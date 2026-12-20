//! Qorvexa-owned JSON parsing, serialization, and typed object decoding.
//! This module deliberately uses the language runtime's native Value model.

use crate::interpreter::Value;
use std::fmt;
use std::sync::Arc;

const MAX_JSON_DEPTH: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub offset: usize,
    pub path: String,
    pub message: String,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(f, "JSON error at byte {}: {}", self.offset, self.message)
        } else {
            write!(f, "JSON error at byte {} at {}: {}", self.offset, self.path, self.message)
        }
    }
}
impl std::error::Error for JsonError {}

struct Parser<'a> {
    input: &'a [u8],
    offset: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self { Self { input: input.as_bytes(), offset: 0 } }
    fn error(&self, message: impl Into<String>) -> JsonError {
        JsonError { offset: self.offset, path: String::new(), message: message.into() }
    }
    fn whitespace(&mut self) {
        while self.input.get(self.offset).is_some_and(|b| matches!(b, b' ' | b'\n' | b'\r' | b'\t')) {
            self.offset += 1;
        }
    }
    fn parse_value(&mut self, depth: usize) -> Result<Value, JsonError> {
        if depth > MAX_JSON_DEPTH { return Err(self.error("maximum JSON nesting depth exceeded")); }
        self.whitespace();
        match self.input.get(self.offset).copied() {
            Some(b'n') => { self.keyword(b"null")?; Ok(Value::Null) }
            Some(b't') => { self.keyword(b"true")?; Ok(Value::Boolean(true)) }
            Some(b'f') => { self.keyword(b"false")?; Ok(Value::Boolean(false)) }
            Some(b'"') => Ok(Value::String(self.string()?)),
            Some(b'[') => self.array(depth + 1),
            Some(b'{') => self.object(depth + 1),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.error("unexpected character while parsing JSON value")),
            None => Err(self.error("unexpected end of JSON input")),
        }
    }
    fn keyword(&mut self, keyword: &[u8]) -> Result<(), JsonError> {
        if self.input.get(self.offset..self.offset + keyword.len()) == Some(keyword) {
            self.offset += keyword.len();
            Ok(())
        } else { Err(self.error("invalid JSON literal")) }
    }
    fn string(&mut self) -> Result<String, JsonError> {
        if self.input.get(self.offset) != Some(&b'"') { return Err(self.error("expected string")); }
        self.offset += 1;
        let mut output = String::new();
        loop {
            let byte = *self.input.get(self.offset).ok_or_else(|| self.error("unterminated JSON string"))?;
            self.offset += 1;
            match byte {
                b'"' => return Ok(output),
                b'\\' => {
                    let escaped = *self.input.get(self.offset).ok_or_else(|| self.error("incomplete string escape"))?;
                    self.offset += 1;
                    match escaped {
                        b'"' => output.push('"'), b'\\' => output.push('\\'), b'/' => output.push('/'),
                        b'b' => output.push('\u{0008}'), b'f' => output.push('\u{000c}'),
                        b'n' => output.push('\n'), b'r' => output.push('\r'), b't' => output.push('\t'),
                        b'u' => {
                            let first = self.hex_quad()?;
                            let scalar = if (0xD800..=0xDBFF).contains(&first) {
                                if self.input.get(self.offset..self.offset + 2) != Some(b"\\u") {
                                    return Err(self.error("high surrogate must be followed by a low surrogate"));
                                }
                                self.offset += 2;
                                let second = self.hex_quad()?;
                                if !(0xDC00..=0xDFFF).contains(&second) {
                                    return Err(self.error("invalid low surrogate"));
                                }
                                0x10000 + (((first - 0xD800) as u32) << 10) + (second - 0xDC00) as u32
                            } else if (0xDC00..=0xDFFF).contains(&first) {
                                return Err(self.error("unexpected low surrogate"));
                            } else { first as u32 };
                            output.push(char::from_u32(scalar).ok_or_else(|| self.error("invalid Unicode scalar"))?);
                        }
                        _ => return Err(self.error("invalid JSON string escape")),
                    }
                }
                0x00..=0x1f => return Err(self.error("unescaped control character in JSON string")),
                0x20..=0x7f => output.push(byte as char),
                _ => {
                    let start = self.offset - 1;
                    let remaining = std::str::from_utf8(&self.input[start..])
                        .map_err(|_| self.error("invalid UTF-8 in JSON string"))?;
                    let ch = remaining.chars().next().ok_or_else(|| self.error("invalid UTF-8"))?;
                    output.push(ch);
                    self.offset = start + ch.len_utf8();
                }
            }
        }
    }
    fn hex_quad(&mut self) -> Result<u16, JsonError> {
        let mut value = 0u16;
        for _ in 0..4 {
            let b = *self.input.get(self.offset).ok_or_else(|| self.error("incomplete Unicode escape"))?;
            self.offset += 1;
            let digit = match b {
                b'0'..=b'9' => b - b'0', b'a'..=b'f' => b - b'a' + 10,
                b'A'..=b'F' => b - b'A' + 10, _ => return Err(self.error("invalid Unicode escape")),
            };
            value = (value << 4) | digit as u16;
        }
        Ok(value)
    }
    fn number(&mut self) -> Result<Value, JsonError> {
        let start = self.offset;
        if self.input.get(self.offset) == Some(&b'-') { self.offset += 1; }
        match self.input.get(self.offset) {
            Some(b'0') => self.offset += 1,
            Some(b'1'..=b'9') => {
                self.offset += 1;
                while self.input.get(self.offset).is_some_and(u8::is_ascii_digit) { self.offset += 1; }
            }
            _ => return Err(self.error("invalid JSON number")),
        }
        let mut decimal = false;
        if self.input.get(self.offset) == Some(&b'.') {
            decimal = true; self.offset += 1;
            let fraction = self.offset;
            while self.input.get(self.offset).is_some_and(u8::is_ascii_digit) { self.offset += 1; }
            if fraction == self.offset { return Err(self.error("fraction requires at least one digit")); }
        }
        if self.input.get(self.offset).is_some_and(|b| matches!(b, b'e' | b'E')) {
            decimal = true; self.offset += 1;
            if self.input.get(self.offset).is_some_and(|b| matches!(b, b'+' | b'-')) { self.offset += 1; }
            let exponent = self.offset;
            while self.input.get(self.offset).is_some_and(u8::is_ascii_digit) { self.offset += 1; }
            if exponent == self.offset { return Err(self.error("exponent requires at least one digit")); }
        }
        let raw = std::str::from_utf8(&self.input[start..self.offset]).map_err(|_| self.error("invalid number bytes"))?;
        if !decimal {
            if let Ok(value) = raw.parse::<i64>() { return Ok(Value::Integer(value)); }
        }
        let value = raw.parse::<f64>().map_err(|_| self.error("number is outside the supported range"))?;
        if !value.is_finite() { return Err(self.error("JSON number must be finite")); }
        Ok(Value::Decimal(value))
    }
    fn array(&mut self, depth: usize) -> Result<Value, JsonError> {
        self.offset += 1; self.whitespace();
        let mut values = Vec::new();
        if self.input.get(self.offset) == Some(&b']') { self.offset += 1; return Ok(Value::List(Arc::new(values))); }
        loop {
            values.push(self.parse_value(depth)?); self.whitespace();
            match self.input.get(self.offset) {
                Some(b',') => { self.offset += 1; self.whitespace(); }
                Some(b']') => { self.offset += 1; break; }
                _ => return Err(self.error("expected ',' or ']' in JSON array")),
            }
        }
        Ok(Value::List(Arc::new(values)))
    }
    fn object(&mut self, depth: usize) -> Result<Value, JsonError> {
        self.offset += 1; self.whitespace();
        let mut fields: Vec<(String, Value)> = Vec::new();
        if self.input.get(self.offset) == Some(&b'}') { self.offset += 1; return Ok(Value::Struct { name: "JsonObject".into(), fields: Arc::new(fields) }); }
        loop {
            self.whitespace();
            let key = self.string()?;
            if fields.iter().any(|(existing, _)| existing == &key) {
                return Err(self.error(format!("duplicate object key '{key}'")));
            }
            self.whitespace();
            if self.input.get(self.offset) != Some(&b':') { return Err(self.error("expected ':' after object key")); }
            self.offset += 1;
            let value = self.parse_value(depth)?;
            fields.push((key, value));
            self.whitespace();
            match self.input.get(self.offset) {
                Some(b',') => { self.offset += 1; self.whitespace(); }
                Some(b'}') => { self.offset += 1; break; }
                _ => return Err(self.error("expected ',' or '}' in JSON object")),
            }
        }
        Ok(Value::Struct { name: "JsonObject".into(), fields: Arc::new(fields) })
    }
}

