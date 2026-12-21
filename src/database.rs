//! Qorvexa-owned database API, parameterized SQL contracts and PostgreSQL dialect.
use std::fmt;
#[derive(Debug, Clone, PartialEq)]
pub enum QxDbValue { Null, Boolean(bool), Integer(i64), Decimal(f64), Text(String), Json(String), Bytes(Vec<u8>) }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxDbError(pub String);
impl fmt::Display for QxDbError { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) } }
impl std::error::Error for QxDbError {}
#[derive(Debug, Clone, PartialEq)]
pub struct QxSqlStatement { pub sql: String, pub parameters: Vec<QxDbValue> }
impl QxSqlStatement {
    pub fn new(sql: impl Into<String>, parameters: Vec<QxDbValue>) -> Result<Self, QxDbError> {
        let sql=sql.into();
        if sql.trim().is_empty() { return Err(QxDbError("SQL statement cannot be empty".into())); }
        if sql.contains('\0') { return Err(QxDbError("SQL statement cannot contain NUL".into())); }
        Ok(Self { sql, parameters })
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct QxDbRow { pub values: Vec<QxDbValue> }
#[derive(Debug, Clone, PartialEq)]
pub struct QxDbResult { pub rows: Vec<QxDbRow>, pub rows_affected: u64 }

/// Host driver owns sockets, credentials and database wire protocol; pooling is optional.
pub trait QxDatabaseDriver: Send {
    fn execute(&mut self, statement: &QxSqlStatement) -> Result<QxDbResult, QxDbError>;
    fn begin(&mut self) -> Result<(), QxDbError>;
    fn commit(&mut self) -> Result<(), QxDbError>;
    fn rollback(&mut self) -> Result<(), QxDbError>;
}
pub struct QxDatabase<D> { driver: D }
impl<D: QxDatabaseDriver> QxDatabase<D> {
    pub fn new(driver: D) -> Self { Self { driver } }
    pub fn execute(&mut self, statement: &QxSqlStatement) -> Result<QxDbResult, QxDbError> { self.driver.execute(statement) }
    pub fn transaction<T,F>(&mut self, operation:F)->Result<T,QxDbError> where F:FnOnce(&mut Self)->Result<T,QxDbError> {
        self.driver.begin()?;
        match operation(self) {
            Ok(value)=>match self.driver.commit() {
                Ok(())=>Ok(value),
                Err(error)=>{let _=self.driver.rollback();Err(error)}
            },
            Err(error)=>match self.driver.rollback() {
                Ok(())=>Err(error),
                Err(rollback)=>Err(QxDbError(format!("{error}; rollback also failed: {rollback}"))),
            }
        }
    }
    pub fn into_driver(self)->D { self.driver }
}
pub trait QxSqlDialect {
    fn placeholder(index:usize)->Result<String,QxDbError>;
    fn quote_identifier(identifier:&str)->Result<String,QxDbError>;
}
pub struct QxPostgresDialect;
impl QxSqlDialect for QxPostgresDialect {
    fn placeholder(index:usize)->Result<String,QxDbError>{
        if index==0{return Err(QxDbError("SQL parameter indexes start at one".into()));}
        Ok(format!("${}", index))
    }
    fn quote_identifier(identifier:&str)->Result<String,QxDbError>{
        if identifier.is_empty()||identifier.len()>63||!identifier.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'){
            return Err(QxDbError("SQL identifier must be 1-63 ASCII letters, digits or underscores".into()));
        }
        Ok(format!("\"{identifier}\""))
    }
}
pub fn build_insert_postgres(table:&str,columns:&[&str],values:Vec<QxDbValue>)->Result<QxSqlStatement,QxDbError>{
    if columns.is_empty()||columns.len()!=values.len(){return Err(QxDbError("insert requires matching non-empty columns and values".into()));}
    let table=QxPostgresDialect::quote_identifier(table)?;
    let quoted=columns.iter().map(|c|QxPostgresDialect::quote_identifier(c)).collect::<Result<Vec<_>,_>>()?;
    let placeholders=(1..=values.len()).map(QxPostgresDialect::placeholder).collect::<Result<Vec<_>,_>>()?;
    QxSqlStatement::new(format!("INSERT INTO {table} ({}) VALUES ({})",quoted.join(", "),placeholders.join(", ")),values)
}

/// Translate one schema operation into validated PostgreSQL DDL.
pub fn migration_operation_sql(operation: &crate::migration::QxMigrationOperation) -> Result<Vec<String>, QxDbError> {
    use crate::migration::QxMigrationOperation as Op;
    use crate::json::JsonType;
    let q = |name: &str| QxPostgresDialect::quote_identifier(name);
    let column_sql = |column: &crate::persistence::QxColumnPlan| -> Result<String,QxDbError> {
        let name=q(&column.name)?;
        let kind=match &column.kind {
            JsonType::String=> "TEXT", JsonType::Integer=> "BIGINT", JsonType::Number=> "DOUBLE PRECISION",
            JsonType::Boolean=> "BOOLEAN", JsonType::Object|JsonType::Array=> "JSONB", JsonType::Null=> "TEXT",
        };
        if column.has_default {
            return Err(QxDbError(format!("column '{}' declares a default, but the schema plan does not yet carry a typed default value",column.name)));
        }
        let mut sql=format!("{name} {kind}");
        if !column.nullable { sql.push_str(" NOT NULL"); }
        if column.primary_key { sql.push_str(" PRIMARY KEY"); }
        Ok(sql)
    };
    match operation {
        Op::CreateModel{schema}=>{
            let table=q(&schema.model_name)?;
            if schema.columns.is_empty(){return Err(QxDbError("cannot create a model table without columns".into()));}
            let columns=schema.columns.iter().map(column_sql).collect::<Result<Vec<_>,_>>()?;
            let mut statements=vec![format!("CREATE TABLE {table} ({})",columns.join(", "))];
            for index in &schema.indexes {
                let idx=q(&index.name)?;
                let fields=index.fields.iter().map(|field|q(field)).collect::<Result<Vec<_>,_>>()?;
                if fields.is_empty(){return Err(QxDbError("index requires at least one field".into()));}
                statements.push(format!("CREATE {}INDEX {idx} ON {table} ({})",if index.unique{"UNIQUE "}else{""},fields.join(", ")));
            }
            Ok(statements)
        }
        Op::DropModel{schema}=>Ok(vec![format!("DROP TABLE {}",q(&schema.model_name)?)]),
        Op::AddColumn{model_name,column}=>Ok(vec![format!("ALTER TABLE {} ADD COLUMN {}",q(model_name)?,column_sql(column)?)]),
        Op::DropColumn{model_name,column}=>Ok(vec![format!("ALTER TABLE {} DROP COLUMN {}",q(model_name)?,q(&column.name)?)]),
        Op::CreateIndex{model_name,index}=>{
            let fields=index.fields.iter().map(|field|q(field)).collect::<Result<Vec<_>,_>>()?;
            if fields.is_empty(){return Err(QxDbError("index requires at least one field".into()));}
            Ok(vec![format!("CREATE {}INDEX {} ON {} ({})",if index.unique{"UNIQUE "}else{""},q(&index.name)?,q(model_name)?,fields.join(", "))])
        }
        Op::DropIndex{index,..}=>Ok(vec![format!("DROP INDEX {}",q(&index.name)?)]),
    }
}

impl<D: QxDatabaseDriver> QxDatabase<D> {
    pub fn ensure_migration_history(&mut self) -> Result<(),QxDbError> {
        self.execute(&QxSqlStatement::new(
            "CREATE TABLE IF NOT EXISTS \"qorvexa_migrations\" (\"version\" BIGINT PRIMARY KEY, \"name\" TEXT NOT NULL, \"applied_at\" TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP)",
            vec![],
        )?)?;
        Ok(())
    }

