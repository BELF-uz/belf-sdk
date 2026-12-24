use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use thiserror::Error;

use crate::contract::{
    CommandContract, ContractEvent, ContractField, ContractType, ModuleContract, TypeDefinition,
};
use crate::manifest::{
    FrontendMenuManifest, FrontendRouteManifest, JobManifest, PermissionManifest, RouteManifest,
    RpcManifest, SubscribedEventManifest,
};
use crate::path_safety::{ensure_existing_parent_directories, ensure_within};
use crate::{DerivedNames, ModuleId, ModuleManifest};

static TRANSACTION_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResourceKind {
    Route,
    Permission,
    Event,
    Handler,
    Job,
    Migration,
    Rpc,
    Page,
    Translation,
}

impl ResourceKind {
    pub const ALL: [&'static str; 9] = [
        "route",
        "permission",
        "event",
        "handler",
        "job",
        "migration",
        "rpc",
        "page",
        "translation",
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Route => "route",
            Self::Permission => "permission",
            Self::Event => "event",
            Self::Handler => "handler",
            Self::Job => "job",
            Self::Migration => "migration",
            Self::Rpc => "rpc",
            Self::Page => "page",
            Self::Translation => "translation",
        }
    }
}

impl fmt::Display for ResourceKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for ResourceKind {
    type Err = ResourceKindParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "route" => Ok(Self::Route),
            "permission" => Ok(Self::Permission),
            "event" => Ok(Self::Event),
            "handler" => Ok(Self::Handler),
            "job" => Ok(Self::Job),
            "migration" => Ok(Self::Migration),
            "rpc" => Ok(Self::Rpc),
            "page" => Ok(Self::Page),
            "translation" => Ok(Self::Translation),
            _ => Err(ResourceKindParseError(value.to_owned())),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResourceResult {
    pub kind: ResourceKind,
    pub logical_id: String,
    pub files: Vec<PathBuf>,
}

pub fn add_resource(
    module_root: &Path,
    kind: ResourceKind,
    name: &str,
) -> Result<ResourceResult, ResourceError> {
    let parsed_name = parse_resource_name(kind, name)?;
    let root = absolute_path(module_root)?;
    ensure_normal_module_root(&root)?;
    for relative in [
        Path::new("belf.module.yaml"),
        Path::new("contracts/module.contract.json"),
    ] {
        ensure_within(&root, relative)
            .map_err(|error| ResourceError::UnsafePlannedPath(error.path))?;
    }

    let manifest_path = root.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&manifest_path)?;
    let baseline_report = manifest.validate();
    if !baseline_report.is_valid() {
        return Err(ResourceError::InvalidModule {
            diagnostics: baseline_report
                .diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.code)
                .collect(),
        });
    }

    let module_id = manifest.id.clone();
    let names = DerivedNames::from(&module_id);
    if let Some(owner) = &parsed_name.owner
        && owner != &module_id
        && !manifest
            .depends_on
            .iter()
            .any(|dependency| &dependency.id == owner)
    {
        return Err(ResourceError::UndeclaredDependency(owner.to_string()));
    }
    let resource_name = parsed_name.local.as_str();
    let logical_id = parsed_name.logical_id(&module_id);
    let file_slug = parsed_name.file_slug(&module_id);
    let mut plan = FilePlan::new(root.clone());
    let mut manifest_changed = false;

    match kind {
        ResourceKind::Permission => {
            if has_permission(&manifest, &logical_id) {
                return Err(ResourceError::AlreadyExists { logical_id });
            }
            manifest.permissions.push(PermissionManifest {
                id: logical_id.clone(),
            });
            manifest_changed = true;
        }
        ResourceKind::Route => {
            if manifest.routes.iter().any(|route| route.id == logical_id) {
                return Err(ResourceError::AlreadyExists { logical_id });
            }
            ensure_permission(&mut manifest, &logical_id);
            let handler = format!("adapters/http/{}-{resource_name}-route", module_id);
            manifest.routes.push(RouteManifest {
                id: logical_id.clone(),
                method: "POST".to_owned(),
                path: format!("/{resource_name}"),
                permission: logical_id.clone(),
                handler,
                authorization: ["organization", "module", "permission", "contract"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
            });
            plan_route_contract(&mut plan, &root, &module_id, &logical_id, resource_name)?;
            plan_route_files(&mut plan, &manifest, resource_name)?;
            manifest_changed = true;
        }
        ResourceKind::Event => {
            if manifest
                .events
                .publishes
                .iter()
                .any(|event| event.id == logical_id)
            {
                return Err(ResourceError::AlreadyExists { logical_id });
            }
            let contract_path = root.join("contracts/module.contract.json");
            let mut contract = ModuleContract::load(&contract_path)?;
            let payload_name = format!("{}Payload", pascal(resource_name));
            if contract.types.contains_key(&payload_name)
                || contract.events.iter().any(|event| event.id == logical_id)
            {
                return Err(ResourceError::AlreadyExists { logical_id });
            }
            contract.types.insert(
                payload_name.clone(),
                TypeDefinition {
                    fields: BTreeMap::from([(
                        "entityId".to_owned(),
                        ContractField {
                            raw_kind: "id".to_owned(),
                            kind: ContractType::Id,
                            required: true,
                            items: None,
                            reference: None,
                        },
                    )]),
                },
            );
            contract.events.push(ContractEvent {
                id: logical_id.clone(),
                payload: payload_name.clone(),
                idempotency: "required".to_owned(),
            });
            let contract_report = contract.validate();
            if !contract_report.is_valid() {
                return Err(ResourceError::InvalidGeneratedState {
                    diagnostics: contract_report
                        .diagnostics
                        .into_iter()
                        .map(|diagnostic| diagnostic.code)
                        .collect(),
                });
            }
            plan.update(
                PathBuf::from("contracts/module.contract.json"),
                json_pretty(&contract)?.into_bytes(),
            )?;
            manifest
                .events
                .publishes
                .push(crate::manifest::PublishedEventManifest {
                    id: logical_id.clone(),
                    contract: payload_name,
                    delivery: "after-commit".to_owned(),
                });
            plan_event_files(&mut plan, &manifest, resource_name)?;
            manifest_changed = true;
        }
        ResourceKind::Handler => {
            if manifest
                .events
                .subscribes
                .iter()
                .any(|event| event.id == logical_id)
            {
                return Err(ResourceError::AlreadyExists { logical_id });
            }
            manifest.events.subscribes.push(SubscribedEventManifest {
                id: logical_id.clone(),
                handler: format!("adapters/events/{}-{file_slug}-handler", module_id),
                idempotent: true,
            });
            plan_handler_files(&mut plan, &manifest, &file_slug)?;
            manifest_changed = true;
        }
        ResourceKind::Job => {
            if manifest.jobs.iter().any(|job| job.id == logical_id) {
                return Err(ResourceError::AlreadyExists { logical_id });
            }
            manifest.jobs.push(JobManifest {
                id: logical_id.clone(),
                schedule: "0 9 * * *".to_owned(),
                handler: format!("adapters/jobs/{}-{resource_name}-job", module_id),
            });
            plan_job_files(&mut plan, &manifest, resource_name)?;
            manifest_changed = true;
        }
        ResourceKind::Migration => {
            plan_migration(&mut plan, &mut manifest, resource_name, &names)?;
            manifest_changed = true;
        }
        ResourceKind::Rpc => {
            if manifest.rpcs.iter().any(|rpc| rpc.id == logical_id) {
                return Err(ResourceError::AlreadyExists { logical_id });
            }
            ensure_permission(&mut manifest, &logical_id);
            let function = format!("{}{}", names.sql_prefix, snake(resource_name));
            manifest.rpcs.push(RpcManifest {
                id: logical_id.clone(),
                function: function.clone(),
                permission: logical_id.clone(),
            });
            plan_rpc(&mut plan, &manifest, resource_name, &function)?;
            manifest_changed = true;
        }
        ResourceKind::Page => {
            let frontend = manifest
                .frontend
                .as_mut()
                .ok_or(ResourceError::FrontendUnavailable)?;
            if frontend.routes.iter().any(|route| route.id == logical_id) {
                return Err(ResourceError::AlreadyExists { logical_id });
            }
            frontend.routes.push(FrontendRouteManifest {
                id: logical_id.clone(),
                path: format!("/{}/{resource_name}", module_id),
                component: format!(
                    "{}{}Page",
                    pascal(module_id.as_str()),
                    pascal(resource_name)
                ),
            });
            frontend.menu.push(FrontendMenuManifest {
                id: logical_id.clone(),
                route: format!("/{}/{resource_name}", module_id),
                label: format!("modules.{}.pages.{resource_name}", module_id),
            });
            plan_page(&mut plan, &module_id, resource_name)?;
            plan_translation(&mut plan, resource_name, &format!("pages.{resource_name}"))?;
            manifest_changed = true;
        }
        ResourceKind::Translation => {
            plan_translation(&mut plan, resource_name, resource_name)?;
        }
    }

    if manifest_changed {
        let report = manifest.validate();
        if !report.is_valid() {
            return Err(ResourceError::InvalidGeneratedState {
                diagnostics: report
                    .diagnostics
                    .into_iter()
                    .map(|diagnostic| diagnostic.code)
                    .collect(),
            });
        }
        plan.update(
            PathBuf::from("belf.module.yaml"),
            serde_yaml::to_string(&manifest)?.into_bytes(),
        )?;
    }

    let files = plan.commit()?;
    Ok(ResourceResult {
        kind,
        logical_id,
        files,
    })
}

