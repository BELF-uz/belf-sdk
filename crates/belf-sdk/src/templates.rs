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

const TYPESCRIPT_SERVICE: TemplateAsset = TemplateAsset {
    path: "services/{{module_id}}-service.ts",
    contents: include_str!(
        "../../../templates/fullstack-typescript/services/module-service.ts.tmpl"
    ),
};

const TYPESCRIPT_ADAPTER: TemplateAsset = TemplateAsset {
    path: "adapters/http/{{module_id}}-http.ts",
    contents: include_str!(
        "../../../templates/fullstack-typescript/adapters/http/module-http.ts.tmpl"
    ),
};

const TYPESCRIPT_PACKAGE: &[TemplateAsset] = &[
    TemplateAsset {
        path: "package.json",
        contents: include_str!("../../../templates/fullstack-typescript/package.json.tmpl"),
    },
    TemplateAsset {
        path: "tsconfig.json",
        contents: include_str!("../../../templates/fullstack-typescript/tsconfig.json.tmpl"),
    },
    TemplateAsset {
        path: "runtime/index.js",
        contents: include_str!("../../../templates/fullstack-typescript/runtime/index.js.tmpl"),
    },
    TemplateAsset {
        path: "tests/integration/runtime.test.js",
        contents: include_str!(
            "../../../templates/fullstack-typescript/tests/integration/runtime.test.js.tmpl"
        ),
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

const NATIVE_CSHARP: &[TemplateAsset] = &[
    TemplateAsset {
        path: "services/{{module_id}}-service.cs",
        contents: include_str!("../../../templates/native-csharp/services/ModuleService.cs.tmpl"),
    },
    TemplateAsset {
        path: "Belf.{{pascal_id}}.Module.csproj",
        contents: include_str!("../../../templates/native-csharp/Module.csproj.tmpl"),
    },
    TemplateAsset {
        path: "Program.cs",
        contents: include_str!("../../../templates/native-csharp/Program.cs.tmpl"),
    },
    TemplateAsset {
        path: "tests/integration/ModuleRuntime.test.cs",
        contents: include_str!(
            "../../../templates/native-csharp/tests/integration/ModuleRuntime.test.cs.tmpl"
        ),
    },
];

const WASM_SERVICE: TemplateAsset = TemplateAsset {
    path: "services/{{module_id}}-service.rs",
    contents: "pub const MODULE_ID: &str = \"{{module_id}}\";\n",
};

const INTEGRATION_SERVICE: TemplateAsset = TemplateAsset {
    path: "services/{{module_id}}-service.json",
    contents: "{\n  \"moduleId\": \"{{module_id}}\",\n  \"protocolVersion\": 1\n}\n",
};

pub(crate) fn assets_for_preset(preset: Preset) -> Vec<&'static TemplateAsset> {
    let mut assets = COMMON.iter().collect::<Vec<_>>();
    match preset {
        Preset::Fullstack => {
            assets.push(&TYPESCRIPT_SERVICE);
            assets.push(&TYPESCRIPT_ADAPTER);
            assets.extend(TYPESCRIPT_PACKAGE);
            assets.extend(FRONTEND);
        }
        Preset::Backend => {
            assets.push(&TYPESCRIPT_SERVICE);
            assets.push(&TYPESCRIPT_ADAPTER);
            assets.extend(TYPESCRIPT_PACKAGE);
        }
        Preset::Frontend => {
            assets.push(&TYPESCRIPT_SERVICE);
            assets.extend(TYPESCRIPT_PACKAGE);
            assets.extend(FRONTEND);
        }
        Preset::Native => assets.extend(NATIVE_CSHARP),
        Preset::Wasm => assets.push(&WASM_SERVICE),
        Preset::Integration => assets.push(&INTEGRATION_SERVICE),
    }
    assets
}