    pub fn migration_history(&mut self) -> Result<crate::migration::QxMigrationHistory,QxDbError> {
        self.ensure_migration_history()?;
        let result=self.execute(&QxSqlStatement::new(
            "SELECT \"version\" FROM \"qorvexa_migrations\" ORDER BY \"version\" ASC",vec![]
        )?)?;
        let mut applied_versions=Vec::with_capacity(result.rows.len());
        for (row_index,row) in result.rows.iter().enumerate() {
            match row.values.first() {
                Some(QxDbValue::Integer(version)) if *version>0=>applied_versions.push(*version as u64),
                _=>return Err(QxDbError(format!("invalid migration version returned in row {row_index}"))),
            }
        }
        let history=crate::migration::QxMigrationHistory{applied_versions};
        history.validate().map_err(|error|QxDbError(error.to_string()))?;
        Ok(history)
    }

    pub fn apply_migration(&mut self,migration:&crate::migration::QxMigration)->Result<(),QxDbError>{
        let version=i64::try_from(migration.version).map_err(|_|QxDbError("migration version exceeds PostgreSQL BIGINT".into()))?;
        self.ensure_migration_history()?;
        self.transaction(|database|{
            for operation in &migration.up {
                for sql in migration_operation_sql(operation)? {
                    database.execute(&QxSqlStatement::new(sql,vec![])?)?;
                }
            }
            database.execute(&QxSqlStatement::new(
                "INSERT INTO \"qorvexa_migrations\" (\"version\", \"name\") VALUES ($1, $2)",
                vec![QxDbValue::Integer(version),QxDbValue::Text(migration.name.clone())],
            )?)?;
            Ok(())
        })
    }

    pub fn rollback_migration(&mut self,migration:&crate::migration::QxMigration)->Result<(),QxDbError>{
        let version=i64::try_from(migration.version).map_err(|_|QxDbError("migration version exceeds PostgreSQL BIGINT".into()))?;
        self.ensure_migration_history()?;
        self.transaction(|database|{
            for operation in &migration.down {
                for sql in migration_operation_sql(operation)? {
                    database.execute(&QxSqlStatement::new(sql,vec![])?)?;
                }
            }
            let deleted=database.execute(&QxSqlStatement::new(
                "DELETE FROM \"qorvexa_migrations\" WHERE \"version\" = $1",
                vec![QxDbValue::Integer(version)],
            )?)?;
            if deleted.rows_affected != 1 {
                return Err(QxDbError("cannot roll back a migration that is not recorded as applied".into()));
            }
            Ok(())
        })
    }

    pub fn apply_migration_plan(&mut self,plan:&crate::migration::QxMigrationPlan)->Result<usize,QxDbError>{
        self.ensure_migration_history()?;
        let mut applied=0;
        for migration in &plan.migrations {
            self.apply_migration(migration)?;
            applied+=1;
        }
        Ok(applied)
    }

    pub fn rollback_migration_plan(&mut self,migrations:&[crate::migration::QxMigration])->Result<usize,QxDbError>{
        let mut rolled_back=0;
        for migration in migrations {
            self.rollback_migration(migration)?;
            rolled_back+=1;
        }
        Ok(rolled_back)
    }
}



/// Cooperative cancellation signal shared with asynchronous database drivers.
/// Drivers must observe this token while waiting for I/O and cancel the active
/// database operation when cancellation is requested.
#[derive(Clone, Default)]
pub struct QxCancellationToken {
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl QxCancellationToken {
    pub fn new() -> Self { Self::default() }
    pub fn cancel(&self) {
        self.cancelled.store(true, std::sync::atomic::Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(std::sync::atomic::Ordering::Acquire)
    }
    pub fn check(&self) -> Result<(), QxDbError> {
        if self.is_cancelled() { Err(QxDbError("database operation was cancelled".into())) } else { Ok(()) }
    }
}

/// Fully asynchronous driver boundary. Implementations must not block the
/// executor; they own protocol I/O, connection pooling and in-flight query
/// cancellation. The synchronous PostgreSQL driver below does not implement it.
pub trait QxAsyncDatabaseDriver: Send {
    fn execute_async<'a>(
        &'a mut self,
        statement: &'a QxSqlStatement,
        cancellation: &'a QxCancellationToken,
    ) -> crate::network::QxFuture<'a, Result<QxDbResult, QxDbError>>;
    fn begin_async<'a>(&'a mut self, cancellation: &'a QxCancellationToken)
        -> crate::network::QxFuture<'a, Result<(), QxDbError>>;
    fn commit_async<'a>(&'a mut self, cancellation: &'a QxCancellationToken)
        -> crate::network::QxFuture<'a, Result<(), QxDbError>>;
    fn rollback_async<'a>(&'a mut self, cancellation: &'a QxCancellationToken)
        -> crate::network::QxFuture<'a, Result<(), QxDbError>>;
}

/// Async database facade with cancellation checks before and after each
/// driver operation. Transactions are explicit so callers can guarantee
/// rollback in their own async control flow, including cancellation paths.
pub struct QxAsyncDatabase<D> {
    driver: D,
    cancellation: QxCancellationToken,
}
impl<D: QxAsyncDatabaseDriver> QxAsyncDatabase<D> {
    pub fn new(driver: D) -> Self {
        Self { driver, cancellation: QxCancellationToken::new() }
    }
    pub fn with_cancellation(driver: D, cancellation: QxCancellationToken) -> Self {
        Self { driver, cancellation }
    }
    pub fn cancellation_token(&self) -> QxCancellationToken { self.cancellation.clone() }
    pub async fn execute(&mut self, statement: &QxSqlStatement) -> Result<QxDbResult, QxDbError> {
        self.cancellation.check()?;
        let result = self.driver.execute_async(statement, &self.cancellation).await?;
        self.cancellation.check()?;
        Ok(result)
    }
    pub async fn begin(&mut self) -> Result<(), QxDbError> {
        self.cancellation.check()?;
        self.driver.begin_async(&self.cancellation).await?;
        self.cancellation.check()
    }
    pub async fn commit(&mut self) -> Result<(), QxDbError> {
        self.cancellation.check()?;
        self.driver.commit_async(&self.cancellation).await?;
        self.cancellation.check()
    }
    /// Rollback is deliberately allowed after cancellation so cleanup can run.
    pub async fn rollback(&mut self) -> Result<(), QxDbError> {
        self.driver.rollback_async(&self.cancellation).await
    }
    /// Run an async transaction. Any operation error (including cancellation)
    /// triggers rollback; commit errors also attempt rollback before returning.
    pub async fn transaction_async<T, F>(&mut self, operation: F) -> Result<T, QxDbError>
    where
        F: for<'a> FnOnce(&'a mut Self) -> crate::network::QxFuture<'a, Result<T, QxDbError>>,
    {
        self.begin().await?;
        match operation(self).await {
            Ok(value) => match self.commit().await {
                Ok(()) => Ok(value),
                Err(error) => {
                    let rollback = self.rollback().await;
                    match rollback {
                        Ok(()) => Err(error),
                        Err(cleanup) => Err(QxDbError(format!("{error}; rollback also failed: {cleanup}"))),
                    }
                }
            },
            Err(error) => match self.rollback().await {
                Ok(()) => Err(error),
                Err(cleanup) => Err(QxDbError(format!("{error}; rollback also failed: {cleanup}"))),
            },
        }
    }
    pub fn into_driver(self) -> D { self.driver }
}

/// A real asynchronous PostgreSQL driver. The host supplies its Tokio runtime;
/// Qorvexa never creates or blocks an executor internally.
pub struct QxAsyncPostgresDriver {
    client: tokio_postgres::Client,
    tls: native_tls::TlsConnector,
    transaction_active: bool,
}
impl QxAsyncPostgresDriver {
    /// Connect with certificate-validated TLS and attach the protocol task to
    /// the caller's already-running Tokio runtime.
    pub async fn connect(
        connection_string: &str,
        runtime: &tokio::runtime::Handle,
    ) -> Result<Self, QxDbError> {
        let mut config = connection_string.parse::<tokio_postgres::Config>()
            .map_err(|error| QxDbError(format!("invalid PostgreSQL connection string: {error}")))?;
        config.ssl_mode(tokio_postgres::config::SslMode::Require);
        config.connect_timeout(std::time::Duration::from_secs(10));
        config.application_name("Qorvexa");
        let native = native_tls::TlsConnector::builder().build()
            .map_err(|error| QxDbError(format!("cannot initialize PostgreSQL TLS: {error}")))?;
        let tls = native;
        let connector = postgres_native_tls::MakeTlsConnector::new(tls.clone());
        let (client, connection) = config.connect(connector).await
            .map_err(|error| QxDbError(format!("asynchronous PostgreSQL connection failed: {error}")))?;
        runtime.spawn(async move {
            if let Err(error) = connection.await {
                eprintln!("Qorvexa PostgreSQL connection task ended: {error}");
            }
        });
        Ok(Self { client, tls, transaction_active: false })
    }

