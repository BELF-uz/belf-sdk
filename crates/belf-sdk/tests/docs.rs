use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

const REQUIRED_DOCS: &[(&str, &[&str])] = &[
    (
        "docs/README.md",
        &["# BELF SDK documentation", "## Reading paths"],
    ),
    (
        "docs/architecture.md",
        &["# Architecture", "## Architectural boundaries"],
    ),
    (
        "docs/manifest-v1.md",
        &["# Manifest v1", "## Complete field reference"],
    ),
    (
        "docs/module-protocol-v1.md",
        &["# Module Protocol v1", "## Envelope"],
    ),
    (
        "docs/execution-profiles.md",
        &["# Execution profiles", "## Calendar example"],
    ),
    (
        "docs/entitlement-leases.md",
        &["# Entitlement leases", "## Integration status"],
    ),
    ("docs/cli.md", &["# CLI reference", "## Commands"]),
    (
        "docs/module-authoring.md",
        &["# Module authoring", "## End-to-end workflow"],
    ),
    (
        "docs/frontend-host.md",
        &["# Frontend host integration", "## Host contract"],
    ),
    (
        "docs/backend-host.md",
        &["# Backend host integration", "## Extension interfaces"],
    ),
    (
        "docs/native-module-runtime.md",
        &["# Native module runtime", "## Host lifecycle"],
    ),
    (
        "docs/database-and-supabase.md",
        &["# Database and Supabase", "## Ownership rules"],
    ),
    (
        "docs/events-and-jobs.md",
        &["# Events and jobs", "## Event delivery"],
    ),
    (
        "docs/security.md",
        &["# Security model", "## Trust boundaries"],
    ),
    ("docs/testing.md", &["# Testing", "## Required layers"]),
    (
        "docs/packaging-and-publishing.md",
        &["# Packaging and publishing", "## Reproducible archive"],
    ),
    (
        "docs/migration-from-current-belf.md",
        &[
            "# Migration from the current BELF architecture",
            "## Migration sequence",
        ],
    ),
    (
        "docs/templates/module-documentation-template.md",
        &[
            "# <Module display name> module",
            "## Overview",
            "## Operations and lifecycle",
        ],
    ),
    (
        "docs/reference/diagnostic-codes.md",
        &["# Diagnostic codes", "## Stable codes"],
    ),
    (
        "docs/reference/generated-names.md",
        &["# Generated names", "## Calendar example"],
    ),
];

#[test]
fn complete_documentation_set_has_required_headings_and_no_placeholders() {
    let root = repository_root();
    for (relative, headings) in REQUIRED_DOCS {
        let path = root.join(relative);
        let contents = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("missing required documentation {relative}: {error}"));
        for heading in *headings {
            assert!(
                contents.lines().any(|line| line.trim() == *heading),
                "{relative} is missing heading `{heading}`"
            );
        }
        let uppercase = contents.to_ascii_uppercase();
        for placeholder in ["TODO", "TBD", "PLACEHOLDER"] {
            assert!(
                !uppercase.contains(placeholder),
                "{relative} contains unfinished marker `{placeholder}`"
            );
        }
    }
}

#[test]
fn documentation_index_links_every_public_guide_and_repository_readme_links_the_index() {
    let root = repository_root();
    let index = fs::read_to_string(root.join("docs/README.md")).unwrap();
    for (relative, _) in REQUIRED_DOCS.iter().skip(1) {
        let from_docs = relative.strip_prefix("docs/").unwrap();
        assert!(
            index.contains(&format!("]({from_docs})")),
            "docs index does not link {relative}"
        );
    }
    let readme = fs::read_to_string(root.join("README.md")).unwrap();
    assert!(readme.contains("](docs/README.md)"));
}

#[test]
fn every_relative_markdown_link_resolves_to_a_file() {
    let root = repository_root();
    let link = Regex::new(r"\[[^\]]+\]\(([^)]+)\)").unwrap();
    for (relative, _) in REQUIRED_DOCS {
        let source = root.join(relative);
        let contents = fs::read_to_string(&source).unwrap();
        for captures in link.captures_iter(&contents) {
            let target = captures[1].split('#').next().unwrap();
            if target.is_empty()
                || target.starts_with("http://")
                || target.starts_with("https://")
                || target.starts_with("mailto:")
            {
                continue;
            }
            let resolved = source.parent().unwrap().join(target);
            assert!(
                resolved.is_file(),
                "broken documentation link in {relative}: {target}"
            );
        }
    }
}

#[test]
fn cli_and_schema_references_match_the_shipped_surface() {
    let root = repository_root();
    let cli = fs::read_to_string(root.join("docs/cli.md")).unwrap();
    for command in [
        "belf module new",
        "belf module add",
        "belf module generate",
        "belf module validate",
        "belf module check",
        "belf module test",
        "belf module package",
        "belf package verify",
        "belf registry build",
        "belf doctor",
    ] {
        assert!(cli.contains(command), "CLI guide omits `{command}`");
    }

    let manifest = fs::read_to_string(root.join("docs/manifest-v1.md")).unwrap();
    assert!(manifest.contains("schemas/belf.module-v1.schema.json"));
    let protocol = fs::read_to_string(root.join("docs/module-protocol-v1.md")).unwrap();
    assert!(protocol.contains("protocol/module-contract-v1.schema.json"));
    assert!(protocol.contains("protocol/module-protocol-v1.schema.json"));
}

