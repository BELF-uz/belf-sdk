mod authorization;
mod docs;
mod events;
mod frontend;
mod imports;
mod pii;
mod sql;
mod tests;

use std::path::{Path, PathBuf};

use crate::{ModuleContract, ModuleManifest, ValidationLevel, ValidationReport};

pub(crate) struct SourceFile {
    pub relative: PathBuf,
    pub contents: Option<String>,
}

impl SourceFile {
    pub fn extension(&self) -> Option<&str> {
        self.relative.extension().and_then(|value| value.to_str())
    }

    pub fn text(&self) -> Option<&str> {
        self.contents.as_deref()
    }

    pub fn display_path(&self) -> String {
        self.relative.to_string_lossy().replace('\\', "/")
    }
}

pub(crate) struct CheckContext<'a> {
    pub root: &'a Path,
    pub manifest: &'a ModuleManifest,
    pub contract: &'a ModuleContract,
    pub files: &'a [SourceFile],
}

pub(crate) fn run(
    context: &CheckContext<'_>,
    level: ValidationLevel,
    report: &mut ValidationReport,
) {
    imports::check(context, report);
    sql::check(context, report);
    authorization::check(context, report);
    events::check(context, report);
    pii::check(context, report);
    frontend::check(context, report);
    if level == ValidationLevel::Check {
        docs::check(context, report);
        tests::check(context, report);
    }
}
