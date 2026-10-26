use crate::lexer::TokenKind;
use crate::parser::{Expr, Stmt};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Type {
    Integer,
    Decimal,
    String,
    Boolean,
    Null,
    List,
    Unknown,
}

impl Type {
    fn name(self) -> &'static str {
        match self {
            Type::Integer => "integer",
            Type::Decimal => "decimal",
            Type::String => "string",
            Type::Boolean => "boolean",
            Type::Null => "null",
            Type::List => "list",
            Type::Unknown => "unknown",
        }
    }

    fn numeric(self) -> bool {
        matches!(self, Type::Integer | Type::Decimal)
    }

    fn compatible(self, other: Type) -> bool {
        self == Type::Unknown || other == Type::Unknown || self == other || (self.numeric() && other.numeric())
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

pub struct TypeChecker {
    scopes: Vec<HashMap<String, BindingType>>,
}

impl TypeChecker {
    pub fn new() -> Self {
        Self { scopes: vec![HashMap::new()] }
    }

    pub fn check(&mut self, statements: &[Stmt]) -> Result<(), TypeError> {
        for statement in statements {
            if let Stmt::Function { parameters, .. } = statement {
                // Function parameter and return types are inferred in a later
                // phase; Unknown keeps this first pass conservative.
                let _ = parameters;
            }
        }
        for statement in statements {
            self.check_statement(statement)?;
        }
        Ok(())
    }

    fn check_statement(&mut self, statement: &Stmt) -> Result<(), TypeError> {
        match statement {
            Stmt::Let { name, mutable, initializer } => {
                let ty = self.infer(initializer)?;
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
                self.infer(condition)?;
                self.check_statement(then_branch)?;
                if let Some(branch) = else_branch { self.check_statement(branch)?; }
            }
            Stmt::While { condition, body } => {
                self.infer(condition)?;
                self.check_statement(body)?;
            }
            Stmt::Function { parameters, body, .. } => {
                self.scopes.push(HashMap::new());
                for parameter in parameters {
                    self.scopes.last_mut().unwrap().insert(parameter.clone(), BindingType {
                        ty: Type::Unknown,
                        mutable: false,
                    });
                }
                for statement in body {
                    if let Err(error) = self.check_statement(statement) {
                        self.scopes.pop();
                        return Err(error);
                    }
                }
                self.scopes.pop();
            }
            Stmt::Return(value) => {
                if let Some(expr) = value { self.infer(expr)?; }
            }
        }
        Ok(())
    }

    fn infer(&self, expr: &Expr) -> Result<Type, TypeError> {
        match expr {
            Expr::Integer(_) => Ok(Type::Integer),
            Expr::Decimal(_) => Ok(Type::Decimal),
            Expr::String(_) => Ok(Type::String),
            Expr::Boolean(_) => Ok(Type::Boolean),
            Expr::Null => Ok(Type::Null),
            Expr::List(elements) => {
                for element in elements { self.infer(element)?; }
                Ok(Type::List)
            }
            Expr::Index { collection, index } => {
                let collection_type = self.infer(collection)?;
                let index_type = self.infer(index)?;
                if index_type != Type::Integer && index_type != Type::Unknown {
                    return Err(TypeError { message: format!("list index must be an integer, got {}", index_type.name()) });
                }
                if collection_type != Type::List && collection_type != Type::Unknown {
                    return Err(TypeError { message: format!("indexing requires a list, got {}", collection_type.name()) });
                }
                Ok(Type::Unknown)
            }
            Expr::Variable(name) => self.lookup(name).map(|binding| binding.ty).ok_or_else(|| TypeError {
                message: format!("cannot infer type of undefined variable '{name}'"),
            }),
            Expr::Grouping(inner) => self.infer(inner),
            Expr::Assign { name, value } => {
                let value_type = self.infer(value)?;
                let binding = self.lookup(name).ok_or_else(|| TypeError {
                    message: format!("cannot infer assignment to undefined variable '{name}'"),
                })?;
                if !binding.mutable {
                    // The semantic checker reports this with the clearer mutability diagnostic.
                    return Ok(value_type);
                }
                if !binding.ty.compatible(value_type) {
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
                    TokenKind::Bang => Ok(Type::Boolean),
                    _ => Ok(Type::Unknown),
                }
            }
            Expr::Binary { left, operator, right } => {
                let lhs = self.infer(left)?;
                let rhs = self.infer(right)?;
                use TokenKind::*;
                match operator {
                    Plus if lhs == Type::Unknown || rhs == Type::Unknown => Ok(Type::Unknown),
                    Plus if lhs == Type::String || rhs == Type::String => Ok(Type::String),
                    Plus if lhs.numeric() && rhs.numeric() => Ok(if lhs == Type::Decimal || rhs == Type::Decimal { Type::Decimal } else { Type::Integer }),
                    Plus => Err(TypeError { message: format!("'+' requires numbers or a string operand, got {} and {}", lhs.name(), rhs.name()) }),
                    Minus | Star | Slash if lhs == Type::Unknown || rhs == Type::Unknown => Ok(Type::Unknown),
                    Minus | Star | Slash if lhs.numeric() && rhs.numeric() => Ok(if lhs == Type::Decimal || rhs == Type::Decimal || (*operator == Slash) { if *operator == Slash && lhs == Type::Integer && rhs == Type::Integer { Type::Integer } else { Type::Decimal } } else { Type::Integer }),
                    Minus | Star | Slash => Err(TypeError { message: "arithmetic operators require numeric operands".into() }),
                    Greater | GreaterEqual | Less | LessEqual => {
                        if lhs == Type::Unknown || rhs == Type::Unknown || (lhs.numeric() && rhs.numeric()) || (lhs == Type::String && rhs == Type::String) {
                            Ok(Type::Boolean)
                        } else {
                            Err(TypeError { message: format!("comparison requires two numbers or two strings, got {} and {}", lhs.name(), rhs.name()) })
                        }
                    }
                    EqualEqual | BangEqual => Ok(Type::Boolean),
                    _ => Ok(Type::Unknown),
                }
            }
            Expr::Call { callee, arguments } => {
                if let Expr::Variable(name) = callee.as_ref() {
                    if name == "len" {
                        if arguments.len() != 1 {
                            return Err(TypeError { message: format!("len expects 1 argument, received {}", arguments.len()) });
                        }
                        let argument_type = self.infer(&arguments[0])?;
                        if argument_type != Type::String && argument_type != Type::List && argument_type != Type::Unknown {
                            return Err(TypeError { message: format!("len expects a string or list, got {}", argument_type.name()) });
                        }
                        return Ok(Type::Integer);
                    }
                }
                Ok(Type::Unknown)
            },
        }
    }

    fn lookup(&self, name: &str) -> Option<&BindingType> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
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
    fn accepts_list_literals_and_rejects_invalid_index_types() {
        assert!(check_source("let values = [1, 2, 3]; print(values[1])").is_ok());
        assert!(check_source("print([1][true])").unwrap_err().contains("must be an integer"));
        assert!(check_source("print(1[0])").unwrap_err().contains("indexing requires a list"));
        assert!(check_source("print(len([1, 2, 3]))").is_ok());
    }

    #[test]
    fn infers_null_literal_type() {
        assert!(check_source("let missing = null; print(missing)").is_ok());
    }

    #[test]
    fn infers_len_as_integer_and_rejects_non_string_arguments() {
        assert!(check_source("let count = len(\"Qorvexa\"); mut total = 0; total = count").is_ok());
        assert!(check_source("print(len(true))").unwrap_err().contains("len expects a string"));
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
        assert!(check_source("mut amount = 1; amount = 2.5").is_ok());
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
}
