#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Identifier(String), Integer(String), Decimal(String), StringLiteral(String),
    Fn, Struct, Enum, Match, Use, As, Let, Mut, Return, If, Else, While, True, False, Null, Print,
    Component, State, On, Click, Input, Change, Submit, Button, Text, Image, TextInput, Checkbox,
    LeftParen, RightParen, LeftBrace, RightBrace, LeftBracket, RightBracket, Comma, Semicolon, Colon, Dot, Arrow, FatArrow,
    Plus, Minus, Star, Slash, Percent, Equal, EqualEqual, Bang, BangEqual, Less, LessEqual,
    Greater, GreaterEqual, AndAnd, OrOr, Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LexError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

pub struct Lexer {
    chars: Vec<char>, start: usize, current: usize, line: usize, column: usize,
    token_line: usize, token_column: usize,
}

impl Lexer {
    pub fn new(source: &str) -> Self {
        Self { chars: source.chars().collect(), start: 0, current: 0, line: 1, column: 1, token_line: 1, token_column: 1 }
    }

    pub fn scan_tokens(&mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens = Vec::new();
        while !self.is_at_end() {
            self.start = self.current;
            self.token_line = self.line;
            self.token_column = self.column;
            let ch = self.advance();
            match ch {
                ' ' | '\r' | '\t' | '\n' => {}
                '(' => tokens.push(self.token(TokenKind::LeftParen)),
                ')' => tokens.push(self.token(TokenKind::RightParen)),
                '[' => tokens.push(self.token(TokenKind::LeftBracket)),
                ']' => tokens.push(self.token(TokenKind::RightBracket)),
                '{' => tokens.push(self.token(TokenKind::LeftBrace)),
                '}' => tokens.push(self.token(TokenKind::RightBrace)),
                ',' => tokens.push(self.token(TokenKind::Comma)),
                ';' => tokens.push(self.token(TokenKind::Semicolon)),
                ':' => tokens.push(self.token(TokenKind::Colon)),
                '.' => tokens.push(self.token(TokenKind::Dot)),
                '+' => tokens.push(self.token(TokenKind::Plus)),
                '*' => tokens.push(self.token(TokenKind::Star)),
                '%' => tokens.push(self.token(TokenKind::Percent)),
                '/' if self.matches('/') => { while self.peek() != '\n' && !self.is_at_end() { self.advance(); } }
                '/' => tokens.push(self.token(TokenKind::Slash)),
                '-' if self.matches('>') => tokens.push(self.token(TokenKind::Arrow)),
                '-' => tokens.push(self.token(TokenKind::Minus)),
                '=' if self.matches('>') => tokens.push(self.token(TokenKind::FatArrow)),
                '=' if self.matches('=') => tokens.push(self.token(TokenKind::EqualEqual)),
                '=' => tokens.push(self.token(TokenKind::Equal)),
                '!' if self.matches('=') => tokens.push(self.token(TokenKind::BangEqual)),
                '!' => tokens.push(self.token(TokenKind::Bang)),
                '<' if self.matches('=') => tokens.push(self.token(TokenKind::LessEqual)),
                '<' => tokens.push(self.token(TokenKind::Less)),
                '>' if self.matches('=') => tokens.push(self.token(TokenKind::GreaterEqual)),
                '>' => tokens.push(self.token(TokenKind::Greater)),
                '&' if self.matches('&') => tokens.push(self.token(TokenKind::AndAnd)),
                '&' => return Err(LexError { message: "expected '&&' for logical AND".into(), line: self.token_line, column: self.token_column }),
                '|' if self.matches('|') => tokens.push(self.token(TokenKind::OrOr)),
                '|' => return Err(LexError { message: "expected '||' for logical OR".into(), line: self.token_line, column: self.token_column }),
                '"' => tokens.push(self.string_literal()?),
                c if c.is_ascii_digit() => tokens.push(self.number()),
                c if is_identifier_start(c) => tokens.push(self.identifier()),
                other => return Err(LexError { message: format!("unexpected character {other:?}"), line: self.token_line, column: self.token_column }),
            }
        }
        tokens.push(Token { kind: TokenKind::Eof, line: self.line, column: self.column });
        Ok(tokens)
    }

    fn string_literal(&mut self) -> Result<Token, LexError> {
        let mut value = String::new();
        while !self.is_at_end() && self.peek() != '"' {
            let ch = self.advance();
            if ch == '\n' { return Err(LexError { message: "newline inside string literal".into(), line: self.token_line, column: self.token_column }); }
            if ch == '\\' {
                if self.is_at_end() { return Err(LexError { message: "unterminated escape sequence".into(), line: self.token_line, column: self.token_column }); }
                match self.advance() {
                    'n' => value.push('\n'), 'r' => value.push('\r'), 't' => value.push('\t'),
                    '"' => value.push('"'), '\\' => value.push('\\'),
                    escaped => return Err(LexError { message: format!("unsupported escape sequence \\{escaped}"), line: self.line, column: self.column.saturating_sub(2) }),
                }
            } else { value.push(ch); }
        }
        if self.is_at_end() { return Err(LexError { message: "unterminated string literal".into(), line: self.token_line, column: self.token_column }); }
        self.advance();
        Ok(self.token(TokenKind::StringLiteral(value)))
    }

