use crate::lexer::TokenKind;
use crate::parser::{Expr, Stmt};
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Instruction {
    Int(i64), Decimal(f64), Text(String), Bool(bool), Null,
    Load(String), Declare(String, bool), Store(String), Dup, CheckBoolean,
    MakeList(usize), MakeStruct(String, Vec<String>), Index, GetField(String), SetField(String, Vec<String>),
    Unary(TokenKind), Binary(TokenKind), Print, Pop,
    Label(usize), Jump(usize), JumpIfFalse(usize),
    Function(String, Vec<String>), EndFunction, Call(String, usize), Return,
    EnterScope, ExitScope,
}

impl fmt::Display for Instruction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(v) => write!(f, "PUSH_INT {v}"),
            Self::Decimal(v) => write!(f, "PUSH_DECIMAL {v}"),
            Self::Text(v) => write!(f, "PUSH_STRING {:?}", v),
            Self::Bool(v) => write!(f, "PUSH_BOOL {v}"),
            Self::Null => write!(f, "PUSH_NULL"),
            Self::Load(n) => write!(f, "LOAD {n}"),
            Self::Declare(n, m) => write!(f, "DECLARE {} {n}", if *m { "MUT" } else { "LET" }),
            Self::Store(n) => write!(f, "STORE {n}"),
            Self::Dup => write!(f, "DUP"),
            Self::CheckBoolean => write!(f, "CHECK_BOOLEAN"),
            Self::MakeList(n) => write!(f, "MAKE_LIST {n}"),
            Self::MakeStruct(name, fields) => write!(f, "MAKE_STRUCT {name} ({})", fields.join(", ")),
            Self::Index => write!(f, "INDEX"),
            Self::GetField(name) => write!(f, "GET_FIELD {name}"),
            Self::SetField(root, path) => write!(f, "SET_FIELD {root}.{}", path.join(".")),
            Self::Unary(op) => write!(f, "UNARY {op:?}"),
            Self::Binary(op) => write!(f, "BINARY {op:?}"),
            Self::Print => write!(f, "PRINT"),
            Self::Pop => write!(f, "POP"),
            Self::Label(n) => write!(f, "L{n}:"),
            Self::Jump(n) => write!(f, "JUMP L{n}"),
            Self::JumpIfFalse(n) => write!(f, "JUMP_IF_FALSE L{n}"),
            Self::Function(n, p) => write!(f, "FUNCTION {n}({})", p.join(", ")),
            Self::EndFunction => write!(f, "END_FUNCTION"),
            Self::Call(n, a) => write!(f, "CALL {n} {a}"),
            Self::Return => write!(f, "RETURN"),
            Self::EnterScope => write!(f, "ENTER_SCOPE"),
            Self::ExitScope => write!(f, "EXIT_SCOPE"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LowerError { pub message: String }

#[derive(Debug, Clone, PartialEq)]
pub struct ValidationError { pub instruction: usize, pub message: String }

/// Checks structural invariants before IR is displayed or handed to a future VM.
pub fn validate(code: &[Instruction]) -> Result<(), ValidationError> {
    use std::collections::HashSet;

    let fail = |instruction, message: &str| ValidationError {
        instruction,
        message: message.to_string(),
    };
    let mut labels = HashSet::new();
    let mut label_positions = std::collections::HashMap::new();
    for (index, instruction) in code.iter().enumerate() {
        if let Instruction::Label(label) = instruction {
            if !labels.insert(*label) {
                return Err(fail(index, &format!("duplicate label L{label}")));
            }
            label_positions.insert(*label, index);
        }
    }

    // Track which function body each instruction belongs to. A jump must never
    // cross the top-level/function boundary or jump into a function declaration.
    let mut regions: Vec<Option<usize>> = vec![None; code.len()];
    let mut active_function: Option<usize> = None;
    for (index, instruction) in code.iter().enumerate() {
        match instruction {
            Instruction::Function(_, _) => active_function = Some(index),
            Instruction::EndFunction => {
                regions[index] = active_function;
                active_function = None;
            }
            _ => regions[index] = active_function,
        }
    }
    for (index, instruction) in code.iter().enumerate() {
        let target = match instruction {
            Instruction::Jump(label) | Instruction::JumpIfFalse(label) => Some(*label),
            _ => None,
        };
        if let Some(label) = target {
            let Some(&target_index) = label_positions.get(&label) else {
                return Err(fail(index, &format!("jump targets missing label L{label}")));
            };
            if matches!(&code[target_index], Instruction::Function(_, _) | Instruction::EndFunction) {
                return Err(fail(index, &format!("jump target L{label} is a function boundary")));
            }
            if regions[index] != regions[target_index] {
                return Err(fail(index, &format!("jump to L{label} crosses a function boundary")));
            }
        }
    }

    for (index, instruction) in code.iter().enumerate() {
        if let Instruction::SetField(root, path) = instruction {
            if root.trim().is_empty() || path.is_empty() || path.iter().any(|field| field.trim().is_empty()) {
                return Err(fail(index, "SET_FIELD requires a root variable and non-empty field path"));
            }
        }
        if let Instruction::MakeStruct(name, fields) = instruction {
            if name.trim().is_empty() {
                return Err(fail(index, "MAKE_STRUCT requires a structure name"));
            }
            for (field_index, field) in fields.iter().enumerate() {
                if field.trim().is_empty() {
                    return Err(fail(index, "MAKE_STRUCT field names cannot be empty"));
                }
                if fields[..field_index].contains(field) {
                    return Err(fail(index, &format!("MAKE_STRUCT contains duplicate field '{field}'")));
                }
            }
        }
    }

    let mut in_function = false;
    let mut function_names = HashSet::new();
    let mut scope_depth = 0usize;
    for (index, instruction) in code.iter().enumerate() {
        match instruction {
            Instruction::Function(name, parameters) => {
                if !function_names.insert(name.clone()) {
                    return Err(fail(index, &format!("duplicate function '{name}'")));
                }
                let mut parameter_names = HashSet::new();
                for parameter in parameters {
                    if !parameter_names.insert(parameter) {
                        return Err(fail(index, &format!("duplicate parameter '{parameter}' in function '{name}'")));
                    }
                }
                if in_function {
                    return Err(fail(index, "nested FUNCTION declaration is not supported in IR"));
                }
                if scope_depth != 0 {
                    return Err(fail(index, "function begins while a scope is open"));
                }
                in_function = true;
            }
            Instruction::EndFunction => {
                if !in_function {
                    return Err(fail(index, "END_FUNCTION without FUNCTION"));
                }
                if scope_depth != 0 {
                    return Err(fail(index, "function ends with unclosed scope"));
                }
                in_function = false;
            }
            Instruction::Return if !in_function => {
                return Err(fail(index, "RETURN appears outside a function"));
            }
            Instruction::EnterScope => scope_depth += 1,
            Instruction::ExitScope => {
                if scope_depth == 0 {
                    return Err(fail(index, "EXIT_SCOPE without matching ENTER_SCOPE"));
                }
                scope_depth -= 1;
            }
            _ => {}
        }
    }
    if in_function {
        return Err(fail(code.len(), "FUNCTION is missing END_FUNCTION"));
    }
    if scope_depth != 0 {
        return Err(fail(code.len(), "IR ends with unclosed scope"));
    }
    Ok(())
}

pub struct Lowerer { code: Vec<Instruction>, next_label: usize }

impl Lowerer {
    pub fn new() -> Self { Self { code: Vec::new(), next_label: 0 } }

    pub fn lower(mut self, statements: &[Stmt]) -> Result<Vec<Instruction>, LowerError> {
        for stmt in statements { self.statement(stmt)?; }
        Ok(self.code)
    }

    fn label(&mut self) -> usize { let n = self.next_label; self.next_label += 1; n }
    fn emit(&mut self, instruction: Instruction) { self.code.push(instruction); }

    fn statement(&mut self, stmt: &Stmt) -> Result<(), LowerError> {
        match stmt {
            Stmt::Struct { .. } => {}
            Stmt::Let { name, mutable, initializer, .. } => {
                self.expression(initializer)?;
                self.emit(Instruction::Declare(name.clone(), *mutable));
            }
            Stmt::Print(expr) => { self.expression(expr)?; self.emit(Instruction::Print); }
            Stmt::Expression(expr) => { self.expression(expr)?; self.emit(Instruction::Pop); }
            Stmt::Block(stmts) => {
                self.emit(Instruction::EnterScope);
                for s in stmts { self.statement(s)?; }
                self.emit(Instruction::ExitScope);
            }
            Stmt::If { condition, then_branch, else_branch } => {
                let otherwise = self.label();
                let end = self.label();
                self.expression(condition)?;
                self.emit(Instruction::JumpIfFalse(otherwise));
                self.statement(then_branch)?;
                if else_branch.is_some() { self.emit(Instruction::Jump(end)); }
                self.emit(Instruction::Label(otherwise));
                if let Some(branch) = else_branch { self.statement(branch)?; self.emit(Instruction::Label(end)); }
            }
            Stmt::While { condition, body } => {
                let start = self.label(); let end = self.label();
                self.emit(Instruction::Label(start));
                self.expression(condition)?;
                self.emit(Instruction::JumpIfFalse(end));
                self.statement(body)?;
                self.emit(Instruction::Jump(start));
                self.emit(Instruction::Label(end));
            }
            Stmt::Function { name, parameters, body, .. } => {
                self.emit(Instruction::Function(name.clone(), parameters.clone()));
                for s in body { self.statement(s)?; }
                self.emit(Instruction::Null);
                self.emit(Instruction::Return);
                self.emit(Instruction::EndFunction);
            }
            Stmt::Return(value) => {
                if let Some(expr) = value { self.expression(expr)?; } else { self.emit(Instruction::Null); }
                self.emit(Instruction::Return);
            }
        }
        Ok(())
    }

    fn expression(&mut self, expr: &Expr) -> Result<(), LowerError> {
        match expr {
            Expr::Integer(v) => self.emit(Instruction::Int(*v)),
            Expr::Decimal(v) => self.emit(Instruction::Decimal(*v)),
            Expr::String(v) => self.emit(Instruction::Text(v.clone())),
            Expr::Boolean(v) => self.emit(Instruction::Bool(*v)),
            Expr::Null => self.emit(Instruction::Null),
            Expr::List(elements) => {
                for element in elements { self.expression(element)?; }
                self.emit(Instruction::MakeList(elements.len()));
            }
            Expr::Get { object, name } => {
                self.expression(object)?;
                self.emit(Instruction::GetField(name.clone()));
            }
            Expr::StructInit { name, fields } => {
                for (_, value) in fields { self.expression(value)?; }
                self.emit(Instruction::MakeStruct(name.clone(), fields.iter().map(|(field, _)| field.clone()).collect()));
            }
            Expr::Index { collection, index } => {
                self.expression(collection)?;
                self.expression(index)?;
                self.emit(Instruction::Index);
            }
            Expr::Variable(n) => self.emit(Instruction::Load(n.clone())),
            Expr::Assign { name, value } => {
                self.expression(value)?; self.emit(Instruction::Dup); self.emit(Instruction::Store(name.clone()));
            }
            Expr::SetField { root, path, value } => {
                self.expression(value)?;
                self.emit(Instruction::Dup);
                self.emit(Instruction::SetField(root.clone(), path.clone()));
            }
            Expr::Unary { operator, right } => {
                self.expression(right)?; self.emit(Instruction::Unary(operator.clone()));
            }
            Expr::Binary { left, operator, right } => {
                match operator {
                    TokenKind::AndAnd => {
                        let short_circuit = self.label();
                        self.expression(left)?;
                        self.emit(Instruction::CheckBoolean);
                        self.emit(Instruction::Dup);
                        self.emit(Instruction::JumpIfFalse(short_circuit));
                        self.emit(Instruction::Pop);
                        self.expression(right)?;
                        self.emit(Instruction::CheckBoolean);
                        self.emit(Instruction::Label(short_circuit));
                    }
                    TokenKind::OrOr => {
                        let evaluate_right = self.label();
                        let end = self.label();
                        self.expression(left)?;
                        self.emit(Instruction::CheckBoolean);
                        self.emit(Instruction::Dup);
                        self.emit(Instruction::JumpIfFalse(evaluate_right));
                        self.emit(Instruction::Jump(end));
                        self.emit(Instruction::Label(evaluate_right));
                        self.emit(Instruction::Pop);
                        self.expression(right)?;
                        self.emit(Instruction::CheckBoolean);
                        self.emit(Instruction::Label(end));
                    }
                    _ => {
                        self.expression(left)?;
                        self.expression(right)?;
                        self.emit(Instruction::Binary(operator.clone()));
                    }
                }
            }
            Expr::Grouping(inner) => self.expression(inner)?,
            Expr::Call { callee, arguments } => {
                let name = qualified_callee_name(callee).ok_or_else(|| LowerError {
                    message: "only named functions and qualified namespace calls can be lowered".into(),
                })?;
                for arg in arguments { self.expression(arg)?; }
                self.emit(Instruction::Call(name, arguments.len()));
            }
        }
        Ok(())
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
    use crate::{lexer::Lexer, parser::Parser};

    fn lower(src: &str) -> Vec<Instruction> {
        let tokens = Lexer::new(src).scan_tokens().unwrap();
        let ast = Parser::new(tokens).parse().unwrap();
        Lowerer::new().lower(&ast).unwrap()
    }

    #[test]
    fn lowers_qualified_standard_library_calls_as_single_call_names() {
        let code = lower("print(std.math.factorial(5)); print(std.strings.reverse(\"abc\"))");
        assert!(code.contains(&Instruction::Call("std.math.factorial".into(), 1)));
        assert!(code.contains(&Instruction::Call("std.strings.reverse".into(), 1)));
    }

    #[test]
    fn validator_accepts_generated_ir() {
        assert!(validate(&lower("while (false) { print(1) } fn answer() { return 42 }")).is_ok());
    }

    #[test]
    fn validator_rejects_missing_jump_target() {
        let error = validate(&[Instruction::Jump(7)]).unwrap_err();
        assert!(error.message.contains("missing label L7"));
    }

    #[test]
    fn validator_rejects_duplicate_labels() {
        let error = validate(&[Instruction::Label(1), Instruction::Label(1)]).unwrap_err();
        assert!(error.message.contains("duplicate label L1"));
    }

    #[test]
    fn validator_rejects_unclosed_function() {
        let error = validate(&[Instruction::Function("f".into(), vec![])]).unwrap_err();
        assert!(error.message.contains("missing END_FUNCTION"));
    }

    #[test]
    fn validator_rejects_scope_underflow() {
        let error = validate(&[Instruction::ExitScope]).unwrap_err();
        assert!(error.message.contains("without matching ENTER_SCOPE"));
    }

    #[test]
    fn validator_rejects_jump_from_top_level_into_function() {
        let code = [
            Instruction::Jump(1),
            Instruction::Function("f".into(), vec![]),
            Instruction::Label(1),
            Instruction::Null,
            Instruction::Return,
            Instruction::EndFunction,
        ];
        let error = validate(&code).unwrap_err();
        assert!(error.message.contains("function boundary"));
    }

    #[test]
    fn validator_rejects_jump_from_function_to_top_level() {
        let code = [
            Instruction::Function("f".into(), vec![]),
            Instruction::Jump(9),
            Instruction::Null,
            Instruction::Return,
            Instruction::EndFunction,
            Instruction::Label(9),
            Instruction::Null,
        ];
        let error = validate(&code).unwrap_err();
        assert!(error.message.contains("function boundary"));
    }

    #[test]
    fn validator_rejects_jump_between_function_bodies() {
        let code = [
            Instruction::Function("first".into(), vec![]),
            Instruction::Jump(8),
            Instruction::Null,
            Instruction::Return,
            Instruction::EndFunction,
            Instruction::Function("second".into(), vec![]),
            Instruction::Label(8),
            Instruction::Null,
            Instruction::Return,
            Instruction::EndFunction,
        ];
        let error = validate(&code).unwrap_err();
        assert!(error.message.contains("function boundary"));
    }

    #[test]
    fn lowers_arithmetic() {
        assert_eq!(lower("print(2 + 3)"), vec![Instruction::Int(2), Instruction::Int(3), Instruction::Binary(TokenKind::Plus), Instruction::Print]);
    }

    #[test]
    fn emits_loop_jumps() {
        let code = lower("while (false) { print(1) }");
        assert!(code.iter().any(|i| matches!(i, Instruction::JumpIfFalse(_))));
        assert!(code.iter().any(|i| matches!(i, Instruction::Jump(_))));
        assert!(code.iter().any(|i| matches!(i, Instruction::Label(_))));
    }

    #[test]
    fn emits_function_and_return() {
        let code = lower("fn answer() { return 42 }");
        assert!(code.iter().any(|i| matches!(i, Instruction::Function(n, _) if n == "answer")));
        assert!(code.iter().any(|i| matches!(i, Instruction::Return)));
    }

    #[test]
    fn lowers_nested_structure_field_assignment() {
        let code = lower("mut student = Student { age: 20 }; student.age = 21");
        assert!(code.iter().any(|instruction| matches!(
            instruction,
            Instruction::SetField(root, path) if root == "student" && path == &vec!["age".to_string()]
        )));
    }

    #[test]
    fn validator_rejects_empty_structure_field_assignment_path() {
        let error = validate(&[Instruction::SetField("student".into(), vec![])]).unwrap_err();
        assert!(error.message.contains("non-empty field path"));
    }

    #[test]
    fn lowers_logical_operators_to_short_circuit_branches() {
        let and_code = lower("print(false && true)");
        assert!(and_code.iter().any(|instruction| matches!(instruction, Instruction::Dup)));
        assert!(and_code.iter().any(|instruction| matches!(instruction, Instruction::CheckBoolean)));
        assert!(and_code.iter().any(|instruction| matches!(instruction, Instruction::JumpIfFalse(_))));
        let or_code = lower("print(true || false)");
        assert!(or_code.iter().filter(|instruction| matches!(instruction, Instruction::Label(_))).count() >= 2);
        assert!(validate(&and_code).is_ok());
        assert!(validate(&or_code).is_ok());
    }

}