fn ensure_permission(manifest: &mut ModuleManifest, id: &str) {
    if !has_permission(manifest, id) {
        manifest
            .permissions
            .push(PermissionManifest { id: id.to_owned() });
    }
}

fn has_permission(manifest: &ModuleManifest, id: &str) -> bool {
    manifest
        .permissions
        .iter()
        .any(|permission| permission.id == id)
}

fn plan_route_contract(
    plan: &mut FilePlan,
    module_root: &Path,
    module_id: &ModuleId,
    logical_id: &str,
    name: &str,
) -> Result<(), ResourceError> {
    let mut contract = ModuleContract::load(&module_root.join("contracts/module.contract.json"))?;
    let base_name = format!("{}{}", pascal(module_id.as_str()), pascal(name));
    let input_name = format!("{base_name}Input");
    let result_name = format!("{base_name}Result");
    if contract
        .commands
        .iter()
        .any(|command| command.id == logical_id)
        || contract.types.contains_key(&input_name)
        || contract.types.contains_key(&result_name)
    {
        return Err(ResourceError::AlreadyExists {
            logical_id: logical_id.to_owned(),
        });
    }
    contract.types.insert(
        input_name.clone(),
        TypeDefinition {
            fields: BTreeMap::from([(
                "organizationId".to_owned(),
                ContractField {
                    raw_kind: "id".to_owned(),
                    kind: ContractType::Id,
                    required: true,
                    items: None,
                    reference: None,
                },
            )]),
        },
    );
    contract.types.insert(
        result_name.clone(),
        TypeDefinition {
            fields: BTreeMap::from([(
                "entityIds".to_owned(),
                ContractField {
                    raw_kind: "array".to_owned(),
                    kind: ContractType::Array,
                    required: true,
                    items: Some("id".to_owned()),
                    reference: None,
                },
            )]),
        },
    );
    contract.commands.push(CommandContract {
        id: logical_id.to_owned(),
        input: input_name,
        output: result_name,
    });
    let report = contract.validate();
    if !report.is_valid() {
        return Err(ResourceError::InvalidGeneratedState {
            diagnostics: report
                .diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.code)
                .collect(),
        });
    }
    plan.update(
        PathBuf::from("contracts/module.contract.json"),
        json_pretty(&contract)?.into_bytes(),
    )
}

