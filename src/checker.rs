use crate::parser::{Expr, Stmt};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub struct CheckError {
    pub message: String,
}

#[derive(Debug, Clone)]
struct Binding {
    mutable: bool,
}

#[derive(Debug, Clone)]
struct FunctionSignature {
    parameters: usize,
}

pub struct Checker {
    scopes: Vec<HashMap<String, Binding>>,
    functions: HashMap<String, FunctionSignature>,
    structures: HashSet<String>,
    in_function: usize,
}

impl Checker {
    pub fn new() -> Self {
        Self {
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            structures: HashSet::new(),
            in_function: 0,
        }
    }

    /// Register dependency exports so package source can be checked with normal
    /// function-call and structure-name validation.
    pub fn register_package_modules(
        &mut self,
        modules: &[(String, Vec<Stmt>)],
    ) -> Result<(), CheckError> {
        for (package, statements) in modules {
            if package.is_empty() || package == "std" {
                return Err(CheckError { message: format!("invalid package namespace '{package}'") });
            }
            for statement in statements {
                match statement {
                    Stmt::Function { name, parameters, .. } => {
                        let qualified = format!("{package}.{name}");
                        if self.functions.contains_key(&qualified) {
                            return Err(CheckError { message: format!("package function '{qualified}' is registered more than once") });
                        }
                        self.functions.insert(qualified, FunctionSignature { parameters: parameters.len() });
                    }
                    Stmt::Struct { name, .. } => {
                        let qualified = format!("{package}.{name}");
                        if !self.structures.insert(qualified.clone()) {
                            return Err(CheckError { message: format!("package structure '{qualified}' is registered more than once") });
                        }
                    }
                    _ => return Err(CheckError { message: format!("package '{package}' may export only top-level functions and structures") }),
                }
            }
        }
        Ok(())
    }

    pub fn check(&mut self, statements: &[Stmt]) -> Result<(), CheckError> {
        // Register top-level function signatures first so calls can be checked
        // consistently even when a function is declared later in the file.
        for statement in statements {
            if let Stmt::Struct { name, .. } = statement {
                if !self.structures.insert(name.clone()) {
                    return Err(CheckError { message: format!("structure '{name}' is declared more than once") });
                }
            }
            if let Stmt::Function { name, parameters, .. } = statement {
                if name == "len" || name == "print" || name == "type_of" || name == "to_string" {
                    return Err(CheckError { message: format!("'{name}' is a reserved built-in function name") });
                }
                if self.functions.contains_key(name) {
                    return Err(CheckError { message: format!("function '{name}' is declared more than once") });
                }
                let mut seen = HashSet::new();
                for parameter in parameters {
                    if !seen.insert(parameter) {
                        return Err(CheckError { message: format!("parameter '{parameter}' appears more than once in function '{name}'") });
                    }
                }
                self.functions.insert(name.clone(), FunctionSignature { parameters: parameters.len() });
            }
        }

        for statement in statements {
            self.check_statement(statement)?;
        }
        Ok(())
    }

