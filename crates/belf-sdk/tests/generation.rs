use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use belf_sdk::manifest::DependencyManifest;
use belf_sdk::{
    ModuleManifest, Preset, ResourceKind, ScaffoldOptions, add_resource, generate_bindings,
    scaffold_module,
};

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-sdk-generation-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn scaffold_calendar(&self) -> PathBuf {
        let root = scaffold_module(ScaffoldOptions {
            module_id: "calendar".to_owned(),
            preset: Preset::Fullstack,
            language: None,
            destination: self.0.clone(),
            in_place: false,
        })
        .unwrap()
        .root;
        add_resource(&root, ResourceKind::Route, "list-events").unwrap();
        add_resource(&root, ResourceKind::Event, "event-created").unwrap();
        root
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn generates_golden_bindings_for_every_language() {
    let temp = TestDirectory::new("golden");
    let root = temp.scaffold_calendar();

    let generated = generate_bindings(&root).unwrap();

    assert_eq!(
        normalize_hash(&fs::read_to_string(root.join("contracts/generated/contracts.ts")).unwrap()),
        include_str!("golden/calendar.contracts.ts")
    );
    assert_eq!(
        normalize_hash(&fs::read_to_string(root.join("contracts/generated/Contracts.cs")).unwrap()),
        include_str!("golden/calendar.Contracts.cs")
    );
    assert_eq!(
        normalize_hash(&fs::read_to_string(root.join("contracts/generated/contracts.rs")).unwrap()),
        include_str!("golden/calendar.contracts.rs")
    );
    assert_eq!(
        normalize_hash(&fs::read_to_string(root.join("contracts/generated/contracts.go")).unwrap()),
        include_str!("golden/calendar.contracts.go")
    );
    assert_eq!(
        normalize_hash(&fs::read_to_string(root.join("contracts/generated/contracts.py")).unwrap()),
        include_str!("golden/calendar.contracts.py")
    );
    assert_eq!(
        normalize_hash(
            &fs::read_to_string(root.join("contracts/generated/Contracts.java")).unwrap()
        ),
        include_str!("golden/calendar.Contracts.java")
    );
    assert_eq!(
        normalize_hash(&fs::read_to_string(root.join("contracts/generated/Contracts.kt")).unwrap()),
        include_str!("golden/calendar.Contracts.kt")
    );
    assert_eq!(generated.files.len(), 8);
}

#[test]
fn keyword_fields_keep_their_json_names_in_java_and_kotlin() {
    let temp = TestDirectory::new("keywords");
    let root = temp.scaffold_calendar();
    let contract_path = root.join("contracts/module.contract.json");
    let mut contract: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&contract_path).unwrap()).unwrap();
    contract["types"]["Tag"] = serde_json::json!({
        "fields": {
            "class": { "type": "string", "required": true },
            "label": { "type": "string", "required": false }
        }
    });
    fs::write(
        &contract_path,
        serde_json::to_string_pretty(&contract).unwrap(),
    )
    .unwrap();

    generate_bindings(&root).unwrap();

    let generated_root = root.join("contracts/generated");
    let java = fs::read_to_string(generated_root.join("Contracts.java")).unwrap();
    assert!(java.contains("import com.fasterxml.jackson.annotation.JsonProperty;"));
    assert!(
        java.contains("public record Tag(@JsonProperty(\"class\") String class_, String label)")
    );
    let kotlin = fs::read_to_string(generated_root.join("Contracts.kt")).unwrap();
    assert!(kotlin.contains("    val `class`: String,\n    val label: String? = null,\n"));
    let python = fs::read_to_string(generated_root.join("contracts.py")).unwrap();
    assert!(python.contains("class_: str"));
}

