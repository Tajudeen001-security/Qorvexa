//! Versioned, storage-neutral schema migrations.
//! A database adapter is responsible for executing plans and recording history.
use crate::persistence::{QxColumnPlan, QxIndexDefinition, QxSchemaPlan};
use crate::json::JsonError;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QxMigrationOperation {
    CreateModel { schema: QxSchemaPlan },
    DropModel { schema: QxSchemaPlan },
    AddColumn { model_name: String, column: QxColumnPlan },
    DropColumn { model_name: String, column: QxColumnPlan },
    CreateIndex { model_name: String, index: QxIndexDefinition },
    DropIndex { model_name: String, index: QxIndexDefinition },
}

impl QxMigrationOperation {
    pub fn inverse(&self) -> Self {
        match self {
            Self::CreateModel { schema } => Self::DropModel { schema: schema.clone() },
            Self::DropModel { schema } => Self::CreateModel { schema: schema.clone() },
            Self::AddColumn { model_name, column } => Self::DropColumn { model_name: model_name.clone(), column: column.clone() },
            Self::DropColumn { model_name, column } => Self::AddColumn {
                model_name: model_name.clone(), column: column.clone()
            },
            Self::CreateIndex { model_name, index } => Self::DropIndex {
                model_name: model_name.clone(), index_name: index.name.clone()
            },
            Self::DropIndex { model_name, index } => Self::CreateIndex {
                model_name: model_name.clone(), index: index.clone()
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
        let mut previous = 0;
        for version in &self.applied_versions {
            if *version == 0 { return Err(err("$history", "history contains invalid version zero")); }
            if !seen.insert(*version) { return Err(err("$history", "history contains duplicate migration versions")); }
            if *version <= previous { return Err(err("$history", "applied versions must be recorded in ascending order")); }
            previous = *version;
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
    let known: HashSet<u64> = ordered.iter().map(|migration| migration.version).collect();
    if history.applied_versions.iter().any(|version| !known.contains(version)) {
        return Err(err("$history", "history references a migration missing from the registry"));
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

/// Plan rollback in reverse applied order, requiring every historical migration.
pub fn plan_rollback(migrations: &[QxMigration], history: &QxMigrationHistory, target_version: u64) -> Result<Vec<QxMigration>, JsonError> {
    history.validate()?;
    let current = history.applied_versions.last().copied().unwrap_or(0);
    if target_version > current { return Err(err("$target_version", "rollback target cannot exceed current version")); }
    let mut by_version = std::collections::HashMap::new();
    for migration in migrations {
        if by_version.insert(migration.version, migration).is_some() {
            return Err(err("$migrations", "duplicate migration version"));
        }
    }
    history.applied_versions.iter().rev().copied().filter(|version| *version > target_version)
        .map(|version| by_version.get(&version).map(|migration| (*migration).clone())
            .ok_or_else(|| err("$history", format!("migration {version} is missing from registry"))))
        .collect()
}

/// Compare schema snapshots. Drops happen before additions; dependent indexes
/// are removed before columns and created after their columns.
pub fn diff_schema(previous: &QxSchemaPlan, desired: &QxSchemaPlan) -> Result<Vec<QxMigrationOperation>, JsonError> {
    if previous.model_name != desired.model_name { return Err(err("$schema", "schema diff requires matching model names")); }
    let mut operations = Vec::new();
    for old_index in &previous.indexes {
        if desired.indexes.iter().find(|index| index.name == old_index.name) != Some(old_index) {
            operations.push(QxMigrationOperation::DropIndex { model_name: previous.model_name.clone(), index: old_index.clone() });
        }
    }
    for old_column in &previous.columns {
        if let Some(new_column) = desired.columns.iter().find(|column| column.name == old_column.name) {
            if old_column != new_column {
                return Err(err(&format!("$.columns.{}", old_column.name), "column alteration requires an explicit migration operation"));
            }
        } else {
            operations.push(QxMigrationOperation::DropColumn { model_name: previous.model_name.clone(), column: old_column.clone() });
        }
    }
    for new_column in &desired.columns {
        if !previous.columns.iter().any(|column| column.name == new_column.name) {
            operations.push(QxMigrationOperation::AddColumn { model_name: desired.model_name.clone(), column: new_column.clone() });
        }
    }
    for new_index in &desired.indexes {
        if previous.indexes.iter().find(|index| index.name == new_index.name) != Some(new_index) {
            operations.push(QxMigrationOperation::CreateIndex { model_name: desired.model_name.clone(), index: new_index.clone() });
        }
    }
    Ok(operations)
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
    fn rollback_plan_uses_reverse_applied_order_and_checks_registry() {
        let migrations = vec![migration(1, "one", "a"), migration(2, "two", "b"), migration(3, "three", "c")];
        let history = QxMigrationHistory { applied_versions: vec![1, 2, 3] };
        let plan = plan_rollback(&migrations, &history, 1).unwrap();
        assert_eq!(plan.iter().map(|item| item.version).collect::<Vec<_>>(), vec![3, 2]);
        assert!(plan_rollback(&migrations[..2], &history, 1).is_err());
    }

    #[test]
    fn schema_diff_orders_index_and_column_changes_safely() {
        let old_column = QxColumnPlan { name: "email".into(), kind: JsonType::String, nullable: false, has_default: false, primary_key: false };
        let new_column = QxColumnPlan { name: "phone".into(), kind: JsonType::String, nullable: true, has_default: false, primary_key: false };
        let old = QxSchemaPlan { model_name: "Account".into(), columns: vec![old_column], indexes: vec![QxIndexDefinition::new("email_idx", vec!["email".into()], false)] };
        let new = QxSchemaPlan { model_name: "Account".into(), columns: vec![new_column], indexes: vec![QxIndexDefinition::new("phone_idx", vec!["phone".into()], false)] };
        let diff = diff_schema(&old, &new).unwrap();
        assert!(matches!(diff[0], QxMigrationOperation::DropIndex { .. }));
        assert!(matches!(diff[1], QxMigrationOperation::DropColumn { .. }));
        assert!(matches!(diff[2], QxMigrationOperation::AddColumn { .. }));
        assert!(matches!(diff[3], QxMigrationOperation::CreateIndex { .. }));
    }

    #[test]
    fn schema_diff_rejects_implicit_column_alterations() {
        let old = QxSchemaPlan { model_name: "Account".into(), columns: vec![QxColumnPlan {
            name: "email".into(), kind: JsonType::String, nullable: false, has_default: false, primary_key: false
        }], indexes: vec![] };
        let mut new = old.clone();
        new.columns[0].nullable = true;
        assert!(diff_schema(&old, &new).is_err());
    }

    #[test]
    fn rejects_empty_or_zero_version_migrations() {
        assert!(QxMigration::new(0, "bad", vec![QxMigrationOperation::DropModel { schema: QxSchemaPlan { model_name: "X".into(), columns: vec![], indexes: vec![] } }]).is_err());
        assert!(QxMigration::new(1, "empty", vec![]).is_err());
    }
}
