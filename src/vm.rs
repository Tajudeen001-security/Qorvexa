use crate::ir::{validate, Instruction};
use crate::interpreter::{update_struct_field, Value};
use crate::lexer::TokenKind;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub struct VmError {
    pub instruction: usize,
    pub message: String,
}

#[derive(Clone)]
struct FunctionInfo {
    parameters: Vec<String>,
    start: usize,
    end: usize,
}

enum Flow {
    Continue,
    Return(Value),
}

/// Executes validated Qorvexa IR. This is a first bytecode engine, not native code.
pub struct Vm {
    scopes: Vec<HashMap<String, (Value, bool)>>,
    functions: HashMap<String, FunctionInfo>,
    labels: HashMap<usize, usize>,
    output: Vec<String>,
    steps: usize,
    max_steps: usize,
    max_operand_stack: usize,
    max_string_bytes: usize,
    max_scopes: usize,
    max_bindings: usize,
    max_output_lines: usize,
    max_output_bytes: usize,
    output_bytes: usize,
    call_depth: usize,
    max_call_depth: usize,
}

impl Vm {
    pub fn new() -> Self {
        Self {
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            labels: HashMap::new(),
            output: Vec::new(),
            steps: 0,
            max_steps: 1_000_000,
            max_operand_stack: 65_536,
            max_string_bytes: 1_048_576,
            max_scopes: 256,
            max_bindings: 65_536,
            max_output_lines: 65_536,
            max_output_bytes: 16 * 1024 * 1024,
            output_bytes: 0,
            call_depth: 0,
            max_call_depth: 128,
        }
    }

    pub fn run(&mut self, code: &[Instruction]) -> Result<Vec<String>, VmError> {
        validate(code).map_err(|e| VmError { instruction: e.instruction, message: e.message })?;
        self.output.clear();
        self.output_bytes = 0;
        self.scopes = vec![HashMap::new()];
        self.steps = 0;
        self.call_depth = 0;
        self.functions.clear();
        self.labels.clear();
        for (index, instruction) in code.iter().enumerate() {
            if let Instruction::Label(label) = instruction {
                self.labels.insert(*label, index);
            }
        }
        self.register_functions(code)?;
        match self.execute_range(code, 0, code.len(), 0)? {
            Flow::Continue => Ok(self.output.clone()),
            Flow::Return(_) => Err(self.error(0, "RETURN escaped top-level execution")),
        }
    }

    fn register_functions(&mut self, code: &[Instruction]) -> Result<(), VmError> {
        let mut index = 0;
        while index < code.len() {
            if let Instruction::Function(name, parameters) = &code[index] {
                let mut end = index + 1;
                while end < code.len() && !matches!(code[end], Instruction::EndFunction) {
                    end += 1;
                }
                if end == code.len() {
                    return Err(self.error(index, "function is missing END_FUNCTION"));
                }
                if self.functions.contains_key(name) {
                    return Err(self.error(index, &format!("function '{name}' is already declared")));
                }
                self.functions.insert(name.clone(), FunctionInfo {
                    parameters: parameters.clone(),
                    start: index + 1,
                    end,
                });
                index = end;
            }
            index += 1;
        }
        Ok(())
    }

