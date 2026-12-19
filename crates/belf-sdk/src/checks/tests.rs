use std::collections::BTreeMap;

use serde::Deserialize;

use crate::generate::{expected_bindings, sha256_hex};
use crate::{ValidationReport, checks::CheckContext};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenerationMetadata {
    schema_version: u32,
    generator_version: String,
    module_id: String,
    source_hash: String,
    files: BTreeMap<String, String>,
}

pub(crate) fn check(context: &CheckContext<'_>, report: &mut ValidationReport) {
    check_layer_tests(context, report);
    check_denial_tests(context, report);
    check_generated_files(context, report);
}

fn check_layer_tests(context: &CheckContext<'_>, report: &mut ValidationReport) {
    let requirements = [
        (
            !context.contract.types.is_empty()
                || !context.contract.commands.is_empty()
                || !context.contract.events.is_empty(),
            "tests/contracts",
        ),
        (
            !context.manifest.routes.is_empty() || !context.manifest.rpcs.is_empty(),
            "tests/permissions",
        ),
        (
            !context.manifest.events.publishes.is_empty()
                || !context.manifest.events.subscribes.is_empty(),
            "tests/events",
        ),
        (true, "tests/integration"),
        (context.manifest.frontend.is_some(), "frontend/tests"),
    ];
    for (active, directory) in requirements {
        if active && !has_test_file(context, directory) {
            report.error(
                "BELF-TEST-LAYER-MISSING",
                directory,
                "an active module layer requires at least one test file",
            );
        }
    }
}

fn has_test_file(context: &CheckContext<'_>, directory: &str) -> bool {
    let prefix = format!("{directory}/");
    context.files.iter().any(|file| {
        let path = file.display_path();
        path.starts_with(&prefix)
            && (path.contains(".test.")
                || path.contains(".spec.")
                || path.ends_with("_test.go")
                || path.ends_with("_test.rs"))
    })
}

fn check_denial_tests(context: &CheckContext<'_>, report: &mut ValidationReport) {
    for (logical, path) in context
        .manifest
        .rpcs
        .iter()
        .map(|rpc| {
            (
                format!("RPC `{}`", rpc.id),
                format!("db/tests/{}_denial.sql", rpc.function),
            )
        })
        .chain(context.manifest.data.tables.iter().map(|table| {
            (
                format!("table `{table}`"),
                format!("db/tests/{table}_policy.sql"),
            )
        }))
    {
        let Ok(source) = std::fs::read_to_string(context.root.join(&path)) else {
            report.error(
                "BELF-TEST-DENIAL-COVERAGE",
                &path,
                format!("{logical} requires a database denial test"),
            );
            continue;
        };
        let lower = source.to_ascii_lowercase();
        let cases = [
            lower.contains("wrong organization") || lower.contains("another organization"),
            lower.contains("missing permission") || lower.contains("no permission"),
            lower.contains("module disabled") || lower.contains("module is disabled"),
        ];
        if cases.iter().any(|covered| !covered) {
            report.error(
                "BELF-TEST-DENIAL-COVERAGE",
                &path,
                format!("{logical} must test wrong organization, missing permission, and disabled module"),
            );
        }
    }
}

fn check_generated_files(context: &CheckContext<'_>, report: &mut ValidationReport) {
    let metadata_path = "contracts/generated/generation.json";
    let Ok(source) = std::fs::read_to_string(context.root.join(metadata_path)) else {
        report.error(
            "BELF-GENERATED-MISSING",
            metadata_path,
            "generated language bindings are missing; run `belf module generate`",
        );
        return;
    };
    let metadata = match serde_json::from_str::<GenerationMetadata>(&source) {
        Ok(metadata) => metadata,
        Err(error) => {
            report.error(
                "BELF-GENERATED-HASH",
                metadata_path,
                format!("invalid generation metadata: {error}"),
            );
            return;
        }
    };
    let (source_hash, expected) = match expected_bindings(context.manifest, context.contract) {
        Ok(expected) => expected,
        Err(error) => {
            report.error(
                "BELF-GENERATED-HASH",
                metadata_path,
                format!("cannot hash canonical sources: {error}"),
            );
            return;
        }
    };
    if metadata.schema_version != 1
        || metadata.generator_version != env!("CARGO_PKG_VERSION")
        || metadata.module_id != context.manifest.id.as_str()
        || metadata.source_hash != source_hash
    {
        report.error(
            "BELF-GENERATED-HASH",
            metadata_path,
            "generation metadata identity or source hash is stale",
        );
    }
    let expected_names = expected.keys().cloned().collect::<Vec<_>>();
    let actual_names = metadata.files.keys().cloned().collect::<Vec<_>>();
    if actual_names != expected_names {
        report.error(
            "BELF-GENERATED-MISSING",
            metadata_path,
            format!(
                "generated inventory must contain exactly: {}",
                expected_names.join(", ")
            ),
        );
    }

    for (name, expected_contents) in expected {
        let relative = format!("contracts/generated/{name}");
        match std::fs::read(context.root.join(&relative)) {
            Ok(contents) => {
                let actual_hash = sha256_hex(&contents);
                let recorded_hash = metadata.files.get(&name);
                if contents != expected_contents.as_bytes()
                    || recorded_hash.is_none_or(|expected_hash| actual_hash != *expected_hash)
                {
                    report.error(
                        "BELF-GENERATED-HASH",
                        &relative,
                        "generated binding content does not match canonical sources",
                    );
                }
            }
            Err(_) => report.error(
                "BELF-GENERATED-MISSING",
                &relative,
                "a generated binding listed in generation metadata is missing",
            ),
        }
    }
}