pub fn parse(input: &str) -> Result<Value, JsonError> {
    let mut parser = Parser::new(input);
    let value = parser.parse_value(0)?;
    parser.whitespace();
    if parser.offset != parser.input.len() { return Err(parser.error("trailing characters after JSON value")); }
    Ok(value)
}

fn write_string(value: &str, output: &mut String) {
    output.push('"');
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""), '\\' => output.push_str("\\\\"),
            '\u{0008}' => output.push_str("\\b"), '\u{000c}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"), '\r' => output.push_str("\\r"), '\t' => output.push_str("\\t"),
            ch if ch <= '\u{001f}' => output.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => output.push(ch),
        }
    }
    output.push('"');
}

fn write_value(value: &Value, output: &mut String) -> Result<(), JsonError> {
    match value {
        Value::Null => output.push_str("null"),
        Value::Boolean(value) => output.push_str(if *value { "true" } else { "false" }),
        Value::Integer(value) => output.push_str(&value.to_string()),
        Value::Decimal(value) if value.is_finite() => output.push_str(&value.to_string()),
        Value::Decimal(_) => return Err(JsonError { offset: 0, path: String::new(), message: "cannot serialize non-finite number".into() }),
        Value::String(value) => write_string(value, output),
        Value::List(values) => {
            output.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 { output.push(','); }
                write_value(value, output)?;
            }
            output.push(']');
        }
        Value::Struct { fields, .. } => {
            output.push('{');
            for (index, (key, value)) in fields.iter().enumerate() {
                if index > 0 { output.push(','); }
                write_string(key, output); output.push(':'); write_value(value, output)?;
            }
            output.push('}');
        }
    }
    Ok(())
}