    fn execute_range(&mut self, code: &[Instruction], start: usize, end: usize, depth: usize) -> Result<Flow, VmError> {
        let mut stack: Vec<Value> = Vec::new();
        let mut pc = start;
        while pc < end {
            self.steps += 1;
            if self.steps > self.max_steps {
                return Err(self.error(pc, "execution step limit exceeded"));
            }
            // Bound memory consumed by malformed or adversarial bytecode. Check at
            // the top of the loop so jump paths are covered as well as fallthrough.
            if stack.len() > self.max_operand_stack {
                return Err(self.error(pc, "operand stack limit exceeded"));
            }
            let instruction = &code[pc];
            match instruction {
                Instruction::Int(v) => stack.push(Value::Integer(*v)),
                Instruction::Decimal(v) => {
                    if !v.is_finite() {
                        return Err(self.error(pc, "non-finite decimal values are not supported"));
                    }
                    stack.push(Value::Decimal(*v));
                },
                Instruction::Text(v) => {
                    if v.len() > self.max_string_bytes {
                        return Err(self.error(pc, "string literal exceeds VM size limit"));
                    }
                    stack.push(Value::String(v.clone()));
                },
                Instruction::Bool(v) => stack.push(Value::Boolean(*v)),
                Instruction::Null => stack.push(Value::Null),
                Instruction::MakeList(count) => {
                    if *count > self.max_operand_stack || *count > stack.len() {
                        return Err(self.error(pc, "invalid list construction operand count"));
                    }
                    let mut values = Vec::with_capacity(*count);
                    for _ in 0..*count { values.push(pop(&mut stack).map_err(|m| self.error(pc, &m))?); }
                    values.reverse();
                    stack.push(Value::List(Arc::new(values)));
                }
                Instruction::MakeStruct(name, field_names) => {
                    if name.trim().is_empty() || field_names.iter().any(|field| field.trim().is_empty()) {
                        return Err(self.error(pc, "structure and field names cannot be empty"));
                    }
                    for (index, field) in field_names.iter().enumerate() {
                        if field_names[..index].contains(field) {
                            return Err(self.error(pc, &format!("duplicate structure field '{field}'")));
                        }
                    }
                    if field_names.len() > self.max_operand_stack || field_names.len() > stack.len() {
                        return Err(self.error(pc, "invalid structure construction operand count"));
                    }
                    let mut values = Vec::with_capacity(field_names.len());
                    for _ in 0..field_names.len() {
                        values.push(pop(&mut stack).map_err(|m| self.error(pc, &m))?);
                    }
                    values.reverse();
                    let fields = field_names.iter().cloned().zip(values).collect();
                    stack.push(Value::Struct { name: name.clone(), fields: Arc::new(fields) });
                }
                Instruction::Index => {
                    let index = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    let collection = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    let Value::Integer(index) = index else {
                        return Err(self.error(pc, "list index must be an integer"));
                    };
                    let Value::List(values) = collection else {
                        return Err(self.error(pc, "indexing requires a list"));
                    };
                    if index < 0 || index as usize >= values.len() {
                        return Err(self.error(pc, &format!("list index {index} out of bounds for length {}", values.len())));
                    }
                    stack.push(values[index as usize].clone());
                }
                Instruction::GetField(name) => {
                    let object = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    let Value::Struct { name: structure_name, fields } = object else {
                        return Err(self.error(pc, &format!("field access '{name}' requires a structure value")));
                    };
                    let value = fields.iter().find(|(field, _)| field == name)
                        .map(|(_, value)| value.clone())
                        .ok_or_else(|| self.error(pc, &format!("structure '{structure_name}' has no field '{name}'")))?;
                    stack.push(value);
                }
                Instruction::SetField(root, path) => {
                    let assigned = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    let current = self.lookup(root).map_err(|m| self.error(pc, &m))?;
                    let updated = update_struct_field(current, path, assigned)
                        .map_err(|error| self.error(pc, &error.message))?;
                    self.assign(root, updated).map_err(|m| self.error(pc, &m))?;
                }
                Instruction::Load(name) => stack.push(self.lookup(name).map_err(|m| self.error(pc, &m))?),
                Instruction::Declare(name, mutable) => {
                    let value = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    if self.scopes.last().expect("VM always has a scope").contains_key(name) {
                        return Err(self.error(pc, &format!("'{name}' is already declared in this scope")));
                    }
                    let binding_count: usize = self.scopes.iter().map(HashMap::len).sum();
                    if binding_count >= self.max_bindings {
                        return Err(self.error(pc, "maximum variable binding count exceeded"));
                    }
                    self.scopes.last_mut().expect("VM always has a scope").insert(name.clone(), (value, *mutable));
                }
                Instruction::Store(name) => {
                    let value = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    self.assign(name, value).map_err(|m| self.error(pc, &m))?;
                }
                Instruction::Dup => {
                    let value = stack.last().cloned().ok_or_else(|| self.error(pc, "DUP requires a stack value"))?;
                    stack.push(value);
                }
                Instruction::CheckBoolean => match stack.last() {
                    Some(Value::Boolean(_)) => {}
                    Some(_) => return Err(self.error(pc, "logical operators require boolean operands")),
                    None => return Err(self.error(pc, "CHECK_BOOLEAN requires a stack value")),
                },
                Instruction::Unary(operator) => {
                    let value = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    stack.push(unary(value, operator).map_err(|m| self.error(pc, &m))?);
                }
                Instruction::Binary(operator) => {
                    let right = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    let left = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    stack.push(binary(left, operator, right, self.max_string_bytes).map_err(|m| self.error(pc, &m))?);
                }
                Instruction::Print => {
                    let value = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    self.push_output(pc, value.to_string())?;
                }
                Instruction::Pop => { pop(&mut stack).map_err(|m| self.error(pc, &m))?; }
                Instruction::Label(_) => {}
                Instruction::Jump(label) => {
                    pc = *self.labels.get(label).ok_or_else(|| self.error(pc, "unknown jump label"))?;
                    continue;
                }
                Instruction::JumpIfFalse(label) => {
                    let condition = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    if !truthy(&condition) {
                        pc = *self.labels.get(label).ok_or_else(|| self.error(pc, "unknown jump label"))?;
                        continue;
                    }
                }
                Instruction::Function(_, _) | Instruction::EndFunction => {
                    // Function bodies are registered separately and never fall through at top level.
                    if depth == 0 {
                        if let Instruction::Function(_, _) = instruction {
                            let info = self.functions.values().find(|f| f.start == pc + 1)
                                .ok_or_else(|| self.error(pc, "function metadata missing"))?;
                            pc = info.end;
                        }
                    } else {
                        return Err(self.error(pc, "unexpected function boundary inside execution range"));
                    }
                }
                Instruction::Call(name, argument_count) => {
                    if name.starts_with("std.") {
                        if *argument_count > self.max_operand_stack || *argument_count > stack.len() {
                            return Err(self.error(pc, "invalid standard-library argument count"));
                        }
                        let mut arguments = Vec::with_capacity(*argument_count);
                        for _ in 0..*argument_count {
                            arguments.push(pop(&mut stack).map_err(|m| self.error(pc, &m))?);
                        }
                        arguments.reverse();
                        let result = crate::interpreter::call_standard_library(name, arguments)
                            .map_err(|error| self.error(pc, &error.message))?;
                        if let Value::String(value) = &result {
                            if value.len() > self.max_string_bytes {
                                return Err(self.error(pc, "standard-library string result exceeds VM size limit"));
                            }
                        }
                        stack.push(result);
                        pc += 1;
                        continue;
                    }
                    if name == "print" {
                        if *argument_count != 1 {
                            return Err(self.error(pc, "print expects exactly one argument"));
                        }
                        let value = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                        self.push_output(pc, value.to_string())?;
                        stack.push(Value::Null);
                        pc += 1;
                        continue;
                    }
                    if name == "len" {
                        if *argument_count != 1 {
                            return Err(self.error(pc, "len expects exactly one argument"));
                        }
                        let value = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                        match value {
                            Value::String(text) => stack.push(Value::Integer(text.chars().count() as i64)),
                            Value::List(values) => stack.push(Value::Integer(values.len() as i64)),
                            _ => return Err(self.error(pc, "len expects a string or list argument")),
                        }
                        pc += 1;
                        continue;
                    }
                    let function = self.functions.get(name).cloned()
                        .ok_or_else(|| self.error(pc, &format!("undefined function '{name}'")))?;
                    if function.parameters.len() != *argument_count {
                        return Err(self.error(pc, &format!("function '{name}' expects {} arguments but got {argument_count}", function.parameters.len())));
                    }
                    if self.call_depth >= self.max_call_depth {
                        return Err(self.error(pc, "maximum function call depth exceeded"));
                    }
                    let mut arguments = Vec::with_capacity(*argument_count);
                    for _ in 0..*argument_count {
                        arguments.push(pop(&mut stack).map_err(|m| self.error(pc, &m))?);
                    }
                    arguments.reverse();
                    self.call_depth += 1;
                    let scope_base = self.scopes.len();
                    if scope_base >= self.max_scopes {
                        self.call_depth -= 1;
                        return Err(self.error(pc, "maximum scope depth exceeded"));
                    }
                    self.scopes.push(HashMap::new());
                    for (parameter, value) in function.parameters.iter().zip(arguments) {
                        self.scopes.last_mut().unwrap().insert(parameter.clone(), (value, false));
                    }
                    let result = self.execute_range(code, function.start, function.end, depth + 1);
                    self.scopes.truncate(scope_base);
                    self.call_depth -= 1;
                    match result? {
                        Flow::Continue => stack.push(Value::Null),
                        Flow::Return(value) => stack.push(value),
                    }
                }
                Instruction::Return => {
                    let value = pop(&mut stack).map_err(|m| self.error(pc, &m))?;
                    return Ok(Flow::Return(value));
                }
                Instruction::EnterScope => {
                    if self.scopes.len() >= self.max_scopes {
                        return Err(self.error(pc, "maximum scope depth exceeded"));
                    }
                    self.scopes.push(HashMap::new());
                },
                Instruction::ExitScope => {
                    if self.scopes.len() <= 1 {
                        return Err(self.error(pc, "cannot exit the global scope"));
                    }
                    self.scopes.pop();
                }
            }
            if stack.len() > self.max_operand_stack {
                return Err(self.error(pc, "operand stack limit exceeded"));
            }
            pc += 1;
        }
        Ok(Flow::Continue)
    }