// Resource generation has no profile selector. Never pick a language based on input order.
fn resource_language(manifest: &ModuleManifest) -> Result<&str, ResourceError> {
    if let Some(runtime) = &manifest.runtime {
        return Ok(&runtime.language);
    }
    let mut languages = manifest
        .execution_profiles
        .iter()
        .flatten()
        .map(|p| p.language.as_str());
    if let Some(first) = languages.next()
        && languages.all(|s| s == first)
    {
        return Ok(first);
    }
    Err(ResourceError::UnsupportedRuntime(
        "ambiguous profile languages".into(),
    ))
}

fn plan_route_files(
    plan: &mut FilePlan,
    manifest: &ModuleManifest,
    name: &str,
) -> Result<(), ResourceError> {
    let module_id = manifest.id.as_str();
    let type_name = format!("{}{}", pascal(module_id), pascal(name));
    match resource_language(manifest)? {
        "typescript" => {
            plan.create(
                format!("services/{module_id}-{name}-service.ts").into(),
                format!(
                    "import type {{ {type_name}Input, {type_name}Result }} from \"../contracts/generated/contracts.js\";\n\nexport async function execute{type_name}(input: {type_name}Input): Promise<{type_name}Result> {{\n  void input;\n  return {{ entityIds: [] }};\n}}\n"
                )
                .into_bytes(),
            )?;
            plan.create(
                format!("adapters/http/{module_id}-{name}-route.ts").into(),
                format!(
                    "import type {{ {type_name}Input, {type_name}Result }} from \"../../contracts/generated/contracts.js\";\nimport {{ execute{type_name} }} from \"../../services/{module_id}-{name}-service.js\";\n\nexport interface {type_name}RouteContext {{\n  organizationId: string;\n  actorId: string;\n}}\n\nexport interface {type_name}RouteGuards {{\n  organization(request: unknown): Promise<{type_name}RouteContext>;\n  moduleEnabled(organizationId: string, moduleId: string): Promise<void>;\n  permission(organizationId: string, actorId: string, permission: string): Promise<void>;\n  contract(request: unknown, contractName: string): {type_name}Input;\n}}\n\nexport function create{type_name}Route(guards: {type_name}RouteGuards) {{\n  return async function {name_camel}Route(request: unknown): Promise<{type_name}Result> {{\n    const context = await guards.organization(request);\n    await guards.moduleEnabled(context.organizationId, \"{module_id}\");\n    await guards.permission(context.organizationId, context.actorId, \"{module_id}.{name}\");\n    const validated = guards.contract(request, \"{type_name}Input\");\n    const input: {type_name}Input = {{\n      ...validated,\n      organizationId: context.organizationId,\n    }};\n    return execute{type_name}(input);\n  }};\n}}\n",
                    name_camel = camel(name)
                )
                .into_bytes(),
            )?;
        }
        "csharp" => {
            plan.create(
                format!("services/{module_id}-{name}-service.cs").into(),
                format!(
                    "using Belf.Modules.{module_pascal}.Contracts;\n\nnamespace Belf.Modules.{module_pascal}.Services;\n\npublic sealed class {type_name}Service\n{{\n    public Task<{type_name}Result> ExecuteAsync({type_name}Input input, CancellationToken cancellationToken = default)\n    {{\n        cancellationToken.ThrowIfCancellationRequested();\n        return Task.FromResult(new {type_name}Result(Array.Empty<string>()));\n    }}\n}}\n",
                    module_pascal = pascal(module_id)
                )
                .into_bytes(),
            )?;
            plan.create(
                format!("adapters/http/{module_id}-{name}-route.cs").into(),
                format!(
                    "using Belf.Modules.{module_pascal}.Contracts;\nusing Belf.Modules.{module_pascal}.Services;\n\nnamespace Belf.Modules.{module_pascal}.Adapters.Http;\n\npublic sealed record {type_name}RouteContext(string OrganizationId, string ActorId);\n\npublic interface I{type_name}RouteGuards\n{{\n    Task<{type_name}RouteContext> OrganizationAsync(object request, CancellationToken cancellationToken);\n    Task ModuleEnabledAsync(string organizationId, string moduleId, CancellationToken cancellationToken);\n    Task PermissionAsync(string organizationId, string actorId, string permission, CancellationToken cancellationToken);\n    Task<{type_name}Input> ContractAsync(object request, string contractName, CancellationToken cancellationToken);\n}}\n\npublic sealed class {type_name}Route({type_name}Service service, I{type_name}RouteGuards guards)\n{{\n    public async Task<{type_name}Result> InvokeAsync(object request, CancellationToken cancellationToken = default)\n    {{\n        var context = await guards.OrganizationAsync(request, cancellationToken);\n        await guards.ModuleEnabledAsync(context.OrganizationId, \"{module_id}\", cancellationToken);\n        await guards.PermissionAsync(context.OrganizationId, context.ActorId, \"{module_id}.{name}\", cancellationToken);\n        var validated = await guards.ContractAsync(request, \"{type_name}Input\", cancellationToken);\n        var input = validated with {{ OrganizationId = context.OrganizationId }};\n        return await service.ExecuteAsync(input, cancellationToken);\n    }}\n}}\n",
                    module_pascal = pascal(module_id)
                )
                .into_bytes(),
            )?;
        }
        language => return Err(ResourceError::UnsupportedRuntime(language.to_owned())),
    }
    Ok(())
}

