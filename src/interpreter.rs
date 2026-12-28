use crate::lexer::{Lexer, TokenKind};
use crate::parser::{Expr, Parser, Stmt};
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Integer(i64),
    Decimal(f64),
    String(String),
    Boolean(bool),
    Null,
    List(Arc<Vec<Value>>),
    Struct { name: String, fields: Arc<Vec<(String, Value)>> },
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Integer(v) => write!(f, "{v}"),
            Value::Decimal(v) => write!(f, "{v}"),
            Value::String(v) => write!(f, "{v}"),
            Value::Boolean(v) => write!(f, "{v}"),
            Value::Null => write!(f, "null"),
            Value::List(values) => write!(f, "[{}]", values.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")),
            Value::Struct { name, fields } => write!(f, "{name} {{ {} }}", fields.iter()
                .map(|(field, value)| format!("{field}: {value}"))
                .collect::<Vec<_>>().join(", ")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeError {
    pub message: String,
}

#[derive(Debug, Clone)]
struct Binding {
    value: Value,
    mutable: bool,
}

#[derive(Clone)]
struct Function {
    parameters: Vec<String>,
    body: Vec<Stmt>,
    package: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct ExecutionLimits {
    pub max_steps: usize,
    pub max_call_depth: usize,
    pub max_output_bytes: usize,
}

impl Default for ExecutionLimits {
    fn default() -> Self {
        Self { max_steps: 1_000_000, max_call_depth: 128, max_output_bytes: 1024 * 1024 }
    }
}

pub struct Interpreter {
    scopes: Vec<HashMap<String, Binding>>,
    functions: HashMap<String, Function>,
    structures: HashMap<String, Vec<String>>,
    active_packages: Vec<String>,
    output: Vec<String>,
    output_bytes: usize,
    steps: usize,
    max_steps: usize,
    call_depth: usize,
    max_call_depth: usize,
    max_output_bytes: usize,
}

enum Flow {
    Continue,
    Return(Value),
}

impl Interpreter {
    pub fn new() -> Self {
        Self::with_limits(ExecutionLimits::default())
    }

    /// Create an interpreter with explicit per-instance execution and output budgets.
    /// Hosts that execute untrusted source should choose conservative limits and
    /// isolate each run in a separate process or sandbox.
    pub fn with_limits(limits: ExecutionLimits) -> Self {
        Self {
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            structures: HashMap::new(),
            active_packages: Vec::new(),
            output: Vec::new(),
            output_bytes: 0,
            steps: 0,
            max_steps: limits.max_steps,
            call_depth: 0,
            max_call_depth: limits.max_call_depth,
            max_output_bytes: limits.max_output_bytes,
        }
    }

    /// Number of statement and loop-iteration steps consumed by this interpreter.
    pub fn steps_used(&self) -> usize {
        self.steps
    }

    fn emit_output(&mut self, value: Value) -> Result<(), RuntimeError> {
        let line = value.to_string();
        let next_bytes = self.output_bytes.checked_add(line.len())
            .ok_or_else(|| RuntimeError { message: "output byte limit exceeded".into() })?;
        if next_bytes > self.max_output_bytes {
            return Err(RuntimeError { message: format!(
                "output byte limit exceeded (maximum {} bytes)", self.max_output_bytes
            ) });
        }
        self.output_bytes = next_bytes;
        self.output.push(line);
        Ok(())
    }

    pub fn run(&mut self, statements: &[Stmt]) -> Result<Vec<String>, RuntimeError> {
        self.run_internal(statements, true)
    }

    /// Execute an application while retaining structures registered from its linked packages.
    pub fn run_with_modules(&mut self, statements: &[Stmt]) -> Result<Vec<String>, RuntimeError> {
        self.run_internal(statements, false)
    }

    fn run_internal(&mut self, statements: &[Stmt], reset_structures: bool) -> Result<Vec<String>, RuntimeError> {
        self.output.clear();
        self.output_bytes = 0;
        self.steps = 0;
        self.call_depth = 0;
        if reset_structures { self.structures.clear(); }
        for statement in statements {
            if let Stmt::Struct { name, fields } = statement {
                self.structures.insert(name.clone(), fields.iter().map(|(field, _)| field.clone()).collect());
            }
        }
        for statement in statements { self.execute(statement)?; }
        Ok(self.output.clone())
    }

    /// Parse and register a function-only module without executing top-level code.
    /// Structure declarations are registered first so functions can construct them.
    pub fn load_function_module(&mut self, source: &str) -> Result<(), RuntimeError> {
        let tokens = Lexer::new(source).scan_tokens().map_err(|error| RuntimeError {
            message: format!("module lexical error at {}:{}: {}", error.line, error.column, error.message),
        })?;
        let statements = Parser::new(tokens).parse().map_err(|error| RuntimeError {
            message: format!("module syntax error at {}:{}: {}", error.line, error.column, error.message),
        })?;

        let mut new_structures: Vec<(String, Vec<String>)> = Vec::new();
        let mut new_functions: Vec<(String, Vec<String>, Vec<Stmt>)> = Vec::new();
        for statement in statements {
            match statement {
                Stmt::Struct { name, fields } => {
                    if self.structures.contains_key(&name) || new_structures.iter().any(|(existing, _)| existing == &name) {
                        return Err(RuntimeError { message: format!("structure '{name}' is already registered") });
                    }
                    new_structures.push((name, fields.into_iter().map(|(field, _)| field).collect()));
                }
                Stmt::Function { name, parameters, body, .. } => {
                    if self.functions.contains_key(&name) || new_functions.iter().any(|(existing, _, _)| existing == &name) {
                        return Err(RuntimeError { message: format!("function '{name}' is already registered") });
                    }
                    new_functions.push((name, parameters, body));
                }
                _ => return Err(RuntimeError {
                    message: "function modules may contain only top-level function and structure declarations".into(),
                }),
            }
        }

        for (name, fields) in new_structures { self.structures.insert(name, fields); }
        for (name, parameters, body) in new_functions {
            self.functions.insert(name, Function { parameters, body, package: None });
        }
        Ok(())
    }

    /// Parse and register a package module under a package-qualified namespace.
    pub fn load_package_module(&mut self, package: &str, source: &str) -> Result<(), RuntimeError> {
        if package.is_empty() || package == "std" {
            return Err(RuntimeError { message: format!("invalid or reserved package namespace '{package}'") });
        }
        let tokens = Lexer::new(source).scan_tokens().map_err(|error| RuntimeError {
            message: format!("package lexical error at {}:{}: {}", error.line, error.column, error.message),
        })?;
        let statements = Parser::new(tokens).parse().map_err(|error| RuntimeError {
            message: format!("package syntax error at {}:{}: {}", error.line, error.column, error.message),
        })?;
        self.load_package_module_statements(package, &statements)
    }

    /// Register a package module that has already been parsed by the compiler
    /// pipeline. This avoids lexing and parsing the same source twice.
    pub fn load_package_module_statements(
        &mut self,
        package: &str,
        statements: &[Stmt],
    ) -> Result<(), RuntimeError> {
        if package.is_empty() || package == "std" {
            return Err(RuntimeError { message: format!("invalid or reserved package namespace '{package}'") });
        }
        let mut staged_structures: Vec<(String, Vec<String>)> = Vec::new();
        let mut staged_functions: Vec<(String, Vec<String>, Vec<Stmt>)> = Vec::new();
        for statement in statements {
            match statement {
                Stmt::Struct { name, fields } => {
                    let qualified = format!("{package}.{name}");
                    if self.structures.contains_key(&qualified) || staged_structures.iter().any(|(existing, _)| existing == &qualified) {
                        return Err(RuntimeError { message: format!("package structure '{qualified}' is already registered") });
                    }
                    staged_structures.push((qualified, fields.iter().map(|(field, _)| field.clone()).collect()));
                }
                Stmt::Function { name, parameters, body, .. } => {
                    let qualified = format!("{package}.{name}");
                    if self.functions.contains_key(&qualified) || staged_functions.iter().any(|(existing, _, _)| existing == &qualified) {
                        return Err(RuntimeError { message: format!("package function '{qualified}' is already registered") });
                    }
                    staged_functions.push((qualified, parameters.clone(), body.clone()));
                }
                _ => return Err(RuntimeError { message: "package modules may contain only top-level functions and structures".into() }),
            }
        }
        for (name, fields) in staged_structures { self.structures.insert(name, fields); }
        for (name, parameters, body) in staged_functions {
            self.functions.insert(name, Function { parameters, body, package: Some(package.to_string()) });
        }
        Ok(())
    }

    /// Invoke a previously registered Qorvexa function with runtime values.
    pub fn call_function(&mut self, name: &str, arguments: Vec<Value>) -> Result<Value, RuntimeError> {
        let function = self.functions.get(name).cloned()
            .ok_or_else(|| RuntimeError { message: format!("undefined function '{name}'") })?;
        if function.parameters.len() != arguments.len() {
            return Err(RuntimeError { message: format!(
                "function '{name}' expects {} arguments but got {}",
                function.parameters.len(), arguments.len()
            ) });
        }
        if self.call_depth >= self.max_call_depth {
            return Err(RuntimeError { message: "maximum function call depth exceeded".into() });
        }
        self.call_depth += 1;
        self.scopes.push(HashMap::new());
        for (parameter, value) in function.parameters.iter().zip(arguments) {
            self.scopes.last_mut().expect("function scope exists")
                .insert(parameter.clone(), Binding { value, mutable: false });
        }
        let result = self.execute_statements(&function.body);
        self.scopes.pop();
        self.call_depth -= 1;
        match result? {
            Flow::Continue => Ok(Value::Null),
            Flow::Return(value) => Ok(value),
        }
    }

    fn execute(&mut self, stmt: &Stmt) -> Result<Flow, RuntimeError> {
        self.steps += 1;
        if self.steps > self.max_steps {
            return Err(RuntimeError { message: "execution step limit exceeded".into() });
        }

        match stmt {
            Stmt::Struct { name, fields } => {
                self.structures.insert(name.clone(), fields.iter().map(|(field, _)| field.clone()).collect());
            }
            Stmt::Let { name, mutable, initializer, .. } => {
                let value = self.evaluate(initializer)?;
                let scope = self.scopes.last_mut().expect("scope always exists");
                if scope.contains_key(name) {
                    return Err(RuntimeError { message: format!("'{name}' is already declared in this scope") });
                }
                scope.insert(name.clone(), Binding { value, mutable: *mutable });
            }
            Stmt::Print(expr) => {
                let value = self.evaluate(expr)?;
                self.emit_output(value)?;
            }
            Stmt::Expression(expr) => { self.evaluate(expr)?; }
            Stmt::Block(statements) => {
                self.scopes.push(HashMap::new());
                let result = self.execute_statements(statements);
                self.scopes.pop();
                return result;
            }
            Stmt::If { condition, then_branch, else_branch } => {
                if self.evaluate(condition)?.truthy() {
                    return self.execute(then_branch);
                } else if let Some(branch) = else_branch {
                    return self.execute(branch);
                }
            }
            Stmt::While { condition, body } => {
                while self.evaluate(condition)?.truthy() {
                    match self.execute(body)? {
                        Flow::Continue => {}
                        flow @ Flow::Return(_) => return Ok(flow),
                    }
                    self.steps += 1;
                    if self.steps > self.max_steps {
                        return Err(RuntimeError { message: "execution step limit exceeded".into() });
                    }
                }
            }
            Stmt::Function { name, parameters, body, .. } => {
                if self.functions.contains_key(name) {
                    return Err(RuntimeError { message: format!("function '{name}' is already declared") });
                }
                self.functions.insert(name.clone(), Function { parameters: parameters.clone(), body: body.clone(), package: None });
            }
            Stmt::Return(value) => {
                let result = if let Some(expr) = value { self.evaluate(expr)? } else { Value::Null };
                return Ok(Flow::Return(result));
            }
        }
        Ok(Flow::Continue)
    }

    fn execute_statements(&mut self, statements: &[Stmt]) -> Result<Flow, RuntimeError> {
        for statement in statements {
            match self.execute(statement)? {
                Flow::Continue => {}
                flow @ Flow::Return(_) => return Ok(flow),
            }
        }
        Ok(Flow::Continue)
    }

    fn evaluate(&mut self, expr: &Expr) -> Result<Value, RuntimeError> {
        match expr {
            Expr::Integer(v) => Ok(Value::Integer(*v)),
            Expr::Decimal(v) => Ok(Value::Decimal(*v)),
            Expr::String(v) => Ok(Value::String(v.clone())),
            Expr::Boolean(v) => Ok(Value::Boolean(*v)),
            Expr::Null => Ok(Value::Null),
            Expr::List(elements) => {
                let mut values = Vec::with_capacity(elements.len());
                for element in elements { values.push(self.evaluate(element)?); }
                Ok(Value::List(Arc::new(values)))
            }
            Expr::Get { object, name } => {
                let value = self.evaluate(object)?;
                let Value::Struct { name: structure_name, fields } = value else {
                    return Err(RuntimeError { message: format!("field access '{name}' requires a structure value") });
                };
                fields.iter().find(|(field, _)| field == name).map(|(_, value)| value.clone())
                    .ok_or_else(|| RuntimeError { message: format!("structure '{structure_name}' has no field '{name}'") })
            }
            Expr::StructInit { name, fields } => {
                let resolved_name = if self.structures.contains_key(name) {
                    name.clone()
                } else if let Some(package) = self.active_packages.last() {
                    let candidate = format!("{package}.{name}");
                    if self.structures.contains_key(&candidate) { candidate } else { name.clone() }
                } else { name.clone() };
                let declared_fields = self.structures.get(&resolved_name).cloned()
                    .ok_or_else(|| RuntimeError { message: format!("unknown structure '{name}'") })?;
                let mut values = Vec::with_capacity(fields.len());
                for (field_name, expression) in fields {
                    if values.iter().any(|(existing, _): &(String, Value)| existing == field_name) {
                        return Err(RuntimeError { message: format!("structure field '{field_name}' is provided more than once") });
                    }
                    if !declared_fields.iter().any(|declared| declared == field_name) {
                        return Err(RuntimeError { message: format!("structure '{name}' has no field '{field_name}'") });
                    }
                    values.push((field_name.clone(), self.evaluate(expression)?));
                }
                for field_name in &declared_fields {
                    if !values.iter().any(|(provided, _)| provided == field_name) {
                        return Err(RuntimeError { message: format!("missing field '{field_name}' in initializer for structure '{name}'") });
                    }
                }
                values.sort_by_key(|(field, _)| declared_fields.iter().position(|declared| declared == field).unwrap_or(usize::MAX));
                Ok(Value::Struct { name: resolved_name, fields: Arc::new(values) })
            },
            Expr::Index { collection, index } => {
                let collection = self.evaluate(collection)?;
                let index = self.evaluate(index)?;
                let Value::Integer(index) = index else {
                    return Err(RuntimeError { message: "list index must be an integer".into() });
                };
                let Value::List(values) = collection else {
                    return Err(RuntimeError { message: "indexing requires a list".into() });
                };
                if index < 0 || index as usize >= values.len() {
                    return Err(RuntimeError { message: format!("list index {index} out of bounds for length {}", values.len()) });
                }
                Ok(values[index as usize].clone())
            }
            Expr::Variable(name) => self.lookup(name),
            Expr::Assign { name, value } => {
                let assigned = self.evaluate(value)?;
                self.assign(name, assigned.clone())?;
                Ok(assigned)
            }
            Expr::SetField { root, path, value } => {
                let assigned = self.evaluate(value)?;
                let current = self.lookup(root)?;
                let updated = update_struct_field(current, path, assigned.clone())?;
                self.assign(root, updated)?;
                Ok(assigned)
            }
            Expr::Grouping(inner) => self.evaluate(inner),
            Expr::Unary { operator, right } => {
                let value = self.evaluate(right)?;
                match (operator, value) {
                    (TokenKind::Minus, Value::Integer(v)) => v.checked_neg().map(Value::Integer)
                        .ok_or_else(|| RuntimeError { message: "integer overflow in unary minus".into() }),
                    (TokenKind::Minus, Value::Decimal(v)) => Ok(Value::Decimal(-v)),
                    (TokenKind::Bang, value) => Ok(Value::Boolean(!value.truthy())),
                    _ => Err(RuntimeError { message: "unsupported unary operation".into() }),
                }
            }
            Expr::Binary { left, operator, right } => {
                let lhs = self.evaluate(left)?;
                match operator {
                    TokenKind::AndAnd => match lhs {
                        Value::Boolean(false) => Ok(Value::Boolean(false)),
                        Value::Boolean(true) => match self.evaluate(right)? {
                            Value::Boolean(value) => Ok(Value::Boolean(value)),
                            _ => Err(RuntimeError { message: "logical '&&' requires boolean operands".into() }),
                        },
                        _ => Err(RuntimeError { message: "logical '&&' requires boolean operands".into() }),
                    },
                    TokenKind::OrOr => match lhs {
                        Value::Boolean(true) => Ok(Value::Boolean(true)),
                        Value::Boolean(false) => match self.evaluate(right)? {
                            Value::Boolean(value) => Ok(Value::Boolean(value)),
                            _ => Err(RuntimeError { message: "logical '||' requires boolean operands".into() }),
                        },
                        _ => Err(RuntimeError { message: "logical '||' requires boolean operands".into() }),
                    },
                    _ => {
                        let rhs = self.evaluate(right)?;
                        self.binary(lhs, operator, rhs)
                    }
                }
            }
            Expr::Call { callee, arguments } => {
                let name = qualified_callee_name(callee).ok_or_else(|| RuntimeError {
                    message: "only named functions and standard-library functions can be called".into(),
                })?;
                if name.starts_with("std.") {
                    let mut values = Vec::with_capacity(arguments.len());
                    for argument in arguments { values.push(self.evaluate(argument)?); }
                    return call_standard_library(&name, values);
                }
                if name == "print" {
                    if arguments.len() != 1 {
                        return Err(RuntimeError { message: "print expects exactly one argument".into() });
                    }
                    let value = self.evaluate(&arguments[0])?;
                    self.emit_output(value)?;
                    return Ok(Value::Null);
                }
                if name == "to_string" {
                    if arguments.len() != 1 {
                        return Err(RuntimeError { message: "to_string expects exactly one argument".into() });
                    }
                    let value = self.evaluate(&arguments[0])?;
                    return Ok(Value::String(value.to_string()));
                }
                if name == "type_of" {
                    if arguments.len() != 1 {
                        return Err(RuntimeError { message: "type_of expects exactly one argument".into() });
                    }
                    let value = self.evaluate(&arguments[0])?;
                    return Ok(Value::String(value.type_name().into()));
                }
                if name == "len" {
                    if arguments.len() != 1 {
                        return Err(RuntimeError { message: "len expects exactly one argument".into() });
                    }
                    return match self.evaluate(&arguments[0])? {
                        Value::String(value) => Ok(Value::Integer(value.chars().count() as i64)),
                        Value::List(values) => Ok(Value::Integer(values.len() as i64)),
                        _ => Err(RuntimeError { message: "len expects a string or list argument".into() }),
                    };
                }
                let resolved_name = if self.functions.contains_key(&name) {
                    name.clone()
                } else if let Some(package) = self.active_packages.last() {
                    let candidate = format!("{package}.{name}");
                    if self.functions.contains_key(&candidate) { candidate } else { name.clone() }
                } else { name.clone() };
                let function = self.functions.get(&resolved_name).cloned()
                    .ok_or_else(|| RuntimeError { message: format!("undefined function '{name}'") })?;
                if function.parameters.len() != arguments.len() {
                    return Err(RuntimeError { message: format!("function '{name}' expects {} arguments but got {}", function.parameters.len(), arguments.len()) });
                }
                if self.call_depth >= self.max_call_depth {
                    return Err(RuntimeError { message: "maximum function call depth exceeded".into() });
                }
                let mut values = Vec::new();
                for argument in arguments { values.push(self.evaluate(argument)?); }
                self.call_depth += 1;
                if let Some(package) = &function.package { self.active_packages.push(package.clone()); }
                self.scopes.push(HashMap::new());
                for (parameter, value) in function.parameters.iter().zip(values) {
                    self.scopes.last_mut().unwrap().insert(parameter.clone(), Binding { value, mutable: false });
                }
                let result = self.execute_statements(&function.body);
                self.scopes.pop();
                if function.package.is_some() { self.active_packages.pop(); }
                self.call_depth -= 1;
                match result? {
                    Flow::Continue => Ok(Value::Null),
                    Flow::Return(value) => Ok(value),
                }
            }
        }
    }

    fn lookup(&self, name: &str) -> Result<Value, RuntimeError> {
        for scope in self.scopes.iter().rev() {
            if let Some(binding) = scope.get(name) { return Ok(binding.value.clone()); }
        }
        Err(RuntimeError { message: format!("undefined variable '{name}'") })
    }

    fn assign(&mut self, name: &str, value: Value) -> Result<(), RuntimeError> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(binding) = scope.get_mut(name) {
                if !binding.mutable {
                    return Err(RuntimeError { message: format!("cannot assign to immutable variable '{name}'; declare it with 'mut'") });
                }
                binding.value = value;
                return Ok(());
            }
        }
        Err(RuntimeError { message: format!("undefined variable '{name}'") })
    }

    fn binary(&self, lhs: Value, operator: &TokenKind, rhs: Value) -> Result<Value, RuntimeError> {
        use TokenKind::*;
        match operator {
            Plus => match (lhs, rhs) {
                (Value::Integer(a), Value::Integer(b)) => a.checked_add(b).map(Value::Integer)
                    .ok_or_else(|| RuntimeError { message: "integer overflow in addition".into() }),
                (Value::Decimal(a), Value::Decimal(b)) => Ok(Value::Decimal(a + b)),
                (Value::Integer(a), Value::Decimal(b)) => Ok(Value::Decimal(a as f64 + b)),
                (Value::Decimal(a), Value::Integer(b)) => Ok(Value::Decimal(a + b as f64)),
                (Value::String(a), Value::String(b)) => Ok(Value::String(a + &b)),
                (Value::String(a), b) => Ok(Value::String(a + &b.to_string())),
                (a, Value::String(b)) => Ok(Value::String(a.to_string() + &b)),
                _ => Err(RuntimeError { message: "addition requires numbers or strings".into() }),
            },
            Minus | Star | Slash | Percent => numeric_binary(lhs, operator, rhs),
            EqualEqual => Ok(Value::Boolean(lhs == rhs)),
            BangEqual => Ok(Value::Boolean(lhs != rhs)),
            Greater | GreaterEqual | Less | LessEqual => compare(lhs, operator, rhs),
            _ => Err(RuntimeError { message: "unsupported binary operation".into() }),
        }
    }
}

pub(crate) fn update_struct_field(value: Value, path: &[String], assigned: Value) -> Result<Value, RuntimeError> {
    let Some((field_name, remaining)) = path.split_first() else {
        return Err(RuntimeError { message: "field assignment requires at least one field".into() });
    };
    let Value::Struct { name, fields } = value else {
        return Err(RuntimeError { message: format!("field assignment '{field_name}' requires a structure value") });
    };
    let mut updated_fields = fields.as_ref().clone();
    let Some(index) = updated_fields.iter().position(|(field, _)| field == field_name) else {
        return Err(RuntimeError { message: format!("structure '{name}' has no field '{field_name}'") });
    };
    if remaining.is_empty() {
        updated_fields[index].1 = assigned;
    } else {
        let nested = updated_fields[index].1.clone();
        updated_fields[index].1 = update_struct_field(nested, remaining, assigned)?;
    }
    Ok(Value::Struct { name, fields: Arc::new(updated_fields) })
}

impl Value {
    fn type_name(&self) -> &'static str {
        match self {
            Value::Integer(_) => "integer",
            Value::Decimal(_) => "decimal",
            Value::String(_) => "string",
            Value::Boolean(_) => "boolean",
            Value::Null => "null",
            Value::List(_) => "list",
            Value::Struct { .. } => "struct",
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Value::Boolean(v) => *v,
            Value::Null => false,
            Value::Integer(v) => *v != 0,
            Value::Decimal(v) => *v != 0.0,
            Value::String(v) => !v.is_empty(),
            Value::List(v) => !v.is_empty(),
            Value::Struct { .. } => true,
        }
    }
}