    fn bound_parameters(
        statement: &QxSqlStatement,
    ) -> Result<Vec<Box<dyn tokio_postgres::types::ToSql + Sync + Send>>, QxDbError> {
        use tokio_postgres::types::ToSql;
        statement.parameters.iter().map(|value| -> Result<Box<dyn ToSql + Sync + Send>, QxDbError> {
            Ok(match value {
                QxDbValue::Null => Box::new(None::<String>),
                QxDbValue::Boolean(value) => Box::new(*value),
                QxDbValue::Integer(value) => Box::new(*value),
                QxDbValue::Decimal(value) => {
                    if !value.is_finite() { return Err(QxDbError("non-finite decimal database parameter is not supported".into())); }
                    Box::new(*value)
                }
                QxDbValue::Text(value) => Box::new(value.clone()),
                QxDbValue::Json(value) => Box::new(serde_json::from_str::<serde_json::Value>(value)
                    .map_err(|error| QxDbError(format!("invalid JSON database parameter: {error}")))?),
                QxDbValue::Bytes(value) => Box::new(value.clone()),
            })
        }).collect()
    }

    fn decode_row(row: &tokio_postgres::Row) -> Result<QxDbRow, QxDbError> {
        use tokio_postgres::types::Type;
        let mut values = Vec::with_capacity(row.len());
        for (index, column) in row.columns().iter().enumerate() {
            let value = match *column.type_() {
                Type::BOOL => row.try_get::<usize, Option<bool>>(index).map_err(db_decode_error)?
                    .map(QxDbValue::Boolean).unwrap_or(QxDbValue::Null),
                Type::INT2 => row.try_get::<usize, Option<i16>>(index).map_err(db_decode_error)?
                    .map(|v| QxDbValue::Integer(v as i64)).unwrap_or(QxDbValue::Null),
                Type::INT4 => row.try_get::<usize, Option<i32>>(index).map_err(db_decode_error)?
                    .map(|v| QxDbValue::Integer(v as i64)).unwrap_or(QxDbValue::Null),
                Type::INT8 => row.try_get::<usize, Option<i64>>(index).map_err(db_decode_error)?
                    .map(QxDbValue::Integer).unwrap_or(QxDbValue::Null),
                Type::FLOAT4 => row.try_get::<usize, Option<f32>>(index).map_err(db_decode_error)?
                    .map(|v| QxDbValue::Decimal(v as f64)).unwrap_or(QxDbValue::Null),
                Type::FLOAT8 => row.try_get::<usize, Option<f64>>(index).map_err(db_decode_error)?
                    .map(QxDbValue::Decimal).unwrap_or(QxDbValue::Null),
                Type::TEXT | Type::VARCHAR | Type::BPCHAR | Type::NAME =>
                    row.try_get::<usize, Option<String>>(index).map_err(db_decode_error)?
                    .map(QxDbValue::Text).unwrap_or(QxDbValue::Null),
                Type::BYTEA => row.try_get::<usize, Option<Vec<u8>>>(index).map_err(db_decode_error)?
                    .map(QxDbValue::Bytes).unwrap_or(QxDbValue::Null),
                Type::JSON | Type::JSONB =>
                    row.try_get::<usize, Option<serde_json::Value>>(index).map_err(db_decode_error)?
                    .map(|json| QxDbValue::Json(serde_json::to_string(&json).unwrap_or_else(|_| "null".into())))
                    .unwrap_or(QxDbValue::Null),
                _ => return Err(QxDbError(format!(
                    "unsupported PostgreSQL result type '{}' for column '{}'",
                    column.type_(), column.name()
                ))),
            };
            values.push(value);
        }
        Ok(QxDbRow { values })
    }

    fn statement_returns_rows(sql: &str) -> bool {
        let keyword = sql.trim_start().split_whitespace().next().unwrap_or("").to_ascii_uppercase();
        if matches!(keyword.as_str(), "SELECT" | "SHOW" | "VALUES" | "TABLE" | "EXPLAIN" | "WITH") {
            return true;
        }
        matches!(keyword.as_str(), "INSERT" | "UPDATE" | "DELETE" | "MERGE")
            && sql.to_ascii_uppercase().contains(" RETURNING ")
    }

    async fn cancellable<T, F>(
        future: F,
        cancellation: &QxCancellationToken,
        cancel_token: tokio_postgres::CancelToken,
        tls: native_tls::TlsConnector,
    ) -> Result<T, QxDbError>
    where
        F: std::future::Future<Output = Result<T, tokio_postgres::Error>>,
    {
        tokio::pin!(future);
        loop {
            if cancellation.is_cancelled() {
                let cancel_result = cancel_token.cancel_query(
                    postgres_native_tls::MakeTlsConnector::new(tls.clone())
                ).await;
                let operation_result = future.await;
                return match operation_result {
                    Err(error) => Err(QxDbError(format!("asynchronous PostgreSQL operation cancelled: {error}"))),
                    Ok(_) => Err(QxDbError(match cancel_result {
                        Ok(()) => "database operation was cancelled".into(),
                        Err(error) => format!("database operation was cancelled; PostgreSQL cancel request failed: {error}"),
                    })),
                };
            }
            tokio::select! {
                result = &mut future => {
                    let value = result.map_err(|error| QxDbError(format!("asynchronous PostgreSQL operation failed: {error}")))?;
                    cancellation.check()?;
                    return Ok(value);
                }
                _ = tokio::time::sleep(std::time::Duration::from_millis(10)) => {}
            }
        }
    }
}

impl QxAsyncDatabaseDriver for QxAsyncPostgresDriver {
    fn execute_async<'a>(
        &'a mut self,
        statement: &'a QxSqlStatement,
        cancellation: &'a QxCancellationToken,
    ) -> crate::network::QxFuture<'a, Result<QxDbResult, QxDbError>> {
        Box::pin(async move {
            cancellation.check()?;
            let owned = Self::bound_parameters(statement)?;
            let parameters: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> =
                owned.iter().map(|value| &**value as &(dyn tokio_postgres::types::ToSql + Sync)).collect();
            let cancel_token = self.client.cancel_token();
            let tls = self.tls.clone();
            if Self::statement_returns_rows(&statement.sql) {
                let rows = Self::cancellable(
                    self.client.query(&statement.sql, &parameters),
                    cancellation, cancel_token, tls
                ).await?;
                let rows = rows.iter().map(Self::decode_row).collect::<Result<Vec<_>, _>>()?;
                let keyword = statement.sql.trim_start().split_whitespace().next().unwrap_or("").to_ascii_uppercase();
                let rows_affected = if matches!(keyword.as_str(), "INSERT" | "UPDATE" | "DELETE" | "MERGE") {
                    rows.len() as u64
                } else { 0 };
                Ok(QxDbResult { rows, rows_affected })
            } else {
                let affected = Self::cancellable(
                    self.client.execute(&statement.sql, &parameters),
                    cancellation, cancel_token, tls
                ).await?;
                Ok(QxDbResult { rows: vec![], rows_affected: affected })
            }
        })
    }

    fn begin_async<'a>(
        &'a mut self,
        cancellation: &'a QxCancellationToken,
    ) -> crate::network::QxFuture<'a, Result<(), QxDbError>> {
        Box::pin(async move {
            cancellation.check()?;
            if self.transaction_active { return Err(QxDbError("nested database transactions are not supported".into())); }
            let cancel_token = self.client.cancel_token();
            Self::cancellable(
                self.client.batch_execute("BEGIN"), cancellation, cancel_token, self.tls.clone()
            ).await?;
            self.transaction_active = true;
            Ok(())
        })
    }

    fn commit_async<'a>(
        &'a mut self,
        cancellation: &'a QxCancellationToken,
    ) -> crate::network::QxFuture<'a, Result<(), QxDbError>> {
        Box::pin(async move {
            cancellation.check()?;
            if !self.transaction_active { return Err(QxDbError("no active database transaction to commit".into())); }
            let cancel_token = self.client.cancel_token();
            Self::cancellable(
                self.client.batch_execute("COMMIT"), cancellation, cancel_token, self.tls.clone()
            ).await?;
            self.transaction_active = false;
            Ok(())
        })
    }

    /// Rollback deliberately ignores the cancelled token so transaction cleanup
    /// can still reach PostgreSQL after an interrupted query.
    fn rollback_async<'a>(
        &'a mut self,
        _cancellation: &'a QxCancellationToken,
    ) -> crate::network::QxFuture<'a, Result<(), QxDbError>> {
        Box::pin(async move {
            if !self.transaction_active { return Err(QxDbError("no active database transaction to roll back".into())); }
            self.client.batch_execute("ROLLBACK").await
                .map_err(|error| QxDbError(format!("asynchronous PostgreSQL ROLLBACK failed: {error}")))?;
            self.transaction_active = false;
            Ok(())
        })
    }
}