fn plan_event_files(
    plan: &mut FilePlan,
    manifest: &ModuleManifest,
    name: &str,
) -> Result<(), ResourceError> {
    let module_id = manifest.id.as_str();
    let type_name = format!("{}{}", pascal(module_id), pascal(name));
    match resource_language(manifest)? {
        "typescript" => plan.create(
            format!("services/{module_id}-{name}-publisher.ts").into(),
            format!(
                "export interface EventOutbox {{\n  publishAfterCommit(event: {{ id: string; name: string; payload: {{ entityId: string }}; idempotencyKey: string }}): Promise<void>;\n}}\n\nexport async function publish{type_name}(outbox: EventOutbox, eventId: string, entityId: string) {{\n  await outbox.publishAfterCommit({{ id: eventId, name: \"{module_id}.{name}\", payload: {{ entityId }}, idempotencyKey: eventId }});\n}}\n"
            )
            .into_bytes(),
        )?,
        "csharp" => plan.create(
            format!("services/{module_id}-{name}-publisher.cs").into(),
            format!(
                "namespace Belf.Modules.{module_pascal}.Services;\n\npublic sealed record {type_name}Event(string Id, string Name, string EntityId, string IdempotencyKey);\n\npublic interface I{type_name}EventOutbox\n{{\n    Task PublishAfterCommitAsync({type_name}Event moduleEvent, CancellationToken cancellationToken);\n}}\n\npublic sealed class {type_name}Publisher(I{type_name}EventOutbox outbox)\n{{\n    public Task PublishAsync(string eventId, string entityId, CancellationToken cancellationToken = default) =>\n        outbox.PublishAfterCommitAsync(\n            new {type_name}Event(eventId, \"{module_id}.{name}\", entityId, eventId),\n            cancellationToken);\n}}\n",
                module_pascal = pascal(module_id)
            )
            .into_bytes(),
        )?,
        language => return Err(ResourceError::UnsupportedRuntime(language.to_owned())),
    }
    Ok(())
}

fn plan_handler_files(
    plan: &mut FilePlan,
    manifest: &ModuleManifest,
    name: &str,
) -> Result<(), ResourceError> {
    let module_id = manifest.id.as_str();
    let type_name = format!("{}{}", pascal(module_id), pascal(name));
    match resource_language(manifest)? {
        "typescript" => {
            plan.create(
                format!("services/{module_id}-{name}-handler-service.ts").into(),
                format!(
                    "export interface ProcessedEventStore {{\n  claim(idempotencyKey: string): Promise<boolean>;\n}}\n\nexport async function handle{type_name}(store: ProcessedEventStore, idempotencyKey: string, entityId: string) {{\n  if (!(await store.claim(idempotencyKey))) return {{ duplicate: true }};\n  return {{ duplicate: false, entityId }};\n}}\n"
                )
                .into_bytes(),
            )?;
            plan.create(
                format!("adapters/events/{module_id}-{name}-handler.ts").into(),
                format!(
                    "export {{ handle{type_name} }} from \"../../services/{module_id}-{name}-handler-service.js\";\n"
                )
                .into_bytes(),
            )?;
        }
        "csharp" => {
            plan.create(
                format!("services/{module_id}-{name}-handler-service.cs").into(),
                format!(
                    "namespace Belf.Modules.{module_pascal}.Services;\n\npublic interface I{type_name}ProcessedEventStore\n{{\n    Task<bool> ClaimAsync(string idempotencyKey, CancellationToken cancellationToken);\n}}\n\npublic sealed record {type_name}HandlerResult(bool Duplicate, string EntityId);\n\npublic sealed class {type_name}HandlerService(I{type_name}ProcessedEventStore store)\n{{\n    public async Task<{type_name}HandlerResult> HandleAsync(string idempotencyKey, string entityId, CancellationToken cancellationToken = default)\n    {{\n        if (!await store.ClaimAsync(idempotencyKey, cancellationToken))\n        {{\n            return new {type_name}HandlerResult(true, entityId);\n        }}\n\n        return new {type_name}HandlerResult(false, entityId);\n    }}\n}}\n",
                    module_pascal = pascal(module_id)
                )
                .into_bytes(),
            )?;
            plan.create(
                format!("adapters/events/{module_id}-{name}-handler.cs").into(),
                format!(
                    "using Belf.Modules.{module_pascal}.Services;\n\nnamespace Belf.Modules.{module_pascal}.Adapters.Events;\n\npublic sealed class {type_name}Handler({type_name}HandlerService service)\n{{\n    public Task<{type_name}HandlerResult> HandleAsync(string idempotencyKey, string entityId, CancellationToken cancellationToken = default) =>\n        service.HandleAsync(idempotencyKey, entityId, cancellationToken);\n}}\n",
                    module_pascal = pascal(module_id)
                )
                .into_bytes(),
            )?;
        }
        language => return Err(ResourceError::UnsupportedRuntime(language.to_owned())),
    }
    Ok(())
}