    fn lookup(&self, name: &str) -> Result<Value, String> {
        self.scopes.iter().rev().find_map(|s| s.get(name).map(|b| b.0.clone()))
            .ok_or_else(|| format!("undefined variable '{name}'"))
    }

    fn assign(&mut self, name: &str, value: Value) -> Result<(), String> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(binding) = scope.get_mut(name) {
                if !binding.1 {
                    return Err(format!("cannot assign to immutable variable '{name}'; declare it with 'mut'"));
                }
                binding.0 = value;
                return Ok(());
            }
        }
        Err(format!("undefined variable '{name}'"))
    }

    fn push_output(&mut self, instruction: usize, line: String) -> Result<(), VmError> {
        let next_bytes = self.output_bytes.checked_add(line.len())
            .ok_or_else(|| self.error(instruction, "output byte count overflow"))?;
        if self.output.len() >= self.max_output_lines {
            return Err(self.error(instruction, "maximum output line count exceeded"));
        }
        if next_bytes > self.max_output_bytes {
            return Err(self.error(instruction, "maximum output size exceeded"));
        }
        self.output_bytes = next_bytes;
        self.output.push(line);
        Ok(())
    }

    fn error(&self, instruction: usize, message: &str) -> VmError {
        VmError { instruction, message: message.to_string() }
    }
}

