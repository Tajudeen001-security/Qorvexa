# Enums and pattern matching

Status: **initial executable support implemented; independent compilation and runtime validation still pending**.

Qorvexa accepts module-level unit enum declarations and exhaustive `match` statements. The parser currently lowers them to existing language constructs so the interpreter and bytecode VM can execute them without introducing a new runtime instruction family.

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

A final wildcard arm covers any variants not named earlier:

```qvx
match state {
    ConnectionState.Online => print("ready"),
    _ => print("not ready")
}
```

## Current behavior

- Enum declarations must be at module scope and contain at least one unique variant.
- Variants are referenced with qualified names such as `ConnectionState.Online`.
- Enum namespaces can be used as type annotations (for example, `let state: ConnectionState = ConnectionState.Online`); assigning a variant from another enum is rejected by the type checker.
- A declaration is lowered to an immutable structure namespace. Each variant field contains a qualified string tag, for example `"ConnectionState.Online"`.
- Match subjects are evaluated once into a generated temporary variable.
- Match arms are lowered to equality tests and conditional branches, preserving execution in both the tree-walk interpreter and IR VM.
- All arms must use variants from the same declared enum.
- Duplicate variants in an enum and duplicate match arms are rejected.
- Without a wildcard, every declared variant must appear exactly once.
- A wildcard may appear once and only as the final arm.
- The match is a statement; arm bodies are statements or blocks.

## Current limitations

This is a deliberately compatible first implementation, not yet a dedicated nominal enum runtime:

- Enum values are currently represented by qualified string tags stored in a generated immutable structure namespace.
- `type_of(ConnectionState.Online)` therefore currently reports `string`, not a nominal enum type.
- The parser verifies the pattern enum and exhaustiveness, but does not yet statically prove that the match subject has that enum type.
- Payload variants, destructuring, guards, match expressions, and enum-specific IR/VM instructions are not supported.
- Enum declarations inside function or block scope are not supported.

## Next hardening work

1. Introduce a dedicated enum type in the type checker and reject a subject whose type does not match the arm enum.
2. Introduce a nominal runtime enum value rather than a string tag.
3. Add enum-specific IR/VM instructions and validation.
4. Add interpreter/VM parity and negative tests for malformed or mismatched values.
5. Run `cargo check --all-targets`, `cargo test --all-targets`, and CLI checks for `check`, `run`, and `vm` on an approved independent runner.

Do not describe payload variants, guards, enum-specific type identity, or native code generation as supported.
