use regex::Regex;

use crate::manifest::is_safe_relative_path;
use crate::{ValidationReport, checks::CheckContext};

pub(crate) fn check(context: &CheckContext<'_>, report: &mut ValidationReport) {
    if !context.manifest.personal_data.is_empty()
        && (context.manifest.hooks.export_personal_data.is_none()
            || context.manifest.hooks.delete_personal_data.is_none())
    {
        report.error(
            "BELF-PII-HOOKS",
            "hooks",
            "declared personal data requires exportPersonalData and deletePersonalData hooks",
        );
    }

    for (name, path) in [
        (
            "exportPersonalData",
            context.manifest.hooks.export_personal_data.as_deref(),
        ),
        (
            "deletePersonalData",
            context.manifest.hooks.delete_personal_data.as_deref(),
        ),
    ] {
        if let Some(path) = path {
            if !is_safe_relative_path(path) {
                continue;
            }
            if context.root.join(path).is_file() {
                continue;
            }
            report.error(
                "BELF-PII-HOOK-MISSING",
                format!("hooks.{name}"),
                format!("declared hook `{path}` does not exist"),
            );
        }
    }

    if let Some(path) = context.manifest.hooks.on_disable.as_deref()
        && is_safe_relative_path(path)
        && let Ok(source) = std::fs::read_to_string(context.root.join(path))
    {
        let destructive = Regex::new(r"(?i)\b(drop|truncate|delete\s+from|remove|unlink)\b")
            .expect("disable hook regex is valid");
        if destructive.is_match(&source) {
            report.error(
                "BELF-PII-DISABLE-DELETES-DATA",
                path,
                "disabling a module must preserve its data",
            );
        }
    }
}
