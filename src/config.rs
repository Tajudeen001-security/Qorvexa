//! Typed, profile-aware configuration for the Qorvexa framework.
//!
//! Configuration is supplied by the host. This module never reads process
//! environment variables or files implicitly, keeping resolution deterministic.

use std::collections::{HashMap, HashSet};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConfigProfile {
    Development,
    Testing,
    Production,
}

impl ConfigProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Testing => "testing",
            Self::Production => "production",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigType {
    String,
    Integer,
    Decimal,
    Boolean,
    Secret,
}

#[derive(Clone, PartialEq)]
pub enum ConfigValue {
    String(String),
    Integer(i64),
    Decimal(f64),
    Boolean(bool),
    Secret(String),
}

impl ConfigValue {
    pub fn config_type(&self) -> ConfigType {
        match self {
            Self::String(_) => ConfigType::String,
            Self::Integer(_) => ConfigType::Integer,
            Self::Decimal(_) => ConfigType::Decimal,
            Self::Boolean(_) => ConfigType::Boolean,
            Self::Secret(_) => ConfigType::Secret,
        }
    }

    pub fn as_string(&self) -> Option<&str> {
        match self { Self::String(value) => Some(value), _ => None }
    }

    pub fn as_integer(&self) -> Option<i64> {
        match self { Self::Integer(value) => Some(*value), _ => None }
    }

    pub fn as_decimal(&self) -> Option<f64> {
        match self { Self::Decimal(value) => Some(*value), _ => None }
    }

    pub fn as_boolean(&self) -> Option<bool> {
        match self { Self::Boolean(value) => Some(*value), _ => None }
    }

    /// Secret material is available only through this explicit accessor.
    pub fn expose_secret(&self) -> Option<&str> {
        match self { Self::Secret(value) => Some(value), _ => None }
    }
}

