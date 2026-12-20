use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use belf_module_host::{
    InstallError, InstalledModule, RuntimeCompatibility, RuntimeDescriptor, RuntimeModule,
};
use serde_json::json;

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestInstall {
    root: PathBuf,
    module: RuntimeModule,
}

impl TestInstall {
    fn new() -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "belf-module-host-install-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let version = root.join("employee-monitoring/versions/0.1.0");
        fs::create_dir_all(version.join("bin")).unwrap();
        fs::write(
            root.join("employee-monitoring/current.json"),
            serde_json::to_vec(&json!({
                "moduleId": "employee-monitoring",
                "version": "0.1.0"
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            version.join("module.json"),
            serde_json::to_vec(&json!({
                "id": "employee-monitoring",
                "version": "0.1.0"
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(version.join(platform_entrypoint()), b"fixture").unwrap();

        Self {
            root,
            module: RuntimeModule {
                id: "employee-monitoring".to_owned(),
                version: "0.1.0".to_owned(),
                directory: "employee-monitoring".to_owned(),
                manifest: PathBuf::from("belf.module.yaml"),
                contract: PathBuf::from("contracts/module.contract.json"),
                compatibility: RuntimeCompatibility {
                    core: ">=1.0.0, <2.0.0".to_owned(),
                    protocol: 1,
                },
                runtime: RuntimeDescriptor {
                    kind: "native".to_owned(),
                    language: "csharp".to_owned(),
                    entrypoint: PathBuf::from("bin/employee-monitoring"),
                },
                client_requirements: None,
            },
        }
    }

    fn module_root(&self) -> PathBuf {
        self.root.join("employee-monitoring")
    }

    fn version_root(&self) -> PathBuf {
        self.module_root().join("versions/0.1.0")
    }
}

impl Drop for TestInstall {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn resolves_the_declared_executable_beneath_the_active_version() {
    let install = TestInstall::new();

    let resolved = InstalledModule::resolve(&install.root, &install.module).unwrap();

    assert_eq!(resolved.module_id(), "employee-monitoring");
    assert_eq!(resolved.version(), "0.1.0");
    assert_eq!(
        resolved.executable(),
        install
            .version_root()
            .join(platform_entrypoint())
            .canonicalize()
            .unwrap()
    );
    assert_eq!(resolved.executable_sha256().len(), 32);
}

#[test]
fn rejects_disabled_and_identity_mismatched_modules() {
    let install = TestInstall::new();
    fs::write(install.module_root().join("disabled.json"), b"{}").unwrap();
    assert!(matches!(
        InstalledModule::resolve(&install.root, &install.module),
        Err(InstallError::Disabled(id)) if id == "employee-monitoring"
    ));
    fs::remove_file(install.module_root().join("disabled.json")).unwrap();

    fs::write(
        install.module_root().join("current.json"),
        br#"{"moduleId":"calendar","version":"0.1.0"}"#,
    )
    .unwrap();
    assert!(matches!(
        InstalledModule::resolve(&install.root, &install.module),
        Err(InstallError::PointerIdentity { .. })
    ));
}

#[test]
fn rejects_pointer_version_and_marker_identity_mismatches() {
    let install = TestInstall::new();
    fs::write(
        install.module_root().join("current.json"),
        br#"{"moduleId":"employee-monitoring","version":"0.2.0"}"#,
    )
    .unwrap();
    assert!(matches!(
        InstalledModule::resolve(&install.root, &install.module),
        Err(InstallError::VersionMismatch { .. })
    ));

    fs::write(
        install.module_root().join("current.json"),
        br#"{"moduleId":"employee-monitoring","version":"0.1.0"}"#,
    )
    .unwrap();
    fs::write(
        install.version_root().join("module.json"),
        br#"{"id":"calendar","version":"0.1.0"}"#,
    )
    .unwrap();
    assert!(matches!(
        InstalledModule::resolve(&install.root, &install.module),
        Err(InstallError::MarkerIdentity { .. })
    ));
}

#[test]
fn rejects_absolute_and_traversing_entrypoints() {
    let install = TestInstall::new();
    let mut module = install.module.clone();
    module.runtime.entrypoint = PathBuf::from("../outside");
    assert!(matches!(
        InstalledModule::resolve(&install.root, &module),
        Err(InstallError::UnsafePath { .. })
    ));

    module.runtime.entrypoint = if cfg!(windows) {
        PathBuf::from(r"C:\outside.exe")
    } else {
        PathBuf::from("/outside")
    };
    assert!(matches!(
        InstalledModule::resolve(&install.root, &module),
        Err(InstallError::UnsafePath { .. })
    ));
}

#[cfg(unix)]
#[test]
fn rejects_a_symlink_that_escapes_the_version_root() {
    use std::os::unix::fs::symlink;

    let install = TestInstall::new();
    let outside = install.root.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("employee-monitoring"), b"outside").unwrap();
    fs::remove_dir_all(install.version_root().join("bin")).unwrap();
    symlink(&outside, install.version_root().join("bin")).unwrap();

    assert!(matches!(
        InstalledModule::resolve(&install.root, &install.module),
        Err(InstallError::Symlink(_)) | Err(InstallError::PathEscape(_))
    ));
}

#[test]
fn rejects_a_missing_declared_executable() {
    let install = TestInstall::new();
    fs::remove_file(install.version_root().join(platform_entrypoint())).unwrap();

    assert!(matches!(
        InstalledModule::resolve(&install.root, &install.module),
        Err(InstallError::MissingExecutable(path))
            if path.ends_with(Path::new(platform_entrypoint()))
    ));
}

#[cfg(windows)]
fn platform_entrypoint() -> &'static str {
    "bin/employee-monitoring.exe"
}

#[cfg(not(windows))]
fn platform_entrypoint() -> &'static str {
    "bin/employee-monitoring"
}
