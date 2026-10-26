

## 1. Design principles

1. **General purpose:** one core language for many domains.
2. **Readable:** consistent syntax and useful diagnostics.
3. **Safety first:** safe defaults for memory, concurrency, networking, and permissions where practical.
4. **Performance choices:** support native compilation and portable targets without requiring every program to pay the same runtime cost.
5. **Interoperability:** integrate with existing operating systems, libraries, GPU stacks, and platform toolchains.
6. **Incremental implementation:** every milestone should compile, test, and document a coherent subset.
7. **Honest support claims:** advertise only targets and features verified by automated tests.

## 2. Proposed source format

- Source extension: `.qvx` (provisional; availability and conflicts still need checking).
- UTF-8 source text.
- Modules and imports will be explicit.
- The compiler should report file, line, and column for diagnostics.

## 3. Illustrative syntax

The following is design illustration only; it is not guaranteed to compile in the current implementation.

```qorvexa
fn square(value: Int64) -> Int64 {
    return value * value
}

fn main() {
    let answer = square(12)
    print(answer)
}
```

Proposed core constructs include bindings, primitive types, functions, blocks, conditionals, loops, modules, collections, and structured error handling.

### 3.1 Current executable prototype subset

The current Rust prototype implements a smaller, untyped subset than the illustrative syntax above:

- `let name = expression` declares an immutable binding.
- `mut name = expression` declares a mutable binding.
- Assignment to mutable bindings uses `name = expression`; assignment to immutable bindings is a runtime error.
- Expressions include integer and decimal literals, strings, booleans, variables, unary operators, arithmetic, comparisons, equality, grouping, and named function calls.
- Statements include `print`, blocks, `if`/`else`, `while`, function declarations, and `return`.
- The command-line `run` command executes top-level statements. Declaring `fn main()` does not automatically invoke it yet.
- Execution has step and call-depth limits. The prototype has no static type checker, module system, compiler backend, or production security guarantees.

This subset is experimental. The tests in the repository are the source of truth for what currently works.

## 4. Type-system direction

The initial design should evaluate:
- Static type checking.
- Type inference for local bindings where unambiguous.
- Explicit mutability.
- Clear numeric conversion rules.
- Distinct integer and floating-point types.
- Nullable/optional values represented explicitly.
- Generics and traits/interfaces for reusable abstractions.
- A principled foreign-function interface for platform interoperability.

Final decisions require a small set of working examples and documented trade-offs before implementation expands.

## 5. Memory and resource model

The language should prioritize memory safety. The project will compare ownership/borrowing, garbage-collected, and region/resource-based approaches before committing to a stable model. Lower-level operations, if supported, must be explicit and carefully isolated.

No memory-safety guarantee should be claimed until the model is specified, implemented, and tested.

## 6. Compiler architecture

Proposed stages:

1. Source loading and diagnostics.
2. Lexing.
3. Parsing into an abstract syntax tree.
4. Name resolution and semantic checks.
5. Type checking.
6. Lowering into an intermediate representation (IR).
7. Verified optimization passes.
8. Code generation for supported targets.
9. Linking and packaging.
10. Automated conformance and regression tests.

An established compiler backend such as LLVM may be evaluated for native targets. Backend selection must follow a small working prototype and build-cost assessment.

## 7. Execution targets (roadmap)

Potential targets include native desktop/server programs, WebAssembly, browser integration, Android, Apple platforms, embedded devices, and GPU compute. Each target has separate toolchain and platform requirements. No target is supported merely because it appears on this list.

## 8. Standard-library domains (roadmap)

- Text, collections, mathematics, time, files, and processes.
- Networking, HTTP, TLS, serialization, and databases.
- Concurrency and asynchronous I/O.
- Testing, logging, diagnostics, and observability.
- Graphics, audio, media, and UI.
- Numerical computing and AI integrations.
- Native system and embedded interfaces.

The core standard library should stay coherent; specialized domains may live in versioned packages.

## 9. Security requirements

- Never commit credentials or secrets.
- Package dependencies must be versioned and auditable.
- Builds should become reproducible as the toolchain matures.
- Untrusted code execution must be isolated and resource-limited.
- Networking APIs should validate TLS certificates by default.
- Platform permissions must be explicit.
- Compiler and package-manager inputs require adversarial testing.
- Security-sensitive features need threat models and regression tests.

## 10. Compatibility and versioning

Before a stable release, the project must define semantic versioning, language editions, deprecation rules, package compatibility, and a conformance suite. Until then, syntax and APIs may change.

## 11. Defensive security tooling

The current `security <file>` CLI command is an early, dependency-free heuristic scanner for common source/config mistakes. The `trace <logfile>` command performs offline, read-only log triage for repeated authentication failures from a single IPv4 address and common path-traversal, SQL-injection, script-injection, and encoded PowerShell indicators. The source/config scanner checks for likely hard-coded secrets, disabled TLS verification, plain HTTP URLs, overly broad permissions, dynamic evaluation/shell use, private-key markers, services bound to every network interface, wildcard CORS policies, disabled authentication settings, debug mode, and MD5/SHA-1 usage. The `security-json <file>` and `trace-json <logfile>` variants emit dependency-free JSON reports for downstream automation, including stable finding fields and a summary count. JSON output is a reporting format, not a stronger detection engine. The scanners do not execute inspected files, perform network probing, prove a system is secure, or replace specialist security testing. Future defensive tooling should prioritize authorized asset inventory, safe configuration audits, log/trace analysis, incident timelines, detection rules, and human-reviewed response actions. Any future network or system-control features must have explicit scope and authorization safeguards.

## 12. Initial milestone

The first implementation milestone is a small, testable compiler foundation. The project should add one layer at a time and demonstrate each with automated tests. It must not claim support for AI, mobile, graphics, robotics, space, or operating-system development until the corresponding implementation and libraries exist.

## 13. Open design decisions

- Final type and memory model.
- Parser and grammar strategy.
- Implementation language for the compiler.
- IR and native backend selection.
- Error-handling syntax.
- Module and package resolution.
- Async/concurrency model.
- Licensing for compiler, runtime, libraries, and registry.
- Naming and trademark/domain availability.

## List semantics

List literals use square brackets: `[expression, ...]`. Empty lists and a trailing comma are allowed. Indexing uses `collection[index]` with zero-based integer indexes. A non-integer index, a non-list collection, or an index outside `0..length` is an error. The `len` built-in returns a list's element count and counts Unicode characters in strings. Both interpreter and VM must produce equivalent results and safe errors.