fn plan_job_files(
    plan: &mut FilePlan,
    manifest: &ModuleManifest,
    name: &str,
) -> Result<(), ResourceError> {
    let module_id = manifest.id.as_str();
    let type_name = format!("{}{}", pascal(module_id), pascal(name));
    match resource_language(manifest)? {
        "typescript" => {
            plan.create(
                format!("services/{module_id}-{name}-job-service.ts").into(),
                format!(
                    "export async function run{type_name}Job(organizationId: string) {{\n  return {{ moduleId: \"{module_id}\", organizationId }};\n}}\n"
                )
                .into_bytes(),
            )?;
            plan.create(
                format!("adapters/jobs/{module_id}-{name}-job.ts").into(),
                format!(
                    "export {{ run{type_name}Job }} from \"../../services/{module_id}-{name}-job-service.js\";\n"
                )
                .into_bytes(),
            )?;
        }
        "csharp" => {
            plan.create(
                format!("services/{module_id}-{name}-job-service.cs").into(),
                format!(
                    "namespace Belf.Modules.{module_pascal}.Services;\n\npublic sealed record {type_name}JobResult(string ModuleId, string OrganizationId);\n\npublic sealed class {type_name}JobService\n{{\n    public Task<{type_name}JobResult> RunAsync(string organizationId, CancellationToken cancellationToken = default) =>\n        Task.FromResult(new {type_name}JobResult(\"{module_id}\", organizationId));\n}}\n",
                    module_pascal = pascal(module_id)
                )
                .into_bytes(),
            )?;
            plan.create(
                format!("adapters/jobs/{module_id}-{name}-job.cs").into(),
                format!(
                    "using Belf.Modules.{module_pascal}.Services;\n\nnamespace Belf.Modules.{module_pascal}.Adapters.Jobs;\n\npublic sealed class {type_name}Job({type_name}JobService service)\n{{\n    public Task<{type_name}JobResult> RunAsync(string organizationId, CancellationToken cancellationToken = default) =>\n        service.RunAsync(organizationId, cancellationToken);\n}}\n",
                    module_pascal = pascal(module_id)
                )
                .into_bytes(),
            )?;
        }
        language => return Err(ResourceError::UnsupportedRuntime(language.to_owned())),
    }
    Ok(())
}

fn plan_migration(
    plan: &mut FilePlan,
    manifest: &mut ModuleManifest,
    name: &str,
    names: &DerivedNames,
) -> Result<(), ResourceError> {
    let migrations = plan.root.join("db/migrations");
    let duplicate_suffix = format!("_{}_{}.sql", snake(manifest.id.as_str()), snake(name));
    for entry in fs::read_dir(&migrations).map_err(|source| ResourceError::Io {
        action: "read migration directory",
        path: migrations.clone(),
        source,
    })? {
        let entry = entry.map_err(|source| ResourceError::Io {
            action: "read migration entry",
            path: migrations.clone(),
            source,
        })?;
        if entry
            .file_name()
            .to_string_lossy()
            .ends_with(&duplicate_suffix)
        {
            return Err(ResourceError::AlreadyExists {
                logical_id: format!("{}.{}", manifest.id, name),
            });
        }
    }
    let sequence = next_migration_sequence(&migrations)?;
    let module_id = manifest.id.to_string();
    let migration_path = PathBuf::from(format!(
        "db/migrations/{sequence:04}_{}_{}.sql",
        snake(&module_id),
        snake(name)
    ));

    if let Some(table_slug) = name.strip_prefix("create-") {
        let table = format!("{}{}", names.sql_prefix, snake(table_slug));
        if manifest.data.tables.iter().any(|item| item == &table) {
            return Err(ResourceError::AlreadyExists {
                logical_id: format!("table:{table}"),
            });
        }
        manifest.data.tables.push(table.clone());
        let read_permission = format!("{module_id}.read");
        ensure_permission(manifest, &read_permission);
        plan.create(migration_path, migration_sql(&table).into_bytes())?;
        plan.create(
            PathBuf::from(format!("db/policies/{table}.sql")),
            policy_sql(&table, &module_id, &read_permission).into_bytes(),
        )?;
        plan.create(
            PathBuf::from(format!("db/tests/{table}_policy.sql")),
            policy_test_sql(&table, &read_permission).into_bytes(),
        )?;
    } else {
        plan.create(
            migration_path,
            format!(
                "-- Forward-only migration for {module_id}.{name}.\nbegin;\n\n-- Add module-owned, forward-only SQL statements in this transaction.\n\ncommit;\n"
            )
            .into_bytes(),
        )?;
    }
    Ok(())
}

fn plan_rpc(
    plan: &mut FilePlan,
    manifest: &ModuleManifest,
    _name: &str,
    function: &str,
) -> Result<(), ResourceError> {
    let rpc = manifest
        .rpcs
        .iter()
        .find(|rpc| rpc.function == function)
        .expect("RPC was added before planning files");
    plan.create(
        PathBuf::from(format!("db/functions/{function}.sql")),
        rpc_sql(function, manifest.id.as_str(), &rpc.permission).into_bytes(),
    )?;
    plan.create(
        PathBuf::from(format!("db/tests/{function}_denial.sql")),
        rpc_test_sql(function, &rpc.permission).into_bytes(),
    )?;
    Ok(())
}

