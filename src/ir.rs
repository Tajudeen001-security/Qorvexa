use crate::lexer::TokenKind;
use crate::parser::{Expr, Stmt};
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Instruction {
    Int(i64), Decimal(f64), Text(String), Bool(bool), Null,
    Load(String), Declare(String, bool), Store(String), Dup,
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
            Stmt::Let { name, mutable, initializer } => {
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
            Stmt::Function { name, parameters, body } => {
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
            Expr::Variable(n) => self.emit(Instruction::Load(n.clone())),
            Expr::Assign { name, value } => {
                self.expression(value)?; self.emit(Instruction::Dup); self.emit(Instruction::Store(name.clone()));
            }
            Expr::Unary { operator, right } => {
                self.expression(right)?; self.emit(Instruction::Unary(operator.clone()));
            }
            Expr::Binary { left, operator, right } => {
                self.expression(left)?; self.expression(right)?; self.emit(Instruction::Binary(operator.clone()));
            }
            Expr::Grouping(inner) => self.expression(inner)?,
            Expr::Call { callee, arguments } => {
                let Expr::Variable(name) = callee.as_ref() else {
                    return Err(LowerError { message: "only named function calls can be lowered".into() });
                };
                for arg in arguments { self.expression(arg)?; }
                self.emit(Instruction::Call(name.clone(), arguments.len()));
            }
        }
        Ok(())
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
}