pub fn stringify(value: &Value) -> Result<String, JsonError> {
    let mut output = String::new();
    write_value(value, &mut output)?;
    Ok(output)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonType { String, Integer, Number, Boolean, Object, Array, Null }

impl JsonType {
    fn matches(&self, value: &Value) -> bool {
        match self {
            Self::String => matches!(value, Value::String(_)),
            Self::Integer => matches!(value, Value::Integer(_)),
            Self::Number => matches!(value, Value::Integer(_) | Value::Decimal(_)),
            Self::Boolean => matches!(value, Value::Boolean(_)),
            Self::Object => matches!(value, Value::Struct { .. }),
            Self::Array => matches!(value, Value::List(_)),
            Self::Null => matches!(value, Value::Null),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonField { pub name: String, pub kind: JsonType, pub required: bool }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonObjectSchema { pub name: String, pub fields: Vec<JsonField>, pub allow_unknown_fields: bool }

impl JsonObjectSchema {
    pub fn validate(&self, value: &Value) -> Result<(), JsonError> {
        let Value::Struct { fields, .. } = value else {
            return Err(JsonError { offset: 0, path: "$".into(), message: "expected JSON object".into() });
        };
        for rule in &self.fields {
            match fields.iter().find(|(name, _)| name == &rule.name) {
                Some((_, value)) if !rule.kind.matches(value) => return Err(JsonError {
                    offset: 0, path: format!("$.{}", rule.name),
                    message: format!("expected {:?}, received {}", rule.kind, value_kind(value)),
                }),
                None if rule.required => return Err(JsonError {
                    offset: 0, path: format!("$.{}", rule.name), message: "required field is missing".into(),
                }),
                _ => {}
            }
        }
        if !self.allow_unknown_fields {
            for (name, _) in fields.iter() {
                if !self.fields.iter().any(|field| field.name == *name) {
                    return Err(JsonError { offset: 0, path: format!("$.{name}"), message: "unknown field is not allowed".into() });
                }
            }
        }
        Ok(())
    }
}

fn value_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null", Value::Boolean(_) => "boolean", Value::Integer(_) => "integer",
        Value::Decimal(_) => "number", Value::String(_) => "string", Value::List(_) => "array",
        Value::Struct { .. } => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_serializes_nested_json_values() {
        let value = parse(r#"{"name":"Qorvexa","active":true,"score":4.5,"items":[1,null,"x"]}"#).unwrap();
        let encoded = stringify(&value).unwrap();
        let decoded = parse(&encoded).unwrap();
        assert_eq!(value, decoded);
    }

    #[test]
    fn handles_unicode_surrogate_pairs_and_escapes() {
        let value = parse(r#""rocket \uD83D\uDE80\n""#).unwrap();
        assert_eq!(value, Value::String("rocket 🚀\n".into()));
        assert_eq!(parse(&stringify(&value).unwrap()).unwrap(), value);
    }

    #[test]
    fn rejects_duplicate_keys_trailing_data_and_invalid_numbers() {
        assert!(parse(r#"{"x":1,"x":2}"#).unwrap_err().message.contains("duplicate"));
        assert!(parse("true false").unwrap_err().message.contains("trailing"));
        assert!(parse("01").is_err());
        assert!(parse("1.").is_err());
        assert!(parse("1e").is_err());
    }

    #[test]
    fn enforces_json_nesting_limit() {
        let input = format!("{}0{}", "[".repeat(MAX_JSON_DEPTH + 2), "]".repeat(MAX_JSON_DEPTH + 2));
        assert!(parse(&input).unwrap_err().message.contains("nesting depth"));
    }

    #[test]
    fn validates_typed_response_fields_and_unknown_field_policy() {
        let value = parse(r#"{"id":7,"email":"user@example.com"}"#).unwrap();
        let schema = JsonObjectSchema {
            name: "User".into(),
            fields: vec![
                JsonField { name: "id".into(), kind: JsonType::Integer, required: true },
                JsonField { name: "email".into(), kind: JsonType::String, required: true },
                JsonField { name: "verified".into(), kind: JsonType::Boolean, required: false },
            ],
            allow_unknown_fields: false,
        };
        assert!(schema.validate(&value).is_ok());
        let bad = parse(r#"{"id":"7","email":"user@example.com"}"#).unwrap();
        assert!(schema.validate(&bad).unwrap_err().path == "$.id");
        let extra = parse(r#"{"id":7,"email":"user@example.com","admin":true}"#).unwrap();
        assert!(schema.validate(&extra).unwrap_err().message.contains("unknown"));
    }
}