fn plan_page(plan: &mut FilePlan, module_id: &ModuleId, name: &str) -> Result<(), ResourceError> {
    let component = format!("{}{}Page", pascal(module_id.as_str()), pascal(name));
    let css_prefix = DerivedNames::from(module_id).css_prefix;
    plan.create(
        PathBuf::from(format!("frontend/pages/{module_id}-{name}.jsx")),
        format!(
            "export function {component}() {{\n  return <section className=\"{css_prefix}page-{name}\">{title}</section>;\n}}\n",
            title = title(name)
        )
        .into_bytes(),
    )?;
    let page_path = format!("./pages/{module_id}-{name}.jsx");
    append_frontend_projection(
        plan,
        Path::new("frontend/index.jsx"),
        &format!("\nexport {{ {component} }} from \"{page_path}\";\n"),
    )?;
    append_frontend_projection(
        plan,
        Path::new("frontend/routes.jsx"),
        &format!(
            "\nroutes.push({{\n  id: \"{module_id}.{name}\",\n  path: \"/{module_id}/{name}\",\n  component: lazy(() =>\n    import(\"{page_path}\").then((module) => ({{ default: module.{component} }})),\n  ),\n}});\n"
        ),
    )?;
    append_frontend_projection(
        plan,
        Path::new("frontend/menu.js"),
        &format!(
            "\nmenuItems.push({{\n  id: \"{module_id}.{name}\",\n  route: \"/{module_id}/{name}\",\n  label: \"modules.{module_id}.pages.{name}\",\n}});\n"
        ),
    )?;
    Ok(())
}

fn append_frontend_projection(
    plan: &mut FilePlan,
    relative: &Path,
    addition: &str,
) -> Result<(), ResourceError> {
    let target = plan.root.join(relative);
    let mut contents = fs::read_to_string(&target).map_err(|source| ResourceError::Io {
        action: "read frontend projection",
        path: target,
        source,
    })?;
    contents.push_str(addition);
    plan.update(relative.to_path_buf(), contents.into_bytes())
}

fn plan_translation(
    plan: &mut FilePlan,
    resource_name: &str,
    key: &str,
) -> Result<(), ResourceError> {
    for locale in ["ru", "en"] {
        let relative = PathBuf::from(format!("frontend/i18n/{locale}.json"));
        let target = plan.root.join(&relative);
        let contents = fs::read_to_string(&target).map_err(|source| ResourceError::Io {
            action: "read translation file",
            path: target.clone(),
            source,
        })?;
        let mut translations: BTreeMap<String, String> = serde_json::from_str(&contents)?;
        if translations.contains_key(key) {
            return Err(ResourceError::AlreadyExists {
                logical_id: format!("translation:{key}:{locale}"),
            });
        }
        translations.insert(key.to_owned(), title(resource_name));
        plan.update(relative, json_pretty(&translations)?.into_bytes())?;
    }
    Ok(())
}

fn migration_sql(table: &str) -> String {
    format!(
        "-- Forward-only, module-owned migration.\nbegin;\n\ncreate table public.{table} (\n  id uuid primary key,\n  organization_id uuid not null references core.organizations(id),\n  created_at timestamptz not null default now()\n);\n\nalter table public.{table} enable row level security;\nrevoke all on table public.{table} from anon, authenticated;\ngrant select on table public.{table} to authenticated;\n\ncommit;\n"
    )
}

fn policy_sql(table: &str, module_id: &str, permission: &str) -> String {
    format!(
        "create policy \"{table}_select\" on public.{table}\nfor select to authenticated\nusing ((select core.module_access_allowed(organization_id, '{module_id}', '{permission}')));\n"
    )
}

fn policy_test_sql(table: &str, permission: &str) -> String {
    format!(
        "begin;\nselect plan(4);\n\n-- wrong organization context\nselect set_config('belf.test.organization_id', '00000000-0000-0000-0000-000000000099', true);\nselect set_config('belf.test.permissions', '{permission}', true);\nselect set_config('belf.test.module_enabled', 'true', true);\nselect throws_ok($$ select * from public.{table} $$, '42501', 'wrong organization is denied');\n\n-- missing permission context\nselect set_config('belf.test.organization_id', '00000000-0000-0000-0000-000000000001', true);\nselect set_config('belf.test.permissions', '', true);\nselect set_config('belf.test.module_enabled', 'true', true);\nselect throws_ok($$ select * from public.{table} $$, '42501', 'missing permission is denied');\n\n-- disabled module context\nselect set_config('belf.test.organization_id', '00000000-0000-0000-0000-000000000001', true);\nselect set_config('belf.test.permissions', '{permission}', true);\nselect set_config('belf.test.module_enabled', 'false', true);\nselect throws_ok($$ select * from public.{table} $$, '42501', 'module disabled is denied');\n\n-- authenticated readers never receive write grants by default\nselect throws_ok($$ insert into public.{table} (id, organization_id) values ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000001') $$, '42501', 'write access is denied');\n\nselect * from finish();\nrollback;\n"
    )
}

fn rpc_sql(function: &str, module_id: &str, permission: &str) -> String {
    format!(
        "create or replace function public.{function}(p_organization_id uuid)\nreturns jsonb\nlanguage plpgsql\nsecurity invoker\nset search_path = ''\nas $function$\nbegin\n  perform core.assert_module_access(p_organization_id, '{module_id}', '{permission}');\n  return jsonb_build_object('ids', jsonb_build_array());\nend;\n$function$;\n\nrevoke all on function public.{function}(uuid) from public, anon;\ngrant execute on function public.{function}(uuid) to authenticated;\n"
    )
}

