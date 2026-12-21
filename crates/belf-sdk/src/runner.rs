use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use thiserror::Error;

use crate::languages;
use crate::{
    ManifestLoadError, ModuleManifest, ValidationLevel, ValidationReport, render_human_report,
    validate_module,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TestRunReport {
    pub commands: Vec<TestCommandResult>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TestCommandResult {
    pub command: String,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DoctorReport {
    pub tools: Vec<ToolStatus>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ToolStatus {
    pub name: String,
    pub available: bool,
    pub version: Option<String>,
}

pub fn run_declared_tests(module_root: &Path) -> Result<TestRunReport, RunnerError> {
    let root = absolute_path(module_root)?;
    let validation = validate_module(&root, ValidationLevel::Check);
    if !validation.is_valid() {
        return Err(invalid_module(validation));
    }
    let manifest = ModuleManifest::load(&root.join("belf.module.yaml"))?;
    let mut results = Vec::new();
    for command_line in &manifest.tests.commands {
        let arguments = parse_command_line(command_line)?;
        let Some((program, arguments)) = arguments.split_first() else {
            return Err(RunnerError::InvalidCommand {
                command: command_line.clone(),
                message: "command is empty".to_owned(),
            });
        };
        let launcher = launcher(program);
        let output = match Command::new(&launcher[0])
            .args(&launcher[1..])
            .args(arguments)
            .current_dir(&root)
            .output()
        {
            Ok(output) => output,
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                return Err(RunnerError::MissingTool {
                    command: command_line.clone(),
                    tool: program.clone(),
                });
            }
            Err(source) => {
                return Err(RunnerError::Spawn {
                    command: command_line.clone(),
                    source,
                });
            }
        };
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        if !output.status.success() {
            return Err(RunnerError::CommandFailed {
                command: command_line.clone(),
                exit_code: output.status.code(),
                stdout,
                stderr,
            });
        }
        results.push(TestCommandResult {
            command: command_line.clone(),
            stdout,
            stderr,
        });
    }
    Ok(TestRunReport { commands: results })
}

pub fn doctor() -> DoctorReport {
    let mut seen = Vec::new();
    let tools = languages::all()
        .flat_map(|pack| pack.toolchain)
        .filter(|tool| {
            let first = !seen.contains(&tool.name);
            seen.push(tool.name);
            first
        })
        .map(inspect_tool)
        .collect();
    DoctorReport { tools }
}

/// The commands that can run `tool`: its own name, then on Windows its
/// stand-ins.
fn candidates(tool: &languages::Tool) -> Vec<Vec<&'static str>> {
    let mut candidates = vec![vec![tool.name]];
    if cfg!(windows) {
        candidates.extend(
            tool.windows_alternatives
                .iter()
                .map(|command| command.to_vec()),
        );
    }
    candidates
}

/// The program and leading arguments that run `program`: itself, unless it
/// is a known tool that answers only under a stand-in name on this platform.
fn launcher(program: &str) -> Vec<String> {
    let chosen = languages::tool(program).and_then(|tool| {
        let candidates = candidates(tool);
        if candidates.len() == 1 {
            return None;
        }
        choose(&candidates, |command| {
            probe(command, tool.version_arguments).is_some_and(|(available, _)| available)
        })
        .map(|command| command.iter().map(|part| (*part).to_owned()).collect())
    });
    chosen.unwrap_or_else(|| vec![program.to_owned()])
}

/// The first candidate that works.
fn choose<'a>(
    candidates: &'a [Vec<&'static str>],
    mut works: impl FnMut(&[&str]) -> bool,
) -> Option<&'a [&'static str]> {
    candidates
        .iter()
        .map(Vec::as_slice)
        .find(|command| works(command))
}

impl RunnerError {
    pub fn exit_code(&self) -> Option<i32> {
        match self {
            Self::CommandFailed { exit_code, .. } => *exit_code,
            _ => None,
        }
    }
}