/// Bounded asynchronous PostgreSQL pool. Each lease exclusively owns one
/// connection; the semaphore bounds both checked-out and opening connections.
struct QxAsyncPostgresPoolInner {
    idle: std::sync::Mutex<Vec<QxAsyncPostgresDriver>>,
    permits: std::sync::Arc<tokio::sync::Semaphore>,
    connection_string: String,
    runtime: tokio::runtime::Handle,
    max_size: usize,
    acquire_timeout: std::time::Duration,
    closed: std::sync::atomic::AtomicBool,
}

/// Cloneable handle to a bounded, lazy asynchronous PostgreSQL pool.
#[derive(Clone)]
pub struct QxAsyncPostgresPool {
    inner: std::sync::Arc<QxAsyncPostgresPoolInner>,
}

/// Exclusive asynchronous connection lease. Dropping a lease with an active
/// transaction discards the connection rather than returning it to the pool.
pub struct QxAsyncPostgresLease {
    driver: Option<QxAsyncPostgresDriver>,
    inner: std::sync::Arc<QxAsyncPostgresPoolInner>,
    _permit: Option<tokio::sync::OwnedSemaphorePermit>,
}

impl QxAsyncPostgresDriver {
    async fn health_check(&self) -> Result<(), QxDbError> {
        if self.client.is_closed() {
            return Err(QxDbError("asynchronous PostgreSQL connection is closed".into()));
        }
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            self.client.simple_query("SELECT 1"),
        ).await
            .map_err(|_| QxDbError("asynchronous PostgreSQL health check timed out".into()))?
            .map_err(|error| QxDbError(format!("asynchronous PostgreSQL health check failed: {error}")))?;
        Ok(())
    }
}

impl QxAsyncPostgresPool {
    pub fn new(
        connection_string: impl Into<String>,
        runtime: tokio::runtime::Handle,
        max_size: usize,
    ) -> Result<Self, QxDbError> {
        if max_size == 0 || max_size > 128 {
            return Err(QxDbError("asynchronous PostgreSQL pool size must be between 1 and 128".into()));
        }
        let connection_string = connection_string.into();
        if connection_string.trim().is_empty() {
            return Err(QxDbError("PostgreSQL connection string cannot be empty".into()));
        }
        Ok(Self {
            inner: std::sync::Arc::new(QxAsyncPostgresPoolInner {
                idle: std::sync::Mutex::new(Vec::new()),
                permits: std::sync::Arc::new(tokio::sync::Semaphore::new(max_size)),
                connection_string,
                runtime,
                max_size,
                acquire_timeout: std::time::Duration::from_secs(15),
                closed: std::sync::atomic::AtomicBool::new(false),
            }),
        })
    }

    /// Wait at most 15 seconds for a lease. Connections are opened lazily;
    /// idle connections are health-checked before they are reused.
    pub async fn acquire(&self) -> Result<QxAsyncPostgresLease, QxDbError> {
        if self.inner.closed.load(std::sync::atomic::Ordering::Acquire) {
            return Err(QxDbError("asynchronous PostgreSQL pool is closed".into()));
        }
        let permit = tokio::time::timeout(
            self.inner.acquire_timeout,
            self.inner.permits.clone().acquire_owned(),
        ).await
            .map_err(|_| QxDbError("timed out waiting for an asynchronous PostgreSQL pool lease".into()))?
            .map_err(|_| QxDbError("asynchronous PostgreSQL pool is closed".into()))?;

        if self.inner.closed.load(std::sync::atomic::Ordering::Acquire) {
            drop(permit);
            return Err(QxDbError("asynchronous PostgreSQL pool is closed".into()));
        }

        let idle = {
            let mut connections = self.inner.idle.lock()
                .map_err(|_| QxDbError("asynchronous PostgreSQL pool state is poisoned".into()))?;
            connections.pop()
        };

        let driver = match idle {
            Some(driver) => {
                if driver.health_check().await.is_ok() {
                    driver
                } else {
                    drop(driver);
                    QxAsyncPostgresDriver::connect(
                        &self.inner.connection_string,
                        &self.inner.runtime,
                    ).await?
                }
            }
            None => QxAsyncPostgresDriver::connect(
                &self.inner.connection_string,
                &self.inner.runtime,
            ).await?,
        };

        if self.inner.closed.load(std::sync::atomic::Ordering::Acquire) {
            drop(driver);
            drop(permit);
            return Err(QxDbError("asynchronous PostgreSQL pool was closed during acquisition".into()));
        }

        Ok(QxAsyncPostgresLease {
            driver: Some(driver),
            inner: self.inner.clone(),
            _permit: Some(permit),
        })
    }

    pub fn max_size(&self) -> usize { self.inner.max_size }

    pub fn idle_count(&self) -> Result<usize, QxDbError> {
        self.inner.idle.lock()
            .map(|connections| connections.len())
            .map_err(|_| QxDbError("asynchronous PostgreSQL pool state is poisoned".into()))
    }

    /// Stop new acquisitions and discard currently idle connections. Active
    /// leases are discarded when returned or dropped.
    pub fn close(&self) {
        self.inner.closed.store(true, std::sync::atomic::Ordering::Release);
        self.inner.permits.close();
        if let Ok(mut idle) = self.inner.idle.lock() {
            idle.clear();
        }
    }

    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl QxAsyncPostgresLease {
    fn driver_mut(&mut self) -> Result<&mut QxAsyncPostgresDriver, QxDbError> {
        self.driver.as_mut()
            .ok_or_else(|| QxDbError("asynchronous PostgreSQL lease has already been released".into()))
    }

    /// Explicitly return a healthy connection. If a transaction is still
    /// active, this method rolls it back first; failed cleanup discards it.
    pub async fn release(mut self) -> Result<(), QxDbError> {
        if self.driver.as_ref().is_some_and(|driver| driver.transaction_active) {
            let cancellation = QxCancellationToken::new();
            self.driver_mut()?.rollback_async(&cancellation).await?;
        }
        let driver = self.driver.take()
            .ok_or_else(|| QxDbError("asynchronous PostgreSQL lease has already been released".into()))?;
        if driver.client.is_closed() {
            return Err(QxDbError("cannot return a closed PostgreSQL connection to the pool".into()));
        }
        if self.inner.closed.load(std::sync::atomic::Ordering::Acquire) {
            return Err(QxDbError("pool is closed; connection was discarded".into()));
        }
        let mut idle = self.inner.idle.lock()
            .map_err(|_| QxDbError("asynchronous PostgreSQL pool state is poisoned".into()))?;
        idle.push(driver);
        Ok(())
    }
}

impl Drop for QxAsyncPostgresLease {
    fn drop(&mut self) {
        let Some(driver) = self.driver.take() else { return; };
        if driver.transaction_active || driver.client.is_closed()
            || self.inner.closed.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        if let Ok(mut idle) = self.inner.idle.lock() {
            idle.push(driver);
        }
    }
}

impl QxAsyncDatabaseDriver for QxAsyncPostgresLease {
    fn execute_async<'a>(
        &'a mut self,
        statement: &'a QxSqlStatement,
        cancellation: &'a QxCancellationToken,
    ) -> crate::network::QxFuture<'a, Result<QxDbResult, QxDbError>> {
        Box::pin(async move { self.driver_mut()?.execute_async(statement, cancellation).await })
    }

    fn begin_async<'a>(
        &'a mut self,
        cancellation: &'a QxCancellationToken,
    ) -> crate::network::QxFuture<'a, Result<(), QxDbError>> {
        Box::pin(async move { self.driver_mut()?.begin_async(cancellation).await })
    }

    fn commit_async<'a>(
        &'a mut self,
        cancellation: &'a QxCancellationToken,
    ) -> crate::network::QxFuture<'a, Result<(), QxDbError>> {
        Box::pin(async move { self.driver_mut()?.commit_async(cancellation).await })
    }

    fn rollback_async<'a>(
        &'a mut self,
        cancellation: &'a QxCancellationToken,
    ) -> crate::network::QxFuture<'a, Result<(), QxDbError>> {
        Box::pin(async move { self.driver_mut()?.rollback_async(cancellation).await })
    }
}

