//! JSON describes a remote integration: the module is a descriptor of a
//! service that runs elsewhere, so there is no source code to check.

use super::{LanguagePack, RuntimeTarget};
use crate::templates::TemplateAsset;

pub(super) static PACK: LanguagePack = LanguagePack {
    id: "json",
    source_extensions: &[],
    entrypoint_extensions: &[],
    build_cache_directories: &[],
    test_file_suffixes: &[],
    toolchain: &[],
    binding: None,
    scan_imports: None,
    runtimes: &[RuntimeTarget {
        kind: "remote",
        entrypoint: "services/{{module_id}}-service.json",
        executable_entrypoint: false,
        test_commands: &[],
        service: TemplateAsset {
            path: "services/{{module_id}}-service.json",
            contents: "{\n  \"moduleId\": \"{{module_id}}\",\n  \"protocolVersion\": 1\n}\n",
        },
        http_adapter: None,
        project: &[],
        resources: None,
    }],
};
