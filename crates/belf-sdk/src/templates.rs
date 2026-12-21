use crate::languages::RuntimeTarget;
use crate::scaffold::Preset;

pub(crate) struct TemplateAsset {
    pub path: &'static str,
    pub contents: &'static str,
}

const COMMON: &[TemplateAsset] = &[
    TemplateAsset {
        path: "README.md",
        contents: include_str!("../../../templates/common/README.md.tmpl"),
    },
    TemplateAsset {
        path: ".gitignore",
        contents: include_str!("../../../templates/common/gitignore.tmpl"),
    },
    TemplateAsset {
        path: "docs/MODULE.md",
        contents: include_str!("../../../templates/common/docs/MODULE.md.tmpl"),
    },
    TemplateAsset {
        path: "contracts/module.contract.json",
        contents: include_str!("../../../templates/common/contracts/module.contract.json.tmpl"),
    },
];

const FRONTEND: &[TemplateAsset] = &[
    TemplateAsset {
        path: "frontend/api.js",
        contents: include_str!("../../../templates/fullstack-typescript/frontend/api.js.tmpl"),
    },
    TemplateAsset {
        path: "frontend/index.jsx",
        contents: include_str!("../../../templates/fullstack-typescript/frontend/index.jsx.tmpl"),
    },
    TemplateAsset {
        path: "frontend/routes.jsx",
        contents: include_str!("../../../templates/fullstack-typescript/frontend/routes.jsx.tmpl"),
    },
    TemplateAsset {
        path: "frontend/menu.js",
        contents: include_str!("../../../templates/fullstack-typescript/frontend/menu.js.tmpl"),
    },
    TemplateAsset {
        path: "frontend/i18n/ru.json",
        contents: include_str!(
            "../../../templates/fullstack-typescript/frontend/i18n/ru.json.tmpl"
        ),
    },
    TemplateAsset {
        path: "frontend/i18n/en.json",
        contents: include_str!(
            "../../../templates/fullstack-typescript/frontend/i18n/en.json.tmpl"
        ),
    },
    TemplateAsset {
        path: "frontend/styles/{{module_id}}.css",
        contents: include_str!(
            "../../../templates/fullstack-typescript/frontend/styles/module.css.tmpl"
        ),
    },
    TemplateAsset {
        path: "frontend/tests/{{module_id}}-api.test.js",
        contents: include_str!(
            "../../../templates/fullstack-typescript/frontend/tests/api.test.js.tmpl"
        ),
    },
];

/// Files of a new module: the common files, then the language pack's files
/// for the preset's runtime, then the frontend when the preset has one.
pub(crate) fn assets_for(
    preset: Preset,
    target: &'static RuntimeTarget,
) -> Vec<&'static TemplateAsset> {
    let mut assets = COMMON.iter().collect::<Vec<_>>();
    assets.push(&target.service);
    if preset.has_http_routes()
        && let Some(adapter) = &target.http_adapter
    {
        assets.push(adapter);
    }
    assets.extend(target.project);
    if preset.has_frontend() {
        assets.extend(FRONTEND);
    }
    assets
}