fn rpc_test_sql(function: &str, permission: &str) -> String {
    format!(
        "begin;\nselect plan(3);\n\n-- wrong organization context\nselect set_config('belf.test.organization_id', '00000000-0000-0000-0000-000000000099', true);\nselect set_config('belf.test.permissions', '{permission}', true);\nselect set_config('belf.test.module_enabled', 'true', true);\nselect throws_ok($$ select public.{function}('00000000-0000-0000-0000-000000000001') $$, '42501', 'wrong organization is denied');\n\n-- missing permission context\nselect set_config('belf.test.organization_id', '00000000-0000-0000-0000-000000000001', true);\nselect set_config('belf.test.permissions', '', true);\nselect set_config('belf.test.module_enabled', 'true', true);\nselect throws_ok($$ select public.{function}('00000000-0000-0000-0000-000000000001') $$, '42501', 'missing permission is denied');\n\n-- disabled module context\nselect set_config('belf.test.organization_id', '00000000-0000-0000-0000-000000000001', true);\nselect set_config('belf.test.permissions', '{permission}', true);\nselect set_config('belf.test.module_enabled', 'false', true);\nselect throws_ok($$ select public.{function}('00000000-0000-0000-0000-000000000001') $$, '42501', 'module disabled is denied');\n\nselect * from finish();\nrollback;\n"
    )
}

fn next_migration_sequence(directory: &Path) -> Result<u32, ResourceError> {
    let mut maximum = 0_u32;
    for entry in fs::read_dir(directory).map_err(|source| ResourceError::Io {
        action: "read migration directory",
        path: directory.to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| ResourceError::Io {
            action: "read migration entry",
            path: directory.to_path_buf(),
            source,
        })?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if let Some(prefix) = name.split('_').next()
            && prefix.len() == 4
            && let Ok(sequence) = prefix.parse::<u32>()
        {
            maximum = maximum.max(sequence);
        }
    }
    maximum
        .checked_add(1)
        .ok_or(ResourceError::MigrationSequenceExhausted)
}

struct ParsedResourceName {
    owner: Option<ModuleId>,
    local: String,
}

impl ParsedResourceName {
    fn logical_id(&self, module_id: &ModuleId) -> String {
        format!(
            "{}.{}",
            self.owner.as_ref().unwrap_or(module_id),
            self.local
        )
    }

    fn file_slug(&self, module_id: &ModuleId) -> String {
        match &self.owner {
            Some(owner) if owner != module_id => format!("{}-{}", owner, self.local),
            _ => self.local.clone(),
        }
    }
}

fn parse_resource_name(
    kind: ResourceKind,
    value: &str,
) -> Result<ParsedResourceName, ResourceError> {
    if kind == ResourceKind::Handler
        && let Some((owner, local)) = value.split_once('.')
        && !local.contains('.')
    {
        let owner = ModuleId::parse(owner)
            .map_err(|_| ResourceError::InvalidResourceName(value.to_owned()))?;
        ModuleId::parse(local).map_err(|_| ResourceError::InvalidResourceName(value.to_owned()))?;
        return Ok(ParsedResourceName {
            owner: Some(owner),
            local: local.to_owned(),
        });
    }
    ModuleId::parse(value).map_err(|_| ResourceError::InvalidResourceName(value.to_owned()))?;
    Ok(ParsedResourceName {
        owner: None,
        local: value.to_owned(),
    })
}

fn ensure_normal_module_root(root: &Path) -> Result<(), ResourceError> {
    let metadata = fs::symlink_metadata(root).map_err(|source| ResourceError::Io {
        action: "inspect module root",
        path: root.to_path_buf(),
        source,
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(ResourceError::InvalidModuleRoot(root.to_path_buf()));
    }
    Ok(())
}

fn absolute_path(path: &Path) -> Result<PathBuf, ResourceError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|current| current.join(path))
            .map_err(|source| ResourceError::Io {
                action: "resolve module root",
                path: path.to_path_buf(),
                source,
            })
    }
}