#[test]
fn frontend_docs_require_russian_and_english_translation_parity() {
    let root = repository_root();
    for relative in [
        "docs/manifest-v1.md",
        "docs/module-authoring.md",
        "docs/frontend-host.md",
    ] {
        let contents = fs::read_to_string(root.join(relative)).unwrap();
        assert!(contents.contains("`ru`"), "{relative} omits `ru`");
        assert!(contents.contains("`en`"), "{relative} omits `en`");
        assert!(
            contents.to_ascii_lowercase().contains("parity"),
            "{relative} does not require translation parity"
        );
    }
}

#[test]
fn diagnostic_reference_covers_every_code_emitted_by_the_sdk() {
    let root = repository_root();
    let code_pattern = Regex::new(r#"\"(BELF-[A-Z0-9-]+)\""#).unwrap();
    let mut codes = BTreeSet::new();
    collect_rust_files(&root.join("crates/belf-sdk/src"), &mut |path| {
        let contents = fs::read_to_string(path).unwrap();
        for captures in code_pattern.captures_iter(&contents) {
            codes.insert(captures[1].to_owned());
        }
    });
    let reference = fs::read_to_string(root.join("docs/reference/diagnostic-codes.md")).unwrap();
    for code in codes {
        assert!(
            reference.contains(&format!("`{code}`")),
            "diagnostic reference omits {code}"
        );
    }
}

fn collect_rust_files(directory: &Path, visit: &mut impl FnMut(&Path)) {
    let mut entries = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap())
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, visit);
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
            visit(&path);
        }
    }
}

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn complete_manifest_in_the_guide_passes_sdk_validation() {
    let guide = fs::read_to_string(repository_root().join("docs/manifest-v1.md")).unwrap();
    let yaml = guide
        .split_once("## Full example")
        .unwrap()
        .1
        .split_once("```yaml\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    let manifest: belf_sdk::ModuleManifest = serde_yaml::from_str(yaml).unwrap();
    let report = manifest.validate();
    assert!(report.is_valid(), "{:?}", report.diagnostics);
}

#[test]
fn calendar_profile_example_migrates_the_documented_manifest() {
    let root = repository_root().join("docs");
    let manifest = fs::read_to_string(root.join("manifest-v1.md")).unwrap();
    let profiles = fs::read_to_string(root.join("execution-profiles.md")).unwrap();
    let yaml = |text: &str| -> serde_yaml::Value {
        serde_yaml::from_str(
            text.split_once("```yaml\n")
                .unwrap()
                .1
                .split_once("\n```")
                .unwrap()
                .0,
        )
        .unwrap()
    };
    let mut value = yaml(&manifest);
    let example = yaml(&profiles);
    value["executionProfiles"] = example["executionProfiles"].clone();
    let mixed: belf_sdk::ModuleManifest = serde_yaml::from_value(value.clone()).unwrap();
    assert!(mixed.validate().has_code("BELF-EXECUTION-PROFILE"));
    value.as_mapping_mut().unwrap().remove("runtime");
    let migrated: belf_sdk::ModuleManifest = serde_yaml::from_value(value).unwrap();
    let report = migrated.validate();
    assert!(report.is_valid(), "{:?}", report.diagnostics);
    let normalized = migrated.normalized_execution_profiles().unwrap();
    assert_eq!(
        normalized.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["cloud", "desktop", "panel"]
    );
}

#[test]
fn commercial_contracts_are_pinned_and_documented() {
    use sha2::{Digest, Sha256};
    let root = repository_root();
    let guide = fs::read_to_string(root.join("docs/entitlement-leases.md")).unwrap();
    let profiles = fs::read_to_string(root.join("docs/execution-profiles.md")).unwrap();
    for name in ["native-sidecar", "worker", "saas-service", "web-extension"] {
        assert!(profiles.contains(name), "missing {name}");
    }
    for code in [
        "Invalid",
        "Header",
        "Key",
        "Signature",
        "Time",
        "Binding",
        "Replay",
        "Artifact",
    ] {
        assert!(guide.contains(&format!("`{code}`")), "missing {code}");
    }
    let lock = fs::read_to_string(root.join("fixtures/security/v1.sha256")).unwrap();
    let mut expected = BTreeSet::new();
    for entry in fs::read_dir(root.join("fixtures/security/v1")).unwrap() {
        let path = entry.unwrap().path();
        expected.insert(
            path.strip_prefix(&root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/"),
        );
    }
    for kind in [
        "device-proof",
        "entitlement-lease",
        "organization-trust-policy",
        "package-metadata",
    ] {
        let path = format!("protocol/{kind}-v1.schema.json");
        assert!(guide.contains(&path), "missing {path}");
        expected.insert(path);
    }
    let mut actual = String::new();
    for path in expected {
        let hash = Sha256::digest(fs::read(root.join(&path)).unwrap());
        actual.push_str(&format!("{hash:x}  {path}\n"));
    }
    assert_eq!(lock, actual, "fixture or schema changed");
    let digest = format!("{:x}", Sha256::digest(lock.as_bytes()));
    assert!(guide.contains(&digest), "update handoff digest");
    assert!(
        Regex::new(r"SDK commit `[a-f0-9]{64}`")
            .unwrap()
            .is_match(&guide)
    );
}