    fn number(&mut self) -> Token {
        while self.peek().is_ascii_digit() { self.advance(); }
        let decimal = self.peek() == '.' && self.peek_next().is_ascii_digit();
        if decimal { self.advance(); while self.peek().is_ascii_digit() { self.advance(); } }
        let text: String = self.chars[self.start..self.current].iter().collect();
        if decimal { self.token(TokenKind::Decimal(text)) } else { self.token(TokenKind::Integer(text)) }
    }

    fn identifier(&mut self) -> Token {
        while is_identifier_continue(self.peek()) { self.advance(); }
        let text: String = self.chars[self.start..self.current].iter().collect();
        let kind = match text.as_str() {
            "fn" => TokenKind::Fn, "struct" => TokenKind::Struct, "enum" => TokenKind::Enum, "match" => TokenKind::Match, "use" => TokenKind::Use, "as" => TokenKind::As, "let" => TokenKind::Let, "mut" => TokenKind::Mut,
            "return" => TokenKind::Return, "if" => TokenKind::If, "else" => TokenKind::Else,
            "while" => TokenKind::While, "true" => TokenKind::True, "false" => TokenKind::False,
            "null" => TokenKind::Null, "print" => TokenKind::Print,
            "component" => TokenKind::Component, "state" => TokenKind::State, "on" => TokenKind::On,
            "click" => TokenKind::Click, "input" => TokenKind::Input, "change" => TokenKind::Change,
            "submit" => TokenKind::Submit, "button" => TokenKind::Button, "text" => TokenKind::Text, "image" => TokenKind::Image, "text_input" => TokenKind::TextInput, "checkbox" => TokenKind::Checkbox,
            _ => TokenKind::Identifier(text),
        };
        self.token(kind)
    }

    fn token(&self, kind: TokenKind) -> Token { Token { kind, line: self.token_line, column: self.token_column } }
    fn is_at_end(&self) -> bool { self.current >= self.chars.len() }
    fn advance(&mut self) -> char {
        let ch = self.chars[self.current]; self.current += 1;
        if ch == '\n' { self.line += 1; self.column = 1; } else { self.column += 1; }
        ch
    }
    fn matches(&mut self, expected: char) -> bool {
        if self.is_at_end() || self.chars[self.current] != expected { return false; }
        self.advance(); true
    }
    fn peek(&self) -> char { self.chars.get(self.current).copied().unwrap_or('\0') }
    fn peek_next(&self) -> char { self.chars.get(self.current + 1).copied().unwrap_or('\0') }
}

fn is_identifier_start(ch: char) -> bool { ch == '_' || ch.is_ascii_alphabetic() }
fn is_identifier_continue(ch: char) -> bool { ch == '_' || ch.is_ascii_alphanumeric() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tokenizes_basic_program() {
        let tokens = Lexer::new("fn main() { let n = 2 + 3; print(n) }").scan_tokens().unwrap();
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Fn));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Plus));
        assert!(Lexer::new("print(17 % 5)").scan_tokens().unwrap().iter().any(|t| t.kind == TokenKind::Percent));
        assert!(Lexer::new("let nothing = null").scan_tokens().unwrap().iter().any(|t| t.kind == TokenKind::Null));
        assert_eq!(tokens.last().unwrap().kind, TokenKind::Eof);
    }
    #[test]
    fn tokenizes_field_access_dot() {
        let tokens = Lexer::new("student.name").scan_tokens().unwrap();
        assert!(tokens.iter().any(|token| token.kind == TokenKind::Dot));
    }

    #[test]
    fn reports_unterminated_string() {
        let error = Lexer::new("\"unfinished").scan_tokens().unwrap_err();
        assert!(error.message.contains("unterminated string"));
    }

    #[test]
    fn tokenizes_enum_match_and_fat_arrow() {
        let tokens = Lexer::new("enum State { Ready } match state { State.Ready => print(1) }").scan_tokens().unwrap();
        assert!(tokens.iter().any(|token| token.kind == TokenKind::Enum));
        assert!(tokens.iter().any(|token| token.kind == TokenKind::Match));
        assert!(tokens.iter().any(|token| token.kind == TokenKind::FatArrow));
    }
    #[test]
    fn tokenizes_logical_operators_and_rejects_single_character_forms() {
        let tokens = Lexer::new("true && false || !false").scan_tokens().unwrap();
        assert!(tokens.iter().any(|token| token.kind == TokenKind::AndAnd));
        assert!(tokens.iter().any(|token| token.kind == TokenKind::OrOr));
        assert!(Lexer::new("true & false").scan_tokens().unwrap_err().message.contains("expected '&&'"));
        assert!(Lexer::new("true | false").scan_tokens().unwrap_err().message.contains("expected '||'"));
    }

}
