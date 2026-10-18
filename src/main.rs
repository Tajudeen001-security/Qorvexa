use std::env;
use std::fs;
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq)]
enum TokenKind {
    Identifier(String),
    Integer(String),
    Decimal(String),
    StringLiteral(String),
    Fn,
    Let,
    Mut,
    Return,
    If,
    Else,
    While,
    True,
    False,
    Print,
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    Comma,
    Semicolon,
    Colon,
    Arrow,
    Plus,
    Minus,
    Star,
    Slash,
    Equal,
    EqualEqual,
    Bang,
    BangEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
struct Token {
    kind: TokenKind,
    line: usize,
    column: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct LexError {
    message: String,
    line: usize,
    column: usize,
}

struct Lexer {
    chars: Vec<char>,
    start: usize,
    current: usize,
    line: usize,
    column: usize,
    token_line: usize,
    token_column: usize,
}

impl Lexer {
    fn new(source: &str) -> Self {
        Self {
            chars: source.chars().collect(),
            start: 0,
            current: 0,
            line: 1,
            column: 1,
            token_line: 1,
            token_column: 1,
        }
    }

    fn scan_tokens(&mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens = Vec::new();

        while !self.is_at_end() {
            self.start = self.current;
            self.token_line = self.line;
            self.token_column = self.column;
            let ch = self.advance();

            match ch {
                ' ' | '\r' | '\t' => {}
                '\n' => {}
                '(' => tokens.push(self.token(TokenKind::LeftParen)),
                ')' => tokens.push(self.token(TokenKind::RightParen)),
                '{' => tokens.push(self.token(TokenKind::LeftBrace)),
                '}' => tokens.push(self.token(TokenKind::RightBrace)),
                ',' => tokens.push(self.token(TokenKind::Comma)),
                ';' => tokens.push(self.token(TokenKind::Semicolon)),
                ':' => tokens.push(self.token(TokenKind::Colon)),
                '+' => tokens.push(self.token(TokenKind::Plus)),
                '*' => tokens.push(self.token(TokenKind::Star)),
                '/' if self.matches('/') => {
                    while self.peek() != '\n' && !self.is_at_end() {
                        self.advance();
                    }
                }
                '/' => tokens.push(self.token(TokenKind::Slash)),
                '-' if self.matches('>') => tokens.push(self.token(TokenKind::Arrow)),
                '-' => tokens.push(self.token(TokenKind::Minus)),
                '=' if self.matches('=') => tokens.push(self.token(TokenKind::EqualEqual)),
                '=' => tokens.push(self.token(TokenKind::Equal)),
                '!' if self.matches('=') => tokens.push(self.token(TokenKind::BangEqual)),
                '!' => tokens.push(self.token(TokenKind::Bang)),
                '<' if self.matches('=') => tokens.push(self.token(TokenKind::LessEqual)),
                '<' => tokens.push(self.token(TokenKind::Less)),
                '>' if self.matches('=') => tokens.push(self.token(TokenKind::GreaterEqual)),
                '>' => tokens.push(self.token(TokenKind::Greater)),
                '"' => tokens.push(self.string_literal()?),
                c if c.is_ascii_digit() => tokens.push(self.number()),
                c if is_identifier_start(c) => tokens.push(self.identifier()),
                other => {
                    return Err(LexError {
                        message: format!("unexpected character {other:?}"),
                        line: self.token_line,
                        column: self.token_column,
                    });
                }
            }
        }

        tokens.push(Token {
            kind: TokenKind::Eof,
            line: self.line,
            column: self.column,
        });
        Ok(tokens)
    }

    fn string_literal(&mut self) -> Result<Token, LexError> {
        let mut value = String::new();

        while !self.is_at_end() && self.peek() != '"' {
            let ch = self.advance();
            if ch == '\n' {
                return Err(LexError {
                    message: "newline inside string literal".to_string(),
                    line: self.token_line,
                    column: self.token_column,
                });
            }
            if ch == '\\' {
                if self.is_at_end() {
                    return Err(LexError {
                        message: "unterminated escape sequence".to_string(),
                        line: self.token_line,
                        column: self.token_column,
                    });
                }
                let escaped = self.advance();
                match escaped {
                    'n' => value.push('\n'),
                    'r' => value.push('\r'),
                    't' => value.push('\t'),
                    '"' => value.push('"'),
                    '\\' => value.push('\\'),
                    _ => {
                        return Err(LexError {
                            message: format!("unsupported escape sequence \\{escaped}"),
                            line: self.line,
                            column: self.column.saturating_sub(2),
                        });
                    }
                }
            } else {
                value.push(ch);
            }
        }

        if self.is_at_end() {
            return Err(LexError {
                message: "unterminated string literal".to_string(),
                line: self.token_line,
                column: self.token_column,
            });
        }

        self.advance(); // closing quote
        Ok(self.token(TokenKind::StringLiteral(value)))
    }