/// Concrete synchronous PostgreSQL driver with TLS required by default.
pub struct QxPostgresDriver {
    client: Option<postgres::Client>,
    transaction_active: bool,
    pool: Option<std::sync::Arc<QxPostgresPoolInner>>,
}
struct QxPostgresPoolState {
    idle: Vec<postgres::Client>,
    total: usize,
}
struct QxPostgresPoolInner {
    state: std::sync::Mutex<QxPostgresPoolState>,
    available: std::sync::Condvar,
    connection_string: String,
    max_size: usize,
    acquire_timeout: std::time::Duration,
}
/// Bounded, lazy PostgreSQL connection pool. Each acquired driver exclusively
/// leases one connection until it is dropped.
#[derive(Clone)]
pub struct QxPostgresPool {
    inner: std::sync::Arc<QxPostgresPoolInner>,
}
impl QxPostgresPool {
    pub fn new(connection_string: impl Into<String>, max_size: usize) -> Result<Self,QxDbError> {
        if max_size == 0 || max_size > 128 {
            return Err(QxDbError("PostgreSQL pool size must be between 1 and 128".into()));
        }
        Ok(Self{inner:std::sync::Arc::new(QxPostgresPoolInner{
            state:std::sync::Mutex::new(QxPostgresPoolState{idle:Vec::new(),total:0}),
            available:std::sync::Condvar::new(),
            connection_string:connection_string.into(),
            max_size,
            acquire_timeout:std::time::Duration::from_secs(15),
        })})
    }
    pub fn max_size(&self)->usize { self.inner.max_size }
    pub fn acquire(&self)->Result<QxPostgresDriver,QxDbError> {
        let deadline=std::time::Instant::now()+self.inner.acquire_timeout;
        loop {
            let mut state=self.inner.state.lock().map_err(|_|QxDbError("PostgreSQL pool state is poisoned".into()))?;
            if let Some(mut client)=state.idle.pop() {
                drop(state);
                if client.simple_query("SELECT 1").is_ok() {
                    return Ok(QxPostgresDriver{client:Some(client),transaction_active:false,pool:Some(self.inner.clone())});
                }
                if let Ok(mut state)=self.inner.state.lock() {
                    state.total=state.total.saturating_sub(1);
                }
                self.inner.available.notify_one();
                continue;
            }
            if state.total < self.inner.max_size {
                state.total+=1;
                drop(state);
                match QxPostgresDriver::open_client(&self.inner.connection_string) {
                    Ok(client)=>return Ok(QxPostgresDriver{client:Some(client),transaction_active:false,pool:Some(self.inner.clone())}),
                    Err(error)=>{
                        if let Ok(mut state)=self.inner.state.lock(){state.total=state.total.saturating_sub(1);}
                        self.inner.available.notify_one();
                        return Err(error);
                    }
                }
            }
            let now=std::time::Instant::now();
            if now>=deadline { return Err(QxDbError("timed out waiting for a PostgreSQL pool connection".into())); }
            let wait=deadline.saturating_duration_since(now);
            let (next,result)=self.inner.available.wait_timeout(state,wait)
                .map_err(|_|QxDbError("PostgreSQL pool wait failed because its state is poisoned".into()))?;
            state=next;
            if result.timed_out() && state.idle.is_empty() {
                return Err(QxDbError("timed out waiting for a PostgreSQL pool connection".into()));
            }
        }
    }
    pub fn idle_count(&self)->Result<usize,QxDbError>{
        self.inner.state.lock().map(|state|state.idle.len()).map_err(|_|QxDbError("PostgreSQL pool state is poisoned".into()))
    }
    pub fn total_count(&self)->Result<usize,QxDbError>{
        self.inner.state.lock().map(|state|state.total).map_err(|_|QxDbError("PostgreSQL pool state is poisoned".into()))
    }
}
impl Drop for QxPostgresDriver {
    fn drop(&mut self) {
        let Some(pool)=self.pool.take() else { return; };
        if self.transaction_active {
            if let Some(client)=self.client.as_mut() {
                if client.batch_execute("ROLLBACK").is_err() { self.client.take(); }
            }
            self.transaction_active=false;
        }
        if let Some(client)=self.client.take() {
            if let Ok(mut state)=pool.state.lock() {
                state.idle.push(client);
                pool.available.notify_one();
            }
        } else if let Ok(mut state)=pool.state.lock() {
            state.total=state.total.saturating_sub(1);
            pool.available.notify_one();
        }
    }
}
impl QxPostgresDriver {
    fn open_client(connection_string: &str) -> Result<postgres::Client,QxDbError> {
        let mut config=connection_string.parse::<postgres::Config>()
            .map_err(|error|QxDbError(format!("invalid PostgreSQL connection string: {error}")))?;
        config.ssl_mode(postgres::config::SslMode::Require);
        config.connect_timeout(std::time::Duration::from_secs(10));
        config.application_name("Qorvexa");
        let tls=native_tls::TlsConnector::builder().build()
            .map_err(|error|QxDbError(format!("cannot initialize PostgreSQL TLS: {error}")))?;
        let connector=postgres_native_tls::MakeTlsConnector::new(tls);
        config.connect(connector).map_err(|error|QxDbError(format!("PostgreSQL connection failed: {error}")))
    }
    pub fn connect(connection_string: &str) -> Result<Self,QxDbError> {
        let client=Self::open_client(connection_string)?;
        Ok(Self{client:Some(client),transaction_active:false,pool:None})
    }
    fn bound_parameters(statement:&QxSqlStatement)->Result<Vec<Box<dyn postgres::types::ToSql+Sync>>,QxDbError> {
        use postgres::types::ToSql;
        statement.parameters.iter().map(|value| -> Result<Box<dyn ToSql+Sync>,QxDbError> {
            Ok(match value {
                QxDbValue::Null=>Box::new(None::<String>),
                QxDbValue::Boolean(value)=>Box::new(*value),
                QxDbValue::Integer(value)=>Box::new(*value),
                QxDbValue::Decimal(value)=>Box::new(*value),
                QxDbValue::Text(value)=>Box::new(value.clone()),
                QxDbValue::Json(value)=>Box::new(serde_json::from_str::<serde_json::Value>(value)
                    .map_err(|error|QxDbError(format!("invalid JSON database parameter: {error}")))?),
                QxDbValue::Bytes(value)=>Box::new(value.clone()),
            })
        }).collect()
    }
    fn decode_row(row:&postgres::Row)->Result<QxDbRow,QxDbError> {
        use postgres::types::Type;
        let mut values=Vec::with_capacity(row.len());
        for (index,column) in row.columns().iter().enumerate() {
            let value=match *column.type_() {
                Type::BOOL=>QxDbValue::Boolean(row.try_get::<usize,bool>(index).map_err(db_decode_error)?),
                Type::INT2=>QxDbValue::Integer(row.try_get::<usize,i16>(index).map_err(db_decode_error)? as i64),
                Type::INT4=>QxDbValue::Integer(row.try_get::<usize,i32>(index).map_err(db_decode_error)? as i64),
                Type::INT8=>QxDbValue::Integer(row.try_get::<usize,i64>(index).map_err(db_decode_error)?),
                Type::FLOAT4=>QxDbValue::Decimal(row.try_get::<usize,f32>(index).map_err(db_decode_error)? as f64),
                Type::FLOAT8=>QxDbValue::Decimal(row.try_get::<usize,f64>(index).map_err(db_decode_error)?),
                Type::TEXT|Type::VARCHAR|Type::BPCHAR|Type::NAME=>QxDbValue::Text(row.try_get::<usize,String>(index).map_err(db_decode_error)?),
                Type::BYTEA=>QxDbValue::Bytes(row.try_get::<usize,Vec<u8>>(index).map_err(db_decode_error)?),
                Type::JSON|Type::JSONB=>{
                    let json:serde_json::Value=row.try_get(index).map_err(db_decode_error)?;
                    QxDbValue::Json(serde_json::to_string(&json).map_err(db_decode_error)?)
                }
                _=>return Err(QxDbError(format!("unsupported PostgreSQL result type '{}' for column '{}'",column.type_(),column.name()))),
            };
            values.push(value);
        }
        Ok(QxDbRow{values})
    }
    fn statement_returns_rows(sql:&str)->bool {
        let keyword=sql.trim_start().split_whitespace().next().unwrap_or("").to_ascii_uppercase();
        if matches!(keyword.as_str(),"SELECT"|"SHOW"|"VALUES"|"TABLE"|"EXPLAIN"|"WITH") { return true; }
        matches!(keyword.as_str(),"INSERT"|"UPDATE"|"DELETE"|"MERGE") && sql.to_ascii_uppercase().contains(" RETURNING ")
    }
}
fn db_decode_error(error:impl std::fmt::Display)->QxDbError {
    QxDbError(format!("PostgreSQL value decoding failed: {error}"))
}
impl QxDatabaseDriver for QxPostgresDriver {
    fn execute(&mut self,statement:&QxSqlStatement)->Result<QxDbResult,QxDbError>{
        let owned=Self::bound_parameters(statement)?;
        let parameters:Vec<&(dyn postgres::types::ToSql+Sync)>=owned.iter().map(|value|value.as_ref()).collect();
        if Self::statement_returns_rows(&statement.sql) {
            let rows=self.client.as_mut().ok_or_else(||QxDbError("PostgreSQL connection is unavailable".into()))?.query(&statement.sql,&parameters)
                .map_err(|error|QxDbError(format!("PostgreSQL query failed: {error}")))?;
            let rows=rows.iter().map(Self::decode_row).collect::<Result<Vec<_>,_>>()?;
            let keyword=statement.sql.trim_start().split_whitespace().next().unwrap_or("").to_ascii_uppercase();
            let rows_affected=if matches!(keyword.as_str(),"INSERT"|"UPDATE"|"DELETE"|"MERGE"){rows.len() as u64}else{0};
            Ok(QxDbResult{rows,rows_affected})
        } else {
            let rows_affected=self.client.as_mut().ok_or_else(||QxDbError("PostgreSQL connection is unavailable".into()))?.execute(&statement.sql,&parameters)
                .map_err(|error|QxDbError(format!("PostgreSQL command failed: {error}")))?;
            Ok(QxDbResult{rows:vec![],rows_affected})
        }
    }
    fn begin(&mut self)->Result<(),QxDbError>{
        if self.transaction_active{return Err(QxDbError("nested database transactions are not supported".into()));}
        self.client.as_mut().ok_or_else(||QxDbError("PostgreSQL connection is unavailable".into()))?.batch_execute("BEGIN").map_err(|error|QxDbError(format!("PostgreSQL BEGIN failed: {error}")))?;
        self.transaction_active=true;Ok(())
    }
    fn commit(&mut self)->Result<(),QxDbError>{
        if !self.transaction_active{return Err(QxDbError("no active database transaction to commit".into()));}
        self.client.as_mut().ok_or_else(||QxDbError("PostgreSQL connection is unavailable".into()))?.batch_execute("COMMIT").map_err(|error|QxDbError(format!("PostgreSQL COMMIT failed: {error}")))?;
        self.transaction_active=false;Ok(())
    }
    fn rollback(&mut self)->Result<(),QxDbError>{
        if !self.transaction_active{return Err(QxDbError("no active database transaction to roll back".into()));}
        self.client.as_mut().ok_or_else(||QxDbError("PostgreSQL connection is unavailable".into()))?.batch_execute("ROLLBACK").map_err(|error|QxDbError(format!("PostgreSQL ROLLBACK failed: {error}")))?;
        self.transaction_active=false;Ok(())
    }
}
#[cfg(test)]
mod migration_execution_tests {
    use super::*;
    use crate::migration::{QxMigration,QxMigrationOperation};
    use crate::persistence::{QxColumnPlan,QxIndexDefinition,QxSchemaPlan};
    use crate::json::JsonType;
    #[derive(Default)] struct RecordingDriver { statements:Vec<QxSqlStatement>, events:Vec<&'static str>, fail:bool }
    impl QxDatabaseDriver for RecordingDriver {
        fn execute(&mut self,s:&QxSqlStatement)->Result<QxDbResult,QxDbError>{
            self.statements.push(s.clone());
            if self.fail && !s.sql.contains("CREATE TABLE IF NOT EXISTS"){return Err(QxDbError("driver rejected statement".into()));}
            Ok(QxDbResult{rows:vec![],rows_affected:1})
        }
        fn begin(&mut self)->Result<(),QxDbError>{self.events.push("begin");Ok(())}
        fn commit(&mut self)->Result<(),QxDbError>{self.events.push("commit");Ok(())}
        fn rollback(&mut self)->Result<(),QxDbError>{self.events.push("rollback");Ok(())}
    }
    fn migration()->QxMigration{
        QxMigration::new(7,"create_accounts",vec![QxMigrationOperation::CreateModel{schema:QxSchemaPlan{
            model_name:"Account".into(),
            columns:vec![QxColumnPlan{name:"id".into(),kind:JsonType::Integer,nullable:false,has_default:false,primary_key:true},
                         QxColumnPlan{name:"email".into(),kind:JsonType::String,nullable:false,has_default:false,primary_key:false}],
            indexes:vec![QxIndexDefinition::new("account_email_idx",vec!["email".into()],true)],
        }}]).unwrap()
    }
    #[test] fn schema_operation_compiles_to_safe_postgres_ddl(){
        let sql=migration_operation_sql(&migration().up[0]).unwrap();
        assert_eq!(sql.len(),2);
        assert!(sql[0].contains("\"id\" BIGINT NOT NULL PRIMARY KEY"));
        assert!(sql[1].contains("CREATE UNIQUE INDEX"));
    }
    #[test] fn migration_executes_ddl_and_persists_history_in_one_transaction(){
        let mut db=QxDatabase::new(RecordingDriver::default());
        db.apply_migration(&migration()).unwrap();
        let driver=db.into_driver();
        assert_eq!(driver.events,vec!["begin","commit"]);
        assert_eq!(driver.statements.len(),4);
        assert!(driver.statements[0].sql.contains("CREATE TABLE IF NOT EXISTS"));
        assert!(driver.statements[3].sql.contains("INSERT INTO \"qorvexa_migrations\""));
        assert_eq!(driver.statements[3].parameters,vec![QxDbValue::Integer(7),QxDbValue::Text("create_accounts".into())]);
    }
    #[test] fn failed_migration_rolls_back_without_history_insert(){
        let mut driver=RecordingDriver::default();driver.fail=true;
        let mut db=QxDatabase::new(driver);
        assert!(db.apply_migration(&migration()).is_err());
        let driver=db.into_driver();
        assert_eq!(driver.events,vec!["begin","rollback"]);
        assert!(!driver.statements.iter().any(|s|s.sql.contains("INSERT INTO")));
    }
    #[test] fn identifiers_in_schema_are_validated_before_ddl(){
        let operation=QxMigrationOperation::DropModel{schema:QxSchemaPlan{model_name:"accounts; DROP".into(),columns:vec![],indexes:vec![]}};
        assert!(migration_operation_sql(&operation).is_err());
    }
}