#[derive(Debug, Error)]
pub enum RunnerError {
    #[error("module validation failed:\n{rendered}")]
    InvalidModule {
        diagnostics: ValidationReport,
        rendered: String,
    },
    #[error(transparent)]
    Manifest(#[from] ManifestLoadError),
    #[error("invalid test command `{command}`: {message}")]
    InvalidCommand { command: String, message: String },
    #[error("test command `{command}` requires missing tool `{tool}`")]
    MissingTool { command: String, tool: String },
    #[error("failed to start test command `{command}`: {source}")]
    Spawn {
        command: String,
        #[source]
        source: io::Error,
    },
    #[error(
        "test command `{command}` failed with exit code {exit_code:?}\nstdout:\n{stdout}\nstderr:\n{stderr}"
    )]
    CommandFailed {
        command: String,
        exit_code: Option<i32>,
        stdout: String,
        stderr: String,
    },
    #[error("failed to resolve module root `{path}`: {source}")]
    ResolveRoot {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

fn invalid_module(diagnostics: ValidationReport) -> RunnerError {
    let rendered = render_human_report(&diagnostics);
    RunnerError::InvalidModule {
        diagnostics,
        rendered,
    }
}

fn inspect_tool(tool: &languages::Tool) -> ToolStatus {
    let candidates = candidates(tool);
    let mut status = ToolStatus {
        name: tool.name.to_owned(),
        available: false,
        version: None,
    };
    for command in &candidates {
        let Some((available, version)) = probe(command, tool.version_arguments) else {
            continue;
        };
        let stand_in = command.as_slice() != [tool.name];
        status.version = match version {
            Some(version) if stand_in => Some(format!("{version} (as `{}`)", command.join(" "))),
            version => version,
        };
        status.available = available;
        if available {
            break;
        }
    }
    status
}

/// Runs `command` with the version arguments: `None` if it cannot start,
/// otherwise whether it succeeded and the first line it printed.
fn probe(command: &[&str], version_arguments: &[&str]) -> Option<(bool, Option<String>)> {
    let (program, leading) = command.split_first()?;
    let output = Command::new(program)
        .args(leading)
        .args(version_arguments)
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let version = stdout
        .lines()
        .chain(stderr.lines())
        .find(|line| !line.trim().is_empty())
        .map(str::trim)
        .map(str::to_owned);
    Some((output.status.success(), version))
}

fn parse_command_line(input: &str) -> Result<Vec<String>, RunnerError> {
    #[derive(Clone, Copy, Eq, PartialEq)]
    enum Quote {
        None,
        Single,
        Double,
    }

    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut quote = Quote::None;
    let mut escaped = false;
    let mut has_token = false;
    for character in input.chars() {
        if escaped {
            current.push(character);
            has_token = true;
            escaped = false;
            continue;
        }
        match (quote, character) {
            (Quote::None | Quote::Double, '\\') => escaped = true,
            (Quote::None, '\'') => {
                quote = Quote::Single;
                has_token = true;
            }
            (Quote::Single, '\'') => quote = Quote::None,
            (Quote::None, '"') => {
                quote = Quote::Double;
                has_token = true;
            }
            (Quote::Double, '"') => quote = Quote::None,
            (Quote::None, character) if character.is_whitespace() => {
                if has_token {
                    arguments.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            (_, character) => {
                current.push(character);
                has_token = true;
            }
        }
    }
    if escaped || quote != Quote::None {
        return Err(RunnerError::InvalidCommand {
            command: input.to_owned(),
            message: "unterminated quote or escape".to_owned(),
        });
    }
    if has_token {
        arguments.push(current);
    }
    Ok(arguments)
}

fn absolute_path(path: &Path) -> Result<PathBuf, RunnerError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|current| current.join(path))
            .map_err(|source| RunnerError::ResolveRoot {
                path: path.to_path_buf(),
                source,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_working_candidate_runs_the_tool() {
        let candidates = vec![vec!["python3"], vec!["py", "-3"], vec!["python"]];
        let chosen = choose(&candidates, |command| command[0] != "python3");
        assert_eq!(chosen, Some(["py", "-3"].as_slice()));
        assert_eq!(choose(&candidates, |_| false), None);
    }

    #[test]
    fn stand_ins_replace_a_tool_only_on_windows() {
        let python = languages::tool("python3").unwrap();
        let expected = if cfg!(windows) { 3 } else { 1 };
        assert_eq!(candidates(python).len(), expected);
        assert_eq!(launcher("cargo"), ["cargo"]);
        assert_eq!(launcher("not-a-belf-tool"), ["not-a-belf-tool"]);
    }
}
