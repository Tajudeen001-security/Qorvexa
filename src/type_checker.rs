use crate::lexer::TokenKind;
use crate::parser::{Expr, Stmt};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Type {
    Integer,
    Decimal,
    String,
    Boolean,
    Null,
    List(Box<Type>),
    Struct(String),
    Unknown,
}

impl Type {
    fn name(&self) -> String {
        match self {
            Type::Integer => "integer".into(),
            Type::Decimal => "decimal".into(),
            Type::String => "string".into(),
            Type::Boolean => "boolean".into(),
            Type::Null => "null".into(),
            Type::List(element) => format!("list<{}>", element.name()),
            Type::Struct(name) => name.clone(),
            Type::Unknown => "unknown".into(),
        }
    }

    fn numeric(&self) -> bool {
        matches!(self, Type::Integer | Type::Decimal)
    }

    fn compatible(&self, other: &Type) -> bool {
        match (self, other) {
            (Type::Unknown, _) | (_, Type::Unknown) => true,
            (Type::Decimal, Type::Integer) => true,
            (Type::List(a), Type::List(b)) => a.compatible(b),
            _ => self == other,
        }
    }

    fn merge(left: Type, right: Type) -> Result<Type, TypeError> {
        if left == Type::Unknown { return Ok(right); }
        if right == Type::Unknown { return Ok(left); }
        if left == Type::Decimal && right == Type::Integer { return Ok(Type::Decimal); }
        if left == Type::Integer && right == Type::Decimal { return Ok(Type::Decimal); }
        match (left, right) {
            (Type::List(a), Type::List(b)) => Ok(Type::List(Box::new(Type::merge(*a, *b)?))),
            (a, b) if a == b => Ok(a),
            (a, b) => Err(TypeError {
                message: format!("list elements must have compatible types, got {} and {}", a.name(), b.name()),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeError {
    pub message: String,
}

#[derive(Clone)]
struct BindingType {
    ty: Type,
    mutable: bool,
}

fn statements_guarantee_return(statements: &[Stmt]) -> bool {
    statements.iter().any(statement_guarantees_return)
}

fn statement_guarantees_return(statement: &Stmt) -> bool {
    match statement {
        Stmt::Return(_) => true,
        Stmt::Block(statements) => statements_guarantee_return(statements),
        Stmt::If { then_branch, else_branch: Some(else_branch), .. } => {
            statement_guarantees_return(then_branch) && statement_guarantees_return(else_branch)
        }
        _ => false,
    }
}

pub struct TypeChecker {
    scopes: Vec<HashMap<String, BindingType>>,
    functions: HashMap<String, Vec<Type>>,
    return_types: HashMap<String, Type>,
    structures: HashMap<String, HashMap<String, Type>>,
    current_return_type: Option<Type>,
    function_depth: usize,
}

impl TypeChecker {
    pub fn new() -> Self {
        Self {
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            return_types: HashMap::new(),
            structures: HashMap::new(),
            current_return_type: None,
            function_depth: 0,
        }
    }

    /// Register function and structure signatures from already-parsed package modules.
    /// Package-local structure annotations are resolved in their package namespace.
    pub fn register_package_modules(
        &mut self,
        modules: &[(String, Vec<Stmt>)],
    ) -> Result<(), TypeError> {
        for (package, statements) in modules {
            if package.is_empty() || package == "std" {
                return Err(TypeError { message: format!("invalid package type namespace '{package}'") });
            }
            for statement in statements {
                if let Stmt::Struct { name, .. } = statement {
                    let qualified = format!("{package}.{name}");
                    if self.structures.contains_key(&qualified) {
                        return Err(TypeError { message: format!("package structure '{qualified}' is registered more than once") });
                    }
                    self.structures.insert(qualified, HashMap::new());
                }
            }
        }

        for (package, statements) in modules {
            for statement in statements {
                if let Stmt::Struct { name, fields } = statement {
                    let qualified = format!("{package}.{name}");
                    let mut resolved = HashMap::new();
                    for (field, annotation) in fields {
                        if resolved.contains_key(field) {
                            return Err(TypeError { message: format!("field '{field}' is declared more than once in package structure '{qualified}'") });
                        }
                        let ty = self.parse_package_type(package, annotation, &format!("as field '{field}' of package structure '{qualified}'"))?;
                        resolved.insert(field.clone(), ty);
                    }
                    self.structures.insert(qualified, resolved);
                }
            }
        }

        for (package, statements) in modules {
            for statement in statements {
                if let Stmt::Function { name, parameter_types, return_type, .. } = statement {
                    let qualified = format!("{package}.{name}");
                    if self.functions.contains_key(&qualified) {
                        return Err(TypeError { message: format!("package function '{qualified}' is registered more than once") });
                    }
                    let mut parameters = Vec::with_capacity(parameter_types.len());
                    for annotation in parameter_types {
                        parameters.push(match annotation.as_deref() {
                            None => Type::Unknown,
                            Some(annotation) => self.parse_package_type(package, annotation, &format!("as a parameter of package function '{qualified}'"))?,
                        });
                    }
                    let result = match return_type.as_deref() {
                        None => Type::Unknown,
                        Some(annotation) => self.parse_package_type(package, annotation, &format!("as the return type of package function '{qualified}'"))?,
                    };
                    self.functions.insert(qualified.clone(), parameters);
                    self.return_types.insert(qualified, result);
                }
            }
        }
        Ok(())
    }

    fn parse_package_type(&self, package: &str, name: &str, context: &str) -> Result<Type, TypeError> {
        if let Some(element) = name.strip_prefix("list<").and_then(|value| value.strip_suffix('>')) {
            if element.is_empty() {
                return Err(TypeError { message: format!("list type requires an element type {context}") });
            }
            return Ok(Type::List(Box::new(self.parse_package_type(package, element, context)?)));
        }
        if matches!(name, "integer" | "decimal" | "string" | "boolean" | "null") {
            return self.parse_type(name, context);
        }
        if self.structures.contains_key(name) || name.contains('.') {
            return self.parse_type(name, context);
        }
        self.parse_type(&format!("{package}.{name}"), context)
    }

    /// Type-check every package module in its own local namespace while exposing
    /// the complete graph's qualified signatures for cross-package calls.
    pub fn check_package_modules(
        modules: &[(String, Vec<Stmt>)],
    ) -> Result<(), TypeError> {
        for (package, statements) in modules {
            let mut checker = TypeChecker::new();
            checker.register_package_modules(modules)?;
            checker.check(statements).map_err(|error| TypeError {
                message: format!("package '{package}': {}", error.message),
            })?;
        }
        Ok(())
    }

    pub fn check(&mut self, statements: &[Stmt]) -> Result<(), TypeError> {
        // Register all structure names before resolving fields so declarations can
        // refer to structures declared later in the same module.
        for statement in statements {
            if let Stmt::Struct { name, .. } = statement {
                if self.structures.insert(name.clone(), HashMap::new()).is_some() {
                    return Err(TypeError { message: format!("structure '{name}' is declared more than once") });
                }
            }
        }
        for statement in statements {
            if let Stmt::Struct { name, fields } = statement {
                let mut resolved = HashMap::new();
                for (field, annotation) in fields {
                    if resolved.contains_key(field) {
                        return Err(TypeError { message: format!("field '{field}' is declared more than once in structure '{name}'") });
                    }
                    let ty = self.parse_type(annotation, &format!("as field '{field}' of structure '{name}'"))?;
                    resolved.insert(field.clone(), ty);
                }
                self.structures.insert(name.clone(), resolved);
            }
        }
        for statement in statements {
            if let Stmt::Function { name, parameter_types, return_type, .. } = statement {
                let mut types = Vec::with_capacity(parameter_types.len());
                for annotation in parameter_types {
                    types.push(match annotation.as_deref() {
                        None => Type::Unknown,
                        Some(annotation) => self.parse_type(annotation, &format!("as parameter type of function '{name}'"))?,
                    });
                }
                self.functions.insert(name.clone(), types);
                let return_type = match return_type.as_deref() {
                    Some(annotation) => self.parse_type(annotation, &format!("as return type of function '{name}'"))?,
                    None => Type::Unknown,
                };
                self.return_types.insert(name.clone(), return_type);
            }
        }
        for statement in statements {
            self.check_statement(statement)?;
        }
        Ok(())
    }

    fn check_statement(&mut self, statement: &Stmt) -> Result<(), TypeError> {
        match statement {
            Stmt::Struct { .. } => {},
            Stmt::Let { name, mutable, type_annotation, initializer } => {
                let inferred = self.infer(initializer)?;
                let ty = if let Some(annotation) = type_annotation {
                    let expected = self.parse_type(annotation, &format!("as the type of variable '{name}'"))?;
                    if !expected.compatible(&inferred) {
                        return Err(TypeError { message: format!(
                            "type mismatch: variable '{name}' is declared as {}, but its initializer has type {}",
                            expected.name(), inferred.name()
                        ) });
                    }
                    expected
                } else {
                    inferred
                };
                let scope = self.scopes.last_mut().expect("type checker always has a scope");
                if scope.contains_key(name) {
                    return Err(TypeError { message: format!("'{name}' is already declared in this scope") });
                }
                scope.insert(name.clone(), BindingType { ty, mutable: *mutable });
            }
            Stmt::Print(expr) | Stmt::Expression(expr) => { self.infer(expr)?; }
            Stmt::Block(statements) => {
                self.scopes.push(HashMap::new());
                for statement in statements {
                    if let Err(error) = self.check_statement(statement) {
                        self.scopes.pop();
                        return Err(error);
                    }
                }
                self.scopes.pop();
            }
            Stmt::If { condition, then_branch, else_branch } => {
                self.check_boolean_condition(condition, "if")?;
                self.check_statement(then_branch)?;
                if let Some(branch) = else_branch { self.check_statement(branch)?; }
            }
            Stmt::While { condition, body } => {
                self.check_boolean_condition(condition, "while")?;
                self.check_statement(body)?;
            }
            Stmt::Function { name, parameters, parameter_types, return_type, body } => {
                // Resolve all annotations before entering the function scope so a
                // malformed signature cannot leave this checker in a nested state.
                let function_return_type = match return_type.as_deref() {
                    Some(annotation) => Some(self.parse_type(annotation, &format!("as return type of function '{name}'"))?),
                    None => None,
                };
                let mut resolved_parameters = Vec::with_capacity(parameters.len());
                let mut parameter_names = std::collections::HashSet::new();
                for (index, parameter) in parameters.iter().enumerate() {
                    if !parameter_names.insert(parameter) {
                        return Err(TypeError { message: format!("function '{name}' declares parameter '{parameter}' more than once") });
                    }
                    let ty = match parameter_types.get(index).and_then(|value| value.as_deref()) {
                        None => Type::Unknown,
                        Some(annotation) => self.parse_type(annotation, &format!("as parameter type of function '{name}'"))?,
                    };
                    resolved_parameters.push((parameter.clone(), ty));
                }

                let previous_return_type = self.current_return_type.clone();
                let previous_function_depth = self.function_depth;
                self.current_return_type = function_return_type;
                self.function_depth = previous_function_depth + 1;
                self.scopes.push(HashMap::new());
                for (parameter, ty) in resolved_parameters {
                    self.scopes.last_mut().unwrap().insert(parameter, BindingType {
                        ty,
                        mutable: false,
                    });
                }
                for statement in body {
                    if let Err(error) = self.check_statement(statement) {
                        self.scopes.pop();
                        self.current_return_type = previous_return_type;
                        self.function_depth = previous_function_depth;
                        return Err(error);
                    }
                }
                if let Some(expected) = self.current_return_type.clone() {
                    if expected != Type::Null && expected != Type::Unknown && !statements_guarantee_return(body) {
                        self.scopes.pop();
                        self.current_return_type = previous_return_type;
                        self.function_depth = previous_function_depth;
                        return Err(TypeError { message: format!(
                            "function '{name}' must return {} on every path",
                            expected.name()
                        ) });
                    }
                }
                self.scopes.pop();
                self.current_return_type = previous_return_type;
                self.function_depth = previous_function_depth;
            }
            Stmt::Return(value) => {
                if self.function_depth == 0 {
                    return Err(TypeError { message: "'return' can only be used inside a function".into() });
                }
                let actual = if let Some(expr) = value { self.infer(expr)? } else { Type::Null };
                if let Some(expected) = &self.current_return_type {
                    if !expected.compatible(&actual) {
                        return Err(TypeError { message: format!(
                            "return type mismatch: function expects {}, got {}",
                            expected.name(), actual.name()
                        ) });
                    }
                }
            }
        }
        Ok(())
    }

    fn check_boolean_condition(&mut self, condition: &Expr, construct: &str) -> Result<(), TypeError> {
        let actual = self.infer(condition)?;
        if actual != Type::Boolean && actual != Type::Unknown {
            return Err(TypeError { message: format!(
                "{construct} condition must be boolean, got {}",
                actual.name()
            ) });
        }
        Ok(())
    }

    fn parse_type(&self, name: &str, context: &str) -> Result<Type, TypeError> {
        if let Some(element_name) = name.strip_prefix("list<").and_then(|value| value.strip_suffix('>')) {
            if element_name.is_empty() {
                return Err(TypeError { message: format!("list type requires an element type {context}") });
            }
            return Ok(Type::List(Box::new(self.parse_type(element_name, context)?)));
        }
        match name {
            "integer" => Ok(Type::Integer),
            "decimal" => Ok(Type::Decimal),
            "string" => Ok(Type::String),
            "boolean" => Ok(Type::Boolean),
            "null" => Ok(Type::Null),
            structure if self.structures.contains_key(structure) => Ok(Type::Struct(structure.to_string())),
            other => Err(TypeError { message: format!("unknown type '{other}' {context}") }),
        }
    }

    fn infer(&mut self, expr: &Expr) -> Result<Type, TypeError> {
        match expr {
            Expr::Integer(_) => Ok(Type::Integer),
            Expr::Decimal(_) => Ok(Type::Decimal),
            Expr::String(_) => Ok(Type::String),
            Expr::Boolean(_) => Ok(Type::Boolean),
            Expr::Null => Ok(Type::Null),
            Expr::List(elements) => {
                let mut element_type = Type::Unknown;
                for element in elements {
                    element_type = Type::merge(element_type, self.infer(element)?)?;
                }
                Ok(Type::List(Box::new(element_type)))
            }
            Expr::Get { object, name } => {
                match self.infer(object)? {
                    Type::Struct(struct_name) => self.structures.get(&struct_name)
                        .and_then(|fields| fields.get(name))
                        .cloned()
                        .ok_or_else(|| TypeError { message: format!("structure '{struct_name}' has no field '{name}'") }),
                    Type::Unknown => Ok(Type::Unknown),
                    other => Err(TypeError { message: format!("field access requires a structure, got {}", other.name()) }),
                }
            }
            Expr::SetField { root, path, value } => {
                let value_type = self.infer(value)?;
                let (mut target_type, mutable) = self.lookup(root)
                    .map(|binding| (binding.ty.clone(), binding.mutable))
                    .ok_or_else(|| TypeError { message: format!("cannot assign a field of undefined variable '{root}'") })?;
                if !mutable {
                    return Err(TypeError { message: format!("cannot modify fields through immutable variable '{root}'; declare it with 'mut'") });
                }
                for field in path {
                    target_type = match target_type {
                        Type::Struct(ref structure_name) => self.structures.get(structure_name)
                            .and_then(|fields| fields.get(field))
                            .cloned()
                            .ok_or_else(|| TypeError { message: format!("structure '{}' has no field '{field}'", structure_name) })?,
                        other => return Err(TypeError { message: format!("field assignment requires a structure before '{field}', got {}", other.name()) }),
                    };
                }
                if !target_type.compatible(&value_type) {
                    return Err(TypeError { message: format!(
                        "field assignment expects {}, got {}", target_type.name(), value_type.name()
                    ) });
                }
                Ok(value_type)
            }
            Expr::StructInit { name, fields } => {
                let expected_fields = self.structures.get(name).cloned()
                    .ok_or_else(|| TypeError { message: format!("unknown structure '{name}'") })?;
                let enum_namespace = expected_fields.len() == fields.len()
                    && expected_fields.values().all(|field_type| field_type == &Type::Struct(name.clone()))
                    && fields.iter().all(|(field_name, value)| {
                        matches!(value, Expr::String(tag) if tag == &format!("{name}.{field_name}"))
                    });
                let mut seen = std::collections::HashSet::new();
                for (field_name, value) in fields {
                    if !seen.insert(field_name) {
                        return Err(TypeError { message: format!("structure initializer field '{field_name}' is provided more than once") });
                    }
                    let actual = self.infer(value)?;
                    let expected = expected_fields.get(field_name).ok_or_else(|| TypeError {
                        message: format!("structure '{name}' has no field '{field_name}'"),
                    })?;
                    // Enum namespaces lower to a structure of qualified string tags.
                    // Their declared field types preserve the enum identity for checking,
                    // while the interpreter/VM keep the compact string runtime representation.
                    if !enum_namespace && !expected.compatible(&actual) {
                        return Err(TypeError { message: format!(
                            "field '{field_name}' of structure '{name}' expects {}, got {}",
                            expected.name(), actual.name()
                        ) });
                    }
                }
                for field_name in expected_fields.keys() {
                    if !seen.contains(field_name) {
                        return Err(TypeError { message: format!("missing field '{field_name}' in initializer for structure '{name}'") });
                    }
                }
                Ok(Type::Struct(name.clone()))
            }
            Expr::Index { collection, index } => {
                let collection_type = self.infer(collection)?;
                let index_type = self.infer(index)?;
                if index_type != Type::Integer && index_type != Type::Unknown {
                    return Err(TypeError { message: format!("list index must be an integer, got {}", index_type.name()) });
                }
                match collection_type {
                    Type::List(element_type) => Ok(*element_type),
                    Type::Unknown => Ok(Type::Unknown),
                    other => Err(TypeError { message: format!("indexing requires a list, got {}", other.name()) }),
                }
            }
            Expr::Variable(name) => self.lookup(name).map(|binding| binding.ty.clone()).ok_or_else(|| TypeError {
                message: format!("cannot infer type of undefined variable '{name}'"),
            }),
            Expr::Grouping(inner) => self.infer(inner),
            Expr::Assign { name, value } => {
                let value_type = self.infer(value)?;
                let binding = self.scopes.iter_mut().rev()
                    .find_map(|scope| scope.get_mut(name))
                    .ok_or_else(|| TypeError {
                        message: format!("cannot infer assignment to undefined variable '{name}'"),
                    })?;
                if !binding.mutable {
                    return Ok(value_type);
                }
                if binding.ty == Type::Integer && value_type == Type::Decimal {
                    // A mutable integer binding widens permanently when assigned a decimal.
                    binding.ty = Type::Decimal;
                } else if !binding.ty.compatible(&value_type) {
                    return Err(TypeError { message: format!(
                        "type mismatch assigning {} to variable '{name}' of type {}",
                        value_type.name(), binding.ty.name()
                    ) });
                }
                Ok(value_type)
            }
            Expr::Unary { operator, right } => {
                let ty = self.infer(right)?;
                match operator {
                    TokenKind::Minus if ty == Type::Unknown || ty.numeric() => Ok(ty),
                    TokenKind::Minus => Err(TypeError { message: format!("unary '-' requires a number, got {}", ty.name()) }),
                    TokenKind::Bang if ty == Type::Unknown || ty == Type::Boolean => Ok(Type::Boolean),
                    TokenKind::Bang => Err(TypeError { message: format!(
                        "unary '!' requires a boolean, got {}",
                        ty.name()
                    ) }),
                    _ => Ok(Type::Unknown),
                }
            }
            Expr::Binary { left, operator, right } => {
                let lhs = self.infer(left)?;
                let rhs = self.infer(right)?;
                use TokenKind::*;
                match operator {
                    AndAnd | OrOr => {
                        for (side, ty) in [("left", &lhs), ("right", &rhs)] {
                            if *ty != Type::Boolean && *ty != Type::Unknown {
                                return Err(TypeError { message: format!(
                                    "logical operator '{}' requires boolean operands; {side} operand has type {}",
                                    if *operator == AndAnd { "&&" } else { "||" }, ty.name()
                                ) });
                            }
                        }
                        Ok(Type::Boolean)
                    }
                    Plus if lhs == Type::Unknown || rhs == Type::Unknown => Ok(Type::Unknown),
                    Plus if lhs == Type::String || rhs == Type::String => Ok(Type::String),
                    Plus if lhs.numeric() && rhs.numeric() => Ok(if lhs == Type::Decimal || rhs == Type::Decimal { Type::Decimal } else { Type::Integer }),
                    Plus => Err(TypeError { message: format!("'+' requires numbers or a string operand, got {} and {}", lhs.name(), rhs.name()) }),
                    Minus | Star | Slash | Percent if lhs == Type::Unknown || rhs == Type::Unknown => Ok(Type::Unknown),
                    Minus | Star | Slash | Percent if lhs.numeric() && rhs.numeric() => Ok(if lhs == Type::Decimal || rhs == Type::Decimal || (*operator == Slash) {
                        if *operator == Slash && lhs == Type::Integer && rhs == Type::Integer { Type::Integer } else { Type::Decimal }
                    } else { Type::Integer }),
                    Minus | Star | Slash | Percent => Err(TypeError { message: "arithmetic operators require numeric operands".into() }),
                    Greater | GreaterEqual | Less | LessEqual => {
                        if lhs == Type::Unknown || rhs == Type::Unknown || (lhs.numeric() && rhs.numeric()) || (lhs == Type::String && rhs == Type::String) {
                            Ok(Type::Boolean)
                        } else {
                            Err(TypeError { message: format!("comparison requires two numbers or two strings, got {} and {}", lhs.name(), rhs.name()) })
                        }
                    }
                    EqualEqual | BangEqual => {
                        if lhs.compatible(&rhs) || rhs.compatible(&lhs) {
                            Ok(Type::Boolean)
                        } else {
                            Err(TypeError { message: format!(
                                "equality comparison requires compatible types, got {} and {}",
                                lhs.name(), rhs.name()
                            ) })
                        }
                    },
                    _ => Ok(Type::Unknown),
                }
            }
            Expr::Call { callee, arguments } => {
                if let Some(name) = qualified_callee_name(callee) {
                    if name.starts_with("std.") {
                        if name.starts_with("std.collections.") {
                            let expected_arity = match name.as_str() {
                                "std.collections.length" | "std.collections.is_empty" |
                                "std.collections.first" | "std.collections.last" |
                                "std.collections.reverse" => 1,
                                "std.collections.contains" | "std.collections.push" |
                                "std.collections.concat" => 2,
                                "std.collections.slice" => 3,
                                _ => return Err(TypeError { message: format!("unknown Qorvexa standard-library function '{name}'") }),
                            };
                            if arguments.len() != expected_arity {
                                return Err(TypeError { message: format!(
                                    "{name} expects {expected_arity} arguments, received {}", arguments.len()
                                ) });
                            }
                            let argument_types = arguments.iter()
                                .map(|argument| self.infer(argument))
                                .collect::<Result<Vec<_>, _>>()?;
                            let element_type = match &argument_types[0] {
                                Type::List(element) => Some((**element).clone()),
                                Type::Unknown => None,
                                other => return Err(TypeError { message: format!(
                                    "argument 1 of {name} must be a list, got {}", other.name()
                                ) }),
                            };
                            match name.as_str() {
                                "std.collections.length" => return Ok(Type::Integer),
                                "std.collections.is_empty" => return Ok(Type::Boolean),
                                "std.collections.first" | "std.collections.last" => {
                                    return Ok(element_type.unwrap_or(Type::Unknown));
                                }
                                "std.collections.reverse" | "std.collections.slice" => {
                                    if name == "std.collections.slice" {
                                        for index in 1..3 {
                                            if argument_types[index] != Type::Integer && argument_types[index] != Type::Unknown {
                                                return Err(TypeError { message: format!(
                                                    "argument {} of {name} must be integer, got {}", index + 1, argument_types[index].name()
                                                ) });
                                            }
                                        }
                                    }
                                    return Ok(argument_types[0].clone());
                                }
                                "std.collections.contains" => {
                                    if let Some(expected) = element_type {
                                        let actual = &argument_types[1];
                                        if !expected.compatible(actual) && !actual.compatible(&expected) {
                                            return Err(TypeError { message: format!(
                                                "argument 2 of {name} must be compatible with list element type {}, got {}",
                                                expected.name(), actual.name()
                                            ) });
                                        }
                                    }
                                    return Ok(Type::Boolean);
                                }
                                "std.collections.push" => {
                                    let merged = match element_type {
                                        Some(element) => Type::merge(element, argument_types[1].clone())?,
                                        None => argument_types[1].clone(),
                                    };
                                    return Ok(Type::List(Box::new(merged)));
                                }
                                "std.collections.concat" => {
                                    let other_element = match &argument_types[1] {
                                        Type::List(element) => (**element).clone(),
                                        Type::Unknown => Type::Unknown,
                                        other => return Err(TypeError { message: format!(
                                            "argument 2 of {name} must be a list, got {}", other.name()
                                        ) }),
                                    };
                                    let merged = match element_type {
                                        Some(element) => Type::merge(element, other_element)?,
                                        None => other_element,
                                    };
                                    return Ok(Type::List(Box::new(merged)));
                                }
                                _ => unreachable!("all supported collection functions handled"),
                            }
                        }
                        let result_type = match name.as_str() {
                            "std.math.checked_add" | "std.math.checked_sub" | "std.math.checked_mul" |
                            "std.math.checked_div" | "std.math.gcd" | "std.math.lcm" |
                            "std.math.factorial" | "std.math.pow_i64" |
                            "std.math.abs" | "std.math.min" | "std.math.max" |
                            "std.strings.byte_length" | "std.strings.length" |
                            "std.strings.index_of" | "std.time.days_in_month" |
                            "std.time.to_unix_seconds" => Type::Integer,
                            "std.math.clamp" => Type::Decimal,
                            "std.math.approximately_equal" | "std.math.is_even" | "std.math.is_odd" |
                            "std.strings.is_empty" | "std.strings.contains" |
                            "std.strings.starts_with" | "std.strings.ends_with" |
                            "std.time.is_leap_year" | "std.time.is_valid_date" => Type::Boolean,
                            "std.strings.split" | "std.strings.split_whitespace" => Type::List(Box::new(Type::String)),
                            "std.strings.trim" | "std.strings.reverse" | "std.strings.replace" |
                            "std.strings.repeat" | "std.strings.to_upper" | "std.strings.to_lower" |
                            "std.strings.char_at" | "std.strings.substring" |
                            "std.encoding.hex_encode" | "std.encoding.hex_decode" => Type::String,
                            _ => return Err(TypeError { message: format!("unknown Qorvexa standard-library function '{name}'") }),
                        };
                        let expected_arity = match name.as_str() {
                            "std.math.checked_add" | "std.math.checked_sub" | "std.math.checked_mul" |
                            "std.math.checked_div" | "std.math.gcd" | "std.math.lcm" |
                            "std.math.pow_i64" | "std.math.min" | "std.math.max" |
                            "std.strings.contains" | "std.strings.starts_with" |
                            "std.strings.ends_with" | "std.strings.split" |
                            "std.strings.index_of" | "std.strings.char_at" => 2,
                            "std.time.days_in_month" => 2,
                            "std.time.is_valid_date" => 3,
                            "std.time.to_unix_seconds" => 6,
                            "std.math.factorial" | "std.strings.byte_length" | "std.strings.length" |
                            "std.strings.is_empty" | "std.strings.trim" | "std.strings.reverse" |
                            "std.strings.split_whitespace" | "std.strings.to_upper" |
                            "std.strings.to_lower" | "std.encoding.hex_encode" |
                            "std.encoding.hex_decode" | "std.math.abs" |
                            "std.math.is_even" | "std.math.is_odd" |
                            "std.time.is_leap_year" => 1,
                            "std.math.clamp" | "std.math.approximately_equal" |
                            "std.strings.replace" | "std.strings.substring" => 3,
                            "std.strings.repeat" => 2,
                            _ => 0,
                        };
                        if arguments.len() != expected_arity {
                            return Err(TypeError { message: format!(
                                "{name} expects {expected_arity} arguments, received {}", arguments.len()
                            ) });
                        }
                        let argument_types = arguments.iter()
                            .map(|argument| self.infer(argument))
                            .collect::<Result<Vec<_>, _>>()?;
                        for (index, actual) in argument_types.iter().enumerate() {
                            let expected = match name.as_str() {
                                "std.math.checked_add" | "std.math.checked_sub" | "std.math.checked_mul" |
                                "std.math.checked_div" | "std.math.gcd" | "std.math.lcm" |
                                "std.math.factorial" | "std.math.pow_i64" |
                                "std.math.abs" | "std.math.min" | "std.math.max" |
                                "std.math.is_even" | "std.math.is_odd" |
                                "std.time.is_leap_year" | "std.time.days_in_month" |
                                "std.time.is_valid_date" | "std.time.to_unix_seconds" => "integer",
                                "std.math.clamp" | "std.math.approximately_equal" => "numeric",
                                "std.strings.repeat" if index == 1 => "integer",
                                "std.strings.char_at" if index == 1 => "integer",
                                "std.strings.substring" if index > 0 => "integer",
                                _ => "string",
                            };
                            let compatible = match expected {
                                "integer" => matches!(actual, Type::Integer | Type::Unknown),
                                "string" => matches!(actual, Type::String | Type::Unknown),
                                "numeric" => matches!(actual, Type::Integer | Type::Decimal | Type::Unknown),
                                _ => false,
                            };
                            if !compatible {
                                return Err(TypeError { message: format!(
                                    "argument {} of {name} must be {expected}, got {}", index + 1, actual.name()
                                ) });
                            }
                        }
                        return Ok(result_type);
                    }
                    if matches!(callee.as_ref(), Expr::Variable(_)) && name == "to_string" {
                        if arguments.len() != 1 {
                            return Err(TypeError { message: format!("to_string expects 1 argument, received {}", arguments.len()) });
                        }
                        self.infer(&arguments[0])?;
                        return Ok(Type::String);
                    }
                    if name == "type_of" {
                        if arguments.len() != 1 {
                            return Err(TypeError { message: format!("type_of expects 1 argument, received {}", arguments.len()) });
                        }
                        self.infer(&arguments[0])?;
                        return Ok(Type::String);
                    }
                    if name == "len" {
                        if arguments.len() != 1 {
                            return Err(TypeError { message: format!("len expects 1 argument, received {}", arguments.len()) });
                        }
                        let argument_type = self.infer(&arguments[0])?;
                        if !matches!(argument_type, Type::String | Type::List(_) | Type::Unknown) {
                            return Err(TypeError { message: format!("len expects a string or list, got {}", argument_type.name()) });
                        }
                        return Ok(Type::Integer);
                    }
                    if let Some(parameter_types) = self.functions.get(&name).cloned() {
                        if parameter_types.len() != arguments.len() {
                            return Err(TypeError { message: format!("function '{name}' expects {} argument(s), received {}", parameter_types.len(), arguments.len()) });
                        }
                        for (index, (expected, argument)) in parameter_types.iter().zip(arguments).enumerate() {
                            let actual = self.infer(argument)?;
                            if !expected.compatible(&actual) {
                                return Err(TypeError { message: format!("argument {} of function '{name}' expects {}, got {}", index + 1, expected.name(), actual.name()) });
                            }
                        }
                        return Ok(self.return_types.get(&name).cloned().unwrap_or(Type::Unknown));
                    }
                }
                Ok(Type::Unknown)
            }
        }
    }

    fn lookup(&self, name: &str) -> Option<&BindingType> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }
}


fn qualified_callee_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Variable(name) => Some(name.clone()),
        Expr::Get { object, name } => Some(format!("{}.{}", qualified_callee_name(object)?, name)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::Checker;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn check_source(source: &str) -> Result<(), String> {
        let tokens = Lexer::new(source).scan_tokens().map_err(|e| e.message)?;
        let statements = Parser::new(tokens).parse().map_err(|e| e.message)?;
        Checker::new().check(&statements).map_err(|e| e.message)?;
        TypeChecker::new().check(&statements).map_err(|e| e.message)
    }


    #[test]
    fn typechecks_each_package_body_with_imported_dependency_signatures() {
        let text = Parser::new(Lexer::new(
            "struct Point { x: integer } fn double(value: integer) -> integer { return value * 2 }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let math = Parser::new(Lexer::new(
            "use text as words; fn quadruple(value: integer) -> integer { return words.double(words.double(value)) } fn make(value: integer) -> words.Point { return words.Point { x: value } }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let modules = vec![("math".into(), math), ("text".into(), text)];
        assert!(TypeChecker::check_package_modules(&modules).is_ok());
    }

    #[test]
    fn rejects_bad_return_types_inside_dependency_function_bodies() {
        let math = Parser::new(Lexer::new(
            "fn broken(value: integer) -> integer { return \"not an integer\" }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let modules = vec![("math".into(), math)];
        let error = TypeChecker::check_package_modules(&modules).unwrap_err();
        assert!(error.message.contains("package 'math'"));
        assert!(error.message.contains("return type mismatch"));
    }

    #[test]
    fn rejects_wrong_argument_types_in_cross_package_dependency_bodies() {
        let text = Parser::new(Lexer::new(
            "fn double(value: integer) -> integer { return value * 2 }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let math = Parser::new(Lexer::new(
            "use text; fn broken() -> integer { return text.double(\"wrong\") }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let modules = vec![("math".into(), math), ("text".into(), text)];
        let error = TypeChecker::check_package_modules(&modules).unwrap_err();
        assert!(error.message.contains("package 'math'"));
        assert!(error.message.contains("expects integer"));
    }

    #[test]
    fn typechecks_imported_package_signatures_and_returned_structures() {
        let module_tokens = Lexer::new(
            "struct Point { x: integer, y: integer } fn double(value: integer) -> integer { return value * 2 } fn create(x: integer) -> Point { return Point { x: x, y: 7 } }",
        ).scan_tokens().unwrap();
        let module_statements = Parser::new(module_tokens).parse().unwrap();
        let app_tokens = Lexer::new(
            "use math as arithmetic; let point = arithmetic.Point { x: 1, y: 2 }; let total: integer = arithmetic.double(3); print(arithmetic.create(total).y)",
        ).scan_tokens().unwrap();
        let app_statements = Parser::new(app_tokens).parse().unwrap();
        let mut checker = TypeChecker::new();
        checker.register_package_modules(&[("math".into(), module_statements)]).unwrap();
        assert!(checker.check(&app_statements).is_ok());
    }

    #[test]
    fn typechecks_signatures_using_another_package_structure() {
        let text = Parser::new(Lexer::new(
            "struct Point { x: integer }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let math = Parser::new(Lexer::new(
            "use text as words; fn create() -> words.Point { return words.Point { x: 4 } }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let app = Parser::new(Lexer::new(
            "use math; print(math.create().x)",
        ).scan_tokens().unwrap()).parse().unwrap();

        let mut checker = TypeChecker::new();
        checker.register_package_modules(&[
            ("math".into(), math),
            ("text".into(), text),
        ]).unwrap();
        assert!(checker.check(&app).is_ok());
    }

    #[test]
    fn rejects_imported_package_argument_and_structure_field_type_mismatches() {
        let module_tokens = Lexer::new(
            "struct Point { x: integer } fn double(value: integer) -> integer { return value * 2 }",
        ).scan_tokens().unwrap();
        let module_statements = Parser::new(module_tokens).parse().unwrap();
        let mut checker = TypeChecker::new();
        checker.register_package_modules(&[("math".into(), module_statements)]).unwrap();

        let bad_call = Parser::new(Lexer::new("use math; print(math.double(\"wrong\"))").scan_tokens().unwrap())
            .parse().unwrap();
        assert!(checker.check(&bad_call).unwrap_err().message.contains("expects integer"));

        let module_tokens = Lexer::new("struct Point { x: integer }").scan_tokens().unwrap();
        let module_statements = Parser::new(module_tokens).parse().unwrap();
        let mut structure_checker = TypeChecker::new();
        structure_checker.register_package_modules(&[("math".into(), module_statements)]).unwrap();
        let bad_structure = Parser::new(Lexer::new("use math; let point = math.Point { x: \"wrong\" }").scan_tokens().unwrap())
            .parse().unwrap();
        assert!(structure_checker.check(&bad_structure).unwrap_err().message.contains("expects integer"));
    }

    #[test]
    fn validates_structure_field_types_and_duplicate_fields() {
        assert!(check_source("struct Student { name: string, age: integer, scores: list<integer> }").is_ok());
        assert!(check_source("struct Student { age: unknown }").unwrap_err().contains("unknown type"));
        assert!(check_source("struct Student { age: integer, age: decimal }").unwrap_err().contains("declared more than once"));
    }

    #[test]
    fn accepts_list_literals_and_rejects_invalid_index_types() {
        assert!(check_source("let values = [1, 2, 3]; print(values[1])").is_ok());
        assert!(check_source("print([1][true])").unwrap_err().contains("must be an integer"));
        assert!(check_source("print(1[0])").unwrap_err().contains("indexing requires a list"));
        assert!(check_source("print(len([1, 2, 3]))").is_ok());
    }

    #[test]
    fn infers_indexed_element_type_for_mutable_bindings() {
        assert!(check_source("let scores = [75, 82, 91]; mut first = scores[0]; first = 95").is_ok());
        assert!(check_source("let scores = [75, 82, 91]; mut first = scores[0]; first = \"high\"").unwrap_err().contains("type mismatch"));
    }

    #[test]
    fn supports_nested_collection_types() {
        assert!(check_source("let matrix = [[1, 2], [3, 4]]; mut cell = matrix[0][1]; cell = 9").is_ok());
        assert!(check_source("let matrix = [[1, 2], [3, 4]]; mut cell = matrix[0][1]; cell = \"bad\"").unwrap_err().contains("type mismatch"));
    }

    #[test]
    fn rejects_incompatible_collection_elements() {
        assert!(check_source("let values = [1, \"two\", 3]").unwrap_err().contains("list elements must have compatible types"));
    }

    #[test]
    fn allows_numeric_widening_inside_collections() {
        assert!(check_source("let values = [1, 2.5, 3]; mut item = values[0]; item = 4.5").is_ok());
    }

    #[test]
    fn infers_empty_list_as_unknown_element_type() {
        assert!(check_source("let values = []; print(len(values))").is_ok());
    }

    #[test]
    fn validates_typed_list_declarations_and_functions() {
        assert!(check_source("let scores: list<integer> = [70, 80, 90]").is_ok());
        assert!(check_source("let matrix: list<list<integer>> = [[1, 2], [3, 4]]").is_ok());
        assert!(check_source("let names: list<string> = [\"Ada\", \"Turing\"]").is_ok());
        assert!(check_source("let scores: list<integer> = [1, \"two\"]").unwrap_err().contains("list elements"));
        assert!(check_source("let scores: list<integer> = [\"wrong\"]").unwrap_err().contains("initializer has type list<string>"));
        assert!(check_source("fn total(values: list<integer>) -> integer { return len(values) } let answer = total([1, 2, 3])").is_ok());
        assert!(check_source("fn total(values: list<integer>) -> integer { return len(values) } total([\"bad\"])").unwrap_err().contains("expects list<integer>"));
        assert!(check_source("let values: list<unknown> = []").unwrap_err().contains("unknown type"));
    }

    #[test]
    fn requires_boolean_if_and_while_conditions() {
        assert!(check_source("if (true) { print(1) }").is_ok());
        assert!(check_source("let enabled = false; if (enabled) { print(1) }").is_ok());
        assert!(check_source("if (1) { print(1) }").unwrap_err().contains("if condition must be boolean"));
        assert!(check_source("while (\"yes\") { print(1) }").unwrap_err().contains("while condition must be boolean"));
        // Untyped parameters remain deferred until a call site provides a type.
        assert!(check_source("fn gate(value) { if (value) { print(1) } }").is_ok());
    }

    #[test]
    fn requires_boolean_operands_for_logical_negation() {
        assert!(check_source("let enabled = !false; print(enabled)").is_ok());
        assert!(check_source("let enabled = !1").unwrap_err().contains("unary '!' requires a boolean"));
        assert!(check_source("let enabled = !\"true\"").unwrap_err().contains("unary '!' requires a boolean"));
        assert!(check_source("fn negate(value) { return !value }").is_ok());
    }

    #[test]
    fn rejects_incompatible_equality_operands() {
        assert!(check_source("let same = 1 == 2; print(same)").is_ok());
        assert!(check_source("let same = 1 == 2.0; print(same)").is_ok());
        assert!(check_source("let same = true != false; print(same)").is_ok());
        assert!(check_source("let same = 1 == \"one\"").unwrap_err().contains("equality comparison requires compatible types"));
        assert!(check_source("let same = \"one\" != false").unwrap_err().contains("equality comparison requires compatible types"));
    }

    #[test]
    fn rejects_return_outside_a_function_in_the_type_checker() {
        let tokens = Lexer::new("return 42").scan_tokens().unwrap();
        let statements = Parser::new(tokens).parse().unwrap();
        let error = TypeChecker::new().check(&statements).unwrap_err();
        assert!(error.message.contains("return"));
        assert!(error.message.contains("inside a function"));
    }

    #[test]
    fn infers_null_literal_type() {
        assert!(check_source("let missing = null; print(missing)").is_ok());
    }

    #[test]
    fn typechecks_remainder_and_expanded_standard_library_signatures() {
        assert!(check_source("let r: integer = 17 % 5; let d: decimal = 17.5 % 5;").is_ok());
        assert!(check_source("use std.collections; let values = [1, 2]; let next: list<integer> = collections.push(values, 3); let item: integer = collections.first(next);").is_ok());
        assert!(check_source("use std.collections; let items = collections.concat([1], [2, 3]); let part: list<integer> = collections.slice(items, 0, 2);").is_ok());
        assert!(check_source("use std.time; let leap: boolean = time.is_leap_year(2000); let seconds: integer = time.to_unix_seconds(1970, 1, 1, 0, 0, 0);").is_ok());
        assert!(check_source("use std.strings; let upper: string = strings.to_upper(\"hello\"); let char: string = strings.char_at(\"abc\", 1);").is_ok());
        assert!(check_source("use std.collections; print(collections.push([1], \"wrong\"))").unwrap_err().contains("compatible"));
        assert!(check_source("use std.collections; print(collections.slice([1], 0, \"end\"))").unwrap_err().contains("must be integer"));
        assert!(check_source("use std.time; print(time.is_leap_year(\"2000\"))").unwrap_err().contains("must be integer"));
        assert!(check_source("use std.strings; print(strings.substring(\"abc\", 0, \"end\"))").unwrap_err().contains("must be integer"));
        assert!(check_source("print(5 % \"two\")").unwrap_err().contains("numeric operands"));
    }

    #[test]
    fn infers_types_for_standard_library_functions() {
        assert!(check_source("let result: integer = std.math.factorial(5)").is_ok());
        assert!(check_source("let result: string = std.strings.reverse(\"abc\")").is_ok());
        assert!(check_source("let result: list<string> = std.strings.split(\"a,b\", \",\")").is_ok());
        assert!(check_source("let result: integer = std.math.not_a_function(1)").unwrap_err().contains("unknown Qorvexa standard-library function"));
        assert!(check_source("let result: integer = std.math.factorial(\"five\")").unwrap_err().contains("must be integer"));
        assert!(check_source("let result: string = std.strings.replace(\"a\", \"a\")").unwrap_err().contains("expects 3 arguments"));
    }

    #[test]
    fn infers_len_as_integer_and_rejects_non_string_arguments() {
        assert!(check_source("let count = len(\"Qorvexa\"); mut total = 0; total = count").is_ok());
        assert!(check_source("print(len(true))").unwrap_err().contains("len expects a string"));
    }

    #[test]
    fn infers_to_string_as_string() {
        assert!(check_source("let label = to_string(42) + \" points\"; print(label)").is_ok());
        assert!(check_source("print(to_string())").unwrap_err().contains("to_string expects 1 argument"));
    }

    #[test]
    fn validates_typed_function_returns_and_infers_call_type() {
        assert!(check_source("fn add(a: integer, b: integer) -> integer { return a + b } let total = add(2, 3); mut count = 0; count = total").is_ok());
        assert!(check_source("fn bad() -> integer { return \"wrong\" }").unwrap_err().contains("return type mismatch"));
        assert!(check_source("fn bad() -> string { return 12 }").unwrap_err().contains("return type mismatch"));
        assert!(check_source("fn bad() -> integer { return }").unwrap_err().contains("return type mismatch"));
        assert!(check_source("fn missing() -> integer { print(1) }").unwrap_err().contains("must return integer on every path"));
        assert!(check_source("fn partial(flag: boolean) -> integer { if (flag) { return 1 } }").unwrap_err().contains("must return integer on every path"));
        assert!(check_source("fn choose(flag: boolean) -> integer { if (flag) { return 1 } else { return 2 } }").is_ok());
        assert!(check_source("fn bad() -> unknown { return 1 }").unwrap_err().contains("unknown type"));
    }

    #[test]
    fn infers_type_of_as_string() {
        assert!(check_source("let kind = type_of(42); let label = kind + \" value\"; print(label)").is_ok());
        assert!(check_source("print(type_of())").unwrap_err().contains("type_of expects 1 argument"));
    }

    #[test]
    fn rejects_string_subtraction() {
        assert!(check_source("print(\"hello\" - \"world\")").unwrap_err().contains("numeric operands"));
    }

    #[test]
    fn rejects_assigning_string_to_numeric_binding() {
        assert!(check_source("mut count = 1; count = \"many\"").unwrap_err().contains("type mismatch"));
    }

    #[test]
    fn accepts_integer_to_decimal_assignment() {
        assert!(check_source("mut amount = 1; amount = 2.5; amount = 3").is_ok());
        assert!(check_source(
            "fn integer_only(value: integer) {} mut amount = 1; amount = 2.5; integer_only(amount)"
        ).unwrap_err().contains("expects integer"));
    }

    #[test]
    fn validates_structure_construction_and_field_types() {
        let valid = "struct Profile { city: string } struct Student { name: string, profile: Profile, age: integer } let student: Student = Student { age: 20, profile: Profile { city: \"Lagos\" }, name: \"Ada\" }; print(student.profile.city)";
        assert!(check_source(valid).is_ok());
        assert!(check_source("struct Student { age: integer } let s = Student { age: \"old\" }").unwrap_err().contains("expects integer"));
        assert!(check_source("struct Student { age: integer } let s = Student { }").unwrap_err().contains("missing field"));
        assert!(check_source("struct Student { age: integer } let s = Student { age: 2, extra: 3 }").unwrap_err().contains("no field 'extra'"));
        assert!(check_source("let s = Missing { age: 2 }").unwrap_err().contains("unknown structure"));
    }

    #[test]
    fn infers_structure_field_access_type() {
        assert!(check_source("struct Student { age: integer } let s = Student { age: 20 }; mut age = 0; age = s.age").is_ok());
        assert!(check_source("struct Student { age: integer } let s = Student { age: 20 }; print(s.missing)").unwrap_err().contains("no field 'missing'"));
    }

    #[test]
    fn infers_string_concatenation() {
        assert!(check_source("let label = \"Qorvexa\" + \" language\"; print(label)").is_ok());
    }

    #[test]
    fn leaves_function_parameter_types_for_later_inference() {
        assert!(check_source("fn add(a, b) { return a + b } print(add(1, 2))").is_ok());
    }

    #[test]
    fn rejects_comparing_string_with_boolean() {
        assert!(check_source("print(\"hello\" < true)").unwrap_err().contains("comparison requires"));
    }

    #[test]
    fn validates_mutable_structure_field_assignments() {
        let valid = "struct Profile { city: string } struct Student { age: integer, profile: Profile } mut s = Student { age: 20, profile: Profile { city: \"Lagos\" } }; s.age = 21; s.profile.city = \"Abuja\"";
        assert!(check_source(valid).is_ok());
        assert!(check_source("struct Student { age: integer } let s = Student { age: 20 }; s.age = 21").unwrap_err().contains("immutable variable"));
        assert!(check_source("struct Student { age: integer } mut s = Student { age: 20 }; s.age = \"old\"").unwrap_err().contains("field assignment expects integer"));
        assert!(check_source("struct Student { age: integer } mut s = Student { age: 20 }; s.missing = 1").unwrap_err().contains("no field 'missing'"));
    }


    #[test]
    fn typechecks_enum_namespaces_and_match_branches() {
        let source = "enum State { Offline, Online } let current: State = State.Online; match current { State.Offline => print(0), State.Online => print(1) }";
        assert!(check_source(source).is_ok());
    }

    #[test]
    fn rejects_wrong_enum_type_annotation() {
        let source = "enum State { Offline, Online } enum Mode { Safe, Fast } let current: State = Mode.Safe";
        assert!(check_source(source).unwrap_err().contains("initializer has type Mode"));
    }
    #[test]
    fn typechecks_short_circuit_logical_operators() {
        assert!(check_source("let enabled = true && !false; let visible = enabled || false").is_ok());
        assert!(check_source("print(false && (1 / 0 == 0))").is_ok());
        assert!(check_source("print(1 && true)").unwrap_err().contains("logical operator '&&' requires boolean operands"));
        assert!(check_source("print(1 || true)").unwrap_err().contains("logical operator '||' requires boolean operands"));
        assert!(check_source("print(false || \"yes\")").unwrap_err().contains("logical operator '||' requires boolean operands"));
    }

}