#[cfg(test)]
mod postgres_driver_contract_tests {
    use super::*;
    #[test]
    fn postgres_pool_rejects_invalid_bounds_without_connecting() {
        assert!(QxPostgresPool::new("postgresql://localhost/qorvexa",0).is_err());
        assert!(QxPostgresPool::new("postgresql://localhost/qorvexa",129).is_err());
        let pool=QxPostgresPool::new("postgresql://localhost/qorvexa",4).unwrap();
        assert_eq!(pool.max_size(),4);
        assert_eq!(pool.idle_count().unwrap(),0);
        assert_eq!(pool.total_count().unwrap(),0);
    }
    #[test]
    fn postgres_driver_classifies_row_queries() {
        assert!(QxPostgresDriver::statement_returns_rows(" SELECT 1"));
        assert!(QxPostgresDriver::statement_returns_rows("SHOW server_version"));
        assert!(QxPostgresDriver::statement_returns_rows("WITH data AS (SELECT 1) SELECT * FROM data"));
        assert!(QxPostgresDriver::statement_returns_rows("INSERT INTO accounts(id) VALUES ($1) RETURNING id"));
        assert!(QxPostgresDriver::statement_returns_rows("UPDATE accounts SET active = true RETURNING id"));
        assert!(!QxPostgresDriver::statement_returns_rows("INSERT INTO accounts(id) VALUES ($1)"));
        assert!(!QxPostgresDriver::statement_returns_rows("CREATE TABLE accounts(id BIGINT)"));
    }
    #[test]
    fn json_parameters_are_parsed_before_binding() {
        let valid=QxSqlStatement::new("INSERT INTO docs(body) VALUES ($1)",vec![QxDbValue::Json("{\"ok\":true}".into())]).unwrap();
        assert!(QxPostgresDriver::bound_parameters(&valid).is_ok());
        let invalid=QxSqlStatement::new("INSERT INTO docs(body) VALUES ($1)",vec![QxDbValue::Json("{bad}".into())]).unwrap();
        assert!(QxPostgresDriver::bound_parameters(&invalid).is_err());
    }
    #[test]
    fn migration_refuses_to_drop_declared_defaults_silently() {
        let operation=crate::migration::QxMigrationOperation::AddColumn{
            model_name:"accounts".into(),
            column:crate::persistence::QxColumnPlan{
                name:"status".into(),kind:crate::json::JsonType::String,
                nullable:false,has_default:true,primary_key:false,
            },
        };
        assert!(migration_operation_sql(&operation).unwrap_err().to_string().contains("does not yet carry a typed default"));
    }
}

