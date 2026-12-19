use regex::Regex;

use crate::{DerivedNames, ValidationReport, checks::CheckContext};

pub(crate) fn check(context: &CheckContext<'_>, report: &mut ValidationReport) {
    let names = DerivedNames::from(&context.manifest.id);
    let relation = Regex::new(
        r#"(?i)\b(?P<kind>join|references)\s+(?:(?:"(?P<quoted_schema>[a-z_][a-z0-9_]*)"|(?P<schema>[a-z_][a-z0-9_]*))\s*\.\s*)?(?:"(?P<quoted_table>[a-z_][a-z0-9_]*)"|(?P<table>[a-z_][a-z0-9_]*))"#,
    )
    .expect("SQL relation regex is valid");
    let destructive = Regex::new(
        r"(?i)\b(drop\s+(table|column|function|schema|type)|truncate\s+|delete\s+from\s+)",
    )
    .expect("destructive SQL regex is valid");
    let auth_role = Regex::new(r"(?i)\bauth\.role\s*\(").expect("auth role regex is valid");

    for file in context
        .files
        .iter()
        .filter(|file| file.extension() == Some("sql"))
    {
        let Some(sql) = file.text() else {
            continue;
        };
        let path = file.display_path();
        for captures in relation.captures_iter(sql) {
            let schema = captures
                .name("quoted_schema")
                .or_else(|| captures.name("schema"))
                .map(|value| value.as_str());
            let table = captures
                .name("quoted_table")
                .or_else(|| captures.name("table"))
                .expect("relation regex always captures a table")
                .as_str();
            let is_core = schema == Some("core");
            let is_owned = table.starts_with(&names.sql_prefix);
            let is_join = captures["kind"].eq_ignore_ascii_case("join");
            if is_core || (is_join && is_owned) {
                continue;
            }
            let code = if is_join {
                "BELF-SQL-CROSS-MODULE-JOIN"
            } else {
                "BELF-SQL-CROSS-MODULE-FOREIGN-KEY"
            };
            report.error(
                code,
                &path,
                format!(
                    "relation `{}` violates module isolation; joins stay module-owned and foreign keys target only core",
                    qualified(schema, table)
                ),
            );
        }

        if path.starts_with("db/migrations/") {
            if destructive.is_match(sql) {
                report.error(
                    "BELF-MIGRATION-FORWARD-ONLY",
                    &path,
                    "forward-only migrations cannot drop, truncate, or delete existing data",
                );
            }
            let file_name = file
                .relative
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or_default();
            let module = regex::escape(&context.manifest.id.as_str().replace('-', "_"));
            let valid_name = Regex::new(&format!(r"^\d{{4}}_{module}_[a-z0-9_]+\.sql$"))
                .expect("escaped module ID produces a valid migration regex");
            if !valid_name.is_match(file_name) {
                report.error(
                    "BELF-MIGRATION-NAMESPACE",
                    &path,
                    "migration filenames must start with a four-digit sequence and the immutable module ID",
                );
            }
        }

        if auth_role.is_match(sql) {
            report.error(
                "BELF-SQL-DEPRECATED-AUTH-ROLE",
                &path,
                "auth.role() is not allowed; use explicit database roles and core access guards",
            );
        }
        if path.starts_with("db/functions/") {
            let lower = sql.to_ascii_lowercase();
            if !lower.contains("security invoker") {
                report.error(
                    "BELF-SQL-FUNCTION-SECURITY",
                    &path,
                    "module functions must explicitly use SECURITY INVOKER",
                );
            }
            if !(lower.contains("revoke all on function") && lower.contains(" from public")) {
                report.error(
                    "BELF-SQL-FUNCTION-GRANTS",
                    &path,
                    "module functions must revoke default PUBLIC execute privileges",
                );
            }
        }
    }

    for table in &context.manifest.data.tables {
        let migration_has_rls = context.files.iter().any(|file| {
            file.display_path().starts_with("db/migrations/")
                && file.text().is_some_and(|sql| {
                    sql.to_ascii_lowercase().contains(&format!(
                        "alter table public.{table} enable row level security"
                    ))
                })
        });
        if !migration_has_rls {
            report.error(
                "BELF-SQL-RLS-MISSING",
                format!("data.tables.{table}"),
                format!("table `{table}` must enable row-level security in a migration"),
            );
        }
        if !context
            .root
            .join(format!("db/policies/{table}.sql"))
            .is_file()
        {
            report.error(
                "BELF-SQL-POLICY-MISSING",
                format!("db/policies/{table}.sql"),
                format!("table `{table}` requires module-owned RLS policies"),
            );
        }
    }
}

fn qualified(schema: Option<&str>, table: &str) -> String {
    schema
        .map(|schema| format!("{schema}.{table}"))
        .unwrap_or_else(|| table.to_owned())
}
