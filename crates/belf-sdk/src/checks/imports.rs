use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path};

use regex::Regex;

use crate::{ValidationReport, checks::CheckContext};

pub(crate) fn check(context: &CheckContext<'_>, report: &mut ValidationReport) {
    let typescript = Regex::new(
        r#"@belf-module/(?P<module>[a-z][a-z0-9]*(?:-[a-z0-9]+)*)/(?P<path>[A-Za-z0-9_./-]+)"#,
    )
    .expect("TypeScript module import regex is valid");
    let go = Regex::new(
        r#"github\.com/BELF-uz/belf-modules/(?P<module>[a-z][a-z0-9]*(?:-[a-z0-9]+)*)/(?P<path>[A-Za-z0-9_./-]+)"#,
    )
    .expect("Go module import regex is valid");
    let rust = Regex::new(
        r"\bbelf_(?P<module>[a-z][a-z0-9_]*?)_(?P<path>contracts|services|adapters|frontend|db)\b",
    )
    .expect("Rust module import regex is valid");
    let csharp = Regex::new(
        r"\bBelf\.Modules\.(?P<namespace>[A-Z][A-Za-z0-9]*)\.(?P<path>[A-Z][A-Za-z0-9.]*)",
    )
    .expect("C# module namespace regex is valid");
    let relative = Regex::new(
        r#"(?:\bfrom\s*|\bimport\s*|\brequire\s*\(\s*)[\"'](?P<path>\.\.?/[^\"']+)[\"']"#,
    )
    .expect("relative import regex is valid");

    let dependencies = context
        .manifest
        .depends_on
        .iter()
        .map(|dependency| dependency.id.as_str())
        .collect::<HashSet<_>>();
    let mut csharp_names = BTreeMap::new();
    csharp_names.insert(
        pascal(context.manifest.id.as_str()),
        context.manifest.id.as_str(),
    );
    for dependency in &context.manifest.depends_on {
        csharp_names.insert(pascal(dependency.id.as_str()), dependency.id.as_str());
    }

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

        for captures in typescript.captures_iter(source) {
            check_import(
                context,
                report,
                file.display_path(),
                &captures["module"],
                captures["path"].trim_end_matches(".js"),
                &dependencies,
            );
        }
        for captures in go.captures_iter(source) {
            check_import(
                context,
                report,
                file.display_path(),
                &captures["module"],
                captures["path"].trim_end_matches('/'),
                &dependencies,
            );
        }
        for captures in rust.captures_iter(source) {
            let owner = captures["module"].replace('_', "-");
            check_import(
                context,
                report,
                file.display_path(),
                &owner,
                &captures["path"],
                &dependencies,
            );
        }
        for captures in csharp.captures_iter(source) {
            let namespace = &captures["namespace"];
            let owner = csharp_names
                .get(namespace)
                .copied()
                .unwrap_or("unknown-csharp-module");
            let path = captures["path"]
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            check_import(
                context,
                report,
                file.display_path(),
                owner,
                &path,
                &dependencies,
            );
        }
        for captures in relative.captures_iter(source) {
            if relative_import_escapes(&file.relative, &captures["path"]) {
                report.error(
                    "BELF-IMPORT-NON-CONTRACT",
                    file.display_path(),
                    "relative import escapes the module root instead of using a contracts entrypoint",
                );
                report.error(
                    "BELF-IMPORT-UNDECLARED-DEPENDENCY",
                    file.display_path(),
                    "relative cross-module imports cannot prove a declared dependsOn boundary",
                );
            }
        }
    }
}

fn check_import(
    context: &CheckContext<'_>,
    report: &mut ValidationReport,
    source_path: String,
    owner: &str,
    imported_path: &str,
    dependencies: &HashSet<&str>,
) {
    if owner == context.manifest.id.as_str() {
        return;
    }
    if imported_path != "contracts" && imported_path != "contracts.ts" {
        report.error(
            "BELF-IMPORT-NON-CONTRACT",
            &source_path,
            format!("module `{owner}` may only be imported through its contracts entrypoint"),
        );
    }
    if !dependencies.contains(owner) {
        report.error(
            "BELF-IMPORT-UNDECLARED-DEPENDENCY",
            source_path,
            format!("module `{owner}` is not declared in dependsOn"),
        );
    }
}

fn relative_import_escapes(source: &Path, imported: &str) -> bool {
    let mut depth = source
        .parent()
        .map_or(0, |parent| parent.components().count() as isize);
    for component in Path::new(imported).components() {
        match component {
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return true,
        }
    }
    false
}

fn pascal(value: &str) -> String {
    value
        .split('-')
        .map(|segment| {
            let mut characters = segment.chars();
            characters.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + characters.as_str()
            })
        })
        .collect()
}
