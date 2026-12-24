//! Storage-neutral persistence metadata and schema planning for Qorvexa models.
//! This layer describes desired storage structure; database drivers execute migrations.
use crate::data_model::QxModelDefinition;
use crate::json::{JsonError, JsonType};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxIndexDefinition {
    pub name: String,
    pub fields: Vec<String>,
    pub unique: bool,
}

impl QxIndexDefinition {
    pub fn new(name: impl Into<String>, fields: Vec<String>, unique: bool) -> Self {
        Self { name: name.into(), fields, unique }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxPersistenceDefinition {
    pub model_name: String,
    pub primary_key: String,
    pub indexes: Vec<QxIndexDefinition>,
}

impl QxPersistenceDefinition {
    pub fn new(model: &QxModelDefinition, primary_key: impl Into<String>, indexes: Vec<QxIndexDefinition>) -> Result<Self, JsonError> {
        let value = Self { model_name: model.name.clone(), primary_key: primary_key.into(), indexes };
        value.validate(model)?;
        Ok(value)
    }

    pub fn validate(&self, model: &QxModelDefinition) -> Result<(), JsonError> {
        if self.model_name != model.name {
            return Err(err("$", "persistence definition belongs to a different model"));
        }
        let exists = |name: &str| model.fields.iter().any(|field| field.name == name);
        let key = model.fields.iter().find(|field| field.name == self.primary_key)
            .ok_or_else(|| err("$primary_key", "primary key must reference a declared model field"))?;
        if !matches!(key.kind, JsonType::String | JsonType::Integer) {
            return Err(err("$primary_key", "primary key must be a string or integer"));
        }
        if !key.required || key.default.is_some() {
            return Err(err("$primary_key", "primary key must be required and cannot have a model default"));
        }
        for (i, index) in self.indexes.iter().enumerate() {
            if index.name.trim().is_empty() || index.fields.is_empty() {
                return Err(err(&format!("$indexes[{i}]"), "index name and at least one field are required"));
            }
            if self.indexes[..i].iter().any(|prior| prior.name == index.name) {
                return Err(err(&format!("$indexes[{i}]"), "duplicate index name"));
            }
            let mut seen = Vec::new();
            for field in &index.fields {
                if !exists(field) {
                    return Err(err(&format!("$indexes[{i}]"), format!("unknown indexed field '{field}'")));
                }
                if seen.iter().any(|prior| *prior == field) {
                    return Err(err(&format!("$indexes[{i}]"), format!("duplicate indexed field '{field}'")));
                }
                seen.push(field);
            }
        }
        Ok(())
    }

    /// Produce a deterministic, driver-neutral schema plan.
    pub fn schema_plan(&self, model: &QxModelDefinition) -> Result<QxSchemaPlan, JsonError> {
        self.validate(model)?;
        let columns = model.fields.iter().map(|field| QxColumnPlan {
            name: field.name.clone(),
            kind: field.kind.clone(),
            nullable: !field.required && field.default.is_none(),
            has_default: field.default.is_some(),
            primary_key: field.name == self.primary_key,
        }).collect();
        Ok(QxSchemaPlan { model_name: model.name.clone(), columns, indexes: self.indexes.clone() })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxColumnPlan {
    pub name: String,
    pub kind: JsonType,
    pub nullable: bool,
    pub has_default: bool,
    pub primary_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxSchemaPlan {
    pub model_name: String,
    pub columns: Vec<QxColumnPlan>,
    pub indexes: Vec<QxIndexDefinition>,
}

fn err(path: &str, message: impl Into<String>) -> JsonError {
    JsonError { offset: 0, path: path.into(), message: message.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_model::QxFieldDefinition;

    fn model() -> QxModelDefinition {
        QxModelDefinition::new("Account", vec![
            QxFieldDefinition::new("id", JsonType::Integer),
            QxFieldDefinition::new("email", JsonType::String),
            QxFieldDefinition::new("display_name", JsonType::String).optional(),
            QxFieldDefinition::new("enabled", JsonType::Boolean).default_value(crate::interpreter::Value::Boolean(true)),
        ]).unwrap()
    }

    #[test]
    fn builds_deterministic_schema_plan_with_keys_indexes_and_nullability() {
        let definition = QxPersistenceDefinition::new(&model(), "id", vec![
            QxIndexDefinition::new("accounts_email_unique", vec!["email".into()], true)
        ]).unwrap();
        let plan = definition.schema_plan(&model()).unwrap();
        assert_eq!(plan.model_name, "Account");
        assert!(plan.columns[0].primary_key);
        assert!(!plan.columns[0].nullable);
        assert!(plan.columns[2].nullable);
        assert!(plan.columns[3].has_default);
        assert!(plan.indexes[0].unique);
    }

    #[test]
    fn rejects_invalid_primary_keys_and_indexes() {
        assert!(QxPersistenceDefinition::new(&model(), "missing", vec![]).is_err());
        assert!(QxPersistenceDefinition::new(&model(), "enabled", vec![]).is_err());
        assert!(QxPersistenceDefinition::new(&model(), "id", vec![
            QxIndexDefinition::new("bad", vec!["not_a_field".into()], false)
        ]).is_err());
    }

    #[test]
    fn rejects_duplicate_index_names_and_fields() {
        let duplicate_names = vec![
            QxIndexDefinition::new("idx", vec!["email".into()], false),
            QxIndexDefinition::new("idx", vec!["display_name".into()], false),
        ];
        assert!(QxPersistenceDefinition::new(&model(), "id", duplicate_names).is_err());
        let duplicate_fields = vec![QxIndexDefinition::new("idx", vec!["email".into(), "email".into()], false)];
        assert!(QxPersistenceDefinition::new(&model(), "id", duplicate_fields).is_err());
    }
}
