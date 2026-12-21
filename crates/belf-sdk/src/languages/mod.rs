//! Language packs.
//!
//! A language pack describes everything the SDK knows about one programming
//! language: the files `belf module new` and `belf module add` write, the
//! generated contract binding, the import-boundary rules, the source file
//! extensions the checks scan, and the toolchain `belf doctor` reports.
//!
//! Supporting a new language means writing one pack and listing it in
//! [`PACKS`]. Nothing else in the crate matches on language names.

mod codegen;
mod csharp;
mod go;
mod java;
mod json;
mod kotlin;
mod python;
mod rust;
mod typescript;

use crate::contract::ModuleContract;
use crate::manifest::ModuleManifest;
use crate::templates::TemplateAsset;

/// Every language the SDK knows. The order is the order `belf doctor` lists
/// toolchains in.
static PACKS: &[&LanguagePack] = &[
    &rust::PACK,
    &typescript::PACK,
    &csharp::PACK,
    &go::PACK,
    &python::PACK,
    &java::PACK,
    &kotlin::PACK,
    &json::PACK,
];

pub(crate) struct LanguagePack {
    /// The value of `runtime.language` in the manifest and of `--language`.
    pub id: &'static str,
    /// Extensions of source files that the import checks scan.
    pub source_extensions: &'static [&'static str],
    /// Extensions tried when a manifest handler path has no extension.
    pub entrypoint_extensions: &'static [&'static str],
    /// Build output and dependency directories that are never module source.
    pub build_cache_directories: &'static [&'static str],
    /// File name endings that mark a test file, besides the language-neutral
    /// `.test.` and `.spec.`.
    pub test_file_suffixes: &'static [&'static str],
    /// Tools `belf doctor` checks, with the arguments that print a version.
    pub toolchain: &'static [Tool],
    /// The contract binding `belf module generate` writes for this language.
    pub binding: Option<Binding>,
    /// Finds references to BELF modules in one source file.
    pub scan_imports: Option<ImportScanner>,
    /// Runtimes a module in this language can be scaffolded for.
    pub runtimes: &'static [RuntimeTarget],
}

impl LanguagePack {
    pub(crate) fn runtime(&self, kind: &str) -> Option<&'static RuntimeTarget> {
        self.runtimes.iter().find(|target| target.kind == kind)
    }
}

pub(crate) struct Tool {
    pub name: &'static str,
    pub version_arguments: &'static [&'static str],
    /// Commands that stand in for `name` on Windows, where installers do not
    /// always provide it. They are tried in order after `name` itself, and
    /// the first that prints a version is used.
    pub windows_alternatives: &'static [&'static [&'static str]],
}

pub(crate) struct Binding {
    /// File name inside `contracts/generated`.
    pub file_name: &'static str,
    pub generate: fn(&ModuleManifest, &ModuleContract, &str) -> String,
}

/// The tool a test command names as its program, if a pack declares it.
pub(crate) fn tool(name: &str) -> Option<&'static Tool> {
    all()
        .flat_map(|pack| pack.toolchain)
        .find(|tool| tool.name == name)
}

/// A module referenced from source: `owner` is the module ID and `path` the
/// part of that module being imported (`contracts` is the only allowed one).
pub(crate) struct ImportReference {
    pub owner: String,
    pub path: String,
}

/// Arguments: the source text and the module IDs it may legitimately name,
/// the module's own ID first and then its declared dependencies.
pub(crate) type ImportScanner = fn(&str, &[&str]) -> Vec<ImportReference>;

/// How `belf module new` lays out a module in one language for one runtime.
/// Paths and contents may use the scaffold placeholders such as
/// `{{module_id}}` and `{{pascal_id}}`.
pub(crate) struct RuntimeTarget {
    /// The manifest `runtime.kind`: `node`, `native`, `wasm` or `remote`.
    pub kind: &'static str,
    /// The manifest `runtime.entrypoint`.
    pub entrypoint: &'static str,
    /// Whether the entrypoint is a native executable, which `belf module
    /// package` then stores with execute permission.
    pub executable_entrypoint: bool,
    /// The manifest `tests.commands`.
    pub test_commands: &'static [&'static str],
    pub service: TemplateAsset,
    /// Written only for presets that expose HTTP routes.
    pub http_adapter: Option<TemplateAsset>,
    /// Project, runtime and test files.
    pub project: &'static [TemplateAsset],
    /// Source files `belf module add` writes; `None` when unsupported.
    pub resources: Option<ResourceTemplates>,
}

/// Writers for the source files of each `belf module add` resource kind that
/// has code.
pub(crate) struct ResourceTemplates {
    /// The file name, without extension, of a resource source file; `role` is
    /// `route`, `handler`, `job` and so on. The manifest records adapter paths
    /// with this name, so it must match the files the writers create.
    pub file_stem: FileStem,
    pub route: ResourceWriter,
    pub event: ResourceWriter,
    pub handler: ResourceWriter,
    pub job: ResourceWriter,
}

