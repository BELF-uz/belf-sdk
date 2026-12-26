use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::path_safety::portable_relative_str;
use crate::{DerivedNames, ModuleId};
pub use belf_module_protocol::{
    ExecutionProfile, ExecutionProfileKind, ExecutionTransport, ServiceLifecycle,
};

pub const MANIFEST_SCHEMA: &str = include_str!("../../../schemas/belf.module-v1.schema.json");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleManifest {
    pub schema_version: u32,
    pub id: ModuleId,
    pub display_name: LocalizedText,
    pub version: String,
    pub compatibility: CompatibilityManifest,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub runtime: Option<RuntimeManifest>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub execution_profiles: Option<Vec<ExecutionProfile>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_requirements: Option<ClientRequirementsManifest>,
    pub depends_on: Vec<DependencyManifest>,
    pub permissions: Vec<PermissionManifest>,
    pub routes: Vec<RouteManifest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rpcs: Vec<RpcManifest>,
    pub events: EventsManifest,
    pub jobs: Vec<JobManifest>,
    pub data: DataManifest,
    pub personal_data: Vec<PersonalDataManifest>,
    pub hooks: HooksManifest,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frontend: Option<FrontendManifest>,
    pub tests: TestsManifest,
}

// Also reject explicit null when loading without schema validation.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl ModuleManifest {
    pub fn load(path: &Path) -> Result<Self, ManifestLoadError> {
        let contents = fs::read_to_string(path).map_err(|source| ManifestLoadError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&contents, path, true)
    }

    pub(crate) fn load_without_schema(path: &Path) -> Result<Self, ManifestLoadError> {
        let contents = fs::read_to_string(path).map_err(|source| ManifestLoadError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&contents, path, false)
    }

    fn parse(
        contents: &str,
        path: &Path,
        validate_schema: bool,
    ) -> Result<Self, ManifestLoadError> {
        if validate_schema {
            let raw: serde_json::Value =
                serde_yaml::from_str(contents).map_err(|source| ManifestLoadError::Parse {
                    path: path.to_path_buf(),
                    source,
                })?;
            let violations = crate::schema_validation::validate(&Self::schema(), &raw);
            if !violations.is_empty() {
                return Err(ManifestLoadError::Schema {
                    path: path.to_path_buf(),
                    violations: violations.join("; "),
                });
            }
        }
        serde_yaml::from_str(contents).map_err(|source| ManifestLoadError::Parse {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn schema() -> serde_json::Value {
        serde_json::from_str(MANIFEST_SCHEMA).expect("bundled manifest schema must be valid JSON")
    }

    pub fn validate(&self) -> ValidationReport {
        let mut report = ValidationReport::default();
        let names = DerivedNames::from(&self.id);

        if self.schema_version != 1 {
            report.error(
                "BELF-MANIFEST-SCHEMA-VERSION",
                "schemaVersion",
                "schemaVersion must be 1",
            );
        }
        if self.display_name.en.trim().is_empty() || self.display_name.ru.trim().is_empty() {
            report.error(
                "BELF-MANIFEST-DISPLAY-NAME",
                "displayName",
                "displayName must contain non-empty en and ru values",
            );
        }
        if Version::parse(&self.version).is_err() {
            report.error(
                "BELF-MANIFEST-VERSION",
                "version",
                "version must be a semantic version",
            );
        }
        if VersionReq::parse(&self.compatibility.core).is_err() || self.compatibility.protocol != 1
        {
            report.error(
                "BELF-MANIFEST-COMPATIBILITY",
                "compatibility",
                "compatibility.core must be a semantic version range and protocol must be 1",
            );
        }

        if let Err(errors) = self.normalized_execution_profiles() {
            report.extend(errors);
        }
        self.validate_client_requirements(&mut report, &names);
        let dependency_ids = self.validate_dependencies(&mut report);
        let permission_ids = self.validate_permissions(&mut report, &names);
        self.validate_routes(&mut report, &permission_ids);
        self.validate_rpcs(&mut report, &permission_ids, &names);
        self.validate_events(&mut report, &dependency_ids, &names);
        self.validate_jobs(&mut report, &names);
        self.validate_data(&mut report, &names);
        self.validate_hooks(&mut report);
        self.validate_frontend(&mut report);

        report
    }

    /// Project one legacy runtime or an explicit profile set into registry order.
    pub fn normalized_execution_profiles(&self) -> Result<Vec<ExecutionProfile>, ValidationReport> {
        let mut report = ValidationReport::default();
        let mut profiles = match (&self.runtime, &self.execution_profiles) {
            (Some(runtime), None) => {
                let native = runtime.kind == "native";
                if !matches!(runtime.kind.as_str(), "node" | "native" | "wasm" | "remote")
                    || runtime.language.trim().is_empty()
                    || !is_safe_relative_path(&runtime.entrypoint)
                {
                    report.error(
                        "BELF-MANIFEST-RUNTIME",
                        "runtime",
                        "invalid runtime kind, language or entrypoint",
                    );
                    return Err(report);
                }
                let kind = match runtime.kind.as_str() {
                    "native" => ExecutionProfileKind::NativeSidecar,
                    "remote" => ExecutionProfileKind::SaasService,
                    _ => ExecutionProfileKind::Worker,
                };
                vec![ExecutionProfile {
                    id: "legacy".into(),
                    kind,
                    language: runtime.language.clone(),
                    entrypoint: Some(runtime.entrypoint.clone()),
                    platforms: Default::default(),
                    transport: if native {
                        ExecutionTransport::Stdio
                    } else {
                        ExecutionTransport::Https
                    },
                    lifecycle: native.then_some(ServiceLifecycle::ChildProcess),
                    dockerfile: None,
                    legacy_runtime_kind: (!native).then(|| runtime.kind.clone()),
                }]
            }
            (None, Some(profiles)) if !profiles.is_empty() => profiles.clone(),
            _ => {
                report.error(
                    "BELF-EXECUTION-PROFILE",
                    "executionProfiles",
                    "declare either runtime or nonempty executionProfiles, never both",
                );
                return Err(report);
            }
        };
        let mut ids = HashSet::new();
        // The native host selects a single child and has no profile selector.
        let mut has_child = false;
        for (index, profile) in profiles.iter().enumerate() {
            let reason = if !ids.insert(&profile.id) {
                Some("duplicate profile ID")
            } else if self.execution_profiles.is_some() && profile.legacy_runtime_kind.is_some() {
                Some("legacyRuntimeKind is reserved for registry projection")
            } else if !profile.files().all(is_safe_relative_path) {
                Some("unsafe profile path")
            } else {
                match profile.validate(self.id.as_str()) {
                    Err(message) => Some(message),
                    Ok(()) if profile.transport == ExecutionTransport::Stdio => {
                        if has_child {
                            Some("only one native child-process/stdio profile is allowed")
                        } else {
                            has_child = true;
                            None
                        }
                    }
                    Ok(()) => None,
                }
            };
            if let Some(message) = reason {
                report.error(
                    "BELF-EXECUTION-PROFILE",
                    format!("executionProfiles[{index}]"),
                    message,
                );
            }
        }
        if !report.is_valid() {
            return Err(report);
        }
        profiles.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(profiles)
    }

    fn validate_client_requirements(&self, report: &mut ValidationReport, names: &DerivedNames) {
        let Some(requirements) = &self.client_requirements else {
            return;
        };
        let mut capabilities = HashSet::new();
        let invalid_capability = requirements.capabilities.is_empty()
            || requirements.capabilities.iter().any(|capability| {
                !capability.starts_with(&names.permission_prefix)
                    || !is_capability_id(capability)
                    || !capabilities.insert(capability)
            });
        if VersionReq::parse(&requirements.version).is_err() || invalid_capability {
            report.error(
                "BELF-MANIFEST-CLIENT-REQUIREMENTS",
                "clientRequirements",
                format!(
                    "client requirements need a semantic version range and unique capabilities starting with `{}`",
                    names.permission_prefix
                ),
            );
        }
    }

    fn validate_dependencies(&self, report: &mut ValidationReport) -> HashSet<String> {
        let mut ids = HashSet::new();
        for (index, dependency) in self.depends_on.iter().enumerate() {
            if dependency.id == self.id {
                report.error(
                    "BELF-MANIFEST-DEPENDENCY-SELF",
                    format!("dependsOn[{index}].id"),
                    "a module cannot depend on itself",
                );
            }
            if !ids.insert(dependency.id.to_string()) {
                report.error(
                    "BELF-MANIFEST-DEPENDENCY-DUPLICATE",
                    format!("dependsOn[{index}].id"),
                    format!("dependency `{}` is declared more than once", dependency.id),
                );
            }
            if VersionReq::parse(&dependency.version).is_err() {
                report.error(
                    "BELF-MANIFEST-DEPENDENCY-VERSION",
                    format!("dependsOn[{index}].version"),
                    "dependency version must be a semantic version range",
                );
            }
        }
        ids
    }

    fn validate_permissions(
        &self,
        report: &mut ValidationReport,
        names: &DerivedNames,
    ) -> HashSet<String> {
        let mut ids = HashSet::new();
        for (index, permission) in self.permissions.iter().enumerate() {
            if !permission.id.starts_with(&names.permission_prefix)
                || !ids.insert(permission.id.clone())
            {
                let code = if ids.contains(&permission.id) {
                    "BELF-MANIFEST-DUPLICATE-PERMISSION"
                } else {
                    "BELF-MANIFEST-PERMISSION-NAMESPACE"
                };
                report.error(
                    code,
                    format!("permissions[{index}].id"),
                    format!(
                        "permission `{}` must be unique and start with `{}`",
                        permission.id, names.permission_prefix
                    ),
                );
            }
        }
        ids
    }

    fn validate_routes(&self, report: &mut ValidationReport, permission_ids: &HashSet<String>) {
        let mut ids = HashSet::new();
        let mut endpoints = HashSet::new();
        for (index, route) in self.routes.iter().enumerate() {
            let endpoint = format!("{} {}", route.method.to_ascii_uppercase(), route.path);
            if !ids.insert(route.id.clone()) || !endpoints.insert(endpoint) {
                report.error(
                    "BELF-MANIFEST-DUPLICATE-ROUTE",
                    format!("routes[{index}]"),
                    format!("route `{}` collides with another route", route.id),
                );
            }
            if !permission_ids.contains(&route.permission) {
                report.error(
                    "BELF-MANIFEST-ROUTE-PERMISSION",
                    format!("routes[{index}].permission"),
                    format!("permission `{}` is not declared", route.permission),
                );
            }
            if !route.path.starts_with('/')
                || route.path.contains("..")
                || !is_safe_relative_path(&route.handler)
            {
                report.error(
                    "BELF-MANIFEST-ROUTE",
                    format!("routes[{index}]"),
                    "route path and handler must be safe module-local paths",
                );
            }
        }
    }

    fn validate_rpcs(
        &self,
        report: &mut ValidationReport,
        permission_ids: &HashSet<String>,
        names: &DerivedNames,
    ) {
        let mut ids = HashSet::new();
        let mut functions = HashSet::new();
        for (index, rpc) in self.rpcs.iter().enumerate() {
            if !rpc.id.starts_with(&names.event_prefix)
                || !ids.insert(rpc.id.clone())
                || !rpc.function.starts_with(&names.sql_prefix)
                || !is_sql_identifier(&rpc.function)
                || !functions.insert(rpc.function.clone())
            {
                report.error(
                    "BELF-MANIFEST-RPC",
                    format!("rpcs[{index}]"),
                    format!("RPC `{}` must be unique and module-owned", rpc.id),
                );
            }
            if !permission_ids.contains(&rpc.permission) {
                report.error(
                    "BELF-MANIFEST-RPC-PERMISSION",
                    format!("rpcs[{index}].permission"),
                    format!("permission `{}` is not declared", rpc.permission),
                );
            }
        }
    }

    fn validate_events(
        &self,
        report: &mut ValidationReport,
        dependency_ids: &HashSet<String>,
        names: &DerivedNames,
    ) {
        let mut event_ids = HashSet::new();
        for (index, event) in self.events.publishes.iter().enumerate() {
            if !event_ids.insert(event.id.clone()) {
                report.error(
                    "BELF-MANIFEST-DUPLICATE-EVENT",
                    format!("events.publishes[{index}].id"),
                    format!("event `{}` is declared more than once", event.id),
                );
            }
            if !event.id.starts_with(&names.event_prefix) || event.delivery != "after-commit" {
                report.error(
                    "BELF-MANIFEST-EVENT",
                    format!("events.publishes[{index}]"),
                    "published events must use the module namespace and after-commit delivery",
                );
            }
        }
        for (index, event) in self.events.subscribes.iter().enumerate() {
            if !event_ids.insert(event.id.clone()) {
                report.error(
                    "BELF-MANIFEST-DUPLICATE-EVENT",
                    format!("events.subscribes[{index}].id"),
                    format!("event `{}` is declared more than once", event.id),
                );
            }
            let owner = event.id.split('.').next().unwrap_or_default();
            if owner != self.id.as_str() && !dependency_ids.contains(owner) {
                report.error(
                    "BELF-MANIFEST-DEPENDENCY-UNDECLARED",
                    format!("events.subscribes[{index}].id"),
                    format!("event owner `{owner}` is not listed in dependsOn"),
                );
            }
            if !is_safe_relative_path(&event.handler) {
                report.error(
                    "BELF-MANIFEST-PATH",
                    format!("events.subscribes[{index}].handler"),
                    "event handlers must use a portable module-relative path",
                );
            }
            if !event.idempotent {
                report.error(
                    "BELF-EVENT-HANDLER-IDEMPOTENCY",
                    format!("events.subscribes[{index}].idempotent"),
                    "event handlers must be declared idempotent",
                );
            }
        }
    }

    fn validate_jobs(&self, report: &mut ValidationReport, names: &DerivedNames) {
        let mut ids = HashSet::new();
        for (index, job) in self.jobs.iter().enumerate() {
            if !job.id.starts_with(&names.event_prefix)
                || !ids.insert(job.id.clone())
                || !is_safe_relative_path(&job.handler)
            {
                report.error(
                    "BELF-MANIFEST-JOB",
                    format!("jobs[{index}]"),
                    format!("job `{}` must be unique and module-owned", job.id),
                );
            }
        }
    }

    fn validate_data(&self, report: &mut ValidationReport, names: &DerivedNames) {
        if self.data.migrations != "forward-only" {
            report.error(
                "BELF-MANIFEST-MIGRATIONS",
                "data.migrations",
                "data.migrations must be forward-only",
            );
        }
        for (index, table) in self.data.tables.iter().enumerate() {
            if !table.starts_with(&names.sql_prefix) || !is_sql_identifier(table) {
                report.error(
                    "BELF-MANIFEST-DATA-OWNERSHIP",
                    format!("data.tables[{index}]"),
                    format!("table `{table}` must start with `{}`", names.sql_prefix),
                );
            }
        }
        for (index, storage) in self.data.storage.iter().enumerate() {
            if !storage.starts_with(&names.storage_prefix) || !is_safe_relative_path(storage) {
                report.error(
                    "BELF-MANIFEST-STORAGE-OWNERSHIP",
                    format!("data.storage[{index}]"),
                    format!(
                        "storage path `{storage}` must start with `{}`",
                        names.storage_prefix
                    ),
                );
            }
        }
    }

    fn validate_hooks(&self, report: &mut ValidationReport) {
        for (name, path) in [
            ("onEnable", self.hooks.on_enable.as_deref()),
            ("onDisable", self.hooks.on_disable.as_deref()),
            (
                "exportPersonalData",
                self.hooks.export_personal_data.as_deref(),
            ),
            (
                "deletePersonalData",
                self.hooks.delete_personal_data.as_deref(),
            ),
        ] {
            if path.is_some_and(|path| !is_safe_relative_path(path)) {
                report.error(
                    "BELF-MANIFEST-PATH",
                    format!("hooks.{name}"),
                    "hook paths must be portable and module-relative",
                );
            }
        }
    }

    fn validate_frontend(&self, report: &mut ValidationReport) {
        let Some(frontend) = &self.frontend else {
            return;
        };
        if !is_safe_relative_path(&frontend.entrypoint)
            || !frontend.translations.iter().any(|locale| locale == "ru")
            || !frontend.translations.iter().any(|locale| locale == "en")
        {
            report.error(
                "BELF-MANIFEST-FRONTEND",
                "frontend",
                "frontend requires a safe entrypoint and ru/en translations",
            );
        }
    }
}

pub(crate) fn is_safe_relative_path(value: &str) -> bool {
    !value.trim().is_empty() && portable_relative_str(value)
}

fn is_sql_identifier(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || *byte == b'_')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn is_capability_id(value: &str) -> bool {
    let Some((owner, capability)) = value.split_once('.') else {
        return false;
    };
    !capability.contains('.')
        && ModuleId::parse(owner).is_ok()
        && ModuleId::parse(capability).is_ok()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LocalizedText {
    pub en: String,
    pub ru: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CompatibilityManifest {
    pub core: String,
    pub protocol: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeManifest {
    pub kind: String,
    pub language: String,
    pub entrypoint: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClientRequirementsManifest {
    pub required: bool,
    pub version: String,
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DependencyManifest {
    pub id: ModuleId,
    pub version: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionManifest {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RouteManifest {
    pub id: String,
    pub method: String,
    pub path: String,
    pub permission: String,
    pub handler: String,
    pub authorization: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RpcManifest {
    pub id: String,
    pub function: String,
    pub permission: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EventsManifest {
    pub publishes: Vec<PublishedEventManifest>,
    pub subscribes: Vec<SubscribedEventManifest>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PublishedEventManifest {
    pub id: String,
    pub contract: String,
    pub delivery: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SubscribedEventManifest {
    pub id: String,
    pub handler: String,
    pub idempotent: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct JobManifest {
    pub id: String,
    pub schedule: String,
    pub handler: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DataManifest {
    pub tables: Vec<String>,
    pub storage: Vec<String>,
    pub migrations: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PersonalDataManifest {
    pub category: String,
    pub fields: Vec<String>,
    pub exportable: bool,
    pub erasable: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HooksManifest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_enable: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_disable: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_personal_data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_personal_data: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrontendManifest {
    pub entrypoint: String,
    pub routes: Vec<FrontendRouteManifest>,
    pub menu: Vec<FrontendMenuManifest>,
    pub translations: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrontendRouteManifest {
    pub id: String,
    pub path: String,
    pub component: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrontendMenuManifest {
    pub id: String,
    pub route: String,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TestsManifest {
    pub commands: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Diagnostic {
    pub code: String,
    pub severity: DiagnosticSeverity,
    pub path: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct ValidationReport {
    pub diagnostics: Vec<Diagnostic>,
}

impl ValidationReport {
    pub fn is_valid(&self) -> bool {
        !self
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
    }

    pub fn has_code(&self, code: &str) -> bool {
        self.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == code)
    }

    pub fn error(
        &mut self,
        code: impl Into<String>,
        path: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.diagnostics.push(Diagnostic {
            code: code.into(),
            severity: DiagnosticSeverity::Error,
            path: path.into(),
            message: message.into(),
        });
    }

    pub fn extend(&mut self, other: ValidationReport) {
        self.diagnostics.extend(other.diagnostics);
    }
}

#[derive(Debug, Error)]
pub enum ManifestLoadError {
    #[error("failed to read manifest `{path}`: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse manifest `{path}`: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_yaml::Error,
    },
    #[error("manifest `{path}` does not conform to Manifest v1: {violations}")]
    Schema { path: PathBuf, violations: String },
}
