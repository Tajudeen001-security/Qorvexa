mod checker;
mod interpreter;
mod ir;
mod lexer;
mod parser;
mod security;
mod type_checker;
mod vm;

use checker::Checker;
use interpreter::Interpreter;
use ir::{validate, Lowerer};
use lexer::Lexer;
use parser::Parser;
use type_checker::TypeChecker;
use vm::Vm;
use std::env;
use std::fs;
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_SOURCE_BYTES: u64 = 4 * 1024 * 1024;

fn usage(program: &str) {
    eprintln!("Qorvexa {VERSION} — experimental language prototype");
    eprintln!("Usage:");
    eprintln!("  {program} lex <source.qvx>   Tokenize source");
    eprintln!("  {program} check <source.qvx> Parse and type-check source");
    eprintln!("  {program} ir <source.qvx>    Show lowered intermediate representation");
    eprintln!("  {program} vm <source.qvx>    Execute lowered IR in the bytecode VM");
    eprintln!("  {program} run <source.qvx>   Execute supported language subset");
    eprintln!("  {program} security <file>    Scan source/config for common security risks");
    eprintln!("  {program} trace <logfile>    Triage a local security log/trace file");
    eprintln!("  {program} --version         Show version");
}

fn read_source(path: &str) -> Result<String, String> {
    let metadata = fs::metadata(path)
        .map_err(|error| format!("cannot inspect {path}: {error}"))?;
    if metadata.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "source file {path} is {} bytes; Qorvexa currently limits each input file to {} bytes",
            metadata.len(),
            MAX_SOURCE_BYTES
        ));
    }
    fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();

    if args.len() == 2 && (args[1] == "--version" || args[1] == "-V") {
        println!("Qorvexa {VERSION}");
        return Ok(());
    }
    if args.len() != 3 {
        usage(args.first().map(String::as_str).unwrap_or("qorvexa"));
        return Err("invalid command".into());
    }

    let command = args[1].as_str();
    let path = args[2].as_str();
    let source = read_source(path)?;

    // Security scanners consume arbitrary source/log text; do not force it
    // through the Qorvexa lexer before scanning.
    let tokens = if command == "security" || command == "trace" {
        Vec::new()
    } else {
        let mut lexer = Lexer::new(&source);
        lexer.scan_tokens().map_err(|error| format!(
            "{path}:{}:{}: lexical error: {}", error.line, error.column, error.message
        ))?
    };

    match command {
        "trace" => {
            let findings = security::scan_trace(&source);
            if findings.is_empty() {
                println!("Trace scan: no supported indicators detected in {path}");
                println!("Note: heuristic triage only; absence of findings does not mean the system is secure.");
                return Ok(());
            }
            println!("Qorvexa Defensive Trace Triage — {path}");
            for finding in &findings {
                println!("{} {} line {}: {}", finding.severity.as_str(), finding.rule, finding.line, finding.message);
                println!("  Next step: {}", finding.remediation);
            }
            println!("{} finding(s). Validate each result against surrounding logs and telemetry.", findings.len());
            Ok(())
        }
        "security" => {
            let findings = security::scan(&source);
            if findings.is_empty() {
                println!("Security scan: no known patterns detected in {path}");
                println!("Note: heuristic scan only; this is not proof that the file is secure.");
                return Ok(());
            }
            println!("Qorvexa Security Scan — {path}");
            for finding in &findings {
                println!("{} {} line {}: {}", finding.severity.as_str(), finding.rule, finding.line, finding.message);
                println!("  Fix: {}", finding.remediation);
            }
            println!("{} finding(s). Heuristic results require human review.", findings.len());
            if findings.iter().any(|finding| finding.severity == security::Severity::High) {
                Err("high-severity security findings detected".into())
            } else {
                Ok(())
            }
        }
        "lex" => {
            for token in tokens {
                println!("{}:{}\t{:?}", token.line, token.column, token.kind);
            }
            Ok(())
        }
        "check" => {
            let statements = Parser::new(tokens).parse().map_err(|error| format!(
                "{path}:{}:{}: syntax error: {}", error.line, error.column, error.message
            ))?;
            Checker::new().check(&statements).map_err(|error| format!(
                "{path}: semantic error: {}", error.message
            ))?;
            TypeChecker::new().check(&statements).map_err(|error| format!(
                "{path}: type error: {}", error.message
            ))?;
            println!("Check OK: {path}");
            Ok(())
        }
        "ir" => {
            let statements = Parser::new(tokens).parse().map_err(|error| format!(
                "{path}:{}:{}: syntax error: {}", error.line, error.column, error.message
            ))?;
            Checker::new().check(&statements).map_err(|error| format!(
                "{path}: semantic error: {}", error.message
            ))?;
            TypeChecker::new().check(&statements).map_err(|error| format!(
                "{path}: type error: {}", error.message
            ))?;
            let instructions = Lowerer::new().lower(&statements).map_err(|error| format!(
                "{path}: IR lowering error: {}", error.message
            ))?;
            validate(&instructions).map_err(|error| format!(
                "{path}: IR validation error at instruction {}: {}", error.instruction, error.message
            ))?;
            for (index, instruction) in instructions.iter().enumerate() {
                println!("{index:04}  {instruction}");
            }
            Ok(())
        }
        "vm" => {
            let statements = Parser::new(tokens).parse().map_err(|error| format!(
                "{path}:{}:{}: syntax error: {}", error.line, error.column, error.message
            ))?;
            Checker::new().check(&statements).map_err(|error| format!(
                "{path}: semantic error: {}", error.message
            ))?;
            TypeChecker::new().check(&statements).map_err(|error| format!(
                "{path}: type error: {}", error.message
            ))?;
            let instructions = Lowerer::new().lower(&statements).map_err(|error| format!(
                "{path}: IR lowering error: {}", error.message
            ))?;
            validate(&instructions).map_err(|error| format!(
                "{path}: IR validation error at instruction {}: {}", error.instruction, error.message
            ))?;
            let mut vm = Vm::new();
            let output = vm.run(&instructions).map_err(|error| format!(
                "{path}: VM runtime error at instruction {}: {}", error.instruction, error.message
            ))?;
            for line in output { println!("{line}"); }
            Ok(())
        }
        "run" => {
            let statements = Parser::new(tokens).parse().map_err(|error| format!(
                "{path}:{}:{}: syntax error: {}", error.line, error.column, error.message
            ))?;
            Checker::new().check(&statements).map_err(|error| format!(
                "{path}: semantic error: {}", error.message
            ))?;
            TypeChecker::new().check(&statements).map_err(|error| format!(
                "{path}: type error: {}", error.message
            ))?;
            let mut interpreter = Interpreter::new();
            let output = interpreter.run(&statements).map_err(|error| format!("{path}: runtime error: {}", error.message))?;
            for line in output { println!("{line}"); }
            Ok(())
        }
        _ => {
            usage(args.first().map(String::as_str).unwrap_or("qorvexa"));
            Err(format!("unknown command '{command}'"))
        }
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