#[cfg(test)]
mod tests{
 use super::*;
 #[derive(Default)] struct MockDriver{events:Vec<&'static str>,fail_execute:bool,fail_commit:bool,fail_rollback:bool}
 impl QxDatabaseDriver for MockDriver{
  fn execute(&mut self,_:&QxSqlStatement)->Result<QxDbResult,QxDbError>{self.events.push("execute");if self.fail_execute{Err(QxDbError("query failed".into()))}else{Ok(QxDbResult{rows:vec![],rows_affected:1})}}
  fn begin(&mut self)->Result<(),QxDbError>{self.events.push("begin");Ok(())}
  fn commit(&mut self)->Result<(),QxDbError>{self.events.push("commit");if self.fail_commit{Err(QxDbError("commit failed".into()))}else{Ok(())}}
  fn rollback(&mut self)->Result<(),QxDbError>{self.events.push("rollback");if self.fail_rollback{Err(QxDbError("rollback failed".into()))}else{Ok(())}}
 }
 #[test] fn postgres_insert_binds_values(){
  let statement=build_insert_postgres("accounts",&["email","active"],vec![QxDbValue::Text("x'); DROP TABLE accounts;--".into()),QxDbValue::Boolean(true)]).unwrap();
  assert_eq!(statement.sql,"INSERT INTO \"accounts\" (\"email\", \"active\") VALUES ($1, $2)");
  assert_eq!(statement.parameters.len(),2);assert!(!statement.sql.contains("DROP TABLE"));
 }
 #[test] fn rejects_invalid_identifiers_and_insert_shapes(){
  assert!(QxPostgresDialect::quote_identifier("users; DROP").is_err());assert!(QxPostgresDialect::quote_identifier("").is_err());
  assert!(build_insert_postgres("users",&["email"],vec![]).is_err());assert!(QxSqlStatement::new(" ",vec![]).is_err());
 }
 #[test] fn transaction_commits_success(){
  let mut db=QxDatabase::new(MockDriver::default());
  assert_eq!(db.transaction(|db|{db.execute(&QxSqlStatement::new("SELECT 1",vec![])?)?;Ok(42)}).unwrap(),42);
  assert_eq!(db.into_driver().events,vec!["begin","execute","commit"]);
 }
 #[test] fn transaction_rolls_back_failed_work(){
  let mut driver=MockDriver::default();driver.fail_execute=true;let mut db=QxDatabase::new(driver);
  assert!(db.transaction(|db|db.execute(&QxSqlStatement::new("bad",vec![])?).map(|_|())).is_err());
  assert_eq!(db.into_driver().events,vec!["begin","execute","rollback"]);
 }
 #[test] fn commit_failure_attempts_rollback(){
  let mut driver=MockDriver::default();driver.fail_commit=true;let mut db=QxDatabase::new(driver);
  assert!(db.transaction(|_|Ok(())).is_err());assert_eq!(db.into_driver().events,vec!["begin","commit","rollback"]);
 }
 #[test] fn rollback_failure_reports_both_errors(){
  let mut driver=MockDriver::default();driver.fail_execute=true;driver.fail_rollback=true;let mut db=QxDatabase::new(driver);
  let error=db.transaction(|db|db.execute(&QxSqlStatement::new("bad",vec![])?).map(|_|())).unwrap_err();
  assert!(error.to_string().contains("query failed"));assert!(error.to_string().contains("rollback also failed"));
 }
}


#[cfg(test)]
mod async_database_contract_tests {
    use super::*;
    use std::future::Future;
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    use std::task::{Context, Poll, Wake, Waker};