#[test]
fn generated_headers_and_metadata_bind_files_to_the_source_hash() {
    let temp = TestDirectory::new("hashes");
    let root = temp.scaffold_calendar();

    let generated = generate_bindings(&root).unwrap();
    let metadata: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(root.join("contracts/generated/generation.json")).unwrap(),
    )
    .unwrap();

    assert_eq!(generated.source_hash.len(), 64);
    assert_eq!(metadata["sourceHash"], generated.source_hash);
    assert_eq!(metadata["moduleId"], "calendar");
    assert_eq!(metadata["files"].as_object().unwrap().len(), 7);
    for file in [
        "contracts.ts",
        "Contracts.cs",
        "contracts.rs",
        "contracts.go",
        "contracts.py",
        "Contracts.java",
        "Contracts.kt",
    ] {
        let contents = fs::read_to_string(root.join("contracts/generated").join(file)).unwrap();
        assert!(contents.contains("@generated by belf-sdk"));
        assert!(contents.contains(&format!("source-sha256: {}", generated.source_hash)));
        assert_eq!(metadata["files"][file].as_str().unwrap().len(), 64);
    }
}

#[test]
fn rerunning_generation_is_byte_for_byte_deterministic_and_preserves_services() {
    let temp = TestDirectory::new("deterministic");
    let root = temp.scaffold_calendar();
    let service_path = root.join("services/calendar-service.ts");
    let service_before = fs::read(&service_path).unwrap();
    generate_bindings(&root).unwrap();
    let first = generated_snapshot(&root);

    generate_bindings(&root).unwrap();

    assert_eq!(generated_snapshot(&root), first);
    assert_eq!(fs::read(service_path).unwrap(), service_before);
}

#[test]
fn declared_dependencies_are_the_only_cross_module_binding_imports() {
    let temp = TestDirectory::new("dependencies");
    let root = temp.scaffold_calendar();
    let manifest_path = root.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&manifest_path).unwrap();
    manifest.depends_on.push(DependencyManifest {
        id: belf_sdk::ModuleId::parse("messaging").unwrap(),
        version: "^1.0.0".to_owned(),
    });
    fs::write(&manifest_path, serde_yaml::to_string(&manifest).unwrap()).unwrap();

    generate_bindings(&root).unwrap();

    let generated_root = root.join("contracts/generated");
    let typescript = fs::read_to_string(generated_root.join("contracts.ts")).unwrap();
    let csharp = fs::read_to_string(generated_root.join("Contracts.cs")).unwrap();
    let rust = fs::read_to_string(generated_root.join("contracts.rs")).unwrap();
    let go = fs::read_to_string(generated_root.join("contracts.go")).unwrap();
    assert!(typescript.contains("@belf-module/messaging/contracts"));
    assert!(csharp.contains("Belf.Modules.Messaging.Contracts"));
    assert!(rust.contains("belf_messaging_contracts"));
    assert!(go.contains("belf-modules/messaging/contracts"));
    for contents in [typescript, csharp, rust, go] {
        assert!(!contents.contains("messaging/services"));
        assert!(!contents.contains("messaging/adapters"));
    }
}

#[test]
#[cfg(unix)]
fn generation_rejects_a_symlinked_contracts_ancestor_before_writing() {
    let temp = TestDirectory::new("symlinked-contracts");
    let root = temp.scaffold_calendar();
    let external = temp.0.join("external-contracts");
    fs::rename(root.join("contracts"), &external).unwrap();
    std::os::unix::fs::symlink(&external, root.join("contracts")).unwrap();
    let before = generated_snapshot_in(&external.join("generated"));

    let error = generate_bindings(&root).unwrap_err();

    assert!(error.to_string().contains("unsafe"));
    assert_eq!(generated_snapshot_in(&external.join("generated")), before);
}

fn normalize_hash(contents: &str) -> String {
    contents
        .lines()
        .map(|line| {
            if line.starts_with("// source-sha256: ") {
                "// source-sha256: <SOURCE_HASH>"
            } else if line.starts_with("# source-sha256: ") {
                "# source-sha256: <SOURCE_HASH>"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn generated_snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    generated_snapshot_in(&root.join("contracts/generated"))
}

fn generated_snapshot_in(generated: &Path) -> Vec<(String, Vec<u8>)> {
    let mut entries = fs::read_dir(generated)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.path().is_file())
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    entries
}
