use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use belf_module_host::{
    HostLimits, InstalledModule, LaunchOptions, ModuleProcess, RuntimeCompatibility,
    RuntimeDescriptor, RuntimeModule, SessionScope,
};
use belf_module_protocol::{MessageKind, ProtocolEnvelope};

fn main() {
    if let Err(error) = run() {
        eprintln!("belf-module-smoke: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let executable = required_argument(&mut arguments, "executable")?;
    let module_id = required_argument(&mut arguments, "module-id")?;
    let version = required_argument(&mut arguments, "version")?;
    let command_name = required_argument(&mut arguments, "command-name")?;
    let payload = required_argument(&mut arguments, "payload-json")?;
    if arguments.next().is_some() {
        return Err("usage: belf-module-smoke <executable> <module-id> <version> <command-name> <payload-json>".into());
    }

    let executable = PathBuf::from(executable).canonicalize()?;
    if !executable.is_file() {
        return Err(format!("executable is not a file: {}", executable.display()).into());
    }
    let payload = serde_json::from_str(&payload)?;
    let fixture = InstalledFixture::create(&executable, &module_id, &version)?;
    let descriptor = RuntimeModule {
        id: module_id.clone(),
        version: version.clone(),
        directory: module_id.clone(),
        manifest: PathBuf::from("belf.module.yaml"),
        contract: PathBuf::from("contracts/module.contract.json"),
        compatibility: RuntimeCompatibility {
            core: ">=1.0.0, <2.0.0".to_owned(),
            protocol: 1,
        },
        runtime: RuntimeDescriptor {
            kind: "native".to_owned(),
            language: "smoke".to_owned(),
            entrypoint: fixture.entrypoint().to_path_buf(),
        },
        client_requirements: None,
    };
    let installed = InstalledModule::resolve(fixture.root(), &descriptor)?;
    let mut options = LaunchOptions::from(limits());
    let storage_root =
        std::env::var_os("BELF_STORAGE_ROOT").map_or_else(|| fixture.storage_root(), PathBuf::from);
    options.environment.push((
        "BELF_STORAGE_ROOT".to_owned(),
        storage_root.to_string_lossy().into_owned(),
    ));
    let scope = SessionScope::new("org_smoke", Some("device_smoke".to_owned()));
    let mut process = ModuleProcess::spawn(installed, scope, options)?;
    let response = process.invoke(ProtocolEnvelope {
        protocol_version: 1,
        message_id: "msg_smoke".to_owned(),
        module_id,
        organization_id: Some("org_smoke".to_owned()),
        device_id: Some("device_smoke".to_owned()),
        kind: MessageKind::Command,
        name: command_name,
        timestamp: "2026-12-20T12:00:00Z".to_owned(),
        idempotency_key: Some("idem_smoke".to_owned()),
        payload,
    })?;
    if response.kind != MessageKind::Result {
        return Err(format!("module returned {:?} instead of result", response.kind).into());
    }
    process.shutdown()?;
    println!("{}", serde_json::to_string(&response)?);
    Ok(())
}

fn required_argument(
    arguments: &mut impl Iterator<Item = String>,
    name: &str,
) -> Result<String, Box<dyn Error>> {
    arguments
        .next()
        .ok_or_else(|| format!("missing required argument {name}").into())
}

fn limits() -> HostLimits {
    HostLimits {
        max_frame_bytes: 1024 * 1024,
        startup_timeout: Duration::from_secs(5),
        command_timeout: Duration::from_secs(5),
        shutdown_timeout: Duration::from_secs(2),
        max_stderr_bytes: 16 * 1024,
        max_pending_frames: 32,
        max_queued_events: 32,
        max_tracked_ids: 128,
        max_frames_per_poll: 32,
    }
}

struct InstalledFixture {
    root: PathBuf,
    entrypoint: PathBuf,
}

impl InstalledFixture {
    fn create(executable: &Path, module_id: &str, version: &str) -> Result<Self, Box<dyn Error>> {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let root =
            std::env::temp_dir().join(format!("belf-module-smoke-{}-{nonce}", std::process::id()));
        let module_root = root.join(module_id);
        let version_root = module_root.join("versions").join(version);
        // Keep a runtime extension such as `.jar`, `.py`, or `.js` so the host
        // picks the matching launcher; a compiled executable keeps the
        // extension-neutral name the registry uses.
        let entrypoint = match executable.extension() {
            Some(extension) if extension != "exe" => {
                PathBuf::from("bin").join(format!("{module_id}.{}", extension.to_string_lossy()))
            }
            _ => PathBuf::from("bin").join(module_id),
        };
        let installed_executable = version_root.join(platform_executable_path(&entrypoint));
        fs::create_dir_all(
            installed_executable
                .parent()
                .ok_or("entrypoint has no parent")?,
        )?;
        fs::write(
            module_root.join("current.json"),
            serde_json::to_vec(&serde_json::json!({
                "moduleId": module_id,
                "version": version
            }))?,
        )?;
        fs::write(
            version_root.join("module.json"),
            serde_json::to_vec(&serde_json::json!({
                "id": module_id,
                "version": version
            }))?,
        )?;
        fs::copy(executable, &installed_executable)?;
        make_executable(&installed_executable)?;
        Ok(Self { root, entrypoint })
    }

    fn root(&self) -> &Path {
        &self.root
    }

    fn entrypoint(&self) -> &Path {
        &self.entrypoint
    }

    fn storage_root(&self) -> PathBuf {
        self.root.join("storage")
    }
}

impl Drop for InstalledFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), Box<dyn Error>> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions)?;
    Ok(())
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<(), Box<dyn Error>> {
    Ok(())
}

fn platform_executable_path(entrypoint: &Path) -> PathBuf {
    if cfg!(windows) && entrypoint.extension().is_none() {
        entrypoint.with_extension("exe")
    } else {
        entrypoint.to_path_buf()
    }
}
