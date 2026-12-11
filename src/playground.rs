use crate::checker::Checker;
use crate::interpreter::{ExecutionLimits, Interpreter};
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::type_checker::TypeChecker;

pub const MAX_PLAYGROUND_SOURCE_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct PlaygroundResult {
    pub success: bool,
    pub phase: &'static str,
    pub output: Vec<String>,
    pub error: Option<String>,
    pub steps_used: usize,
}

impl PlaygroundResult {
    fn success(output: Vec<String>, steps_used: usize) -> Self {
        Self { success: true, phase: "complete", output, error: None, steps_used }
    }

    fn failure(phase: &'static str, message: String, steps_used: usize) -> Self {
        Self { success: false, phase, output: Vec::new(), error: Some(message), steps_used }
    }

    /// Stable JSON response for local CLI and future isolated execution hosts.
    pub fn to_json(&self) -> String {
        let output = self.output.iter().map(|line| json_string(line)).collect::<Vec<_>>().join(", ");
        let error = self.error.as_deref().map(json_string).unwrap_or_else(|| "null".into());
        format!(
            "{{\"success\":{},\"phase\":{},\"output\":[{}],\"error\":{},\"steps_used\":{}}}",
            self.success, json_string(self.phase), output, error, self.steps_used
        )
    }
}

/// Run source through the actual Qorvexa lexer, parser, semantic checker,
/// type checker, and interpreter. This function grants no host capabilities.
/// Callers handling untrusted source must isolate the process and enforce
/// wall-clock and memory limits in addition to these interpreter budgets.
pub fn run_source(source: &str, limits: ExecutionLimits) -> PlaygroundResult {
    if source.len() > MAX_PLAYGROUND_SOURCE_BYTES {
        return PlaygroundResult::failure(
            "input",
            format!("source exceeds the {} byte playground limit", MAX_PLAYGROUND_SOURCE_BYTES),
            0,
        );
    }

    let tokens = match Lexer::new(source).scan_tokens() {
        Ok(tokens) => tokens,
        Err(error) => return PlaygroundResult::failure(
            "lex",
            format!("{}:{}: {}", error.line, error.column, error.message),
            0,
        ),
    };

    let statements = match Parser::new(tokens).parse() {
        Ok(statements) => statements,
        Err(error) => return PlaygroundResult::failure(
            "parse",
            format!("{}:{}: {}", error.line, error.column, error.message),
            0,
        ),
    };

    if let Err(error) = Checker::new().check(&statements) {
        return PlaygroundResult::failure("check", error.message, 0);
    }

    if let Err(error) = TypeChecker::new().check(&statements) {
        return PlaygroundResult::failure("type", error.message, 0);
    }

    let mut interpreter = Interpreter::with_limits(limits);
    match interpreter.run(&statements) {
        Ok(output) => PlaygroundResult::success(output, interpreter.steps_used()),
        Err(error) => PlaygroundResult::failure("runtime", error.message, interpreter.steps_used()),
    }
}

fn json_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    escaped.push('"');
    for ch in value.chars() {
        match ch {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            ch if ch <= '\u{1f}' => escaped.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => escaped.push(ch),
        }
    }
    escaped.push('"');
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> ExecutionLimits {
        ExecutionLimits { max_steps: 100, max_call_depth: 8, max_output_bytes: 128 }
    }

    #[test]
    fn runs_program_through_the_complete_language_pipeline() {
        let result = run_source("fn add(a: integer, b: integer) -> integer { return a + b } print(add(20, 22))", limits());
        assert!(result.success, "{:?}", result.error);
        assert_eq!(result.phase, "complete");
        assert_eq!(result.output, vec!["42"]);
        assert!(result.steps_used > 0);
    }

    #[test]
    fn reports_lex_parse_semantic_and_type_phases() {
        assert_eq!(run_source("@", limits()).phase, "lex");
        assert_eq!(run_source("let value =", limits()).phase, "parse");
        assert_eq!(run_source("print(missing)", limits()).phase, "check");
        assert_eq!(run_source("let value: integer = \"wrong\"", limits()).phase, "type");
    }

    #[test]
    fn enforces_source_size_before_parsing() {
        let source = " ".repeat(MAX_PLAYGROUND_SOURCE_BYTES + 1);
        let result = run_source(&source, limits());
        assert_eq!(result.phase, "input");
        assert!(result.error.unwrap().contains("byte playground limit"));
    }

    #[test]
    fn emits_machine_readable_json_with_escaped_output() {
        let result = run_source("print(\"hello\\nQorvexa\")", limits());
        let json = result.to_json();
        assert!(json.starts_with("{\"success\":true"));
        assert!(json.contains("\"output\":[\"hello\\nQorvexa\"]"));
        assert!(json.ends_with("\"steps_used\":1}"));
    }
}
