//! Versioned, storage-neutral schema migrations.
//! A database adapter is responsible for executing plans and recording history.
use crate::persistence::{QxColumnPlan, QxIndexDefinition, QxSchemaPlan};
use crate::json::JsonError;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QxMigrationOperation {
    CreateModel { schema: QxSchemaPlan },
    DropModel { model_name: String },
    AddColumn { model_name: String, column: QxColumnPlan },
    DropColumn { model_name: String, column_name: String },
    CreateIndex { model_name: String, index: QxIndexDefinition },
    DropIndex { model_name: String, index_name: String },
}

impl QxMigrationOperation {
    pub fn inverse(&self) -> Self {
        match self {
            Self::CreateModel { schema } => Self::DropModel { model_name: schema.model_name.clone() },
            Self::DropModel { model_name } => Self::CreateModel {
                schema: QxSchemaPlan { model_name: model_name.clone(), columns: Vec::new(), indexes: Vec::new() }
            },
            Self::AddColumn { model_name, column } => Self::DropColumn {
                model_name: model_name.clone(), column_name: column.name.clone()
            },
            Self::DropColumn { model_name, column_name } => Self::AddColumn {
                model_name: model_name.clone(),
                column: QxColumnPlan { name: column_name.clone(), kind: crate::json::JsonType::Null,
                    nullable: true, has_default: false, primary_key: false }
            },
            Self::CreateIndex { model_name, index } => Self::DropIndex {
                model_name: model_name.clone(), index_name: index.name.clone()
            },
            Self::DropIndex { model_name, index_name } => Self::CreateIndex {
                model_name: model_name.clone(),
                index: QxIndexDefinition { name: index_name.clone(), fields: Vec::new(), unique: false }
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxMigration {
    pub version: u64,
    pub name: String,
    pub up: Vec<QxMigrationOperation>,
    pub down: Vec<QxMigrationOperation>,
}

impl QxMigration {
    pub fn new(version: u64, name: impl Into<String>, up: Vec<QxMigrationOperation>) -> Result<Self, JsonError> {
        let name = name.into();
        if version == 0 { return Err(err("$version", "migration version must be greater than zero")); }
        if name.trim().is_empty() { return Err(err("$name", "migration name cannot be empty")); }
        if up.is_empty() { return Err(err("$up", "migration must contain at least one operation")); }
        let down = up.iter().rev().map(QxMigrationOperation::inverse).collect();
        Ok(Self { version, name, up, down })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QxMigrationHistory {
    pub applied_versions: Vec<u64>,
}

impl QxMigrationHistory {
    pub fn validate(&self) -> Result<(), JsonError> {
        let mut seen = HashSet::new();
        for version in &self.applied_versions {
            if *version == 0 { return Err(err("$history", "history contains invalid version zero")); }
            if !seen.insert(*version) { return Err(err("$history", "history contains duplicate migration versions")); }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxMigrationPlan {
    pub target_version: u64,
    pub migrations: Vec<QxMigration>,
    pub operations: Vec<QxMigrationOperation>,
}

pub fn plan_pending(
    migrations: &[QxMigration],
    history: &QxMigrationHistory,
) -> Result<QxMigrationPlan, JsonError> {
    history.validate()?;
    let mut ordered = migrations.to_vec();
    ordered.sort_by_key(|migration| migration.version);
    let mut seen = HashSet::new();
    for migration in &ordered {
        if migration.version == 0 || migration.name.trim().is_empty() || migration.up.is_empty() {
            return Err(err("$migrations", "migration metadata is invalid"));
        }
        if !seen.insert(migration.version) {
            return Err(err("$migrations", "duplicate migration version"));
        }
    }
    let applied: HashSet<u64> = history.applied_versions.iter().copied().collect();
    let pending: Vec<QxMigration> = ordered.into_iter()
        .filter(|migration| !applied.contains(&migration.version)).collect();
    let mut operations = Vec::new();
    for migration in &pending { operations.extend(migration.up.clone()); }
    let target_version = history.applied_versions.iter().copied()
        .chain(pending.iter().map(|migration| migration.version)).max().unwrap_or(0);
    Ok(QxMigrationPlan { target_version, migrations: pending, operations })
}

pub fn rollback_operations(migration: &QxMigration) -> Vec<QxMigrationOperation> {
    migration.down.clone()
}

fn err(path: &str, message: impl Into<String>) -> JsonError {
    JsonError { offset: 0, path: path.into(), message: message.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::QxColumnPlan;
    use crate::json::JsonType;

    fn migration(version: u64, name: &str, column: &str) -> QxMigration {
        QxMigration::new(version, name, vec![
            QxMigrationOperation::AddColumn {
                model_name: "Account".into(),
                column: QxColumnPlan { name: column.into(), kind: JsonType::String,
                    nullable: true, has_default: false, primary_key: false },
            }
        ]).unwrap()
    }

    #[test]
    fn pending_migrations_are_sorted_and_skip_applied_versions() {
        let migrations = vec![migration(3, "add_phone", "phone"), migration(1, "create_accounts", "email"), migration(2, "add_name", "name")];
        let history = QxMigrationHistory { applied_versions: vec![1] };
        let plan = plan_pending(&migrations, &history).unwrap();
        assert_eq!(plan.migrations.iter().map(|m| m.version).collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(plan.target_version, 3);
        assert_eq!(plan.operations.len(), 2);
    }

    #[test]
    fn rollback_is_reverse_order_and_has_inverse_operations() {
        let migration = QxMigration::new(1, "create_and_index", vec![
            QxMigrationOperation::AddColumn {
                model_name: "Account".into(),
                column: QxColumnPlan { name: "email".into(), kind: JsonType::String,
                    nullable: false, has_default: false, primary_key: false },
            },
            QxMigrationOperation::CreateIndex {
                model_name: "Account".into(),
                index: QxIndexDefinition::new("email_idx", vec!["email".into()], true),
            }
        ]).unwrap();
        let down = rollback_operations(&migration);
        assert!(matches!(down[0], QxMigrationOperation::DropIndex { .. }));
        assert!(matches!(down[1], QxMigrationOperation::DropColumn { .. }));
    }

    #[test]
    fn rejects_duplicate_versions_and_invalid_history() {
        let duplicate = vec![migration(1, "one", "a"), migration(1, "two", "b")];
        assert!(plan_pending(&duplicate, &QxMigrationHistory::default()).is_err());
        let history = QxMigrationHistory { applied_versions: vec![2, 2] };
        assert!(plan_pending(&[], &history).is_err());
    }

    #[test]
    fn rejects_empty_or_zero_version_migrations() {
        assert!(QxMigration::new(0, "bad", vec![QxMigrationOperation::DropModel { model_name: "X".into() }]).is_err());
        assert!(QxMigration::new(1, "empty", vec![]).is_err());
    }
}
