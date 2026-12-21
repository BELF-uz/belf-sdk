use crate::languages;
use crate::manifest::is_safe_relative_path;
use crate::{ValidationReport, checks::CheckContext};

pub(crate) fn check(context: &CheckContext<'_>, report: &mut ValidationReport) {
    for (index, route) in context.manifest.routes.iter().enumerate() {
        if !context
            .contract
            .commands
            .iter()
            .any(|command| command.id == route.id)
        {
            report.error(
                "BELF-CONTRACT-REFERENCE",
                format!("routes[{index}].id"),
                format!("route `{}` has no canonical command", route.id),
            );
        }
    }
    for (index, event) in context.manifest.events.publishes.iter().enumerate() {
        if event.delivery != "after-commit" {
            report.error(
                "BELF-EVENT-AFTER-COMMIT",
                format!("events.publishes[{index}].delivery"),
                "published events must be delivered after the transaction commits",
            );
        }
        if !context
            .contract
            .events
            .iter()
            .any(|contract| contract.id == event.id && contract.payload == event.contract)
        {
            report.error(
                "BELF-EVENT-CONTRACT-MISSING",
                format!("events.publishes[{index}].contract"),
                format!(
                    "published event `{}` is absent from the canonical contract",
                    event.id
                ),
            );
        }
    }
    for (index, subscription) in context.manifest.events.subscribes.iter().enumerate() {
        if !subscription.idempotent {
            report.error(
                "BELF-EVENT-HANDLER-IDEMPOTENCY",
                format!("events.subscribes[{index}].idempotent"),
                "event handlers must be declared idempotent",
            );
        }
        if !entrypoint_exists(context, &subscription.handler) {
            report.error(
                "BELF-EVENT-HANDLER-MISSING",
                &subscription.handler,
                "declared event handler file does not exist",
            );
            continue;
        }
        let event_slug = name_key(
            subscription
                .id
                .split_once('.')
                .map_or(subscription.id.as_str(), |(_, local)| local),
        );
        let has_idempotency_guard = context.files.iter().any(|file| {
            name_key(&file.display_path()).contains(&event_slug)
                && file.text().is_some_and(|source| {
                    source.contains("claim(") || source.to_ascii_lowercase().contains("idempotency")
                })
        });
        if !has_idempotency_guard {
            report.error(
                "BELF-EVENT-HANDLER-IDEMPOTENCY",
                &subscription.handler,
                "event handler must claim or persist an idempotency key",
            );
        }
    }
}

fn entrypoint_exists(context: &CheckContext<'_>, logical_path: &str) -> bool {
    is_safe_relative_path(logical_path)
        && (context.root.join(logical_path).is_file()
            || languages::entrypoint_extensions().any(|extension| {
                context
                    .root
                    .join(format!("{logical_path}.{extension}"))
                    .is_file()
            }))
}

/// Lowercases a name and drops `-` and `_`, so a kebab-case event name matches
/// a file named in snake case (Python) or PascalCase (Java).
fn name_key(value: &str) -> String {
    value
        .chars()
        .filter(|character| !matches!(character, '-' | '_'))
        .map(|character| character.to_ascii_lowercase())
        .collect()
}
