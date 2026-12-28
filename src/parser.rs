use crate::lexer::{Token, TokenKind};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Integer(i64),
    Decimal(f64),
    String(String),
    Boolean(bool),
    Null,
    Variable(String),
    Assign { name: String, value: Box<Expr> },
    SetField { root: String, path: Vec<String>, value: Box<Expr> },
    Unary { operator: TokenKind, right: Box<Expr> },
    Binary { left: Box<Expr>, operator: TokenKind, right: Box<Expr> },
    Grouping(Box<Expr>),
    Call { callee: Box<Expr>, arguments: Vec<Expr> },
    List(Vec<Expr>),
    Index { collection: Box<Expr>, index: Box<Expr> },
    Get { object: Box<Expr>, name: String },
    StructInit { name: String, fields: Vec<(String, Expr)> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Let { name: String, mutable: bool, type_annotation: Option<String>, initializer: Expr },
    Print(Expr),
    Expression(Expr),
    Block(Vec<Stmt>),
    If { condition: Expr, then_branch: Box<Stmt>, else_branch: Option<Box<Stmt>> },
    While { condition: Expr, body: Box<Stmt> },
    Function { name: String, parameters: Vec<String>, parameter_types: Vec<Option<String>>, return_type: Option<String>, body: Vec<Stmt> },
    Return(Option<Expr>),
    Struct { name: String, fields: Vec<(String, String)> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

pub struct Parser {
    tokens: Vec<Token>,
    current: usize,
    enum_variants: HashMap<String, Vec<String>>,
    match_temp_counter: usize,
    import_aliases: HashMap<String, Vec<String>>,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, current: 0, enum_variants: HashMap::new(), match_temp_counter: 0, import_aliases: HashMap::new() }
    }

    /// Return package and standard-library import aliases declared by this module.
    pub fn imports(&self) -> &HashMap<String, Vec<String>> {
        &self.import_aliases
    }

    pub fn parse(&mut self) -> Result<Vec<Stmt>, ParseError> {
        let mut statements = Vec::new();
        let mut module_body_started = false;
        while !self.is_at_end() {
            if self.matches(&[TokenKind::Use]) {
                if module_body_started {
                    let token = self.previous();
                    return Err(ParseError {
                        message: "use declarations must appear before module declarations".into(),
                        line: token.line,
                        column: token.column,
                    });
                }
                self.use_declaration()?;
            } else if self.matches(&[TokenKind::Enum]) {
                module_body_started = true;
                statements.extend(self.enum_declaration()?);
            } else {
                module_body_started = true;
                statements.push(self.declaration()?);
            }
        }
        Ok(statements)
    }

    fn declaration(&mut self) -> Result<Stmt, ParseError> {
        if self.check(&TokenKind::Use) {
            let token = self.peek();
            return Err(ParseError { message: "use declarations are only allowed at module scope".into(), line: token.line, column: token.column });
        }
        if self.check(&TokenKind::Enum) {
            let token = self.peek();
            return Err(ParseError { message: "enum declarations are only allowed at module scope".into(), line: token.line, column: token.column });
        }
        if self.matches(&[TokenKind::Fn]) {
            return self.function();
        }
        if self.matches(&[TokenKind::Struct]) {
            return self.struct_declaration();
        }
        if self.matches(&[TokenKind::Let]) {
            return self.let_declaration(false);
        }
        if self.matches(&[TokenKind::Mut]) {
            return self.let_declaration(true);
        }
        self.statement()
    }

    fn use_declaration(&mut self) -> Result<(), ParseError> {
        let root = self.consume_identifier("expected module or package name after 'use'")?;
        let (path, default_alias) = if self.matches(&[TokenKind::Dot]) {
            let module = self.consume_identifier("expected module name after namespace")?;
            if root != "std" || !matches!(module.as_str(), "math" | "strings" | "encoding" | "collections" | "time") {
                return Err(self.error_here(&format!("unknown import module '{root}.{module}'")));
            }
            (vec![root, module.clone()], module)
        } else {
            if matches!(root.as_str(), "std" | "print" | "len" | "type_of" | "to_string") {
                return Err(self.error_here(&format!("'{root}' cannot be used as a package alias")));
            }
            (vec![root.clone()], root)
        };
        let alias = if self.matches(&[TokenKind::As]) {
            self.consume_identifier("expected import alias after 'as'")?
        } else { default_alias };
        if matches!(alias.as_str(), "std" | "print" | "len" | "type_of" | "to_string") {
            return Err(self.error_here(&format!("'{alias}' cannot be used as an import alias")));
        }
        if self.import_aliases.contains_key(&alias) {
            return Err(self.error_here(&format!("import alias '{alias}' is already declared")));
        }
        self.import_aliases.insert(alias, path);
        self.matches(&[TokenKind::Semicolon]);
        Ok(())
    }

    fn struct_declaration(&mut self) -> Result<Stmt, ParseError> {
        let name = self.consume_identifier("expected structure name")?;
        self.reject_import_alias_collision(&name)?;
        self.consume(&TokenKind::LeftBrace, "expected '{' after structure name")?;
        let mut fields = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let field_name = self.consume_identifier("expected field name")?;
            self.consume(&TokenKind::Colon, "expected ':' after field name")?;
            let field_type = self.type_annotation()?;
            fields.push((field_name, field_type));
            if !self.matches(&[TokenKind::Comma]) { break; }
            if self.check(&TokenKind::RightBrace) { break; }
        }
        self.consume(&TokenKind::RightBrace, "expected '}' after structure fields")?;
        Ok(Stmt::Struct { name, fields })
    }


    fn enum_declaration(&mut self) -> Result<Vec<Stmt>, ParseError> {
        let name = self.consume_identifier("expected enum name")?;
        if self.enum_variants.contains_key(&name) {
            let token = self.previous();
            return Err(ParseError { message: format!("enum '{name}' is declared more than once"), line: token.line, column: token.column });
        }
        self.consume(&TokenKind::LeftBrace, "expected '{' after enum name")?;
        let mut variants = Vec::new();
        let mut seen = HashSet::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let variant = self.consume_identifier("expected enum variant name")?;
            if !seen.insert(variant.clone()) {
                let token = self.previous();
                return Err(ParseError { message: format!("enum variant '{variant}' is declared more than once"), line: token.line, column: token.column });
            }
            variants.push(variant);
            if !self.matches(&[TokenKind::Comma]) { break; }
            if self.check(&TokenKind::RightBrace) { break; }
        }
        self.consume(&TokenKind::RightBrace, "expected '}' after enum variants")?;
        if variants.is_empty() {
            let token = self.previous();
            return Err(ParseError { message: format!("enum '{name}' must declare at least one variant"), line: token.line, column: token.column });
        }
        self.enum_variants.insert(name.clone(), variants.clone());
        let fields = variants.iter().map(|variant| (variant.clone(), name.clone())).collect::<Vec<_>>();
        let values = variants.iter().map(|variant| (variant.clone(), Expr::String(format!("{name}.{variant}")))).collect::<Vec<_>>();
        Ok(vec![
            Stmt::Struct { name: name.clone(), fields },
            Stmt::Let {
                name: name.clone(),
                mutable: false,
                type_annotation: None,
                initializer: Expr::StructInit { name, fields: values },
            },
        ])
    }

    fn match_statement(&mut self) -> Result<Stmt, ParseError> {
        let subject = self.expression()?;
        self.consume(&TokenKind::LeftBrace, "expected '{' after match subject")?;
        let mut arms: Vec<(Option<String>, Stmt)> = Vec::new();
        let mut enum_name: Option<String> = None;
        let mut covered = HashSet::new();
        let mut wildcard_seen = false;
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let first = self.consume_identifier("expected enum variant or '_' in match arm")?;
            let pattern = if first == "_" {
                if wildcard_seen { return Err(self.error_here("match may contain only one wildcard arm")); }
                wildcard_seen = true;
                None
            } else {
                if wildcard_seen { return Err(self.error_here("wildcard arm must be the final match arm")); }
                self.consume(&TokenKind::Dot, "expected '.' in qualified enum match pattern")?;
                let variant = self.consume_identifier("expected enum variant after '.'")?;
                let known = self.enum_variants.get(&first)
                    .ok_or_else(|| self.error_here(&format!("unknown enum '{first}' in match pattern")))?;
                if !known.contains(&variant) {
                    return Err(self.error_here(&format!("enum '{first}' has no variant '{variant}'")));
                }
                if let Some(expected) = &enum_name {
                    if expected != &first {
                        return Err(self.error_here("all match arms must use variants from the same enum"));
                    }
                } else {
                    enum_name = Some(first.clone());
                }
                if !covered.insert(variant.clone()) {
                    return Err(self.error_here(&format!("duplicate match arm '{first}.{variant}'")));
                }
                Some(format!("{first}.{variant}"))
            };
            self.consume(&TokenKind::FatArrow, "expected '=>' after match pattern")?;
            let body = self.statement_or_block()?;
            arms.push((pattern, body));
            if self.matches(&[TokenKind::Comma]) { continue; }
            if !self.check(&TokenKind::RightBrace) {
                return Err(self.error_here("expected ',' between match arms"));
            }
        }
        self.consume(&TokenKind::RightBrace, "expected '}' after match arms")?;
        if arms.is_empty() { return Err(self.error_here("match requires at least one arm")); }
        if !wildcard_seen {
            let name = enum_name.as_ref().ok_or_else(|| self.error_here("match requires enum variant arms or a wildcard"))?;
            let variants = self.enum_variants.get(name).expect("enum name was validated");
            let missing = variants.iter().filter(|variant| !covered.contains(*variant)).cloned().collect::<Vec<_>>();
            if !missing.is_empty() {
                return Err(self.error_here(&format!("non-exhaustive match for '{name}'; missing: {}", missing.join(", "))));
            }
        }
        let mut temp = format!("__qvx_match_{}", self.match_temp_counter);
        self.match_temp_counter += 1;
        while self.tokens.iter().any(|token| matches!(&token.kind, TokenKind::Identifier(name) if name == &temp)) {
            temp = format!("__qvx_match_{}", self.match_temp_counter);
            self.match_temp_counter += 1;
        }
        let mut fallback: Option<Box<Stmt>> = None;
        for (pattern, body) in arms.into_iter().rev() {
            if let Some(pattern) = pattern {
                let condition = Expr::Binary {
                    left: Box::new(Expr::Variable(temp.clone())),
                    operator: TokenKind::EqualEqual,
                    right: Box::new(Expr::String(pattern)),
                };
                fallback = Some(Box::new(Stmt::If {
                    condition,
                    then_branch: Box::new(body),
                    else_branch: fallback,
                }));
            } else {
                fallback = Some(Box::new(body));
            }
        }
        Ok(Stmt::Block(vec![
            Stmt::Let { name: temp, mutable: false, type_annotation: None, initializer: subject },
            *fallback.expect("non-empty match has a body"),
        ]))
    }

    fn error_here(&self, message: &str) -> ParseError {
        let token = self.peek();
        ParseError { message: message.into(), line: token.line, column: token.column }
    }

    fn function(&mut self) -> Result<Stmt, ParseError> {
        let name = self.consume_identifier("expected function name")?;
        self.reject_import_alias_collision(&name)?;
        self.consume(&TokenKind::LeftParen, "expected '(' after function name")?;
        let mut parameters = Vec::new();
        let mut parameter_types = Vec::new();
        if !self.check(&TokenKind::RightParen) {
            loop {
                parameters.push(self.consume_identifier("expected parameter name")?);
                let parameter_type = if self.matches(&[TokenKind::Colon]) {
                    Some(self.type_annotation()?)
                } else {
                    None
                };
                parameter_types.push(parameter_type);
                if !self.matches(&[TokenKind::Comma]) { break; }
                if self.check(&TokenKind::RightParen) { break; }
            }
        }
        self.consume(&TokenKind::RightParen, "expected ')' after parameters")?;
        let return_type = if self.matches(&[TokenKind::Arrow]) {
            Some(self.type_annotation()?)
        } else {
            None
        };
        self.consume(&TokenKind::LeftBrace, "expected '{' before function body")?;
        let body = self.block_contents()?;
        Ok(Stmt::Function { name, parameters, parameter_types, return_type, body })
    }

    fn let_declaration(&mut self, mutable: bool) -> Result<Stmt, ParseError> {
        let name = self.consume_identifier("expected variable name")?;
        self.reject_import_alias_collision(&name)?;
        let type_annotation = if self.matches(&[TokenKind::Colon]) {
            Some(self.type_annotation()?)
        } else {
            None
        };
        self.consume(&TokenKind::Equal, "expected '=' after variable name or type")?;
        let initializer = self.expression()?;
        self.matches(&[TokenKind::Semicolon]);
        Ok(Stmt::Let { name, mutable, type_annotation, initializer })
    }

    fn statement(&mut self) -> Result<Stmt, ParseError> {
        if self.matches(&[TokenKind::Match]) { return self.match_statement(); }
        if self.matches(&[TokenKind::Print]) {
            let value = self.expression()?;
            self.matches(&[TokenKind::Semicolon]);
            return Ok(Stmt::Print(value));
        }
        if self.matches(&[TokenKind::Return]) {
            let value = if self.check(&TokenKind::RightBrace) || self.check(&TokenKind::Eof) {
                None
            } else {
                Some(self.expression()?)
            };
            self.matches(&[TokenKind::Semicolon]);
            return Ok(Stmt::Return(value));
        }
        if self.matches(&[TokenKind::If]) {
            self.consume(&TokenKind::LeftParen, "expected '(' after 'if'")?;
            let condition = self.expression()?;
            self.consume(&TokenKind::RightParen, "expected ')' after condition")?;
            let then_branch = Box::new(self.statement_or_block()?);
            let else_branch = if self.matches(&[TokenKind::Else]) {
                Some(Box::new(self.statement_or_block()?))
            } else { None };
            return Ok(Stmt::If { condition, then_branch, else_branch });
        }
        if self.matches(&[TokenKind::While]) {
            self.consume(&TokenKind::LeftParen, "expected '(' after 'while'")?;
            let condition = self.expression()?;
            self.consume(&TokenKind::RightParen, "expected ')' after condition")?;
            let body = Box::new(self.statement_or_block()?);
            return Ok(Stmt::While { condition, body });
        }
        if self.matches(&[TokenKind::LeftBrace]) {
            return Ok(Stmt::Block(self.block_contents()?));
        }
        let expr = self.expression()?;
        self.matches(&[TokenKind::Semicolon]);
        Ok(Stmt::Expression(expr))
    }

    fn statement_or_block(&mut self) -> Result<Stmt, ParseError> {
        if self.matches(&[TokenKind::LeftBrace]) {
            Ok(Stmt::Block(self.block_contents()?))
        } else {
            self.statement()
        }
    }

    fn block_contents(&mut self) -> Result<Vec<Stmt>, ParseError> {
        let mut statements = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            statements.push(self.declaration()?);
        }
        self.consume(&TokenKind::RightBrace, "expected '}' after block")?;
        Ok(statements)
    }

    fn expression(&mut self) -> Result<Expr, ParseError> { self.assignment() }

    fn assignment(&mut self) -> Result<Expr, ParseError> {
        let expr = self.logical_or()?;
        if self.matches(&[TokenKind::Equal]) {
            let equals = self.previous().clone();
            let value = self.assignment()?;
            match expr {
                Expr::Variable(name) => return Ok(Expr::Assign { name, value: Box::new(value) }),
                target @ Expr::Get { .. } => {
                    if let Some((root, path)) = Self::field_assignment_target(target) {
                        return Ok(Expr::SetField { root, path, value: Box::new(value) });
                    }
                }
                _ => {}
            }
            return Err(ParseError {
                message: "invalid assignment target; expected a variable or structure field".into(),
                line: equals.line,
                column: equals.column,
            });
        }
        Ok(expr)
    }

    fn field_assignment_target(expr: Expr) -> Option<(String, Vec<String>)> {
        fn collect(expr: Expr, path: &mut Vec<String>) -> Option<String> {
            match expr {
                Expr::Variable(root) => Some(root),
                Expr::Get { object, name } => {
                    let root = collect(*object, path)?;
                    path.push(name);
                    Some(root)
                }
                _ => None,
            }
        }
        let mut path = Vec::new();
        let root = collect(expr, &mut path)?;
        Some((root, path))
    }

    fn logical_or(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.logical_and()?;
        while self.matches(&[TokenKind::OrOr]) {
            let operator = self.previous().kind.clone();
            let right = self.logical_and()?;
            expr = Expr::Binary { left: Box::new(expr), operator, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn logical_and(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.equality()?;
        while self.matches(&[TokenKind::AndAnd]) {
            let operator = self.previous().kind.clone();
            let right = self.equality()?;
            expr = Expr::Binary { left: Box::new(expr), operator, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn equality(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.comparison()?;
        while self.matches(&[TokenKind::EqualEqual, TokenKind::BangEqual]) {
            let operator = self.previous().kind.clone();
            let right = self.comparison()?;
            expr = Expr::Binary { left: Box::new(expr), operator, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn comparison(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.term()?;
        while self.matches(&[TokenKind::Greater, TokenKind::GreaterEqual, TokenKind::Less, TokenKind::LessEqual]) {
            let operator = self.previous().kind.clone();
            let right = self.term()?;
            expr = Expr::Binary { left: Box::new(expr), operator, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn term(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.factor()?;
        while self.matches(&[TokenKind::Plus, TokenKind::Minus]) {
            let operator = self.previous().kind.clone();
            let right = self.factor()?;
            expr = Expr::Binary { left: Box::new(expr), operator, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn factor(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.unary()?;
        while self.matches(&[TokenKind::Star, TokenKind::Slash, TokenKind::Percent]) {
            let operator = self.previous().kind.clone();
            let right = self.unary()?;
            expr = Expr::Binary { left: Box::new(expr), operator, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn unary(&mut self) -> Result<Expr, ParseError> {
        if self.matches(&[TokenKind::Bang, TokenKind::Minus]) {
            let operator = self.previous().kind.clone();
            let right = self.unary()?;
            return Ok(Expr::Unary { operator, right: Box::new(right) });
        }
        self.call()
    }

    fn call(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.primary()?;
        loop {
            if self.matches(&[TokenKind::LeftParen]) {
                let mut arguments = Vec::new();
                if !self.check(&TokenKind::RightParen) {
                    loop {
                        arguments.push(self.expression()?);
                        if !self.matches(&[TokenKind::Comma]) { break; }
                        if self.check(&TokenKind::RightParen) { break; }
                    }
                }
                self.consume(&TokenKind::RightParen, "expected ')' after arguments")?;
                expr = Expr::Call { callee: Box::new(expr), arguments };
            } else if self.matches(&[TokenKind::LeftBracket]) {
                let index = self.expression()?;
                self.consume(&TokenKind::RightBracket, "expected ']' after index")?;
                expr = Expr::Index { collection: Box::new(expr), index: Box::new(index) };
            } else if self.matches(&[TokenKind::Dot]) {
                let name = self.consume_identifier("expected field name after '.'")?;
                expr = Expr::Get { object: Box::new(expr), name };
            } else { break; }
        }
        Ok(expr)
    }

    fn looks_like_qualified_struct_initializer(&self) -> bool {
        if !self.check(&TokenKind::Dot) { return false; }
        matches!(self.tokens.get(self.current + 1).map(|token| &token.kind), Some(TokenKind::Identifier(_)))
            && self.tokens.get(self.current + 2).is_some_and(|token| token.kind == TokenKind::LeftBrace)
    }

    fn looks_like_struct_initializer(&self) -> bool {
        if !self.check(&TokenKind::LeftBrace) {
            return false;
        }
        let Some(first) = self.tokens.get(self.current + 1) else {
            return false;
        };
        if matches!(first.kind, TokenKind::RightBrace) {
            return true;
        }
        matches!(first.kind, TokenKind::Identifier(_))
            && self.tokens.get(self.current + 2)
                .is_some_and(|token| token.kind == TokenKind::Colon)
    }

    fn primary(&mut self) -> Result<Expr, ParseError> {
        let token = self.advance().clone();
        match token.kind {
            TokenKind::Integer(text) => text.parse::<i64>()
                .map(Expr::Integer)
                .map_err(|_| ParseError { message: "integer literal is out of range".into(), line: token.line, column: token.column }),
            TokenKind::Decimal(text) => text.parse::<f64>()
                .map(Expr::Decimal)
                .map_err(|_| ParseError { message: "invalid decimal literal".into(), line: token.line, column: token.column }),
            TokenKind::StringLiteral(value) => Ok(Expr::String(value)),
            TokenKind::True => Ok(Expr::Boolean(true)),
            TokenKind::False => Ok(Expr::Boolean(false)),
            TokenKind::Null => Ok(Expr::Null),
            TokenKind::Text => Ok(Expr::Variable("text".into())),
            TokenKind::Identifier(name) => {
                if self.looks_like_qualified_struct_initializer() {
                    self.consume(&TokenKind::Dot, "expected '.' in qualified structure name")?;
                    let structure_name = self.consume_identifier("expected structure name after package namespace")?;
                    let path = self.import_aliases.get(&name)
                        .ok_or_else(|| self.error_here(&format!("'{name}' is not an imported package namespace")))?;
                    let qualified_name = format!("{}.{}", path.join("."), structure_name);
                    self.consume(&TokenKind::LeftBrace, "expected '{' after qualified structure name")?;
                    let mut fields = Vec::new();
                    if !self.check(&TokenKind::RightBrace) {
                        loop {
                            let field_name = self.consume_identifier("expected field name in structure initializer")?;
                            self.consume(&TokenKind::Colon, "expected ':' after structure field name")?;
                            fields.push((field_name, self.expression()?));
                            if !self.matches(&[TokenKind::Comma]) { break; }
                            if self.check(&TokenKind::RightBrace) { break; }
                        }
                    }
                    self.consume(&TokenKind::RightBrace, "expected '}' after structure initializer")?;
                    Ok(Expr::StructInit { name: qualified_name, fields })
                } else if self.looks_like_struct_initializer() {
                    self.advance();
                    let mut fields = Vec::new();
                    if !self.check(&TokenKind::RightBrace) {
                        loop {
                            let field_name = self.consume_identifier("expected field name in structure initializer")?;
                            self.consume(&TokenKind::Colon, "expected ':' after structure field name")?;
                            fields.push((field_name, self.expression()?));
                            if !self.matches(&[TokenKind::Comma]) { break; }
                            if self.check(&TokenKind::RightBrace) { break; }
                        }
                    }
                    self.consume(&TokenKind::RightBrace, "expected '}' after structure initializer")?;
                    Ok(Expr::StructInit { name, fields })
                } else if let Some(path) = self.import_aliases.get(&name) {
                    let mut expr = Expr::Variable(path[0].clone());
                    for part in &path[1..] {
                        expr = Expr::Get { object: Box::new(expr), name: part.clone() };
                    }
                    Ok(expr)
                } else {
                    Ok(Expr::Variable(name))
                }
            },
            TokenKind::LeftBracket => {
                let mut elements = Vec::new();
                if !self.check(&TokenKind::RightBracket) {
                    loop {
                        elements.push(self.expression()?);
                        if !self.matches(&[TokenKind::Comma]) { break; }
                        if self.check(&TokenKind::RightBracket) { break; }
                    }
                }
                self.consume(&TokenKind::RightBracket, "expected closing bracket after list elements")?;
                Ok(Expr::List(elements))
            }
            TokenKind::LeftParen => {
                let expr = self.expression()?;
                self.consume(&TokenKind::RightParen, "expected ')' after expression")?;
                Ok(Expr::Grouping(Box::new(expr)))
            }
            _ => Err(ParseError { message: "expected an expression".into(), line: token.line, column: token.column }),
        }
    }

    fn type_annotation(&mut self) -> Result<String, ParseError> {
        let name = self.consume_identifier("expected type name")?;
        if name == "list" && self.matches(&[TokenKind::Less]) {
            let element = self.type_annotation()?;
            self.consume(&TokenKind::Greater, "expected '>' after list element type")?;
            return Ok(format!("list<{element}>"));
        }

        let mut path = vec![name];
        while self.matches(&[TokenKind::Dot]) {
            path.push(self.consume_identifier("expected type name after '.'")?);
        }
        if path.len() > 1 {
            if let Some(imported_path) = self.import_aliases.get(&path[0]) {
                let mut resolved = imported_path.clone();
                resolved.extend(path.into_iter().skip(1));
                return Ok(resolved.join("."));
            }
        }
        Ok(path.join("."))
    }

    fn reject_import_alias_collision(&self, name: &str) -> Result<(), ParseError> {
        if self.import_aliases.contains_key(name) {
            let token = self.previous();
            return Err(ParseError {
                message: format!("'{name}' is already reserved by an imported module alias"),
                line: token.line,
                column: token.column,
            });
        }
        Ok(())
    }

    fn consume_identifier(&mut self, message: &str) -> Result<String, ParseError> {
        let token = self.advance().clone();
        match token.kind {
            TokenKind::Identifier(name) => Ok(name),
            TokenKind::Text => Ok("text".into()),
            _ => {
                Err(ParseError { message: message.into(), line: token.line, column: token.column })
            }
        }
    }

    fn consume(&mut self, expected: &TokenKind, message: &str) -> Result<(), ParseError> {
        if self.check(expected) {
            self.advance();
            Ok(())
        } else {
            let token = self.peek();
            Err(ParseError { message: message.into(), line: token.line, column: token.column })
        }
    }

    fn matches(&mut self, kinds: &[TokenKind]) -> bool {
        for kind in kinds {
            if self.check(kind) {
                self.advance();
                return true;
            }
        }
        false
    }

    fn check(&self, kind: &TokenKind) -> bool {
        if self.is_at_end() { return *kind == TokenKind::Eof; }
        std::mem::discriminant(&self.peek().kind) == std::mem::discriminant(kind)
    }

    fn advance(&mut self) -> &Token {
        if !self.is_at_end() { self.current += 1; }
        self.previous()
    }

    fn is_at_end(&self) -> bool { self.peek().kind == TokenKind::Eof }
    fn peek(&self) -> &Token { &self.tokens[self.current] }
    fn previous(&self) -> &Token { &self.tokens[self.current.saturating_sub(1)] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;

    fn parse(source: &str) -> Result<Vec<Stmt>, ParseError> {
        let tokens = Lexer::new(source).scan_tokens().expect("lexer should succeed");
        Parser::new(tokens).parse()
    }

    fn qualified_name(expr: &Expr) -> Option<String> {
        match expr {
            Expr::Variable(name) => Some(name.clone()),
            Expr::Get { object, name } => Some(format!("{}.{}", qualified_name(object)?, name)),
            _ => None,
        }
    }

    #[test]
    fn parses_structure_declarations_and_typed_fields() {
        let statements = parse("struct Student { name: string, age: integer, scores: list<integer> }").unwrap();
        assert!(matches!(&statements[0], Stmt::Struct { name, fields }
            if name == "Student" && fields == &vec![
                ("name".into(), "string".into()),
                ("age".into(), "integer".into()),
                ("scores".into(), "list<integer>".into())
            ]));
    }

    #[test]
    fn parses_imported_package_types_with_aliases() {
        let statements = parse("use common as shared; fn create() -> shared.Point { return shared.Point { x: 1 } }").unwrap();
        assert!(matches!(&statements[0], Stmt::Function { return_type: Some(name), .. } if name == "common.Point"));
    }

    #[test]
    fn parses_package_qualified_structure_initializers_and_aliases() {
        let statements = parse("use math as arithmetic; let point = arithmetic.Point { x: 3, y: 4 }").unwrap();
        assert!(matches!(&statements[0], Stmt::Let {
            initializer: Expr::StructInit { name, fields }, ..
        } if name == "math.Point" && fields.len() == 2));
    }

    #[test]
    fn parses_structure_initializers_and_field_expressions() {
        let statements = parse("let student = Student { name: \"Ada\", age: 20, };").unwrap();
        assert!(matches!(&statements[0], Stmt::Let {
            initializer: Expr::StructInit { name, fields }, ..
        } if name == "Student" && fields.len() == 2
            && fields[0].0 == "name" && matches!(&fields[0].1, Expr::String(value) if value == "Ada")
            && fields[1].0 == "age" && matches!(&fields[1].1, Expr::Integer(20))));
    }

    #[test]
    fn parses_lists_and_chained_indexing() {
        let statements = parse("let values = [10, 20, 30,]; print(values[1])").unwrap();
        assert_eq!(statements.len(), 2);
        assert!(matches!(&statements[0], Stmt::Let { initializer: Expr::List(items), .. } if items.len() == 3));
        assert!(matches!(&statements[1], Stmt::Print(Expr::Grouping(inner))
            if matches!(inner.as_ref(), Expr::Index { .. })));
    }

    #[test]
    fn parses_chained_structure_field_access() {
        let statements = parse("print(student.profile.name)").unwrap();
        assert!(matches!(&statements[0], Stmt::Print(Expr::Grouping(inner))
            if matches!(inner.as_ref(), Expr::Get { name, object }
                if name == "name" && matches!(object.as_ref(), Expr::Get { name, .. } if name == "profile"))));
    }

    #[test]
    fn parses_variable_and_print() {
        let statements = parse("let total = 2 + 3; print(total)").unwrap();
        assert_eq!(statements.len(), 2);
        assert!(matches!(statements[0], Stmt::Let { .. }));
        assert!(matches!(statements[1], Stmt::Print(_)));
    }

    #[test]
    fn multiplication_has_higher_precedence_than_addition() {
        let statements = parse("print(2 + 3 * 4)").unwrap();
        let Stmt::Print(Expr::Grouping(inner)) = &statements[0] else {
            panic!("expected grouped print expression");
        };
        let Expr::Binary { operator: TokenKind::Plus, right, .. } = inner.as_ref() else {
            panic!("addition should be the outer operation");
        };
        assert!(matches!(right.as_ref(), Expr::Binary { operator: TokenKind::Star, .. }),
            "multiplication should bind more tightly than addition");
    }


    #[test]
    fn parses_right_associative_assignment() {
        let statements = parse("mut a = 0; mut b = 0; a = b = 4").unwrap();
        let Stmt::Expression(Expr::Assign { name, value }) = &statements[2] else {
            panic!("expected assignment expression");
        };
        assert_eq!(name, "a");
        assert!(matches!(value.as_ref(), Expr::Assign { name, .. } if name == "b"));
    }

    #[test]
    fn rejects_non_variable_assignment_target() {
        let error = parse("(a + b) = 4").unwrap_err();
        assert!(error.message.contains("invalid assignment target"));
    }

    #[test]
    fn parses_builtin_module_imports_and_aliases() {
        let statements = parse("use std.math; use std.strings as textops; print(math.factorial(5)); print(textops.reverse(\"abc\"))").unwrap();
        assert_eq!(statements.len(), 2);
        let Stmt::Print(Expr::Grouping(math_call)) = &statements[0] else { panic!("expected grouped imported math call"); };
        let Expr::Call { callee, .. } = math_call.as_ref() else { panic!("expected math call"); };
        assert_eq!(qualified_name(callee).as_deref(), Some("std.math.factorial"));
        let Stmt::Print(Expr::Grouping(strings_call)) = &statements[1] else { panic!("expected grouped aliased strings call"); };
        let Expr::Call { callee, .. } = strings_call.as_ref() else { panic!("expected strings call"); };
        assert_eq!(qualified_name(callee).as_deref(), Some("std.strings.reverse"));
    }

    #[test]
    fn parses_local_package_imports_and_aliases() {
        let statements = parse("use math; use data as records; print(math.double(2)); print(records.load())").unwrap();
        assert_eq!(statements.len(), 2);
        assert!(parse("use math; use math as arithmetic").unwrap_err().message.contains("already declared"));
    }

    #[test]
    fn rejects_unknown_duplicate_and_nested_imports() {
        assert!(parse("use std.filesystem").unwrap_err().message.contains("unknown import module"));
        assert!(parse("use std.math; use std.math as math").unwrap_err().message.contains("already declared"));
        assert!(parse("use std.math; let math = 2").unwrap_err().message.contains("reserved by an imported module alias"));
        assert!(parse("use std.math as std").unwrap_err().message.contains("cannot be used as an import alias"));
        assert!(parse("if (true) { use std.math }").unwrap_err().message.contains("only allowed at module scope"));
        assert!(parse("let value = 1; use std.math").unwrap_err().message.contains("before module declarations"));
    }

    #[test]
    fn parses_remainder_and_trailing_commas_in_function_calls() {
        let statements = parse("fn add(a: integer, b: integer,) -> integer { return a + b } print(add(17, 5,))").unwrap();
        assert_eq!(statements.len(), 2);
        let imports = parse("use std.collections; use std.time").unwrap();
        assert!(imports.is_empty());
    }

    #[test]
    fn parses_function_parameters_and_body() {
        let statements = parse("fn sum(a, b) { return a + b }").unwrap();
        assert!(matches!(&statements[0], Stmt::Function { name, parameters, .. } if name == "sum" && parameters.len() == 2));
    }

    #[test]
    fn parses_typed_function_parameters() {
        let statements = parse("fn sum(a: integer, b: decimal) { return a + b }").unwrap();
        assert!(matches!(&statements[0], Stmt::Function { parameter_types, .. }
            if parameter_types == &vec![Some("integer".into()), Some("decimal".into())]));
    }

    #[test]
    fn parses_function_return_type() {
        let statements = parse("fn sum(a: integer, b: integer) -> integer { return a + b }").unwrap();
        assert!(matches!(&statements[0], Stmt::Function { return_type, .. }
            if return_type.as_deref() == Some("integer")));
    }

    #[test]
    fn parses_typed_variable_declarations() {
        let statements = parse("let age: integer = 20; mut name: string = \"JagX\"").unwrap();
        assert!(matches!(&statements[0], Stmt::Let { type_annotation, .. } if type_annotation.as_deref() == Some("integer")));
        assert!(matches!(&statements[1], Stmt::Let { type_annotation, .. } if type_annotation.as_deref() == Some("string")));
    }

    #[test]
    fn parses_generic_list_annotations() {
        let statements = parse("let scores: list<integer> = [1, 2]; fn names(items: list<string>) -> list<integer> { return [1] }").unwrap();
        assert!(matches!(&statements[0], Stmt::Let { type_annotation, .. } if type_annotation.as_deref() == Some("list<integer>")));
        assert!(matches!(&statements[1], Stmt::Function { parameter_types, return_type, .. }
            if parameter_types[0].as_deref() == Some("list<string>") && return_type.as_deref() == Some("list<integer>")));
    }

    #[test]
    fn parses_null_literal() {
        let statements = parse("let missing = null; print(missing)").unwrap();
        assert!(matches!(&statements[0], Stmt::Let { initializer: Expr::Null, .. }));
    }

    #[test]
    fn reports_missing_closing_brace() {
        let error = parse("fn main() { print(1)").unwrap_err();
        assert!(error.message.contains("expected '}'"));
    }

    #[test]
    fn parses_if_else_and_while() {
        let statements = parse("if (true) { print(1) } else { print(2) } while (false) { print(3) }").unwrap();
        assert_eq!(statements.len(), 2);
        assert!(matches!(statements[0], Stmt::If { .. }));
        assert!(matches!(statements[1], Stmt::While { .. }));
    }

    #[test]
    fn parses_nested_structure_field_assignment() {
        let statements = parse("mut student = Student { profile: Profile { city: \"Lagos\" } }; student.profile.city = \"Abuja\"").unwrap();
        let Stmt::Expression(Expr::SetField { root, path, value }) = &statements[1] else {
            panic!("expected structure field assignment");
        };
        assert_eq!(root, "student");
        assert_eq!(path, &vec!["profile".to_string(), "city".to_string()]);
        assert!(matches!(value.as_ref(), Expr::String(city) if city == "Abuja"));
    }


    #[test]
    fn expands_enum_declarations_into_a_constant_variant_namespace() {
        let statements = parse("enum State { Offline, Online, } let current = State.Online").unwrap();
        assert!(matches!(&statements[0], Stmt::Struct { name, fields }
            if name == "State" && fields == &vec![("Offline".into(), "State".into()), ("Online".into(), "State".into())]));
        assert!(matches!(&statements[1], Stmt::Let { name, initializer: Expr::StructInit { name: structure, fields }, .. }
            if name == "State" && structure == "State" && fields.len() == 2
            && matches!(&fields[1].1, Expr::String(value) if value == "State.Online")));
    }

    #[test]
    fn parses_exhaustive_match_and_desugars_to_single_evaluation_branching() {
        let statements = parse("enum State { Offline, Online } let current = State.Online match current { State.Offline => print(0), State.Online => print(1) }").unwrap();
        assert!(matches!(&statements[3], Stmt::Block(items) if items.len() == 2
            && matches!(&items[0], Stmt::Let { name, .. } if name.starts_with("__qvx_match_"))
            && matches!(&items[1], Stmt::If { .. })));
    }

    #[test]
    fn rejects_non_exhaustive_and_duplicate_match_arms() {
        assert!(parse("enum State { Offline, Online } match State.Online { State.Online => print(1) }")
            .unwrap_err().message.contains("non-exhaustive"));
        assert!(parse("enum State { Offline, Online } match State.Online { State.Online => print(1), State.Online => print(2), State.Offline => print(0) }")
            .unwrap_err().message.contains("duplicate match arm"));
    }

    #[test]
    fn accepts_final_wildcard_and_rejects_non_final_wildcard() {
        assert!(parse("enum State { Offline, Online } match State.Online { State.Online => print(1), _ => print(0) }").is_ok());
        assert!(parse("enum State { Offline, Online } match State.Online { _ => print(0), State.Online => print(1) }")
            .unwrap_err().message.contains("wildcard arm must be the final"));
    }
    #[test]
    fn parses_logical_operators_with_and_precedence_over_or() {
        let statements = parse("print(true || false && false)").unwrap();
        let Stmt::Print(Expr::Binary { operator: TokenKind::OrOr, right, .. }) = &statements[0] else {
            panic!("expected OR expression at the root");
        };
        assert!(matches!(right.as_ref(), Expr::Binary { operator: TokenKind::AndAnd, .. }));
    }

}