fn pascal(value: &str) -> String {
    value
        .split('-')
        .map(|segment| {
            let mut characters = segment.chars();
            match characters.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

fn camel(value: &str) -> String {
    let pascal = pascal(value);
    let mut characters = pascal.chars();
    match characters.next() {
        Some(first) => first.to_ascii_lowercase().to_string() + characters.as_str(),
        None => String::new(),
    }
}

fn snake(value: &str) -> String {
    value.replace('-', "_")
}

fn title(value: &str) -> String {
    value
        .split('-')
        .map(|segment| {
            let mut characters = segment.chars();
            match characters.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn json_pretty<T: serde::Serialize>(value: &T) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(value).map(|mut contents| {
        contents.push('\n');
        contents
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PlannedMode {
    Create,
    Update,
}

struct PlannedFile {
    mode: PlannedMode,
    contents: Vec<u8>,
}

struct FilePlan {
    root: PathBuf,
    files: BTreeMap<PathBuf, PlannedFile>,
}

impl FilePlan {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            files: BTreeMap::new(),
        }
    }

    fn create(&mut self, relative: PathBuf, contents: Vec<u8>) -> Result<(), ResourceError> {
        self.insert(relative, contents, PlannedMode::Create)
    }

    fn update(&mut self, relative: PathBuf, contents: Vec<u8>) -> Result<(), ResourceError> {
        self.insert(relative, contents, PlannedMode::Update)
    }

    fn insert(
        &mut self,
        relative: PathBuf,
        contents: Vec<u8>,
        mode: PlannedMode,
    ) -> Result<(), ResourceError> {
        if !safe_relative_path(&relative) || self.files.contains_key(&relative) {
            return Err(ResourceError::UnsafePlannedPath(relative));
        }
        let target = self.root.join(&relative);
        match mode {
            PlannedMode::Create if target.exists() => {
                return Err(ResourceError::FileAlreadyExists(relative));
            }
            PlannedMode::Update if !target.is_file() => {
                return Err(ResourceError::MissingOwnedFile(relative));
            }
            _ => {}
        }
        self.files.insert(relative, PlannedFile { mode, contents });
        Ok(())
    }

    fn commit(self) -> Result<Vec<PathBuf>, ResourceError> {
        let token = format!(
            "{}-{}",
            std::process::id(),
            TRANSACTION_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        );
        let mut prepared = Vec::new();

        for relative in self.files.keys() {
            ensure_existing_parent_directories(&self.root, relative)
                .map_err(|error| ResourceError::UnsafePlannedPath(error.path))?;
        }

        for (relative, planned) in &self.files {
            let target = self.root.join(relative);
            let temporary = sibling_path(&target, &format!("belf-tmp-{token}"))?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
                .map_err(|source| ResourceError::Io {
                    action: "create resource temporary file",
                    path: temporary.clone(),
                    source,
                })?;
            if let Err(source) = file.write_all(&planned.contents) {
                let _ = fs::remove_file(&temporary);
                cleanup_temporaries(&prepared);
                return Err(ResourceError::Io {
                    action: "write resource temporary file",
                    path: temporary,
                    source,
                });
            }
            prepared.push(PreparedFile {
                relative: relative.clone(),
                target,
                temporary,
                mode: planned.mode,
                backup: None,
                installed: false,
            });
        }

        for index in 0..prepared.len() {
            if prepared[index].mode == PlannedMode::Update {
                let backup =
                    sibling_path(&prepared[index].target, &format!("belf-backup-{token}"))?;
                if let Err(source) = fs::rename(&prepared[index].target, &backup) {
                    rollback(&mut prepared);
                    return Err(ResourceError::Io {
                        action: "backup owned file",
                        path: prepared[index].target.clone(),
                        source,
                    });
                }
                prepared[index].backup = Some(backup);
            }
            if let Err(source) = fs::rename(&prepared[index].temporary, &prepared[index].target) {
                rollback(&mut prepared);
                return Err(ResourceError::Io {
                    action: "install resource file",
                    path: prepared[index].target.clone(),
                    source,
                });
            }
            prepared[index].installed = true;
        }

        for file in &prepared {
            if let Some(backup) = &file.backup {
                fs::remove_file(backup).map_err(|source| ResourceError::Io {
                    action: "remove resource backup",
                    path: backup.clone(),
                    source,
                })?;
            }
        }

        Ok(prepared.into_iter().map(|file| file.relative).collect())
    }
}

struct PreparedFile {
    relative: PathBuf,
    target: PathBuf,
    temporary: PathBuf,
    mode: PlannedMode,
    backup: Option<PathBuf>,
    installed: bool,
}

fn rollback(files: &mut [PreparedFile]) {
    for file in files.iter_mut().rev() {
        if file.installed {
            let _ = fs::remove_file(&file.target);
            file.installed = false;
        }
        if let Some(backup) = file.backup.take() {
            let _ = fs::rename(backup, &file.target);
        }
        if file.temporary.exists() {
            let _ = fs::remove_file(&file.temporary);
        }
    }
}

fn cleanup_temporaries(files: &[PreparedFile]) {
    for file in files {
        let _ = fs::remove_file(&file.temporary);
    }
}

fn sibling_path(path: &Path, suffix: &str) -> Result<PathBuf, ResourceError> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| ResourceError::UnsafePlannedPath(path.to_path_buf()))?;
    Ok(path.with_file_name(format!(".{file_name}.{suffix}")))
}

fn safe_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

#[derive(Debug, Error, Eq, PartialEq)]
#[error(
    "unknown resource kind `{0}`; expected one of: route, permission, event, handler, job, migration, rpc, page, translation"
)]
pub struct ResourceKindParseError(pub String);

#[derive(Debug, Error)]
pub enum ResourceError {
    #[error("invalid resource name `{0}`; expected lowercase kebab-case")]
    InvalidResourceName(String),
    #[error("resource `{logical_id}` already exists")]
    AlreadyExists { logical_id: String },
    #[error("file `{0}` already exists and is user-owned")]
    FileAlreadyExists(PathBuf),
    #[error("owned file `{0}` is missing")]
    MissingOwnedFile(PathBuf),
    #[error("module root `{0}` must be a normal directory")]
    InvalidModuleRoot(PathBuf),
    #[error("resource path `{0}` is unsafe")]
    UnsafePlannedPath(PathBuf),
    #[error("frontend resources are unavailable because the manifest has no frontend contribution")]
    FrontendUnavailable,
    #[error("module `{0}` must be declared in dependsOn before its event can be handled")]
    UndeclaredDependency(String),
    #[error("resource generation is not available for runtime language `{0}`")]
    UnsupportedRuntime(String),
    #[error("migration sequence is exhausted")]
    MigrationSequenceExhausted,
    #[error("module is invalid before generation: {diagnostics:?}")]
    InvalidModule { diagnostics: Vec<String> },
    #[error("generated resource state is invalid: {diagnostics:?}")]
    InvalidGeneratedState { diagnostics: Vec<String> },
    #[error(transparent)]
    LoadManifest(#[from] crate::ManifestLoadError),
    #[error(transparent)]
    LoadContract(#[from] crate::ContractLoadError),
    #[error("failed to serialize manifest: {0}")]
    SerializeManifest(#[from] serde_yaml::Error),
    #[error("failed to read or write JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("failed to {action} at `{path}`: {source}")]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