    fn check_statement(&mut self, statement: &Stmt) -> Result<(), CheckError> {
        match statement {
            Stmt::Let { name, mutable, initializer, .. } => {
                self.check_expr(initializer)?;
                let scope = self.scopes.last_mut().expect("checker always has a scope");
                if scope.contains_key(name) {
                    return Err(CheckError { message: format!("'{name}' is already declared in this scope") });
                }
                scope.insert(name.clone(), Binding { mutable: *mutable });
            }
            Stmt::Print(expr) | Stmt::Expression(expr) => self.check_expr(expr)?,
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
                self.check_expr(condition)?;
                self.check_statement(then_branch)?;
                if let Some(branch) = else_branch { self.check_statement(branch)?; }
            }
            Stmt::While { condition, body } => {
                self.check_expr(condition)?;
                self.check_statement(body)?;
            }
            Stmt::Function { name, parameters, body, .. } => {
                let previous_depth = self.in_function;
                self.in_function += 1;
                self.scopes.push(HashMap::new());
                for parameter in parameters {
                    self.scopes.last_mut().unwrap().insert(parameter.clone(), Binding { mutable: false });
                }
                for statement in body {
                    if let Err(error) = self.check_statement(statement) {
                        self.scopes.pop();
                        self.in_function = previous_depth;
                        return Err(error);
                    }
                }
                self.scopes.pop();
                self.in_function = previous_depth;
                let _ = name;
            }
            Stmt::Struct { .. } => {}
            Stmt::Return(value) => {
                if self.in_function == 0 {
                    return Err(CheckError { message: "'return' can only be used inside a function".into() });
                }
                if let Some(expr) = value { self.check_expr(expr)?; }
            }
        }
        Ok(())
    }

    fn check_expr(&self, expr: &Expr) -> Result<(), CheckError> {
        match expr {
            Expr::Integer(_) | Expr::Decimal(_) | Expr::String(_) | Expr::Boolean(_) | Expr::Null => Ok(()),
            Expr::List(elements) => { for element in elements { self.check_expr(element)?; } Ok(()) }
            Expr::Index { collection, index } => { self.check_expr(collection)?; self.check_expr(index) }
            Expr::Get { object, .. } => self.check_expr(object),
            Expr::StructInit { name, fields } => {
                if !self.structures.contains(name) {
                    return Err(CheckError { message: format!("unknown structure '{name}'") });
                }
                for (_, value) in fields { self.check_expr(value)?; }
                Ok(())
            }
            Expr::Variable(name) => {
                if self.lookup(name).is_some() {
                    Ok(())
                } else {
                    Err(CheckError { message: format!("undefined variable '{name}'") })
                }
            }
            Expr::SetField { root, path, value } => {
                self.check_expr(value)?;
                match self.lookup(root) {
                    None => Err(CheckError { message: format!("field assignment through undefined variable '{root}'") }),
                    Some(binding) if !binding.mutable => Err(CheckError {
                        message: format!("cannot modify fields through immutable variable '{root}'; declare it with 'mut'")
                    }),
                    Some(_) if path.is_empty() => Err(CheckError { message: "field assignment requires at least one field".into() }),
                    Some(_) => Ok(()),
                }
            }
            Expr::Assign { name, value } => {
                self.check_expr(value)?;
                match self.lookup(name) {
                    None => Err(CheckError { message: format!("assignment to undefined variable '{name}'") }),
                    Some(binding) if !binding.mutable => Err(CheckError { message: format!("cannot assign to immutable variable '{name}'") }),
                    Some(_) => Ok(()),
                }
            }
            Expr::Grouping(inner) | Expr::Unary { right: inner, .. } => self.check_expr(inner),
            Expr::Binary { left, right, .. } => {
                self.check_expr(left)?;
                self.check_expr(right)
            }
            Expr::Call { callee, arguments } => {
                for argument in arguments { self.check_expr(argument)?; }
                if let Some(name) = qualified_callee_name(callee) {
                    if name.starts_with("std.") {
                        if !is_known_standard_library_function(&name) {
                            return Err(CheckError { message: format!("unknown Qorvexa standard-library function '{name}'") });
                        }
                        return Ok(());
                    }
                    if matches!(callee.as_ref(), Expr::Variable(_)) && (name == "len" || name == "print" || name == "type_of" || name == "to_string") {
                        if arguments.len() != 1 {
                            return Err(CheckError { message: format!("{name} expects 1 argument, received {}", arguments.len()) });
                        }
                        return Ok(());
                    }
                    if let Some(signature) = self.functions.get(&name) {
                        if signature.parameters != arguments.len() {
                            return Err(CheckError { message: format!("function '{name}' expects {} argument(s), received {}", signature.parameters, arguments.len()) });
                        }
                        Ok(())
                    } else {
                        Err(CheckError { message: format!("undefined function '{name}'") })
                    }
                } else {
                    Err(CheckError { message: "only named functions can be called in this prototype".into() })
                }
            }
        }
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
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

fn is_known_standard_library_function(name: &str) -> bool {
    matches!(name,
        "std.math.checked_add" | "std.math.checked_sub" | "std.math.checked_mul" |
        "std.math.checked_div" | "std.math.gcd" | "std.math.lcm" | "std.math.factorial" |
        "std.math.pow_i64" | "std.math.clamp" | "std.math.approximately_equal" |
        "std.math.abs" | "std.math.min" | "std.math.max" | "std.math.is_even" | "std.math.is_odd" |
        "std.strings.byte_length" | "std.strings.length" | "std.strings.is_empty" |
        "std.strings.trim" | "std.strings.reverse" | "std.strings.split_whitespace" |
        "std.strings.contains" | "std.strings.starts_with" | "std.strings.ends_with" |
        "std.strings.replace" | "std.strings.split" | "std.strings.repeat" |
        "std.strings.to_upper" | "std.strings.to_lower" | "std.strings.index_of" |
        "std.strings.char_at" | "std.strings.substring" |
        "std.collections.length" | "std.collections.is_empty" | "std.collections.contains" |
        "std.collections.first" | "std.collections.last" | "std.collections.push" |
        "std.collections.concat" | "std.collections.reverse" | "std.collections.slice" |
        "std.time.is_leap_year" | "std.time.days_in_month" |
        "std.time.is_valid_date" | "std.time.to_unix_seconds" |
        "std.encoding.hex_encode" | "std.encoding.hex_decode"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn check_source(source: &str) -> Result<(), String> {
        let tokens = Lexer::new(source).scan_tokens().map_err(|e| e.message)?;
        let statements = Parser::new(tokens).parse().map_err(|e| e.message)?;
        Checker::new().check(&statements).map_err(|e| e.message)
    }

    #[test]
    fn accepts_null_literal() {
        assert!(check_source("let missing = null; print(missing)").is_ok());
    }

    #[test]
    fn accepts_known_standard_library_calls_and_rejects_unknown_ones() {
        assert!(check_source("print(std.math.factorial(5)); print(std.strings.reverse(\"abc\"))").is_ok());
        assert!(check_source("print(std.math.not_a_function(1))").unwrap_err().contains("unknown Qorvexa standard-library function"));
        assert!(check_source("use std.collections; use std.time; print(collections.length([1])); print(time.is_leap_year(2000))").is_ok());
        assert!(check_source("print(std.collections.unknown([1]))").unwrap_err().contains("unknown Qorvexa standard-library function"));
    }

    #[test]
    fn catches_undefined_variables() {
        assert!(check_source("print(missing)").unwrap_err().contains("undefined variable"));
    }

    #[test]
    fn catches_immutable_assignment_before_execution() {
        assert!(check_source("let value = 1; value = 2").unwrap_err().contains("immutable variable"));
    }

    #[test]
    fn checks_function_arity() {
        assert!(check_source("fn add(a, b) { return a + b } print(add(1))").unwrap_err().contains("expects 2 argument"));
    }

    #[test]
    fn accepts_len_and_type_of_builtins_and_checks_arity() {
        assert!(check_source("print(len(\"Qorvexa\")); print(type_of(42)); print(to_string(42))").is_ok());
        assert!(check_source("print(len())").unwrap_err().contains("len expects 1 argument"));
        assert!(check_source("print(type_of())").unwrap_err().contains("type_of expects 1 argument"));
        assert!(check_source("print(to_string())").unwrap_err().contains("to_string expects 1 argument"));
    }

    #[test]
    fn accepts_len_builtin_and_checks_arity() {
        assert!(check_source("print(len(\"Qorvexa\"))").is_ok());
        assert!(check_source("print(len())").unwrap_err().contains("len expects 1 argument"));
    }

    #[test]
    fn rejects_user_functions_that_shadow_builtins() {
        assert!(check_source("fn to_string(value) { return value }").unwrap_err().contains("reserved built-in"));
        assert!(check_source("fn len(value) { return value }").unwrap_err().contains("reserved built-in"));
    }


    #[test]
    fn checks_package_bodies_with_imported_dependency_signatures() {
        let dependency = Parser::new(Lexer::new(
            "fn double(value: integer) -> integer { return value * 2 } struct Point { x: integer }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let module = Parser::new(Lexer::new(
            "use text as words; fn quadruple(value: integer) -> integer { return words.double(words.double(value)) } fn make(value: integer) -> words.Point { return words.Point { x: value } }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let modules = vec![("math".into(), module), ("text".into(), dependency)];
        let mut checker = Checker::new();
        checker.register_package_modules(&modules).unwrap();
        assert!(checker.check(&modules[0].1).is_ok());
        assert!(checker.check(&modules[1].1).is_ok());
    }

    #[test]
    fn rejects_unknown_cross_package_calls_in_package_bodies() {
        let module = Parser::new(Lexer::new(
            "use text; fn bad(value: integer) { return text.missing(value) }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let modules = vec![("math".into(), module)];
        let mut checker = Checker::new();
        checker.register_package_modules(&modules).unwrap();
        assert!(checker.check(&modules[0].1).unwrap_err().message.contains("undefined function 'text.missing'"));
    }

    #[test]
    fn accepts_valid_program() {
        assert!(check_source("fn add(a, b) { return a + b } let result = add(2, 3); print(result)").is_ok());
    }


    #[test]
    fn rejects_duplicate_local_declarations() {
        assert!(check_source("let value = 1; let value = 2").unwrap_err().contains("already declared"));
    }

    #[test]
    fn permits_shadowing_inside_a_nested_block() {
        assert!(check_source("let value = 1; { let value = 2; print(value) } print(value)").is_ok());
    }

    #[test]
    fn rejects_return_outside_function() {
        assert!(check_source("return 3").unwrap_err().contains("inside a function"));
    }

    #[test]
    fn accepts_enum_and_match_after_parser_lowering() {
        let source = "enum State { Offline, Online } let current = State.Online; match current { State.Offline => print(0), State.Online => print(1) }";
        assert!(check_source(source).is_ok());
    }
}
