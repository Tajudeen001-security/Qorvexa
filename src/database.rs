//! Qorvexa-owned database API, parameterized SQL contracts and PostgreSQL dialect.
use std::fmt;
#[derive(Debug, Clone, PartialEq)]
pub enum QxDbValue { Null, Boolean(bool), Integer(i64), Decimal(f64), Text(String), Bytes(Vec<u8>) }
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

/// Host driver owns sockets, credentials, pooling and database wire protocol.
pub trait QxDatabaseDriver: Send + Sync {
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
