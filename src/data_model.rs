//! Qorvexa application data models and validation.
//! Model metadata is independent of storage; adapters can map it to SQL or other stores.

use crate::interpreter::Value;
use crate::json::{JsonError, JsonField, JsonObjectSchema, JsonType};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub struct QxFieldDefinition {
    pub name: String,
    pub kind: JsonType,
    pub required: bool,
    pub default: Option<Value>,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
    pub min_number: Option<f64>,
    pub max_number: Option<f64>,
}

impl QxFieldDefinition {
    pub fn new(name: impl Into<String>, kind: JsonType) -> Self {
        Self { name: name.into(), kind, required: true, default: None,
            min_length: None, max_length: None, min_number: None, max_number: None }
    }
    pub fn optional(mut self) -> Self { self.required = false; self }
    pub fn default_value(mut self, value: Value) -> Self {
        self.required = false; self.default = Some(value); self
    }
    pub fn length_range(mut self, min: Option<usize>, max: Option<usize>) -> Self {
        self.min_length = min; self.max_length = max; self
    }
    pub fn number_range(mut self, min: Option<f64>, max: Option<f64>) -> Self {
        self.min_number = min; self.max_number = max; self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct QxModelDefinition {
    pub name: String,
    pub fields: Vec<QxFieldDefinition>,
    pub allow_unknown_fields: bool,
}

impl QxModelDefinition {
    pub fn new(name: impl Into<String>, fields: Vec<QxFieldDefinition>) -> Result<Self, JsonError> {
        let model = Self { name: name.into(), fields, allow_unknown_fields: false };
        model.validate_definition()?;
        Ok(model)
    }

    pub fn validate_definition(&self) -> Result<(), JsonError> {
        if self.name.trim().is_empty() {
            return Err(error("$", "model name cannot be empty"));
        }
        for (index, field) in self.fields.iter().enumerate() {
            let path = format!("{}.{}", self.name, field.name);
            if field.name.trim().is_empty() { return Err(error(&path, "field name cannot be empty")); }
            if self.fields[..index].iter().any(|prior| prior.name == field.name) {
                return Err(error(&path, "duplicate model field"));
            }
            if field.min_length.zip(field.max_length).is_some_and(|(a,b)| a > b) {
                return Err(error(&path, "minimum length cannot exceed maximum length"));
            }
            if field.min_number.zip(field.max_number).is_some_and(|(a,b)| a > b) {
                return Err(error(&path, "minimum number cannot exceed maximum number"));
            }
            if let Some(default) = &field.default {
                if !matches_kind(&field.kind, default) {
                    return Err(error(&path, "default value does not match field type"));
                }
            }
        }
        Ok(())
    }

    pub fn json_schema(&self) -> JsonObjectSchema {
        JsonObjectSchema {
            name: self.name.clone(),
            fields: self.fields.iter().map(|field| JsonField {
                name: field.name.clone(), kind: field.kind.clone(),
                required: field.required && field.default.is_none(),
            }).collect(),
            allow_unknown_fields: self.allow_unknown_fields,
        }
    }

    /// Validate an object, apply defaults, and return a named Qorvexa Struct.
    pub fn materialize(&self, value: &Value) -> Result<Value, JsonError> {
        self.validate_definition()?;
        let Value::Struct { fields: supplied, .. } = value else {
            return Err(error("$", "expected model object"));
        };
        let mut output = Vec::with_capacity(self.fields.len() + supplied.len());
        for field in &self.fields {
            match supplied.iter().find(|(name, _)| name == &field.name) {
                Some((_, value)) => {
                    if !matches_kind(&field.kind, value) {
                        return Err(error(&format!("$.{}", field.name), format!("expected {:?}, received {}", field.kind, kind_name(value))));
                    }
                    validate_constraints(field, value)?;
                    output.push((field.name.clone(), value.clone()));
                }
                None => match &field.default {
                    Some(default) => output.push((field.name.clone(), default.clone())),
                    None if field.required => return Err(error(&format!("$.{}", field.name), "required field is missing")),
                    None => {}
                }
            }
        }
        if self.allow_unknown_fields {
            for (name, value) in supplied.iter() {
                if !self.fields.iter().any(|field| field.name == *name) {
                    output.push((name.clone(), value.clone()));
                }
            }
        } else if let Some((name, _)) = supplied.iter().find(|(name, _)| !self.fields.iter().any(|field| field.name == *name)) {
            return Err(error(&format!("$.{name}"), "unknown field is not allowed"));
        }
        Ok(Value::Struct { name: self.name.clone(), fields: Arc::new(output) })
    }
}

#[derive(Debug, Default, Clone)]
pub struct QxModelRegistry { models: HashMap<String, QxModelDefinition> }

impl QxModelRegistry {
    pub fn register(&mut self, model: QxModelDefinition) -> Result<(), JsonError> {
        model.validate_definition()?;
        if self.models.contains_key(&model.name) {
            return Err(error(&model.name, "model is already registered"));
        }
        self.models.insert(model.name.clone(), model);
        Ok(())
    }
    pub fn get(&self, name: &str) -> Option<&QxModelDefinition> { self.models.get(name) }
    pub fn materialize(&self, name: &str, value: &Value) -> Result<Value, JsonError> {
        self.get(name).ok_or_else(|| error("$", format!("unknown model '{name}'")))?.materialize(value)
    }
}

fn validate_constraints(field: &QxFieldDefinition, value: &Value) -> Result<(), JsonError> {
    if let Value::String(text) = value {
        if field.min_length.is_some_and(|min| text.chars().count() < min) {
            return Err(error(&format!("$.{}", field.name), "string is shorter than minimum length"));
        }
        if field.max_length.is_some_and(|max| text.chars().count() > max) {
            return Err(error(&format!("$.{}", field.name), "string exceeds maximum length"));
        }
    }
    let number = match value { Value::Integer(v) => Some(*v as f64), Value::Decimal(v) => Some(*v), _ => None };
    if let Some(number) = number {
        if field.min_number.is_some_and(|min| number < min) {
            return Err(error(&format!("$.{}", field.name), "number is below minimum"));
        }
        if field.max_number.is_some_and(|max| number > max) {
            return Err(error(&format!("$.{}", field.name), "number exceeds maximum"));
        }
    }
    Ok(())
}
fn matches_kind(kind: &JsonType, value: &Value) -> bool {
    match kind {
        JsonType::String => matches!(value, Value::String(_)),
        JsonType::Integer => matches!(value, Value::Integer(_)),
        JsonType::Number => matches!(value, Value::Integer(_) | Value::Decimal(_)),
        JsonType::Boolean => matches!(value, Value::Boolean(_)),
        JsonType::Object => matches!(value, Value::Struct { .. }),
        JsonType::Array => matches!(value, Value::List(_)),
        JsonType::Null => matches!(value, Value::Null),
    }
}
fn kind_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null", Value::Boolean(_) => "boolean", Value::Integer(_) => "integer",
        Value::Decimal(_) => "number", Value::String(_) => "string", Value::List(_) => "array",
        Value::Struct { .. } => "object",
    }
}
fn error(path: &str, message: impl Into<String>) -> JsonError {
    JsonError { offset: 0, path: path.into(), message: message.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn user_model() -> QxModelDefinition {
        QxModelDefinition::new("User", vec![
            QxFieldDefinition::new("id", JsonType::Integer),
            QxFieldDefinition::new("name", JsonType::String).length_range(Some(2), Some(40)),
            QxFieldDefinition::new("active", JsonType::Boolean).default_value(Value::Boolean(true)),
            QxFieldDefinition::new("age", JsonType::Integer).optional().number_range(Some(0.0), Some(130.0)),
        ]).unwrap()
    }

    #[test]
    fn materializes_defaults_and_returns_named_model_value() {
        let raw = parse(r#"{"id":8,"name":"Ada"}"#).unwrap();
        let result = user_model().materialize(&raw).unwrap();
        let Value::Struct { name, fields } = result else { panic!("expected model struct") };
        assert_eq!(name, "User");
        assert_eq!(fields.iter().find(|(key,_)| key == "active").unwrap().1, Value::Boolean(true));
    }

    #[test]
    fn enforces_required_types_constraints_and_unknown_fields() {
        let model = user_model();
        assert!(model.materialize(&parse(r#"{"id":"8","name":"Ada"}"#).unwrap()).unwrap_err().path == "$.id");
        assert!(model.materialize(&parse(r#"{"id":8,"name":"A"}"#).unwrap()).unwrap_err().message.contains("shorter"));
        assert!(model.materialize(&parse(r#"{"id":8,"name":"Ada","extra":1}"#).unwrap()).unwrap_err().message.contains("unknown"));
        assert!(model.materialize(&parse(r#"{"name":"Ada"}"#).unwrap()).unwrap_err().message.contains("missing"));
    }

    #[test]
    fn registry_rejects_duplicate_models_and_materializes_by_name() {
        let mut registry = QxModelRegistry::default();
        registry.register(user_model()).unwrap();
        assert!(registry.register(user_model()).is_err());
        assert!(matches!(registry.materialize("User", &parse(r#"{"id":1,"name":"Jo"}"#).unwrap()).unwrap(),
            Value::Struct { name, .. } if name == "User"));
        assert!(registry.materialize("Missing", &Value::Null).is_err());
    }

    #[test]
    fn model_definition_rejects_duplicate_fields_and_invalid_defaults() {
        let duplicate = QxModelDefinition { name: "X".into(), fields: vec![
            QxFieldDefinition::new("id", JsonType::Integer), QxFieldDefinition::new("id", JsonType::Integer)
        ], allow_unknown_fields: false };
        assert!(duplicate.validate_definition().is_err());
        let bad_default = QxFieldDefinition::new("age", JsonType::Integer).default_value(Value::String("old".into()));
        assert!(QxModelDefinition::new("Bad", vec![bad_default]).is_err());
    }
}