fn qualified_callee_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Variable(name) => Some(name.clone()),
        Expr::Get { object, name } => Some(format!("{}.{}", qualified_callee_name(object)?, name)),
        _ => None,
    }
}

pub(crate) fn call_standard_library(name: &str, args: Vec<Value>) -> Result<Value, RuntimeError> {
    fn arity(name: &str, args: &[Value], expected: usize) -> Result<(), RuntimeError> {
        if args.len() == expected { Ok(()) } else {
            Err(RuntimeError { message: format!("{name} expects {expected} arguments but got {}", args.len()) })
        }
    }
    fn string_arg<'a>(name: &str, args: &'a [Value], index: usize) -> Result<&'a str, RuntimeError> {
        match args.get(index) {
            Some(Value::String(value)) => Ok(value),
            Some(value) => Err(RuntimeError { message: format!("{name} argument {} must be a string, got {}", index + 1, value.type_name()) }),
            None => Err(RuntimeError { message: format!("{name} is missing argument {}", index + 1) }),
        }
    }
    fn list_arg<'a>(name: &str, args: &'a [Value], index: usize) -> Result<&'a [Value], RuntimeError> {
        match args.get(index) {
            Some(Value::List(values)) => Ok(values.as_slice()),
            Some(value) => Err(RuntimeError { message: format!("{name} argument {} must be a list, got {}", index + 1, value.type_name()) }),
            None => Err(RuntimeError { message: format!("{name} is missing argument {}", index + 1) }),
        }
    }
    fn integer_arg(name: &str, args: &[Value], index: usize) -> Result<i64, RuntimeError> {
        match args.get(index) {
            Some(Value::Integer(value)) => Ok(*value),
            Some(value) => Err(RuntimeError { message: format!("{name} argument {} must be an integer, got {}", index + 1, value.type_name()) }),
            None => Err(RuntimeError { message: format!("{name} is missing argument {}", index + 1) }),
        }
    }
    fn numeric_arg(name: &str, args: &[Value], index: usize) -> Result<f64, RuntimeError> {
        match args.get(index) {
            Some(Value::Integer(value)) => Ok(*value as f64),
            Some(Value::Decimal(value)) => Ok(*value),
            Some(value) => Err(RuntimeError { message: format!("{name} argument {} must be numeric, got {}", index + 1, value.type_name()) }),
            None => Err(RuntimeError { message: format!("{name} is missing argument {}", index + 1) }),
        }
    }
    match name {
        "std.math.abs" => {
            arity(name, &args, 1)?;
            crate::stdlib::math::abs(integer_arg(name, &args, 0)?).map(Value::Integer)
                .map_err(|message| RuntimeError { message })
        }
        "std.math.is_even" | "std.math.is_odd" => {
            arity(name, &args, 1)?;
            let value = integer_arg(name, &args, 0)?;
            Ok(Value::Boolean(if name == "std.math.is_even" {
                crate::stdlib::math::is_even(value)
            } else { crate::stdlib::math::is_odd(value) }))
        }
        "std.math.min" | "std.math.max" => {
            arity(name, &args, 2)?;
            let a = integer_arg(name, &args, 0)?;
            let b = integer_arg(name, &args, 1)?;
            Ok(Value::Integer(if name == "std.math.min" {
                crate::stdlib::math::min(a, b)
            } else { crate::stdlib::math::max(a, b) }))
        }
        "std.math.checked_add" | "std.math.checked_sub" | "std.math.checked_mul" | "std.math.checked_div" => {
            arity(name, &args, 2)?;
            let a = integer_arg(name, &args, 0)?;
            let b = integer_arg(name, &args, 1)?;
            let result = match name {
                "std.math.checked_add" => crate::stdlib::math::checked_add(a, b),
                "std.math.checked_sub" => crate::stdlib::math::checked_sub(a, b),
                "std.math.checked_mul" => crate::stdlib::math::checked_mul(a, b),
                _ => crate::stdlib::math::checked_div(a, b),
            };
            result.map(Value::Integer).map_err(|message| RuntimeError { message })
        }
        "std.math.gcd" | "std.math.lcm" => {
            arity(name, &args, 2)?;
            let a = integer_arg(name, &args, 0)?;
            let b = integer_arg(name, &args, 1)?;
            let result = if name == "std.math.gcd" {
                Ok(crate::stdlib::math::gcd(a, b))
            } else {
                crate::stdlib::math::lcm(a, b)
            }.map_err(|message: String| RuntimeError { message })?;
            i64::try_from(result).map(Value::Integer)
                .map_err(|_| RuntimeError { message: format!("{name} result exceeds Qorvexa's current integer range") })
        }
        "std.math.factorial" => {
            arity(name, &args, 1)?;
            let input = integer_arg(name, &args, 0)?;
            let input = u32::try_from(input).map_err(|_| RuntimeError { message: "factorial expects an integer from 0 to 34".into() })?;
            let result = crate::stdlib::math::factorial(input).map_err(|message| RuntimeError { message })?;
            i64::try_from(result).map(Value::Integer)
                .map_err(|_| RuntimeError { message: "factorial result exceeds Qorvexa's current integer range (maximum representable input is 20)".into() })
        }
        "std.math.pow_i64" => {
            arity(name, &args, 2)?;
            let base = integer_arg(name, &args, 0)?;
            let exponent = u32::try_from(integer_arg(name, &args, 1)?)
                .map_err(|_| RuntimeError { message: "pow_i64 exponent must be a non-negative 32-bit integer".into() })?;
            crate::stdlib::math::pow_i64(base, exponent).map(Value::Integer)
                .map_err(|message| RuntimeError { message })
        }
        "std.math.clamp" => {
            arity(name, &args, 3)?;
            let value = numeric_arg(name, &args, 0)?;
            let minimum = numeric_arg(name, &args, 1)?;
            let maximum = numeric_arg(name, &args, 2)?;
            crate::stdlib::math::clamp(value, minimum, maximum).map(Value::Decimal)
                .map_err(|message| RuntimeError { message })
        }
        "std.math.approximately_equal" => {
            arity(name, &args, 3)?;
            Ok(Value::Boolean(crate::stdlib::math::approximately_equal(
                numeric_arg(name, &args, 0)?, numeric_arg(name, &args, 1)?, numeric_arg(name, &args, 2)?
            )))
        }
        "std.strings.byte_length" | "std.strings.length" | "std.strings.is_empty" |
        "std.strings.trim" | "std.strings.reverse" | "std.strings.split_whitespace" |
        "std.strings.to_upper" | "std.strings.to_lower" => {
            arity(name, &args, 1)?;
            let value = string_arg(name, &args, 0)?;
            match name {
                "std.strings.byte_length" => Ok(Value::Integer(crate::stdlib::strings::byte_length(value) as i64)),
                "std.strings.length" => Ok(Value::Integer(crate::stdlib::strings::length(value) as i64)),
                "std.strings.is_empty" => Ok(Value::Boolean(crate::stdlib::strings::is_empty(value))),
                "std.strings.trim" => Ok(Value::String(crate::stdlib::strings::trim(value))),
                "std.strings.reverse" => Ok(Value::String(crate::stdlib::strings::reverse(value))),
                "std.strings.to_upper" => Ok(Value::String(crate::stdlib::strings::to_upper(value))),
                "std.strings.to_lower" => Ok(Value::String(crate::stdlib::strings::to_lower(value))),
                _ => Ok(Value::List(Arc::new(crate::stdlib::strings::split_whitespace(value)
                    .into_iter().map(Value::String).collect()))),
            }
        }
        "std.strings.contains" | "std.strings.starts_with" | "std.strings.ends_with" => {
            arity(name, &args, 2)?;
            let value = string_arg(name, &args, 0)?;
            let other = string_arg(name, &args, 1)?;
            let result = match name {
                "std.strings.contains" => crate::stdlib::strings::contains(value, other),
                "std.strings.starts_with" => crate::stdlib::strings::starts_with(value, other),
                _ => crate::stdlib::strings::ends_with(value, other),
            };
            Ok(Value::Boolean(result))
        }
        "std.strings.index_of" => {
            arity(name, &args, 2)?;
            Ok(Value::Integer(crate::stdlib::strings::index_of(
                string_arg(name, &args, 0)?, string_arg(name, &args, 1)?
            )))
        }
        "std.strings.char_at" => {
            arity(name, &args, 2)?;
            let value = string_arg(name, &args, 0)?;
            let index = usize::try_from(integer_arg(name, &args, 1)?)
                .map_err(|_| RuntimeError { message: "character index must be a non-negative integer".into() })?;
            crate::stdlib::strings::char_at(value, index).map(Value::String)
                .map_err(|message| RuntimeError { message })
        }
        "std.strings.substring" => {
            arity(name, &args, 3)?;
            let value = string_arg(name, &args, 0)?;
            let start = usize::try_from(integer_arg(name, &args, 1)?)
                .map_err(|_| RuntimeError { message: "substring start must be a non-negative integer".into() })?;
            let end = usize::try_from(integer_arg(name, &args, 2)?)
                .map_err(|_| RuntimeError { message: "substring end must be a non-negative integer".into() })?;
            crate::stdlib::strings::substring(value, start, end).map(Value::String)
                .map_err(|message| RuntimeError { message })
        }
        "std.strings.replace" => {
            arity(name, &args, 3)?;
            Ok(Value::String(crate::stdlib::strings::replace(
                string_arg(name, &args, 0)?, string_arg(name, &args, 1)?, string_arg(name, &args, 2)?
            )))
        }
        "std.strings.split" => {
            arity(name, &args, 2)?;
            Ok(Value::List(Arc::new(crate::stdlib::strings::split(
                string_arg(name, &args, 0)?, string_arg(name, &args, 1)?
            ).into_iter().map(Value::String).collect())))
        }
        "std.strings.repeat" => {
            arity(name, &args, 2)?;
            let value = string_arg(name, &args, 0)?;
            let count = usize::try_from(integer_arg(name, &args, 1)?)
                .map_err(|_| RuntimeError { message: "repeat count must be a non-negative integer".into() })?;
            crate::stdlib::strings::repeat(value, count).map(Value::String)
                .map_err(|message| RuntimeError { message })
        }
        "std.collections.length" | "std.collections.is_empty" |
        "std.collections.first" | "std.collections.last" |
        "std.collections.reverse" => {
            arity(name, &args, 1)?;
            let values = list_arg(name, &args, 0)?;
            match name {
                "std.collections.length" => Ok(Value::Integer(values.len() as i64)),
                "std.collections.is_empty" => Ok(Value::Boolean(values.is_empty())),
                "std.collections.first" => values.first().cloned().ok_or_else(|| RuntimeError {
                    message: "first cannot read an empty list".into()
                }),
                "std.collections.last" => values.last().cloned().ok_or_else(|| RuntimeError {
                    message: "last cannot read an empty list".into()
                }),
                _ => Ok(Value::List(Arc::new(values.iter().rev().cloned().collect()))),
            }
        }
        "std.collections.contains" => {
            arity(name, &args, 2)?;
            Ok(Value::Boolean(list_arg(name, &args, 0)?.contains(&args[1])))
        }
        "std.collections.push" => {
            arity(name, &args, 2)?;
            let mut values = list_arg(name, &args, 0)?.to_vec();
            if values.len() >= 1_000_000 {
                return Err(RuntimeError { message: "collection exceeds the maximum item count".into() });
            }
            values.push(args[1].clone());
            Ok(Value::List(Arc::new(values)))
        }
        "std.collections.concat" => {
            arity(name, &args, 2)?;
            let left = list_arg(name, &args, 0)?;
            let right = list_arg(name, &args, 1)?;
            let size = left.len().checked_add(right.len())
                .filter(|size| *size <= 1_000_000)
                .ok_or_else(|| RuntimeError { message: "collection exceeds the maximum item count".into() })?;
            let mut values = Vec::with_capacity(size);
            values.extend_from_slice(left);
            values.extend_from_slice(right);
            Ok(Value::List(Arc::new(values)))
        }
        "std.collections.slice" => {
            arity(name, &args, 3)?;
            let values = list_arg(name, &args, 0)?;
            let start = usize::try_from(integer_arg(name, &args, 1)?)
                .map_err(|_| RuntimeError { message: "slice start must be a non-negative integer".into() })?;
            let end = usize::try_from(integer_arg(name, &args, 2)?)
                .map_err(|_| RuntimeError { message: "slice end must be a non-negative integer".into() })?;
            if start > end || end > values.len() {
                return Err(RuntimeError { message: format!("slice range {start}..{end} is out of bounds for list length {}", values.len()) });
            }
            Ok(Value::List(Arc::new(values[start..end].to_vec())))
        }
        "std.time.is_leap_year" => {
            arity(name, &args, 1)?;
            let year = i32::try_from(integer_arg(name, &args, 0)?)
                .map_err(|_| RuntimeError { message: "year is outside the supported integer range".into() })?;
            Ok(Value::Boolean(crate::stdlib::time::is_leap_year(year)))
        }
        "std.time.days_in_month" => {
            arity(name, &args, 2)?;
            let year = i32::try_from(integer_arg(name, &args, 0)?)
                .map_err(|_| RuntimeError { message: "year is outside the supported integer range".into() })?;
            let month = u8::try_from(integer_arg(name, &args, 1)?)
                .map_err(|_| RuntimeError { message: "month must be between 1 and 12".into() })?;
            Ok(Value::Integer(crate::stdlib::time::days_in_month(year, month).unwrap_or(0) as i64))
        }
        "std.time.is_valid_date" => {
            arity(name, &args, 3)?;
            let year = i32::try_from(integer_arg(name, &args, 0)?)
                .map_err(|_| RuntimeError { message: "year is outside the supported integer range".into() })?;
            let month = u8::try_from(integer_arg(name, &args, 1)?)
                .map_err(|_| RuntimeError { message: "month must be between 1 and 12".into() })?;
            let day = u8::try_from(integer_arg(name, &args, 2)?)
                .map_err(|_| RuntimeError { message: "day must be between 1 and 31".into() })?;
            Ok(Value::Boolean(crate::stdlib::time::is_valid_date(year, month, day)))
        }
        "std.time.to_unix_seconds" => {
            arity(name, &args, 6)?;
            let year = i32::try_from(integer_arg(name, &args, 0)?)
                .map_err(|_| RuntimeError { message: "year is outside the supported integer range".into() })?;
            let month = u8::try_from(integer_arg(name, &args, 1)?)
                .map_err(|_| RuntimeError { message: "month must be between 1 and 12".into() })?;
            let day = u8::try_from(integer_arg(name, &args, 2)?)
                .map_err(|_| RuntimeError { message: "day must be between 1 and 31".into() })?;
            let hour = u8::try_from(integer_arg(name, &args, 3)?)
                .map_err(|_| RuntimeError { message: "hour must be between 0 and 23".into() })?;
            let minute = u8::try_from(integer_arg(name, &args, 4)?)
                .map_err(|_| RuntimeError { message: "minute must be between 0 and 59".into() })?;
            let second = u8::try_from(integer_arg(name, &args, 5)?)
                .map_err(|_| RuntimeError { message: "second must be between 0 and 59".into() })?;
            crate::stdlib::time::to_unix_seconds(crate::stdlib::time::UtcDateTime {
                year, month, day, hour, minute, second
            }).map(Value::Integer).map_err(|message| RuntimeError { message })
        }
        "std.encoding.hex_encode" => {
            arity(name, &args, 1)?;
            Ok(Value::String(crate::stdlib::encoding::hex_encode(string_arg(name, &args, 0)?.as_bytes())))
        }
        "std.encoding.hex_decode" => {
            arity(name, &args, 1)?;
            let decoded = crate::stdlib::encoding::hex_decode(string_arg(name, &args, 0)?)
                .map_err(|message| RuntimeError { message })?;
            String::from_utf8(decoded).map(Value::String)
                .map_err(|_| RuntimeError { message: "decoded hexadecimal bytes are not valid UTF-8 text".into() })
        }
        _ => Err(RuntimeError { message: format!("unknown Qorvexa standard-library function '{name}'") }),
    }
}