impl fmt::Debug for ConfigValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(value) => f.debug_tuple("String").field(value).finish(),
            Self::Integer(value) => f.debug_tuple("Integer").field(value).finish(),
            Self::Decimal(value) => f.debug_tuple("Decimal").field(value).finish(),
            Self::Boolean(value) => f.debug_tuple("Boolean").field(value).finish(),
            Self::Secret(_) => f.write_str("Secret([REDACTED])"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConfigField {
    pub name: String,
    pub value_type: ConfigType,
    pub required: bool,
    pub default: Option<ConfigValue>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConfigSchema {
    fields: Vec<ConfigField>,
}

impl ConfigSchema {
    pub fn new() -> Self { Self::default() }

    pub fn define(
        &mut self,
        name: impl Into<String>,
        value_type: ConfigType,
        required: bool,
        default: Option<ConfigValue>,
    ) -> Result<(), ConfigError> {
        let name = name.into();
        if !valid_config_name(&name) {
            return Err(ConfigError(format!("configuration key '{name}' must be a dotted identifier")));
        }
        if self.fields.iter().any(|field| field.name == name) {
            return Err(ConfigError(format!("configuration key '{name}' is defined more than once")));
        }
        if let Some(value) = &default {
            validate_value(&name, value_type, value)?;
        }
        if required && default.is_some() {
            return Err(ConfigError(format!("required configuration key '{name}' cannot also have a default")));
        }
        self.fields.push(ConfigField { name, value_type, required, default });
        Ok(())
    }

    pub fn fields(&self) -> &[ConfigField] { &self.fields }

    pub fn field(&self, name: &str) -> Option<&ConfigField> { self.fields.iter().find(|field| field.name == name) }

    pub fn resolve(
        &self,
        profile: ConfigProfile,
        shared: &ConfigInput,
        profile_values: &ConfigInput,
    ) -> Result<ResolvedConfig, ConfigError> {
        self.resolve_with_profile_defaults(profile, shared, profile_values, &ConfigInput::new())
    }

    /// Resolve with application-declared profile defaults beneath explicit host values.
    pub fn resolve_with_profile_defaults(
        &self,
        profile: ConfigProfile,
        shared: &ConfigInput,
        profile_values: &ConfigInput,
        profile_defaults: &ConfigInput,
    ) -> Result<ResolvedConfig, ConfigError> {
        let known = self.fields.iter().map(|field| field.name.as_str()).collect::<HashSet<_>>();
        for key in shared.values.keys().chain(profile_values.values.keys()).chain(profile_defaults.values.keys()) {
            if !known.contains(key.as_str()) {
                return Err(ConfigError(format!("unknown configuration key '{key}'")));
            }
        }

        let mut values = HashMap::new();
        for field in &self.fields {
            let selected = profile_values.values.get(&field.name)
                .or_else(|| shared.values.get(&field.name))
                .or_else(|| profile_defaults.values.get(&field.name))
                .or(field.default.as_ref());
            match selected {
                Some(value) => {
                    validate_value(&field.name, field.value_type, value)?;
                    values.insert(field.name.clone(), value.clone());
                }
                None if field.required => {
                    return Err(ConfigError(format!(
                        "required configuration key '{}' is missing for profile '{}'",
                        field.name, profile.as_str()
                    )));
                }
                None => {}
            }
        }

        Ok(ResolvedConfig { profile, values })
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConfigInput {
    values: HashMap<String, ConfigValue>,
}

impl ConfigInput {
    pub fn new() -> Self { Self::default() }

    pub fn set(
        &mut self,
        name: impl Into<String>,
        value: ConfigValue,
    ) -> Result<(), ConfigError> {
        let name = name.into();
        if !valid_config_name(&name) {
            return Err(ConfigError(format!("configuration key '{name}' must be a dotted identifier")));
        }
        self.values.insert(name, value);
        Ok(())
    }

    pub fn contains(&self, name: &str) -> bool { self.values.contains_key(name) }
    pub fn len(&self) -> usize { self.values.len() }
    pub fn is_empty(&self) -> bool { self.values.is_empty() }
}

#[derive(Clone, PartialEq)]
pub struct ResolvedConfig {
    profile: ConfigProfile,
    values: HashMap<String, ConfigValue>,
}

impl ResolvedConfig {
    pub fn profile(&self) -> ConfigProfile { self.profile }

    pub fn get(&self, name: &str) -> Option<&ConfigValue> {
        self.values.get(name)
    }

    pub fn get_string(&self, name: &str) -> Result<&str, ConfigError> {
        match self.get(name).and_then(ConfigValue::as_string) {
            Some(value) => Ok(value),
            None => Err(ConfigError(format!("configuration key '{name}' is missing or is not a string"))),
        }
    }

    pub fn get_integer(&self, name: &str) -> Result<i64, ConfigError> {
        self.get(name).and_then(ConfigValue::as_integer)
            .ok_or_else(|| ConfigError(format!("configuration key '{name}' is missing or is not an integer")))
    }

    pub fn get_boolean(&self, name: &str) -> Result<bool, ConfigError> {
        self.get(name).and_then(ConfigValue::as_boolean)
            .ok_or_else(|| ConfigError(format!("configuration key '{name}' is missing or is not a boolean")))
    }

    pub fn get_secret(&self, name: &str) -> Result<&str, ConfigError> {
        self.get(name).and_then(ConfigValue::expose_secret)
            .ok_or_else(|| ConfigError(format!("secret configuration key '{name}' is missing or is not a secret")))
    }

    pub fn len(&self) -> usize { self.values.len() }
    pub fn is_empty(&self) -> bool { self.values.is_empty() }
}

impl fmt::Debug for ResolvedConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResolvedConfig")
            .field("profile", &self.profile)
            .field("values", &self.values)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
}

impl std::error::Error for ConfigError {}

fn validate_value(name: &str, expected: ConfigType, value: &ConfigValue) -> Result<(), ConfigError> {
    if value.config_type() != expected {
        return Err(ConfigError(format!(
            "configuration key '{name}' expects {expected:?}, received {:?}",
            value.config_type()
        )));
    }
    if let ConfigValue::Decimal(number) = value {
        if !number.is_finite() {
            return Err(ConfigError(format!("configuration key '{name}' must be a finite decimal")));
        }
    }
    Ok(())
}

fn valid_config_name(value: &str) -> bool {
    !value.is_empty() && value.split('.').all(|part| {
        let mut chars = part.chars();
        matches!(chars.next(), Some(ch) if ch == '_' || ch.is_ascii_alphabetic())
            && chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> ConfigSchema {
        let mut schema = ConfigSchema::new();
        schema.define("server.port", ConfigType::Integer, false, Some(ConfigValue::Integer(8080))).unwrap();
        schema.define("server.debug", ConfigType::Boolean, false, Some(ConfigValue::Boolean(false))).unwrap();
        schema.define("database.url", ConfigType::Secret, true, None).unwrap();
        schema.define("app.name", ConfigType::String, false, Some(ConfigValue::String("JagX".into()))).unwrap();
        schema
    }

    #[test]
    fn resolves_profile_overrides_shared_values_and_defaults() {
        let mut shared = ConfigInput::new();
        shared.set("server.port", ConfigValue::Integer(8000)).unwrap();
        shared.set("database.url", ConfigValue::Secret("shared-secret".into())).unwrap();
        let mut production = ConfigInput::new();
        production.set("server.port", ConfigValue::Integer(9000)).unwrap();
        production.set("server.debug", ConfigValue::Boolean(false)).unwrap();

        let resolved = schema().resolve(ConfigProfile::Production, &shared, &production).unwrap();
        assert_eq!(resolved.get_integer("server.port").unwrap(), 9000);
        assert!(!resolved.get_boolean("server.debug").unwrap());
        assert_eq!(resolved.get_string("app.name").unwrap(), "JagX");
        assert_eq!(resolved.get_secret("database.url").unwrap(), "shared-secret");
        assert_eq!(resolved.profile(), ConfigProfile::Production);
    }

    #[test]
    fn requires_secrets_and_rejects_type_mismatches() {
        let empty = ConfigInput::new();
        let error = schema().resolve(ConfigProfile::Development, &empty, &empty).unwrap_err();
        assert!(error.0.contains("database.url"));
        let mut shared = ConfigInput::new();
        shared.set("database.url", ConfigValue::Secret("secret".into())).unwrap();
        shared.set("server.port", ConfigValue::String("9000".into())).unwrap();
        assert!(schema().resolve(ConfigProfile::Testing, &shared, &empty).unwrap_err().0.contains("expects Integer"));
    }

    #[test]
    fn rejects_unknown_duplicate_and_invalid_keys() {
        let mut schema = ConfigSchema::new();
        schema.define("server.port", ConfigType::Integer, false, None).unwrap();
        assert!(schema.define("server.port", ConfigType::Integer, false, None).unwrap_err().0.contains("more than once"));
        assert!(schema.define("bad-name", ConfigType::String, false, None).is_err());
        let mut input = ConfigInput::new();
        input.set("unknown.key", ConfigValue::String("x".into())).unwrap();
        assert!(schema.resolve(ConfigProfile::Development, &input, &ConfigInput::new()).unwrap_err().0.contains("unknown"));
    }

    #[test]
    fn secret_values_are_redacted_from_debug_output() {
        let mut input = ConfigInput::new();
        input.set("database.url", ConfigValue::Secret("do-not-print-this".into())).unwrap();
        let mut schema = ConfigSchema::new();
        schema.define("database.url", ConfigType::Secret, true, None).unwrap();
        let resolved = schema.resolve(ConfigProfile::Production, &input, &ConfigInput::new()).unwrap();
        let debug = format!("{resolved:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains("do-not-print-this"));
        assert!(format!("{:?}", ConfigValue::Secret("hidden".into())).contains("[REDACTED]"));
    }

    #[test]
    fn rejects_non_finite_decimal_values() {
        let mut schema = ConfigSchema::new();
        schema.define("limits.ratio", ConfigType::Decimal, false, None).unwrap();
        let mut input = ConfigInput::new();
        input.set("limits.ratio", ConfigValue::Decimal(f64::NAN)).unwrap();
        assert!(schema.resolve(ConfigProfile::Testing, &input, &ConfigInput::new()).unwrap_err().0.contains("finite"));
    }
}
