# Enums and pattern matching design

Status: **design approved for implementation; not yet executable**.

This document defines the first enum and pattern-matching milestone for Qorvexa. It is deliberately narrower than Rust-style enums: variants carry no payload in this milestone. Payload variants, destructuring, guards, and match expressions are future work.

## Syntax

```qvx
enum ConnectionState {
    Offline,
    Connecting,
    Online,
    Failed
}

let state = ConnectionState.Online

match state {
    ConnectionState.Offline => print("offline"),
    ConnectionState.Connecting => print("connecting"),
    ConnectionState.Online => print("online"),
    ConnectionState.Failed => print("failed")
}
```

A wildcard arm is allowed and covers any variants not named earlier:

```qvx
match state {
    ConnectionState.Online => print("ready"),
    _ => print("not ready")
}
```

## Language rules

1. An enum declaration has a unique type name and at least one unique variant name.
2. Enum type and variant names are case-sensitive identifiers.
3. A variant is constructed using qualified syntax: EnumName.VariantName.
4. A qualified variant must refer to a declared enum and a declared variant. A bare variant name is not resolved implicitly.
5. A match is a statement in this milestone. It evaluates its subject exactly once, then executes at most one arm.
6. Each arm uses => followed by one statement. Braced blocks are supported as arm bodies.
7. Each arm pattern must belong to the same enum type as the subject. Duplicate variant arms are errors.
8. A match is exhaustive when every variant is covered exactly once, or when a final wildcard arm covers the remainder. A wildcard may appear only once and must be the final arm.
9. Non-exhaustive matches are compile-time errors; there is no implicit no-op default.
10. Enum values support equality and inequality only against values of the same enum type. Ordering and arithmetic are invalid.
11. The interpreter and IR virtual machine must produce identical observable results and errors.
12. The first implementation must retain current let/mut, structure, list, and function behavior.

## Planned AST and runtime model

- Stmt::Enum { name, variants } stores the declaration.
- Expr::EnumVariant { enum_name, variant } represents a qualified variant value.
- Stmt::Match { value, arms } stores ordered arms, each with a variant name or wildcard and a statement body.
- Runtime values use an enum identity plus variant identity; display output is EnumName.VariantName.
- Type checking registers all enum names before validating declarations, then resolves variants and checks match exhaustiveness.
- IR lowering evaluates the subject once, dispatches by enum identity/variant, and jumps to a single arm body. The IR validator checks all jump targets and enum dispatch operands.

## Diagnostics to implement

- Duplicate enum declaration.
- Duplicate variant within an enum.
- Empty enum declaration.
- Unknown enum type or variant.
- Variant used without a declared enum.
- Match arm from a different enum type.
- Duplicate match arm.
- Wildcard not in final position or repeated.
- Non-exhaustive match with the missing variant names listed.
- Runtime corruption/type mismatch if malformed IR bypasses normal type checking.

## Implementation and conformance checklist

- [ ] Lexer keywords: enum, match.
- [ ] Parser support and parser regression tests.
- [ ] Semantic registration and duplicate-name checks.
- [ ] Static enum type and exhaustive-match checking.
- [ ] Interpreter construction, equality, and dispatch.
- [ ] IR representation, validation, and lowering.
- [ ] VM construction, equality, and dispatch.
- [ ] Interpreter/VM parity tests, including wildcard and error cases.
- [ ] Executable example and README/SPECIFICATION updates.
- [ ] cargo check --all-targets, cargo test --all-targets, and CLI example checks on an independent runner.

This is a design contract, not a claim that enum syntax currently compiles. Do not advertise enum or match support until the checklist is implemented and validated.