fn numeric_binary(lhs: Value, operator: &TokenKind, rhs: Value) -> Result<Value, RuntimeError> {
    if let (Value::Integer(a), Value::Integer(b)) = (&lhs, &rhs) {
        if (*operator == TokenKind::Slash || *operator == TokenKind::Percent) && *b == 0 {
            return Err(RuntimeError { message: if *operator == TokenKind::Slash { "division by zero" } else { "remainder by zero" }.into() });
        }
        let result = match operator {
            TokenKind::Minus => a.checked_sub(*b),
            TokenKind::Star => a.checked_mul(*b),
            TokenKind::Slash => a.checked_div(*b),
            TokenKind::Percent => a.checked_rem(*b),
            _ => None,
        };
        return result.map(Value::Integer).ok_or_else(|| RuntimeError {
            message: if *operator == TokenKind::Minus || *operator == TokenKind::Star || *operator == TokenKind::Slash || *operator == TokenKind::Percent {
                "integer overflow in arithmetic operation".into()
            } else {
                "unsupported arithmetic operation".into()
            },
        });
    }

    let (a, b) = match (lhs, rhs) {
        (Value::Integer(a), Value::Decimal(b)) => (a as f64, b),
        (Value::Decimal(a), Value::Integer(b)) => (a, b as f64),
        (Value::Decimal(a), Value::Decimal(b)) => (a, b),
        _ => return Err(RuntimeError { message: "arithmetic requires numeric values".into() }),
    };
    if (*operator == TokenKind::Slash || *operator == TokenKind::Percent) && b == 0.0 {
        return Err(RuntimeError { message: if *operator == TokenKind::Slash { "division by zero" } else { "remainder by zero" }.into() });
    }
    let result = match operator {
        TokenKind::Minus => a - b,
        TokenKind::Star => a * b,
        TokenKind::Slash => a / b,
        TokenKind::Percent => a % b,
        _ => return Err(RuntimeError { message: "unsupported arithmetic operation".into() }),
    };
    Ok(Value::Decimal(result))
}