pub(crate) type ResourceWriter = fn(&ResourceNames<'_>) -> ResourceFiles;

/// Arguments: the module ID, the resource name and the file role.
pub(crate) type FileStem = fn(&str, &str, &str) -> String;

/// `calendar`, `list-events`, `route` → `calendar-list-events-route`, for
/// languages whose file names may contain `-`.
pub(crate) fn kebab_stem(module_id: &str, name: &str, role: &str) -> String {
    format!("{module_id}-{name}-{role}")
}

pub(crate) struct ResourceFiles {
    /// New files, in creation order. None of them may exist yet.
    pub create: Vec<SourceFile>,
    /// Text appended to an existing module file, such as a `mod` declaration
    /// in a Rust crate root. Text the file already contains is skipped, so
    /// registering the same item twice is harmless.
    pub register: Vec<SourceFile>,
}

impl From<Vec<SourceFile>> for ResourceFiles {
    fn from(create: Vec<SourceFile>) -> Self {
        Self {
            create,
            register: Vec::new(),
        }
    }
}

pub(crate) struct ResourceNames<'a> {
    /// The module ID, for example `calendar`.
    pub module_id: &'a str,
    /// The resource file slug, for example `list-events`.
    pub name: &'a str,
    /// `module_pascal` followed by the PascalCase name, for example
    /// `CalendarListEvents`.
    pub type_name: String,
    /// The PascalCase module ID, for example `Calendar`.
    pub module_pascal: String,
}

impl<'a> ResourceNames<'a> {
    pub(crate) fn new(module_id: &'a str, name: &'a str) -> Self {
        let module_pascal = codegen::pascal(module_id);
        Self {
            module_id,
            name,
            type_name: format!("{module_pascal}{}", codegen::pascal(name)),
            module_pascal,
        }
    }
}

pub(crate) struct SourceFile {
    pub path: String,
    pub contents: String,
}

/// The scaffold target for a module's manifest `runtime.language` and
/// `runtime.kind`.
pub(crate) fn target(language: &str, kind: &str) -> Option<&'static RuntimeTarget> {
    find(language).and_then(|pack| pack.runtime(kind))
}

pub(crate) fn all() -> impl Iterator<Item = &'static LanguagePack> {
    PACKS.iter().copied()
}

pub(crate) fn find(id: &str) -> Option<&'static LanguagePack> {
    all().find(|pack| pack.id == id)
}

/// IDs of the languages that can be scaffolded for a runtime kind.
pub(crate) fn supported_for_runtime(kind: &str) -> Vec<&'static str> {
    let mut languages = all()
        .filter(|pack| pack.runtime(kind).is_some())
        .map(|pack| pack.id)
        .collect::<Vec<_>>();
    languages.sort_unstable();
    languages
}

pub(crate) fn is_source_extension(extension: &str) -> bool {
    all().any(|pack| pack.source_extensions.contains(&extension))
}

pub(crate) fn entrypoint_extensions() -> impl Iterator<Item = &'static str> {
    all().flat_map(|pack| pack.entrypoint_extensions.iter().copied())
}

pub(crate) fn is_test_file(path: &str) -> bool {
    path.contains(".test.")
        || path.contains(".spec.")
        || all().any(|pack| {
            pack.test_file_suffixes
                .iter()
                .any(|suffix| path.ends_with(suffix))
        })
}

pub(crate) fn is_build_cache_directory(name: &str) -> bool {
    all().any(|pack| pack.build_cache_directories.contains(&name))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn language_ids_and_binding_files_are_unique() {
        let mut ids = HashSet::new();
        let mut bindings = HashSet::new();
        for pack in all() {
            assert!(ids.insert(pack.id), "duplicate language `{}`", pack.id);
            if let Some(binding) = &pack.binding {
                assert!(
                    bindings.insert(binding.file_name),
                    "duplicate binding file `{}`",
                    binding.file_name
                );
            }
        }
    }

    #[test]
    fn each_language_targets_a_runtime_at_most_once() {
        for pack in all() {
            let mut kinds = HashSet::new();
            for target in pack.runtimes {
                assert!(
                    kinds.insert(target.kind),
                    "`{}` targets `{}` twice",
                    pack.id,
                    target.kind
                );
            }
        }
    }

    #[test]
    fn languages_with_resources_declare_source_extensions() {
        for pack in all().filter(|pack| {
            pack.runtimes
                .iter()
                .any(|target| target.resources.is_some())
        }) {
            assert!(!pack.source_extensions.is_empty(), "`{}`", pack.id);
            assert!(!pack.entrypoint_extensions.is_empty(), "`{}`", pack.id);
            assert!(pack.scan_imports.is_some(), "`{}`", pack.id);
        }
    }
}
