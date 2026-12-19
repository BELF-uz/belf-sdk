use std::collections::HashSet;

use regex::Regex;

use crate::{ValidationReport, checks::CheckContext};

pub(crate) fn check(context: &CheckContext<'_>, report: &mut ValidationReport) {
    let module_import = Regex::new(
        r#"@belf-module/(?P<module>[a-z][a-z0-9]*(?:-[a-z0-9]+)*)/(?P<path>[A-Za-z0-9_./-]+)"#,
    )
    .expect("module import regex is valid");
    let dependencies = context
        .manifest
        .depends_on
        .iter()
        .map(|dependency| dependency.id.as_str())
        .collect::<HashSet<_>>();

    for file in context.files {
        if !matches!(
            file.extension(),
            Some("ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "cs" | "rs" | "go")
        ) {
            continue;
        }
        let Some(source) = file.text() else {
            continue;
        };
        for captures in module_import.captures_iter(source) {
            let owner = &captures["module"];
            if owner == context.manifest.id.as_str() {
                continue;
            }
            let imported_path = captures["path"].trim_end_matches(".js");
            if !matches!(imported_path, "contracts" | "contracts.ts") {
                report.error(
                    "BELF-IMPORT-NON-CONTRACT",
                    file.display_path(),
                    format!(
                        "module `{owner}` may only be imported through its contracts entrypoint"
                    ),
                );
            }
            if !dependencies.contains(owner) {
                report.error(
                    "BELF-IMPORT-UNDECLARED-DEPENDENCY",
                    file.display_path(),
                    format!("module `{owner}` is not declared in dependsOn"),
                );
            }
        }
    }
}