fn compare(lhs: Value, operator: &TokenKind, rhs: Value) -> Result<Value, RuntimeError> {
    let ordering = match (&lhs, &rhs) {
        (Value::Integer(a), Value::Integer(b)) => a.partial_cmp(b),
        (Value::Decimal(a), Value::Decimal(b)) => a.partial_cmp(b),
        (Value::Integer(a), Value::Decimal(b)) => (*a as f64).partial_cmp(b),
        (Value::Decimal(a), Value::Integer(b)) => a.partial_cmp(&(*b as f64)),
        (Value::String(a), Value::String(b)) => a.partial_cmp(b),
        _ => return Err(RuntimeError { message: "comparison requires two numbers or two strings".into() }),
    }.ok_or_else(|| RuntimeError { message: "cannot compare unordered values".into() })?;

    let result = match operator {
        TokenKind::Greater => ordering.is_gt(),
        TokenKind::GreaterEqual => ordering.is_ge(),
        TokenKind::Less => ordering.is_lt(),
        TokenKind::LessEqual => ordering.is_le(),
        _ => false,
    };
    Ok(Value::Boolean(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn execute(source: &str) -> Result<Vec<String>, String> {
        let tokens = Lexer::new(source).scan_tokens().map_err(|e| e.message)?;
        let statements = Parser::new(tokens).parse().map_err(|e| e.message)?;
        Interpreter::new().run(&statements).map_err(|e| e.message)
    }

    #[test]
    fn constructs_imported_package_structures_and_package_local_structures() {
        let mut interpreter = Interpreter::new();
        interpreter.load_package_module("math", "struct Point { x: integer, y: integer } fn make(x) { return Point { x: x, y: 7 } }").unwrap();
        let tokens = Lexer::new("use math as arithmetic; let p = arithmetic.Point { x: 3, y: 4 }; print(p.x); print(arithmetic.make(9).y)").scan_tokens().unwrap();
        let statements = Parser::new(tokens).parse().unwrap();
        assert_eq!(interpreter.run_with_modules(&statements).unwrap(), vec!["3", "7"]);
    }

    #[test]
    fn registers_preparsed_package_ast_without_relexing_source() {
        let tokens = Lexer::new(
            "fn double(value: integer) -> integer { return value * 2 }",
        ).scan_tokens().unwrap();
        let declarations = Parser::new(tokens).parse().unwrap();
        let mut interpreter = Interpreter::new();
        interpreter.load_package_module_statements("math", &declarations).unwrap();

        let app = Parser::new(Lexer::new("use math; print(math.double(21))")
            .scan_tokens().unwrap()).parse().unwrap();
        assert_eq!(interpreter.run_with_modules(&app).unwrap(), vec!["42"]);
    }

    #[test]
    fn executes_cross_package_calls_and_imported_structures() {
        let mut interpreter = Interpreter::new();
        interpreter.load_package_module(
            "text",
            "struct Point { x: integer } fn double(value) { return value * 2 }",
        ).unwrap();
        interpreter.load_package_module(
            "math",
            "use text as words; fn quadruple(value) { return words.double(words.double(value)) } fn make(value) { return words.Point { x: value } }",
        ).unwrap();
        let tokens = Lexer::new(
            "use math; print(math.quadruple(3)); print(math.make(8).x)",
        ).scan_tokens().unwrap();
        let statements = Parser::new(tokens).parse().unwrap();
        assert_eq!(interpreter.run_with_modules(&statements).unwrap(), vec!["12", "8"]);
    }

    #[test]
    fn executes_remainder_and_expanded_standard_library() {
        let source = r#"
            use std.collections
            use std.time
            use std.strings
            use std.math
            let values = [1, 2, 2, 3]
            print(17 % 5)
            print(17.5 % 5)
            print(collections.length(values))
            print(collections.first(values))
            print(collections.last(values))
            print(collections.contains(values, 2))
            print(collections.push(values, 4))
            print(collections.concat(values, [5]))
            print(collections.reverse(values))
            print(collections.slice(values, 1, 3))
            print(time.is_leap_year(2000))
            print(time.days_in_month(2024, 2))
            print(time.is_valid_date(1900, 2, 29))
            print(time.to_unix_seconds(1970, 1, 1, 0, 0, 0))
            print(strings.to_upper("Qorvexa"))
            print(strings.to_lower("QORVEXA"))
            print(strings.index_of("a🙂b", "b"))
            print(strings.char_at("a🙂b", 1))
            print(strings.substring("a🙂bc", 1, 3))
            print(math.is_even(-4))
            print(math.abs(-12))
        "#;
        assert_eq!(execute(source).unwrap(), vec![
            "2", "2.5", "4", "1", "3", "true", "[1, 2, 2, 3, 4]",
            "[1, 2, 2, 3, 5]", "[3, 2, 2, 1]", "[2, 2]", "true",
            "29", "false", "0", "QORVEXA", "qorvexa", "2", "🙂", "🙂b",
            "true", "12"
        ]);
        assert!(execute("use std.collections; print(collections.first([]))").unwrap_err().contains("empty list"));
        assert!(execute("print(5 % 0)").unwrap_err().contains("remainder by zero"));
    }

    #[test]
    fn executes_namespaced_package_functions_and_local_helpers() {
        let mut interpreter = Interpreter::new();
        interpreter.load_package_module("math", "fn double(x) { return x * 2 } fn quadruple(x) { return double(double(x)) }").unwrap();
        let tokens = Lexer::new("use math; print(math.quadruple(3))").scan_tokens().unwrap();
        let statements = Parser::new(tokens).parse().unwrap();
        assert_eq!(interpreter.run_with_modules(&statements).unwrap(), vec!["12"]);
    }

    #[test]
    fn loads_function_modules_without_running_top_level_statements() {
        let mut interpreter = Interpreter::new();
        let source = r#"
            struct User { name: string }
            fn greet(user) { return "Hello " + user.name }
        "#;
        interpreter.load_function_module(source).unwrap();
        let value = Value::Struct {
            name: "User".into(),
            fields: Arc::new(vec![("name".into(), Value::String("JagX".into()))]),
        };
        assert_eq!(
            interpreter.call_function("greet", vec![value]).unwrap(),
            Value::String("Hello JagX".into())
        );
    }

    #[test]
    fn rejects_executable_top_level_module_statements_atomically() {
        let mut interpreter = Interpreter::new();
        let source = r#"fn safe() { return 1 } print("must not execute")"#;
        let error = interpreter.load_function_module(source).unwrap_err();
        assert!(error.message.contains("only top-level function and structure"));
        assert!(interpreter.call_function("safe", vec![]).unwrap_err().message.contains("undefined function"));
    }

    #[test]
    fn rejects_duplicate_module_symbols_and_bad_call_arity() {
        let mut interpreter = Interpreter::new();
        interpreter.load_function_module("fn one() { return 1 }").unwrap();
        assert!(interpreter.load_function_module("fn one() { return 2 }").unwrap_err().message.contains("already registered"));
        assert!(interpreter.call_function("one", vec![Value::Null]).unwrap_err().message.contains("expects 0 arguments"));
    }


    #[test]
    fn execution_limits_bound_steps_and_output() {
        let tokens = Lexer::new("while (true) { print(\"x\") }").scan_tokens().unwrap();
        let statements = Parser::new(tokens).parse().unwrap();
        let mut bounded = Interpreter::with_limits(ExecutionLimits {
            max_steps: 12,
            max_call_depth: 8,
            max_output_bytes: 4,
        });
        let error = bounded.run(&statements).unwrap_err();
        assert!(error.message.contains("output byte limit exceeded") || error.message.contains("execution step limit exceeded"));
        assert!(bounded.steps_used() <= 13);

        let tokens = Lexer::new("print(\"12345\")").scan_tokens().unwrap();
        let statements = Parser::new(tokens).parse().unwrap();
        let mut output_bounded = Interpreter::with_limits(ExecutionLimits {
            max_steps: 100,
            max_call_depth: 8,
            max_output_bytes: 4,
        });
        assert!(output_bounded.run(&statements).unwrap_err().message.contains("output byte limit exceeded"));
    }

    #[test]
    fn execution_limits_can_be_configured_for_step_budget() {
        let tokens = Lexer::new("while (true) {}").scan_tokens().unwrap();
        let statements = Parser::new(tokens).parse().unwrap();
        let mut interpreter = Interpreter::with_limits(ExecutionLimits {
            max_steps: 5,
            max_call_depth: 4,
            max_output_bytes: 64,
        });
        let error = interpreter.run(&statements).unwrap_err();
        assert!(error.message.contains("execution step limit exceeded"));
        assert!(interpreter.steps_used() <= 6);
    }

    #[test]
    fn prints_null_literal() {
        assert_eq!(execute("print(null)").unwrap(), vec!["null"]);
    }

    #[test]
    fn to_string_converts_values_for_string_operations() {
        assert_eq!(execute("print(to_string(42)); print(to_string(true)); print(to_string([1, 2])); print(to_string(null))").unwrap(), vec!["42", "true", "[1, 2]", "null"]);
    }

    #[test]
    fn type_of_reports_runtime_value_types() {
        assert_eq!(execute("print(type_of(7)); print(type_of(2.5)); print(type_of(\"hi\")); print(type_of(true)); print(type_of(null)); print(type_of([1, 2]))").unwrap(), vec!["integer", "decimal", "string", "boolean", "null", "list"]);
    }

    #[test]
    fn len_counts_unicode_characters_not_utf8_bytes() {
        assert_eq!(execute("print(len(\"Qorvexa\")); print(len(\"é🙂\"))").unwrap(), vec!["7", "2"]);
    }

    #[test]
    fn len_rejects_non_string_values() {
        assert!(execute("print(len(42))").unwrap_err().contains("len expects a string"));
    }

    #[test]
    fn evaluates_lists_and_indexing() {
        assert_eq!(execute("let values = [10, 20, 30]; print(values[0]); print(values[2]); print([1, \"two\", null])").unwrap(), vec!["10", "30", "[1, two, null]"]);
        assert!(execute("print([1][ -1 ])").unwrap_err().contains("out of bounds"));
        assert!(execute("print([1][true])").unwrap_err().contains("must be an integer"));
        assert!(execute("print(1[0])").unwrap_err().contains("requires a list"));
        assert_eq!(execute("print(len([1, 2, 3])); print(len([]))").unwrap(), vec!["3", "0"]);
    }

    #[test]
    fn constructs_structures_and_reads_nested_fields() {
        let source = "struct Profile { city: string } struct Student { name: string, profile: Profile, age: integer } let student = Student { age: 20, profile: Profile { city: \"Lagos\" }, name: \"Ada\" }; print(student.name); print(student.profile.city); print(student.age)";
        assert_eq!(execute(source).unwrap(), vec!["Ada", "Lagos", "20"]);
    }

    #[test]
    fn rejects_missing_and_unknown_structure_fields_at_runtime() {
        assert!(execute("struct Student { age: integer } print(Student { })").unwrap_err().contains("missing field"));
        assert!(execute("struct Student { age: integer } print(Student { age: 1, extra: 2 })").unwrap_err().contains("no field 'extra'"));
    }

    #[test]
    fn executes_arithmetic_and_print() {
        assert_eq!(execute("print(2 + 3 * 4)").unwrap(), vec!["14"]);
    }

    #[test]
    fn executes_variables_and_functions() {
        let output = execute("fn add(a, b) { return a + b } let total = add(8, 5); print(total)").unwrap();
        assert_eq!(output, vec!["13"]);
    }

    #[test]
    fn calls_namespaced_standard_library_functions_from_qorvexa_source() {
        let source = r#"
            print(std.math.factorial(5));
            print(std.math.gcd(24, 18));
            print(std.strings.reverse("Qorvexa"));
            print(std.strings.length("é🙂"));
            print(std.strings.split("red,blue", ","));
            print(std.encoding.hex_encode("Hi"));
            print(std.encoding.hex_decode("4869"));
        "#;
        assert_eq!(execute(source).unwrap(), vec![
            "120", "6", "axevroQ", "2", "[red, blue]", "4869", "Hi"
        ]);
    }

    #[test]
    fn standard_library_reports_argument_and_range_errors() {
        assert!(execute("print(std.math.factorial(-1))").unwrap_err().contains("0 to 34"));
        assert!(execute("print(std.strings.reverse(42))").unwrap_err().contains("must be a string"));
        assert!(execute("print(std.math.checked_div(5, 0))").unwrap_err().contains("division"));
        assert!(execute("print(std.strings.repeat(\"x\", -1))").unwrap_err().contains("non-negative"));
        assert!(execute("print(std.encoding.hex_decode(\"ff\"))").unwrap_err().contains("not valid UTF-8"));
    }

    #[test]
    fn reports_division_by_zero() {
        assert!(execute("print(8 / 0)").unwrap_err().contains("division by zero"));
    }


    #[test]
    fn reports_integer_overflow() {
        let error = execute("print(9223372036854775807 + 1)").unwrap_err();
        assert!(error.contains("integer overflow"));
    }

    #[test]
    fn reports_immutable_parameter_assignment() {
        let error = execute("fn update(value) { value = 2 } update(1)").unwrap_err();
        assert!(error.contains("immutable variable"));
    }

    #[test]
    fn executes_mutable_assignment_and_loop() {
        let source = "mut n = 0; while (n < 3) { print(n); n = n + 1; }";
        assert_eq!(execute(source).unwrap(), vec!["0", "1", "2"]);
    }

    #[test]
    fn rejects_assignment_to_immutable_variable() {
        let error = execute("let n = 1; n = 2").unwrap_err();
        assert!(error.contains("immutable variable"));
    }

    #[test]
    fn executes_if_else_and_skips_false_loop() {
        let source = "if (true) { print(1) } else { print(2) } while (false) { print(3) }";
        assert_eq!(execute(source).unwrap(), vec!["1"]);
    }

    #[test]
    fn mutates_top_level_and_nested_structure_fields() {
        let source = "struct Profile { city: string } struct Student { age: integer, profile: Profile } mut student = Student { age: 20, profile: Profile { city: \"Lagos\" } }; student.age = 21; student.profile.city = \"Abuja\"; print(student.age); print(student.profile.city)";
        assert_eq!(execute(source).unwrap(), vec!["21", "Abuja"]);
        assert!(execute("struct Student { age: integer } let student = Student { age: 20 }; student.age = 21").unwrap_err().contains("immutable variable"));
        assert!(execute("struct Student { age: integer } mut student = Student { age: 20 }; student.missing = 21").unwrap_err().contains("no field 'missing'"));
    }


    #[test]
    fn executes_enum_variants_and_exhaustive_match() {
        let source = "enum State { Offline, Connecting, Online } let current = State.Online; match current { State.Offline => print(\"offline\"), State.Connecting => print(\"connecting\"), State.Online => print(\"online\") }";
        assert_eq!(execute(source).unwrap(), vec!["online"]);
        let wildcard = "enum State { Offline, Online } match State.Offline { State.Online => print(1), _ => print(0) }";
        assert_eq!(execute(wildcard).unwrap(), vec!["0"]);
    }
    #[test]
    fn evaluates_logical_operators_with_short_circuit_semantics() {
        assert_eq!(execute("print(true && false); print(false || true); print(true || false && false)").unwrap(), vec!["false", "true", "true"]);
        assert_eq!(execute("print(false && (1 / 0 == 0)); print(true || (1 / 0 == 0))").unwrap(), vec!["false", "true"]);
        assert!(execute("print(1 && true)").unwrap_err().contains("requires boolean operands"));
    }

}
