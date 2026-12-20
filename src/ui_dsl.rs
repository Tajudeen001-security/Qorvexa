//! Parser for the first declarative Qorvexa component syntax.
//!
//! This is an isolated frontend parser milestone. Its AST is not yet connected
//! to the general-purpose language parser or an execution/rendering backend.

use crate::lexer::{Lexer, Token, TokenKind};
use crate::form_validation::FieldRules;

#[derive(Debug, Clone, PartialEq)]
pub enum UiLiteral {
    Integer(i64),
    Boolean(bool),
    String(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiStateType {
    Integer,
    Boolean,
    String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StateDeclaration {
    pub name: String,
    pub value_type: UiStateType,
    pub initial: UiLiteral,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiEventKind {
    Click,
    Input,
    Change,
    Submit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UiAction {
    Set { name: String, value: UiLiteral },
    Increment { name: String, amount: i64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiEventHandler {
    pub event: UiEventKind,
    pub action: UiAction,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UiElement {
    Button { label: String, handlers: Vec<UiEventHandler> },
    Text(UiLiteralOrBinding),
    Image { source: String, alt: String },
    TextInput { label: String, placeholder: String, state: String, rules: FieldRules },
    Checkbox { label: String, state: String },
    Container { layout: UiLayoutKind, children: Vec<UiElement> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLayoutKind { Surface, Row, Column, Overlay }

#[derive(Debug, Clone, PartialEq)]
pub enum UiLiteralOrBinding {
    Literal(UiLiteral),
    Binding(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub name: String,
    pub states: Vec<StateDeclaration>,
    pub elements: Vec<UiElement>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiDslError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

pub fn parse_component_source(source: &str) -> Result<Component, UiDslError> {
    let tokens = Lexer::new(source).scan_tokens().map_err(|error| UiDslError {
        message: error.message, line: error.line, column: error.column,
    })?;
    Parser { tokens, current: 0 }.component()
}

struct Parser {
    tokens: Vec<Token>,
    current: usize,
}

impl Parser {
    fn component(mut self) -> Result<Component, UiDslError> {
        self.consume(&TokenKind::Component, "expected 'component'")?;
        let name = self.identifier("expected component name")?;
        self.consume(&TokenKind::LeftBrace, "expected '{' after component name")?;
        let mut states = Vec::new();
        let mut elements = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.check(&TokenKind::Eof) {
            if self.matches(&TokenKind::State) {
                let state = self.state_declaration()?;
                if states.iter().any(|existing: &StateDeclaration| existing.name == state.name) {
                    return Err(self.error("state name is declared more than once"));
                }
                states.push(state);
            } else if self.matches(&TokenKind::Button) {
                elements.push(self.button()?);
            } else if self.matches(&TokenKind::Text) {
                elements.push(self.text_element()?);
            } else if self.matches(&TokenKind::Image) {
                elements.push(self.image_element()?);
            } else if self.matches(&TokenKind::TextInput) {
                elements.push(self.text_input_element()?);
            } else if self.matches(&TokenKind::Checkbox) {
                elements.push(self.checkbox_element()?);
            } else if matches!(&self.peek().kind, TokenKind::Identifier(name) if ["surface", "row", "column", "overlay"].contains(&name.as_str())) {
                elements.push(self.container()?);
            } else {
                return Err(self.error("expected state, button, text, or layout component"));
            }
            self.matches(&TokenKind::Semicolon);
        }
        self.consume(&TokenKind::RightBrace, "expected '}' after component body")?;
        if !self.check(&TokenKind::Eof) {
            return Err(self.error("unexpected tokens after component declaration"));
        }
        for element in &elements { self.validate_element(element, &states)?; }
        Ok(Component { name, states, elements })
    }

    fn validate_element(&self, element: &UiElement, states: &[StateDeclaration]) -> Result<(), UiDslError> {
        match element {
            UiElement::Container { children, .. } => {
                for child in children { self.validate_element(child, states)?; }
            }
            UiElement::Button { handlers, .. } => {
                for handler in handlers {
                    let target = match &handler.action {
                        UiAction::Set { name, .. } | UiAction::Increment { name, .. } => name,
                    };
                    let state = states.iter().find(|state| &state.name == target)
                        .ok_or_else(|| self.error(&format!("event action refers to unknown state '{target}'")))?;
                    match &handler.action {
                        UiAction::Increment { .. } if state.value_type != UiStateType::Integer =>
                            return Err(self.error("increment action requires integer state")),
                        UiAction::Set { value, .. } => {
                            let compatible = matches!(
                                (&state.value_type, value),
                                (UiStateType::Integer, UiLiteral::Integer(_))
                                    | (UiStateType::Boolean, UiLiteral::Boolean(_))
                                    | (UiStateType::String, UiLiteral::String(_))
                            );
                            if !compatible { return Err(self.error("event assignment value does not match state type")); }
                        }
                        _ => {}
                    }
                }
            }
            UiElement::Text(UiLiteralOrBinding::Binding(name)) => {
                if !states.iter().any(|state| &state.name == name) {
                    return Err(self.error(&format!("text binding refers to unknown state '{name}'")));
                }
            }
            UiElement::Text(UiLiteralOrBinding::Literal(_)) => {}
            UiElement::TextInput { label, state, .. } => {
                if label.trim().is_empty() { return Err(self.error("text input label cannot be empty")); }
                if !states.iter().any(|item| item.name == *state && item.value_type == UiStateType::String) { return Err(self.error("text input must bind to a declared string state")); }
            }
            UiElement::Checkbox { label, state } => {
                if label.trim().is_empty() { return Err(self.error("checkbox label cannot be empty")); }
                if !states.iter().any(|item| item.name == *state && item.value_type == UiStateType::Boolean) { return Err(self.error("checkbox must bind to a declared boolean state")); }
            }
            UiElement::Image { source, alt } => {
                if source.trim().is_empty() { return Err(self.error("image source cannot be empty")); }
                if alt.trim().is_empty() { return Err(self.error("image requires non-empty alternative text")); }
            }
        }
        Ok(())
    }

    fn container(&mut self) -> Result<UiElement, UiDslError> {
        let token = self.advance().clone();
        let TokenKind::Identifier(name) = token.kind else { unreachable!() };
        let layout = match name.as_str() {
            "surface" => UiLayoutKind::Surface,
            "row" => UiLayoutKind::Row,
            "column" => UiLayoutKind::Column,
            "overlay" => UiLayoutKind::Overlay,
            _ => return Err(self.error("unknown layout component")),
        };
        self.consume(&TokenKind::LeftBrace, "expected '{' after layout component")?;
        let mut children = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.check(&TokenKind::Eof) {
            if self.matches(&TokenKind::Button) { children.push(self.button()?); }
            else if self.matches(&TokenKind::Text) { children.push(self.text_element()?); }
            else if self.matches(&TokenKind::Image) { children.push(self.image_element()?); }
            else if self.matches(&TokenKind::TextInput) { children.push(self.text_input_element()?); }
            else if self.matches(&TokenKind::Checkbox) { children.push(self.checkbox_element()?); }
            else if matches!(&self.peek().kind, TokenKind::Identifier(name) if ["surface", "row", "column", "overlay"].contains(&name.as_str())) {
                children.push(self.container()?);
            } else { return Err(self.error("expected button, text, or nested layout component")); }
            self.matches(&TokenKind::Semicolon);
        }
        self.consume(&TokenKind::RightBrace, "expected '}' after layout children")?;
        Ok(UiElement::Container { layout, children })
    }

    fn state_declaration(&mut self) -> Result<StateDeclaration, UiDslError> {
        let name = self.identifier("expected state name")?;
        self.consume(&TokenKind::Colon, "expected ':' after state name")?;
        let type_name = self.identifier("expected state type")?;
        let value_type = match type_name.as_str() {
            "integer" => UiStateType::Integer,
            "boolean" => UiStateType::Boolean,
            "string" => UiStateType::String,
            _ => return Err(self.error("component state type must be integer, boolean, or string")),
        };
        self.consume(&TokenKind::Equal, "expected '=' before initial state value")?;
        let initial = self.literal()?;
        let valid = matches!(
            (&value_type, &initial),
            (UiStateType::Integer, UiLiteral::Integer(_))
                | (UiStateType::Boolean, UiLiteral::Boolean(_))
                | (UiStateType::String, UiLiteral::String(_))
        );
        if !valid { return Err(self.error("initial state value does not match its declared type")); }
        Ok(StateDeclaration { name, value_type, initial })
    }

    fn button(&mut self) -> Result<UiElement, UiDslError> {
        self.consume(&TokenKind::LeftParen, "expected '(' after button")?;
        let UiLiteral::String(label) = self.literal()? else {
            return Err(self.error("button label must be a string literal"));
        };
        self.consume(&TokenKind::RightParen, "expected ')' after button label")?;
        self.consume(&TokenKind::LeftBrace, "expected '{' before button handlers")?;
        let mut handlers = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.check(&TokenKind::Eof) {
            self.consume(&TokenKind::On, "expected 'on' event handler")?;
            let event = self.event_kind()?;
            self.consume(&TokenKind::LeftBrace, "expected '{' before event action")?;
            let action = self.action()?;
            self.matches(&TokenKind::Semicolon);
            self.consume(&TokenKind::RightBrace, "expected '}' after event action")?;
            handlers.push(UiEventHandler { event, action });
        }
        self.consume(&TokenKind::RightBrace, "expected '}' after button handlers")?;
        Ok(UiElement::Button { label, handlers })
    }

    fn text_element(&mut self) -> Result<UiElement, UiDslError> {
        self.consume(&TokenKind::LeftParen, "expected '(' after text")?;
        let value = if let TokenKind::Identifier(name) = self.peek().kind.clone() {
            self.advance();
            UiLiteralOrBinding::Binding(name)
        } else {
            UiLiteralOrBinding::Literal(self.literal()?)
        };
        self.consume(&TokenKind::RightParen, "expected ')' after text value")?;
        Ok(UiElement::Text(value))
    }

    fn image_element(&mut self) -> Result<UiElement, UiDslError> {
        self.consume(&TokenKind::LeftParen, "expected '(' after image")?;
        let UiLiteral::String(source) = self.literal()? else {
            return Err(self.error("image source must be a string literal"));
        };
        self.consume(&TokenKind::Comma, "expected ',' between image source and alternative text")?;
        let UiLiteral::String(alt) = self.literal()? else {
            return Err(self.error("image alternative text must be a string literal"));
        };
        self.consume(&TokenKind::RightParen, "expected ')' after image arguments")?;
        if source.trim().is_empty() { return Err(self.error("image source cannot be empty")); }
        if alt.trim().is_empty() { return Err(self.error("image requires non-empty alternative text")); }
        Ok(UiElement::Image { source, alt })
    }

    fn text_input_element(&mut self) -> Result<UiElement, UiDslError> {
        self.consume(&TokenKind::LeftParen, "expected '(' after text_input")?;
        let UiLiteral::String(label) = self.literal()? else { return Err(self.error("text input label must be a string")); };
        self.consume(&TokenKind::Comma, "expected placeholder after label")?;
        let UiLiteral::String(placeholder) = self.literal()? else { return Err(self.error("text input placeholder must be a string")); };
        self.consume(&TokenKind::Comma, "expected state binding after placeholder")?;
        let state = self.identifier("expected string state binding")?;
        self.consume(&TokenKind::RightParen, "expected ')' after text_input arguments")?;
        let mut rules = FieldRules::default();
        if self.matches(&TokenKind::LeftBrace) {
            while !self.check(&TokenKind::RightBrace) && !self.check(&TokenKind::Eof) {
                let rule = self.identifier("expected required, email, min_length, or max_length rule")?;
                match rule.as_str() {
                    "required" => rules.required = true,
                    "email" => rules.email = true,
                    "min_length" | "max_length" => {
                        self.consume(&TokenKind::LeftParen, "expected '(' before validation length")?;
                        let length = self.integer("expected non-negative validation length")?;
                        if length < 0 { return Err(self.error("validation length cannot be negative")); }
                        self.consume(&TokenKind::RightParen, "expected ')' after validation length")?;
                        if rule == "min_length" { rules.min_length = Some(length as usize); }
                        else { rules.max_length = Some(length as usize); }
                    }
                    _ => return Err(self.error(&format!("unknown text input validation rule '{rule}'"))),
                }
                self.matches(&TokenKind::Semicolon);
            }
            self.consume(&TokenKind::RightBrace, "expected '}' after text input validation rules")?;
        }
        if let (Some(minimum), Some(maximum)) = (rules.min_length, rules.max_length) {
            if minimum > maximum { return Err(self.error("minimum length cannot exceed maximum length")); }
        }
        Ok(UiElement::TextInput { label, placeholder, state, rules })
    }

    fn checkbox_element(&mut self) -> Result<UiElement, UiDslError> {
        self.consume(&TokenKind::LeftParen, "expected '(' after checkbox")?;
        let UiLiteral::String(label) = self.literal()? else { return Err(self.error("checkbox label must be a string")); };
        self.consume(&TokenKind::Comma, "expected boolean state binding")?;
        let state = self.identifier("expected boolean state binding")?;
        self.consume(&TokenKind::RightParen, "expected ')' after checkbox arguments")?;
        Ok(UiElement::Checkbox { label, state })
    }

    fn action(&mut self) -> Result<UiAction, UiDslError> {
        let name = self.identifier("expected state name in event action")?;
        self.consume(&TokenKind::Equal, "expected '=' in event action")?;
        if matches!(&self.peek().kind, TokenKind::Identifier(_)) {
            let source = self.identifier("expected source state")?;
            self.consume(&TokenKind::Plus, "expected '+' in increment action")?;
            let amount = self.integer("expected integer increment")?;
            if source != name {
                return Err(self.error("increment source must be the state being updated"));
            }
            Ok(UiAction::Increment { name, amount })
        } else {
            Ok(UiAction::Set { name, value: self.literal()? })
        }
    }

    fn event_kind(&mut self) -> Result<UiEventKind, UiDslError> {
        let token = self.advance().clone();
        match token.kind {
            TokenKind::Click => Ok(UiEventKind::Click),
            TokenKind::Input => Ok(UiEventKind::Input),
            TokenKind::Change => Ok(UiEventKind::Change),
            TokenKind::Submit => Ok(UiEventKind::Submit),
            _ => Err(UiDslError { message: "expected click, input, change, or submit event".into(), line: token.line, column: token.column }),
        }
    }

    fn literal(&mut self) -> Result<UiLiteral, UiDslError> {
        let token = self.advance().clone();
        match token.kind {
            TokenKind::Integer(value) => value.parse::<i64>().map(UiLiteral::Integer)
                .map_err(|_| UiDslError { message: "integer literal is out of range".into(), line: token.line, column: token.column }),
            TokenKind::StringLiteral(value) => Ok(UiLiteral::String(value)),
            TokenKind::True => Ok(UiLiteral::Boolean(true)),
            TokenKind::False => Ok(UiLiteral::Boolean(false)),
            _ => Err(UiDslError { message: "expected integer, boolean, or string literal".into(), line: token.line, column: token.column }),
        }
    }

    fn integer(&mut self, message: &str) -> Result<i64, UiDslError> {
        let token = self.advance().clone();
        if let TokenKind::Integer(value) = token.kind {
            value.parse().map_err(|_| UiDslError { message: "integer literal is out of range".into(), line: token.line, column: token.column })
        } else {
            Err(UiDslError { message: message.into(), line: token.line, column: token.column })
        }
    }

    fn identifier(&mut self, message: &str) -> Result<String, UiDslError> {
        let token = self.advance().clone();
        if let TokenKind::Identifier(name) = token.kind { Ok(name) }
        else { Err(UiDslError { message: message.into(), line: token.line, column: token.column }) }
    }

    fn consume(&mut self, kind: &TokenKind, message: &str) -> Result<(), UiDslError> {
        if self.matches(kind) { Ok(()) } else { Err(self.error(message)) }
    }

    fn matches(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) { self.advance(); true } else { false }
    }

    fn check(&self, kind: &TokenKind) -> bool {
        std::mem::discriminant(&self.peek().kind) == std::mem::discriminant(kind)
    }

    fn advance(&mut self) -> &Token {
        if !self.check(&TokenKind::Eof) { self.current += 1; }
        &self.tokens[self.current.saturating_sub(1)]
    }

    fn peek(&self) -> &Token { &self.tokens[self.current] }

    fn error(&self, message: &str) -> UiDslError {
        let token = self.peek();
        UiDslError { message: message.into(), line: token.line, column: token.column }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COUNTER: &str = r#"
        component Counter {
            state count: integer = 0
            button("Increase") {
                on click {
                    count = count + 1
                }
            }
            text(count)
        }
    "#;

    #[test]
    fn parses_state_event_and_text_binding() {
        let component = parse_component_source(COUNTER).unwrap();
        assert_eq!(component.name, "Counter");
        assert_eq!(component.states, vec![StateDeclaration {
            name: "count".into(), value_type: UiStateType::Integer, initial: UiLiteral::Integer(0),
        }]);
        assert_eq!(component.elements.len(), 2);
        assert_eq!(component.elements[0], UiElement::Button {
            label: "Increase".into(),
            handlers: vec![UiEventHandler { event: UiEventKind::Click, action: UiAction::Increment { name: "count".into(), amount: 1 } }],
        });
        assert_eq!(component.elements[1], UiElement::Text(UiLiteralOrBinding::Binding("count".into())));
    }

    #[test]
    fn rejects_duplicate_and_unknown_state_references() {
        let duplicate = "component A { state count: integer = 0 state count: integer = 1 }";
        assert!(parse_component_source(duplicate).unwrap_err().message.contains("more than once"));
        let unknown = "component A { button(\"Go\") { on click { missing = 1 } } }";
        assert!(parse_component_source(unknown).unwrap_err().message.contains("unknown state"));
    }

    #[test]
    fn rejects_state_type_mismatch_and_wrong_increment_type() {
        assert!(parse_component_source("component A { state count: integer = true }").unwrap_err().message.contains("does not match"));
        let wrong = "component A { state title: string = \"Hi\" button(\"Go\") { on click { title = title + 1 } } }";
        assert!(parse_component_source(wrong).unwrap_err().message.contains("requires integer state"));
        let bad_assignment = "component A { state count: integer = 0 button(\"Go\") { on click { count = true } } }";
        assert!(parse_component_source(bad_assignment).unwrap_err().message.contains("does not match state type"));
    }

    #[test]
    fn parses_nested_platform_neutral_layouts_and_validates_nested_bindings() {
        let source = r#"
            component Dashboard {
                state count: integer = 3
                column {
                    text("Overview")
                    row {
                        text(count)
                        button("Add") { on click { count = count + 1 } }
                        overlay { text("Badge") }
                    }
                }
            }
        "#;
        let component = parse_component_source(source).unwrap();
        let UiElement::Container { layout: UiLayoutKind::Column, children } = &component.elements[0] else { panic!("expected column") };
        assert_eq!(children.len(), 2);
        let UiElement::Container { layout: UiLayoutKind::Row, children: row } = &children[1] else { panic!("expected row") };
        assert_eq!(row.len(), 3);
        assert!(parse_component_source("component Bad { column { text(missing) } }").unwrap_err().message.contains("unknown state"));
    }

    #[test]
    fn parses_images_with_required_accessible_alternative_text() {
        let component = parse_component_source(r#"component Gallery { image("https://example.test/a.png", "Mountain at sunrise") }"#).unwrap();
        assert_eq!(component.elements[0], UiElement::Image { source: "https://example.test/a.png".into(), alt: "Mountain at sunrise".into() });
        assert!(parse_component_source(r#"component Bad { image("photo.png", "") }"#).unwrap_err().message.contains("alternative text"));
        assert!(parse_component_source(r#"component Bad { image("", "Photo") }"#).unwrap_err().message.contains("source"));
    }

    #[test]
    fn parses_declarative_text_input_validation_rules() {
        let component = parse_component_source(r#"
            component Signup {
                state email: string = ""
                text_input("Email", "name@example.com", email) {
                    required;
                    email;
                    min_length(5);
                    max_length(100);
                }
            }
        "#).unwrap();
        let UiElement::TextInput { rules, .. } = &component.elements[0] else { panic!("expected text input"); };
        assert!(rules.required);
        assert!(rules.email);
        assert_eq!(rules.min_length, Some(5));
        assert_eq!(rules.max_length, Some(100));
    }

    #[test]
    fn rejects_invalid_declarative_validation_ranges_and_unknown_rules() {
        let range = r#"component A { state name: string = "" text_input("Name", "", name) { min_length(8); max_length(2); } }"#;
        assert!(parse_component_source(range).unwrap_err().message.contains("minimum length"));
        let unknown = r#"component A { state name: string = "" text_input("Name", "", name) { unique; } }"#;
        assert!(parse_component_source(unknown).unwrap_err().message.contains("unknown text input validation rule"));
    }

    #[test]
    fn parses_and_type_checks_bound_text_inputs_and_checkboxes() {
        let component = parse_component_source(r#"component Signup {
            state email: string = ""
            state accepted: boolean = false
            text_input("Email address", "name@example.com", email)
            checkbox("I agree", accepted)
        }"#).unwrap();
        assert!(matches!(&component.elements[0], UiElement::TextInput { state, .. } if state == "email"));
        assert!(matches!(&component.elements[1], UiElement::Checkbox { state, .. } if state == "accepted"));
        assert!(parse_component_source(r#"component Bad { state email: integer = 0 text_input("Email", "", email) }"#).unwrap_err().message.contains("string state"));
        assert!(parse_component_source(r#"component Bad { state ok: string = "" checkbox("Agree", ok) }"#).unwrap_err().message.contains("boolean state"));
    }

    #[test]
    fn rejects_malformed_or_trailing_source() {
        assert!(parse_component_source("component A { text(\"hi\")").is_err());
        assert!(parse_component_source("component A {} print(1)").unwrap_err().message.contains("unexpected tokens"));
    }
}