    struct NoopWake;
    impl Wake for NoopWake { fn wake(self: Arc<Self>) {} }
    fn block_on<F: Future>(future: F) -> F::Output {
        let waker=Waker::from(Arc::new(NoopWake));
        let mut context=Context::from_waker(&waker);
        let mut future=Box::pin(future);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value)=>value,
            Poll::Pending=>panic!("test future unexpectedly required an executor"),
        }
    }

    struct AsyncMock {
        calls: Arc<AtomicUsize>,
        cancel_during_execute: bool,
        cancellation_seen_by_rollback: Arc<AtomicUsize>,
    }
    impl QxAsyncDatabaseDriver for AsyncMock {
        fn execute_async<'a>(&'a mut self, _statement:&'a QxSqlStatement, token:&'a QxCancellationToken)
            -> crate::network::QxFuture<'a,Result<QxDbResult,QxDbError>> {
            self.calls.fetch_add(1,Ordering::SeqCst);
            if self.cancel_during_execute { token.cancel(); }
            Box::pin(async { Ok(QxDbResult{rows:vec![],rows_affected:1}) })
        }
        fn begin_async<'a>(&'a mut self,_:&'a QxCancellationToken)->crate::network::QxFuture<'a,Result<(),QxDbError>> {
            Box::pin(async { Ok(()) })
        }
        fn commit_async<'a>(&'a mut self,_:&'a QxCancellationToken)->crate::network::QxFuture<'a,Result<(),QxDbError>> {
            Box::pin(async { Ok(()) })
        }
        fn rollback_async<'a>(&'a mut self,token:&'a QxCancellationToken)->crate::network::QxFuture<'a,Result<(),QxDbError>> {
            if token.is_cancelled(){self.cancellation_seen_by_rollback.fetch_add(1,Ordering::SeqCst);}
            Box::pin(async { Ok(()) })
        }
    }

    #[test]
    fn cancelled_operation_is_rejected_before_driver_is_called() {
        let calls=Arc::new(AtomicUsize::new(0));
        let cleanup=Arc::new(AtomicUsize::new(0));
        let token=QxCancellationToken::new();
        token.cancel();
        let driver=AsyncMock{calls:calls.clone(),cancel_during_execute:false,cancellation_seen_by_rollback:cleanup};
        let mut db=QxAsyncDatabase::with_cancellation(driver,token);
        let statement=QxSqlStatement::new("SELECT 1",vec![]).unwrap();
        assert!(block_on(db.execute(&statement)).unwrap_err().to_string().contains("cancelled"));
        assert_eq!(calls.load(Ordering::SeqCst),0);
    }

    #[test]
    fn cancellation_during_driver_operation_is_reported_after_await() {
        let calls=Arc::new(AtomicUsize::new(0));
        let cleanup=Arc::new(AtomicUsize::new(0));
        let driver=AsyncMock{calls:calls.clone(),cancel_during_execute:true,cancellation_seen_by_rollback:cleanup.clone()};
        let mut db=QxAsyncDatabase::new(driver);
        let statement=QxSqlStatement::new("SELECT 1",vec![]).unwrap();
        assert!(block_on(db.execute(&statement)).unwrap_err().to_string().contains("cancelled"));
        assert_eq!(calls.load(Ordering::SeqCst),1);
        assert!(block_on(db.rollback()).is_ok());
        assert_eq!(cleanup.load(Ordering::SeqCst),1);
    }

    #[test]
    fn cancellation_token_is_shared_and_monotonic() {
        let token=QxCancellationToken::new();
        let clone=token.clone();
        assert!(!clone.is_cancelled());
        token.cancel();
        assert!(clone.is_cancelled());
        assert!(clone.check().is_err());
    }
}


#[cfg(test)]
mod async_transaction_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    struct TxDriver { events: Arc<Mutex<Vec<&'static str>>> }
    impl QxAsyncDatabaseDriver for TxDriver {
        fn execute_async<'a>(&'a mut self,_:&'a QxSqlStatement,_:&'a QxCancellationToken)->crate::network::QxFuture<'a,Result<QxDbResult,QxDbError>> {
            self.events.lock().unwrap().push("execute");
            Box::pin(async { Ok(QxDbResult{rows:vec![],rows_affected:1}) })
        }
        fn begin_async<'a>(&'a mut self,_:&'a QxCancellationToken)->crate::network::QxFuture<'a,Result<(),QxDbError>> {
            self.events.lock().unwrap().push("begin");
            Box::pin(async { Ok(()) })
        }
        fn commit_async<'a>(&'a mut self,_:&'a QxCancellationToken)->crate::network::QxFuture<'a,Result<(),QxDbError>> {
            self.events.lock().unwrap().push("commit");
            Box::pin(async { Ok(()) })
        }
        fn rollback_async<'a>(&'a mut self,_:&'a QxCancellationToken)->crate::network::QxFuture<'a,Result<(),QxDbError>> {
            self.events.lock().unwrap().push("rollback");
            Box::pin(async { Ok(()) })
        }
    }
    struct NoopWake;
    impl std::task::Wake for NoopWake { fn wake(self:Arc<Self>){} }
    fn block_on<F:std::future::Future>(future:F)->F::Output {
        let waker=std::task::Waker::from(Arc::new(NoopWake));
        let mut context=std::task::Context::from_waker(&waker);
        let mut future=Box::pin(future);
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value)=>value,
            std::task::Poll::Pending=>panic!("test future unexpectedly required an executor"),
        }
    }
    #[test]
    fn async_transaction_commits_after_successful_operation() {
        let events=Arc::new(Mutex::new(Vec::new()));
        let mut db=QxAsyncDatabase::new(TxDriver{events:events.clone()});
        let result=block_on(db.transaction_async(|database| Box::pin(async move {
            database.execute(&QxSqlStatement::new("SELECT 1",vec![])?).await?;
            Ok(17)
        }))).unwrap();
        assert_eq!(result,17);
        assert_eq!(*events.lock().unwrap(),vec!["begin","execute","commit"]);
    }
    #[test]
    fn async_transaction_rolls_back_after_operation_error() {
        let events=Arc::new(Mutex::new(Vec::new()));
        let mut db=QxAsyncDatabase::new(TxDriver{events:events.clone()});
        let result=block_on(db.transaction_async(|_database| Box::pin(async {
            Err::<(),_>(QxDbError("simulated failure".into()))
        })));
        assert!(result.unwrap_err().to_string().contains("simulated failure"));
        assert_eq!(*events.lock().unwrap(),vec!["begin","rollback"]);
    }
}


#[cfg(test)]
mod async_postgres_contract_tests {
    use super::*;

    #[test]
    fn async_postgres_detects_select_and_returning_statements() {
        assert!(QxAsyncPostgresDriver::statement_returns_rows("SELECT 1"));
        assert!(QxAsyncPostgresDriver::statement_returns_rows(
            "INSERT INTO accounts (name) VALUES ($1) RETURNING id"
        ));
        assert!(!QxAsyncPostgresDriver::statement_returns_rows(
            "UPDATE accounts SET active = $1"
        ));
    }

    #[test]
    fn async_postgres_rejects_non_finite_decimal_parameters() {
        let statement = QxSqlStatement {
            sql: "SELECT $1".into(),
            parameters: vec![QxDbValue::Decimal(f64::NAN)],
        };
        assert!(QxAsyncPostgresDriver::bound_parameters(&statement)
            .unwrap_err().to_string().contains("non-finite"));
    }

    #[test]
    fn async_postgres_rejects_malformed_json_parameters() {
        let statement = QxSqlStatement {
            sql: "SELECT $1".into(),
            parameters: vec![QxDbValue::Json("{not-json}".into())],
        };
        assert!(QxAsyncPostgresDriver::bound_parameters(&statement)
            .unwrap_err().to_string().contains("invalid JSON"));
    }
}


#[cfg(test)]
mod async_postgres_pool_tests {
    use super::*;

    #[tokio::test]
    async fn async_pool_rejects_invalid_capacity() {
        let runtime = tokio::runtime::Handle::current();
        assert!(QxAsyncPostgresPool::new("host=localhost", runtime.clone(), 0).is_err());
        assert!(QxAsyncPostgresPool::new("host=localhost", runtime, 129).is_err());
    }

    #[tokio::test]
    async fn async_pool_rejects_empty_connection_string() {
        let runtime = tokio::runtime::Handle::current();
        assert!(QxAsyncPostgresPool::new("   ", runtime, 2).is_err());
    }

    #[tokio::test]
    async fn async_pool_bounds_leases_and_times_out_when_capacity_is_held() {
        let runtime = tokio::runtime::Handle::current();
        let mut pool = QxAsyncPostgresPool::new("host=localhost", runtime, 1).unwrap();
        std::sync::Arc::get_mut(&mut pool.inner).unwrap().acquire_timeout =
            std::time::Duration::from_millis(10);
        let held = pool.inner.permits.clone().acquire_owned().await.unwrap();
        assert_eq!(pool.inner.permits.available_permits(), 0);
        let error = pool.acquire().await.err().unwrap();
        assert!(error.to_string().contains("timed out"));
        drop(held);
        assert_eq!(pool.inner.permits.available_permits(), 1);
    }

    #[tokio::test]
    async fn closed_async_pool_rejects_acquisition_without_network_access() {
        let runtime = tokio::runtime::Handle::current();
        let pool = QxAsyncPostgresPool::new("host=localhost", runtime, 2).unwrap();
        assert_eq!(pool.max_size(), 2);
        assert_eq!(pool.idle_count().unwrap(), 0);
        pool.close();
        assert!(pool.is_closed());
        assert!(pool.acquire().await.err().unwrap().to_string().contains("pool is closed"));
    }
}