fn pop(stack: &mut Vec<Value>) -> Result<Value, String> {
    stack.pop().ok_or_else(|| "operand stack underflow".into())
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Boolean(v) => *v,
        Value::Null => false,
        Value::Integer(v) => *v != 0,
        Value::Decimal(v) => *v != 0.0,
        Value::String(v) => !v.is_empty(),
        Value::List(v) => !v.is_empty(),
        Value::Struct { .. } => true,
    }
}

fn unary(value: Value, operator: &TokenKind) -> Result<Value, String> {
    match (operator, value) {
        (TokenKind::Minus, Value::Integer(v)) => v.checked_neg().map(Value::Integer).ok_or_else(|| "integer overflow in unary minus".into()),
        (TokenKind::Minus, Value::Decimal(v)) => finite_decimal(-v),
        (TokenKind::Bang, v) => Ok(Value::Boolean(!truthy(&v))),
        _ => Err("unsupported unary operation".into()),
    }
}

fn binary(left: Value, operator: &TokenKind, right: Value, max_string_bytes: usize) -> Result<Value, String> {
    use TokenKind::*;
    match operator {
        Plus => match (left, right) {
            (Value::Integer(a), Value::Integer(b)) => a.checked_add(b).map(Value::Integer).ok_or_else(|| "integer overflow in addition".into()),
            (Value::Decimal(a), Value::Decimal(b)) => finite_decimal(a + b),
            (Value::Integer(a), Value::Decimal(b)) => finite_decimal(a as f64 + b),
            (Value::Decimal(a), Value::Integer(b)) => finite_decimal(a + b as f64),
            (Value::String(a), Value::String(b)) => concat_bounded(a, b, max_string_bytes),
            (Value::String(a), b) => concat_bounded(a, b.to_string(), max_string_bytes),
            (a, Value::String(b)) => concat_bounded(a.to_string(), b, max_string_bytes),
            _ => Err("addition requires numbers or strings".into()),
        },
        Minus | Star | Slash | Percent => numeric(left, operator, right),
        EqualEqual => Ok(Value::Boolean(left == right)),
        BangEqual => Ok(Value::Boolean(left != right)),
        Greater | GreaterEqual | Less | LessEqual => compare(left, operator, right),
        _ => Err("unsupported binary operation".into()),
    }
}

