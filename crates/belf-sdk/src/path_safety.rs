use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Debug)]
pub(crate) struct PathSafetyError {
    pub path: PathBuf,
    pub reason: &'static str,
}

impl fmt::Display for PathSafetyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.path.display(), self.reason)
    }
}

impl std::error::Error for PathSafetyError {}

pub(crate) fn portable_relative(path: &Path) -> Result<(), PathSafetyError> {
    if path.as_os_str().is_empty() || path.is_absolute() {
        return Err(error(path, "path must be non-empty and relative"));
    }
    for component in path.components() {
        let Component::Normal(segment) = component else {
            return Err(error(path, "path contains a non-normal component"));
        };
        if !portable_segment(segment) {
            return Err(error(path, "path contains a non-portable segment"));
        }
    }
    Ok(())
}

pub(crate) fn portable_relative_str(value: &str) -> bool {
    portable_relative(Path::new(value)).is_ok()
}

pub(crate) fn ensure_within(root: &Path, relative: &Path) -> Result<(), PathSafetyError> {
    portable_relative(relative)?;
    let metadata =
        fs::symlink_metadata(root).map_err(|_| error(root, "module root cannot be inspected"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(error(root, "module root must be a normal directory"));
    }

    let components = relative.components().collect::<Vec<_>>();
    let mut current = root.to_path_buf();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(segment) = component else {
            return Err(error(relative, "path contains a non-normal component"));
        };
        current.push(segment);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(error(&current, "symlinked path components are forbidden"));
                }
                if index + 1 < components.len() && !metadata.is_dir() {
                    return Err(error(&current, "path ancestor is not a directory"));
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => break,
            Err(_) => return Err(error(&current, "path component cannot be inspected")),
        }
    }
    Ok(())
}

pub(crate) fn ensure_existing_parent_directories(
    root: &Path,
    relative: &Path,
) -> Result<(), PathSafetyError> {
    ensure_within(root, relative)?;
    let Some(parent) = relative.parent() else {
        return Err(error(relative, "path has no parent"));
    };
    let mut current = root.to_path_buf();
    for component in parent.components() {
        let Component::Normal(segment) = component else {
            return Err(error(relative, "path contains a non-normal component"));
        };
        current.push(segment);
        let metadata = fs::symlink_metadata(&current)
            .map_err(|_| error(&current, "parent directory does not exist"))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(error(&current, "parent must be a normal directory"));
        }
    }
    Ok(())
}

pub(crate) fn create_directory_all_without_symlinks(path: &Path) -> Result<(), PathSafetyError> {
    let mut current = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => current.push(prefix.as_os_str()),
            Component::RootDir => current.push(Path::new(std::path::MAIN_SEPARATOR_STR)),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(error(path, "directory path contains a parent component"));
            }
            Component::Normal(segment) => {
                current.push(segment);
                match fs::symlink_metadata(&current) {
                    Ok(metadata) => {
                        if metadata.file_type().is_symlink() || !metadata.is_dir() {
                            return Err(error(&current, "directory ancestor is not normal"));
                        }
                    }
                    Err(source) if source.kind() == io::ErrorKind::NotFound => {
                        fs::create_dir(&current)
                            .map_err(|_| error(&current, "directory cannot be created"))?;
                        let metadata = fs::symlink_metadata(&current).map_err(|_| {
                            error(&current, "created directory cannot be inspected")
                        })?;
                        if metadata.file_type().is_symlink() || !metadata.is_dir() {
                            return Err(error(&current, "created directory is not normal"));
                        }
                    }
                    Err(_) => return Err(error(&current, "directory cannot be inspected")),
                }
            }
        }
    }
    Ok(())
}

fn portable_segment(segment: &OsStr) -> bool {
    let Some(value) = segment.to_str() else {
        return false;
    };
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.ends_with(' ')
        || value.ends_with('.')
        || value
            .chars()
            .any(|character| character.is_control() || matches!(character, '\\' | '/' | ':'))
    {
        return false;
    }

    let stem = value
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0')
}

fn error(path: &Path, reason: &'static str) -> PathSafetyError {
    PathSafetyError {
        path: path.to_path_buf(),
        reason,
    }
}