    fn number(&mut self) -> Token {
        while self.peek().is_ascii_digit() {
            self.advance();
        }

        let is_decimal = self.peek() == '.'
            && self.peek_next().is_ascii_digit();

        if is_decimal {
            self.advance(); // decimal point
            while self.peek().is_ascii_digit() {
                self.advance();
            }
        }

        let text: String = self.chars[self.start..self.current].iter().collect();
        if is_decimal {
            self.token(TokenKind::Decimal(text))
        } else {
            self.token(TokenKind::Integer(text))
        }
    }

    fn identifier(&mut self) -> Token {
        while is_identifier_continue(self.peek()) {
            self.advance();
        }

        let text: String = self.chars[self.start..self.current].iter().collect();
        let kind = match text.as_str() {
            "fn" => TokenKind::Fn,
            "let" => TokenKind::Let,
            "mut" => TokenKind::Mut,
            "return" => TokenKind::Return,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "print" => TokenKind::Print,
            _ => TokenKind::Identifier(text),
        };
        self.token(kind)
    }

    fn token(&self, kind: TokenKind) -> Token {
        Token {
            kind,
            line: self.token_line,
            column: self.token_column,
        }
    }

    fn is_at_end(&self) -> bool {
        self.current >= self.chars.len()
    }

    fn advance(&mut self) -> char {
        let ch = self.chars[self.current];
        self.current += 1;
        if ch == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        ch
    }

    fn matches(&mut self, expected: char) -> bool {
        if self.is_at_end() || self.chars[self.current] != expected {
            return false;
        }
        self.advance();
        true
    }

    fn peek(&self) -> char {
        self.chars.get(self.current).copied().unwrap_or('\0')
    }

    fn peek_next(&self) -> char {
        self.chars.get(self.current + 1).copied().unwrap_or('\0')
    }
}

fn is_identifier_start(ch: char) -> bool {
    ch == '_' || ch.is_ascii_alphabetic()
}

fn is_identifier_continue(ch: char) -> bool {
    ch == '_' || ch.is_ascii_alphanumeric()
}

fn usage(program: &str) {
    eprintln!("Qorvexa {VERSION} — early language-tooling prototype");
    eprintln!("Usage:");
    eprintln!("  {program} lex <source.qvx>   Tokenize a Qorvexa source file");
    eprintln!("  {program} --version         Show version");
    eprintln!();
    eprintln!("This prototype currently tokenizes source; parsing and execution are not implemented yet.");
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();

    if args.len() == 2 && (args[1] == "--version" || args[1] == "-V") {
        println!("Qorvexa {VERSION}");
        return Ok(());
    }

    if args.len() != 3 || args[1] != "lex" {
        usage(args.first().map(String::as_str).unwrap_or("qorvexa"));
        return Err("invalid command".to_string());
    }

    let path = &args[2];
    let source = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {path}: {error}"))?;

    let mut lexer = Lexer::new(&source);
    match lexer.scan_tokens() {
        Ok(tokens) => {
            for token in tokens {
                println!("{}:{}\t{:?}", token.line, token.column, token.kind);
            }
            Ok(())
        }
        Err(error) => Err(format!(
            "{path}:{}:{}: lexical error: {}",
            error.line, error.column, error.message
        )),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex(source: &str) -> Result<Vec<Token>, LexError> {
        Lexer::new(source).scan_tokens()
    }

    #[test]
    fn recognizes_keywords_identifiers_and_operators() {
        let tokens = lex("fn main() { let total = 2 + 3; print(total) }").unwrap();
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Fn));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Let));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Plus));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Print));
        assert_eq!(tokens.last().unwrap().kind, TokenKind::Eof);
    }

    #[test]
    fn reads_integer_and_decimal_literals() {
        let tokens = lex("42 3.14").unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Integer("42".to_string()));
        assert_eq!(tokens[1].kind, TokenKind::Decimal("3.14".to_string()));
    }

    #[test]
    fn decodes_string_escapes() {
        let tokens = lex(r#""hello\nworld\"""#).unwrap();
        assert_eq!(
            tokens[0].kind,
            TokenKind::StringLiteral("hello\nworld\"".to_string())
        );
    }

    #[test]
    fn skips_line_comments() {
        let tokens = lex("let x = 1; // comment\nprint(x)").unwrap();
        assert_eq!(tokens.iter().filter(|t| t.kind == TokenKind::Let).count(), 1);
        assert_eq!(tokens.iter().filter(|t| t.kind == TokenKind::Print).count(), 1);
    }

    #[test]
    fn reports_unterminated_string() {
        let error = lex(r#""unfinished"#).unwrap_err();
        assert!(error.message.contains("unterminated string"));
        assert_eq!(error.line, 1);
        assert_eq!(error.column, 1);
    }

    #[test]
    fn reports_unexpected_characters() {
        let error = lex("@").unwrap_err();
        assert!(error.message.contains("unexpected character"));
        assert_eq!(error.column, 1);
    }
}