fn concat_bounded(mut left: String, right: String, limit: usize) -> Result<Value, String> {
    if left.len().checked_add(right.len()).filter(|length| *length <= limit).is_none() {
        return Err("string result exceeds VM size limit".into());
    }
    left.push_str(&right);
    Ok(Value::String(left))
}

fn numeric(left: Value, operator: &TokenKind, right: Value) -> Result<Value, String> {
    if let (Value::Integer(a), Value::Integer(b)) = (&left, &right) {
        if (*operator == TokenKind::Slash || *operator == TokenKind::Percent) && *b == 0 { return Err(if *operator == TokenKind::Slash { "division by zero" } else { "remainder by zero" }.into()); }
        let value = match operator {
            TokenKind::Minus => a.checked_sub(*b),
            TokenKind::Star => a.checked_mul(*b),
            TokenKind::Slash => a.checked_div(*b),
            TokenKind::Percent => a.checked_rem(*b),
            _ => None,
        };
        return value.map(Value::Integer).ok_or_else(|| "integer overflow or invalid arithmetic".into());
    }
    let (a, b) = match (left, right) {
        (Value::Integer(a), Value::Decimal(b)) => (a as f64, b),
        (Value::Decimal(a), Value::Integer(b)) => (a, b as f64),
        (Value::Decimal(a), Value::Decimal(b)) => (a, b),
        _ => return Err("arithmetic requires numeric values".into()),
    };
    if (operator == &TokenKind::Slash || operator == &TokenKind::Percent) && b == 0.0 { return Err(if operator == &TokenKind::Slash { "division by zero" } else { "remainder by zero" }.into()); }
    finite_decimal(match operator {
        TokenKind::Minus => a - b,
        TokenKind::Star => a * b,
        TokenKind::Slash => a / b,
        TokenKind::Percent => a % b,
        _ => return Err("unsupported arithmetic operation".into()),
    })
}

fn finite_decimal(value: f64) -> Result<Value, String> {
    if value.is_finite() {
        Ok(Value::Decimal(value))
    } else {
        Err("decimal overflow or non-finite result".into())
    }
}

