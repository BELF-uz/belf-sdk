use crate::{ValidationReport, checks::CheckContext};

const REQUIRED_ORDER: [&str; 4] = ["organization", "module", "permission", "contract"];

pub(crate) fn check(context: &CheckContext<'_>, report: &mut ValidationReport) {
    for (index, route) in context.manifest.routes.iter().enumerate() {
        if route.authorization != REQUIRED_ORDER {
            report.error(
                "BELF-AUTHORIZATION-ORDER",
                format!("routes[{index}].authorization"),
                "authorization must run in this order: organization, module, permission, contract",
            );
        }
    }
}
