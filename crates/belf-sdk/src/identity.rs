use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use thiserror::Error;

/// An immutable, storage-safe module identifier.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ModuleId(String);

impl ModuleId {
    /// Parses the canonical lowercase kebab-case module identifier.
    pub fn parse(value: &str) -> Result<Self, ModuleIdError> {
        let mut segments = value.split('-');
        let Some(first) = segments.next() else {
            return Err(ModuleIdError::Invalid(value.to_owned()));
        };

        let valid_first = first.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && first
                .bytes()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit());
        let valid_rest = segments.all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
        });

        if value.is_empty() || !valid_first || !valid_rest {
            return Err(ModuleIdError::Invalid(value.to_owned()));
        }

        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for ModuleId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for ModuleId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ModuleId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ModuleId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(de::Error::custom)
    }
}

#[derive(Debug, Error, Eq, PartialEq)]
pub enum ModuleIdError {
    #[error(
        "invalid module ID `{0}`; expected lowercase kebab-case matching ^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$"
    )]
    Invalid(String),
}

/// All permanent technical namespaces derived from a module ID.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DerivedNames {
    pub directory: String,
    pub sql_prefix: String,
    pub api_base: String,
    pub permission_prefix: String,
    pub event_prefix: String,
    pub error_prefix: String,
    pub storage_prefix: String,
    pub css_prefix: String,
    pub translation_prefix: String,
    pub registry_key: String,
}

impl From<&ModuleId> for DerivedNames {
    fn from(module_id: &ModuleId) -> Self {
        let id = module_id.as_str();
        let sql_name = id.replace('-', "_");
        Self {
            directory: id.to_owned(),
            sql_prefix: format!("{sql_name}_"),
            api_base: format!("/api/modules/{id}"),
            permission_prefix: format!("{id}."),
            event_prefix: format!("{id}."),
            error_prefix: format!("{}_", sql_name.to_ascii_uppercase()),
            storage_prefix: format!("modules/{id}/"),
            css_prefix: format!("belf-module-{id}-"),
            translation_prefix: format!("modules.{id}."),
            registry_key: id.to_owned(),
        }
    }
}