fn compare(left: Value, operator: &TokenKind, right: Value) -> Result<Value, String> {
    let ordering = match (&left, &right) {
        (Value::Integer(a), Value::Integer(b)) => a.partial_cmp(b),
        (Value::Decimal(a), Value::Decimal(b)) => a.partial_cmp(b),
        (Value::Integer(a), Value::Decimal(b)) => (*a as f64).partial_cmp(b),
        (Value::Decimal(a), Value::Integer(b)) => a.partial_cmp(&(*b as f64)),
        (Value::String(a), Value::String(b)) => a.partial_cmp(b),
        _ => return Err("comparison requires two numbers or two strings".into()),
    }.ok_or_else(|| "cannot compare unordered values".to_string())?;
    Ok(Value::Boolean(match operator {
        TokenKind::Greater => ordering.is_gt(),
        TokenKind::GreaterEqual => ordering.is_ge(),
        TokenKind::Less => ordering.is_lt(),
        TokenKind::LessEqual => ordering.is_le(),
        _ => false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ir::Lowerer, lexer::Lexer, parser::Parser};

    fn run_source(source: &str) -> Result<Vec<String>, String> {
        let tokens = Lexer::new(source).scan_tokens().map_err(|e| e.message)?;
        let statements = Parser::new(tokens).parse().map_err(|e| e.message)?;
        let code = Lowerer::new().lower(&statements).map_err(|e| e.message)?;
        Vm::new().run(&code).map_err(|e| format!("instruction {}: {}", e.instruction, e.message))
    }

    #[test]
    fn list_indexing_matches_interpreter_and_checks_bounds() {
        let source = "let values = [10, 20, 30]; print(values[0]); print(values[2]); print([1, \"two\", null])";
        assert_eq!(run_source(source).unwrap(), vec!["10", "30", "[1, two, null]"]);
        assert_eq!(run_source(source).unwrap(), interpreter_output(source).unwrap());
        assert!(run_source("print([1][-1])").unwrap_err().contains("out of bounds"));
        assert!(run_source("print([1][true])").unwrap_err().contains("must be an integer"));
        assert!(run_source("print(1[0])").unwrap_err().contains("requires a list"));
        assert_eq!(run_source("print(len([1, 2, 3])); print(len([]))").unwrap(), vec!["3", "0"]);
    }

    #[test]
    fn executes_nested_structure_construction_and_field_access() {
        let source = "struct Profile { city: string } struct Student { name: string, profile: Profile, age: integer } let student = Student { age: 20, profile: Profile { city: \"Lagos\" }, name: \"Ada\" }; print(student.name); print(student.profile.city); print(student.age)";
        assert_eq!(run_source(source).unwrap(), vec!["Ada", "Lagos", "20"]);
        assert_eq!(run_source(source).unwrap(), interpreter_output(source).unwrap());
    }

    #[test]
    fn vm_rejects_duplicate_fields_in_malformed_structure_ir() {
        let code = [
            Instruction::Int(1),
            Instruction::Int(2),
            Instruction::MakeStruct("Student".into(), vec!["age".into(), "age".into()]),
            Instruction::Print,
        ];
        let error = Vm::new().run(&code).unwrap_err();
        assert!(error.message.contains("MAKE_STRUCT contains duplicate field"));
    }

    #[test]
    fn vm_rejects_structure_field_access_on_non_struct_values() {
        assert!(run_source("let value = 1; print(value.name)").unwrap_err().contains("requires a structure value"));
    }

    #[test]
    fn bytecode_vm_executes_standard_library_calls_and_matches_interpreter() {
        let source = r#"
            print(std.math.factorial(5));
            print(std.math.gcd(24, 18));
            print(std.strings.reverse("Qorvexa"));
            print(std.strings.length("é🙂"));
            print(std.strings.split("red,blue", ","));
            print(std.encoding.hex_encode("Hi"));
            print(std.encoding.hex_decode("4869"));
        "#;
        let expected = vec!["120", "6", "axevroQ", "2", "[red, blue]", "4869", "Hi"];
        assert_eq!(run_source(source).unwrap(), expected);
        assert_eq!(run_source(source).unwrap(), interpreter_output(source).unwrap());
    }

    #[test]
    fn bytecode_vm_standard_library_enforces_runtime_limits() {
        assert!(run_source("print(std.math.factorial(-1))").unwrap_err().contains("0 to 34"));
        assert!(run_source("print(std.strings.reverse(42))").unwrap_err().contains("must be a string"));
        assert!(run_source("print(std.math.checked_div(5, 0))").unwrap_err().contains("division"));
        assert!(run_source("print(std.strings.repeat(\"x\", -1))").unwrap_err().contains("non-negative"));
        assert!(run_source("print(std.encoding.hex_decode(\"ff\"))").unwrap_err().contains("not valid UTF-8"));
    }

    #[test]
    fn vm_executes_remainder_and_expanded_standard_library_like_interpreter() {
        let source = r#"
            use std.collections
            use std.time
            use std.strings
            use std.math
            let values = [1, 2, 2, 3]
            print(17 % 5)
            print(17.5 % 5)
            print(collections.length(values))
            print(collections.first(values))
            print(collections.last(values))
            print(collections.contains(values, 2))
            print(collections.push(values, 4))
            print(collections.concat(values, [5]))
            print(collections.reverse(values))
            print(collections.slice(values, 1, 3))
            print(time.is_leap_year(2000))
            print(time.days_in_month(2024, 2))
            print(time.is_valid_date(1900, 2, 29))
            print(time.to_unix_seconds(1970, 1, 1, 0, 0, 0))
            print(strings.to_upper("Qorvexa"))
            print(strings.to_lower("QORVEXA"))
            print(strings.index_of("a🙂b", "b"))
            print(strings.char_at("a🙂b", 1))
            print(strings.substring("a🙂bc", 1, 3))
            print(math.is_even(-4))
            print(math.abs(-12))
        "#;
        assert_eq!(run_source(source).unwrap(), interpreter_output(source).unwrap());
        assert!(run_source("print(5 % 0)").unwrap_err().contains("remainder by zero"));
        assert!(run_source("use std.collections; print(collections.slice([1], 0, 2))").unwrap_err().contains("out of bounds"));
    }

    #[test]
    fn executes_arithmetic_and_print() {
        assert_eq!(run_source("print(2 + 3 * 4)").unwrap(), vec!["14"]);
    }

    #[test]
    fn len_builtin_matches_interpreter_for_unicode_strings() {
        let source = "print(len(\"Qorvexa\")); print(len(\"é🙂\"))";
        assert_eq!(run_source(source).unwrap(), vec!["7", "2"]);
        assert_eq!(run_source(source).unwrap(), interpreter_output(source).unwrap());
    }

    #[test]
    fn len_builtin_rejects_non_string_values() {
        assert!(run_source("print(len(42))").unwrap_err().contains("len expects a string"));
    }

    #[test]
    fn executes_print_call_syntax() {
        assert_eq!(run_source("print(\"hello\")").unwrap(), vec!["hello"]);
    }

    #[test]
    fn executes_mutable_loop() {
        assert_eq!(run_source("mut n = 0; while (n < 3) { print(n); n = n + 1; }").unwrap(), vec!["0", "1", "2"]);
    }

    #[test]
    fn executes_function_calls() {
        assert_eq!(run_source("fn add(a, b) { return a + b } print(add(8, 5))").unwrap(), vec!["13"]);
    }

    #[test]
    fn restores_scopes_when_returning_from_nested_block() {
        assert_eq!(run_source("fn value() { { return 9 } } print(value()); print(2)").unwrap(), vec!["9", "2"]);
    }

    fn interpreter_output(source: &str) -> Result<Vec<String>, String> {
        let tokens = Lexer::new(source).scan_tokens().map_err(|e| e.message)?;
        let statements = Parser::new(tokens).parse().map_err(|e| e.message)?;
        let mut interpreter = crate::interpreter::Interpreter::new();
        interpreter.run(&statements).map_err(|e| e.message)
    }

    #[test]
    fn vm_matches_interpreter_for_core_programs() {
        let programs = [
            "print(2 + 3 * 4)",
            "print(null)",
            "print(len(\"Qorvexa\")); print(len(\"é🙂\"))",
            "fn empty() { return null } print(empty())",
            "fn empty() { return } print(empty())",
            "mut n = 0; while (n < 4) { print(n); n = n + 1; }",
            "if (3 > 2) { print(\"yes\") } else { print(\"no\") }",
            "fn add(a, b) { return a + b } print(add(8, 5))",
            "mut text = \"Qor\"; text = text + \"vexa\"; print(text)",
            "fn value() { { return 9 } } print(value()); print(2)",
        ];
        for source in programs {
            assert_eq!(
                run_source(source).unwrap(),
                interpreter_output(source).unwrap(),
                "VM output diverged for source: {source}"
            );
        }
    }

    #[test]
    fn explicitly_checks_null_output_in_both_engines() {
        let programs = [
            ("print(null)", vec!["null"]),
            ("fn empty() { return null } print(empty())", vec!["null"]),
            ("fn empty() { return } print(empty())", vec!["null"]),
        ];
        for (source, expected) in programs {
            assert_eq!(run_source(source).unwrap(), expected, "VM output for: {source}");
            assert_eq!(interpreter_output(source).unwrap(), expected, "interpreter output for: {source}");
        }
    }

    #[test]
    fn vm_instance_can_be_reused_without_leaking_variables() {
        let mut vm = Vm::new();
        let first_tokens = Lexer::new("let secret = 41; print(secret)").scan_tokens().unwrap();
        let first_ast = Parser::new(first_tokens).parse().unwrap();
        let first_code = Lowerer::new().lower(&first_ast).unwrap();
        assert_eq!(vm.run(&first_code).unwrap(), vec!["41"]);

        let second_tokens = Lexer::new("print(secret)").scan_tokens().unwrap();
        let second_ast = Parser::new(second_tokens).parse().unwrap();
        let second_code = Lowerer::new().lower(&second_ast).unwrap();
        assert!(vm.run(&second_code).unwrap_err().message.contains("undefined variable"));
    }

    #[test]
    fn rejects_excessive_operand_stack_growth() {
        let code = vec![Instruction::Int(1); 65_537];
        let error = Vm::new().run(&code).unwrap_err();
        assert!(error.message.contains("operand stack limit"));
    }

    #[test]
    fn rejects_non_finite_decimal_literal() {
        let code = [Instruction::Decimal(f64::NAN), Instruction::Print];
        let error = Vm::new().run(&code).unwrap_err();
        assert!(error.message.contains("non-finite"));
    }

    #[test]
    fn rejects_oversized_string_literal() {
        let code = [Instruction::Text("x".repeat(1_048_577)), Instruction::Print];
        let error = Vm::new().run(&code).unwrap_err();
        assert!(error.message.contains("string literal exceeds"));
    }

    #[test]
    fn rejects_string_concatenation_over_limit() {
        let code = [
            Instruction::Text("a".repeat(600_000)),
            Instruction::Text("b".repeat(600_000)),
            Instruction::Binary(TokenKind::Plus),
            Instruction::Print,
        ];
        let error = Vm::new().run(&code).unwrap_err();
        assert!(error.message.contains("string result exceeds"));
    }

    #[test]
    fn rejects_decimal_overflow() {
        let code = [
            Instruction::Decimal(f64::MAX),
            Instruction::Decimal(f64::MAX),
            Instruction::Binary(TokenKind::Plus),
            Instruction::Print,
        ];
        let error = Vm::new().run(&code).unwrap_err();
        assert!(error.message.contains("decimal overflow"));
    }

    #[test]
    fn rejects_excessive_output_lines() {
        let mut code = Vec::new();
        for _ in 0..65_537 {
            code.push(Instruction::Int(1));
            code.push(Instruction::Print);
        }
        let error = Vm::new().run(&code).unwrap_err();
        assert!(error.message.contains("output line count"));
    }

    #[test]
    fn rejects_excessive_scope_depth() {
        let mut code = vec![Instruction::EnterScope; 257];
        code.extend(vec![Instruction::ExitScope; 257]);
        let error = Vm::new().run(&code).unwrap_err();
        assert!(error.message.contains("scope depth"));
    }

    #[test]
    fn reports_division_by_zero() {
        assert!(run_source("print(8 / 0)").unwrap_err().contains("division by zero"));
    }

    #[test]
    fn rejects_immutable_assignment() {
        assert!(run_source("let n = 1; n = 2").unwrap_err().contains("immutable variable"));
    }

    #[test]
    fn vm_mutates_nested_structure_fields_like_interpreter() {
        let source = "struct Profile { city: string } struct Student { age: integer, profile: Profile } mut student = Student { age: 20, profile: Profile { city: \"Lagos\" } }; student.age = 21; student.profile.city = \"Abuja\"; print(student.age); print(student.profile.city)";
        assert_eq!(run_source(source).unwrap(), vec!["21", "Abuja"]);
        assert!(run_source("struct Student { age: integer } let student = Student { age: 20 }; student.age = 21").unwrap_err().contains("immutable variable"));
    }


    #[test]
    fn vm_matches_interpreter_for_enum_match_and_wildcard() {
        let programs = [
            "enum State { Offline, Connecting, Online } let current = State.Online; match current { State.Offline => print(\"offline\"), State.Connecting => print(\"connecting\"), State.Online => print(\"online\") }",
            "enum State { Offline, Online } match State.Offline { State.Online => print(1), _ => print(0) }",
        ];
        for source in programs {
            assert_eq!(run_source(source).unwrap(), interpreter_output(source).unwrap(), "enum VM mismatch: {source}");
        }
    }
    #[test]
    fn vm_matches_interpreter_for_short_circuit_logical_operators() {
        let programs = [
            "print(true && false); print(false || true)",
            "print(true || false && false)",
            "print(false && (1 / 0 == 0)); print(true || (1 / 0 == 0))",
        ];
        for source in programs {
            assert_eq!(run_source(source).unwrap(), interpreter_output(source).unwrap(), "logical VM mismatch: {source}");
        }
        assert_eq!(run_source("print(false && (1 / 0 == 0)); print(true || (1 / 0 == 0))").unwrap(), vec!["false", "true"]);
    }

    #[test]
    fn vm_rejects_non_boolean_logical_operands() {
        assert!(run_source("print(1 && true)").unwrap_err().contains("require boolean operands"));
        assert!(run_source("print(true && 1)").unwrap_err().contains("require boolean operands"));
        assert!(run_source("print(1 || true)").unwrap_err().contains("require boolean operands"));
        assert!(run_source("print(false || 1)").unwrap_err().contains("require boolean operands"));
    }

}
