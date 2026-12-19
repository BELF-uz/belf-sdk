use std::collections::BTreeSet;

use regex::Regex;
use serde_json::Value;

use crate::{DerivedNames, ValidationReport, checks::CheckContext};

pub(crate) fn check(context: &CheckContext<'_>, report: &mut ValidationReport) {
    if context.manifest.frontend.is_none() {
        return;
    }
    if !context.root.join("frontend/api.js").is_file() {
        report.error(
            "BELF-FRONTEND-API-MISSING",
            "frontend/api.js",
            "frontend modules must expose all requests through frontend/api.js",
        );
    }

    let direct_network = Regex::new(
        r"(?i)(\bfetch\s*\(|\baxios(?:\.|\s*\()|\bsupabase\s*\.|\bcreateClient\s*\(|\bXMLHttpRequest\b|\bWebSocket\s*\()",
    )
    .expect("network regex is valid");
    for file in context.files.iter().filter(|file| {
        file.display_path().starts_with("frontend/")
            && matches!(
                file.extension(),
                Some("js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs")
            )
            && file.display_path() != "frontend/api.js"
    }) {
        if file
            .text()
            .is_some_and(|source| direct_network.is_match(source))
        {
            report.error(
                "BELF-FRONTEND-DIRECT-NETWORK",
                file.display_path(),
                "frontend network and data access must go through frontend/api.js and the host capability",
            );
        }
    }

    check_translations(context, report);
    check_css(context, report);
}

fn check_translations(context: &CheckContext<'_>, report: &mut ValidationReport) {
    let load = |locale: &str| -> Option<BTreeSet<String>> {
        let value =
            std::fs::read_to_string(context.root.join(format!("frontend/i18n/{locale}.json")))
                .ok()
                .and_then(|source| serde_json::from_str::<Value>(&source).ok())?;
        let mut keys = BTreeSet::new();
        flatten_keys("", &value, &mut keys);
        Some(keys)
    };
    match (load("ru"), load("en")) {
        (Some(ru), Some(en)) if ru == en => {}
        (Some(ru), Some(en)) => {
            let only_ru = ru.difference(&en).cloned().collect::<Vec<_>>();
            let only_en = en.difference(&ru).cloned().collect::<Vec<_>>();
            report.error(
                "BELF-FRONTEND-TRANSLATION-PARITY",
                "frontend/i18n",
                format!("Russian and English translation keys differ (only ru: {only_ru:?}; only en: {only_en:?})"),
            );
        }
        _ => report.error(
            "BELF-FRONTEND-TRANSLATION-PARITY",
            "frontend/i18n",
            "frontend modules require valid ru.json and en.json translation objects",
        ),
    }
}

fn flatten_keys(prefix: &str, value: &Value, keys: &mut BTreeSet<String>) {
    if let Value::Object(object) = value {
        for (key, nested) in object {
            let full = if prefix.is_empty() {
                key.to_owned()
            } else {
                format!("{prefix}.{key}")
            };
            if nested.is_object() {
                flatten_keys(&full, nested, keys);
            } else {
                keys.insert(full);
            }
        }
    }
}

fn check_css(context: &CheckContext<'_>, report: &mut ValidationReport) {
    let class = Regex::new(r"\.([A-Za-z_][A-Za-z0-9_-]*)").expect("CSS class regex is valid");
    let prefix = DerivedNames::from(&context.manifest.id).css_prefix;
    for file in context
        .files
        .iter()
        .filter(|file| file.extension() == Some("css"))
    {
        let Some(source) = file.text() else {
            continue;
        };
        for captures in class.captures_iter(source) {
            let name = &captures[1];
            if !name.starts_with(&prefix) {
                report.error(
                    "BELF-FRONTEND-CSS-NAMESPACE",
                    file.display_path(),
                    format!("CSS class `.{name}` must start with `.{prefix}`"),
                );
            }
        }
    }
}
