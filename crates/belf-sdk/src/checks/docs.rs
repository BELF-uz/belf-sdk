use crate::{ValidationReport, checks::CheckContext};

const REQUIRED_SECTIONS: [&str; 10] = [
    "Overview",
    "Identity and compatibility",
    "Architecture",
    "Contracts and dependencies",
    "Permissions and routes",
    "Events and jobs",
    "Data and personal data",
    "Frontend",
    "Testing",
    "Operations and lifecycle",
];

pub(crate) fn check(context: &CheckContext<'_>, report: &mut ValidationReport) {
    let path = "docs/MODULE.md";
    let Ok(contents) = std::fs::read_to_string(context.root.join(path)) else {
        report.error(
            "BELF-DOCS-SECTIONS",
            path,
            "module documentation file is missing",
        );
        return;
    };
    let missing = REQUIRED_SECTIONS
        .iter()
        .filter(|section| {
            !contents
                .lines()
                .any(|line| line.trim() == format!("## {section}"))
        })
        .copied()
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        report.error(
            "BELF-DOCS-SECTIONS",
            path,
            format!(
                "module documentation is missing required sections: {}",
                missing.join(", ")
            ),
        );
    }
}
