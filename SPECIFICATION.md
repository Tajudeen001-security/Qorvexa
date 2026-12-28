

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

The current Rust prototype is experimental. Its implemented subset includes:

- `let name = expression` for immutable bindings and `mut name = expression` for mutable bindings; typed bindings may use primitive or list annotations.
- Assignment to mutable bindings, with semantic checks for undeclared names and immutable reassignment.
- Integer and decimal literals, strings, booleans, null, variables, unary/binary operators, grouping, named function calls, list literals, zero-based list indexing, and parsed dot-field access. Boolean `&&` and `||` operators use short-circuit evaluation (`&&` binds more tightly than `||`) and require boolean operands.
- `print`, blocks, `if`/`else`, `while`, named functions, typed parameters, optional return-type annotations, and `return`.
- A semantic checker and an initial static type-checking pass, including list types and function signatures.
- Structure declarations using `struct Name { field: type }`, including fields typed as primitives, lists, or other declared structures. Constructors use `Name { field: value, ... }`; every declared field must be supplied exactly once with a compatible type. Dot access reads a declared field, including nested structure fields. The interpreter and experimental bytecode VM both execute structure construction and field access. Mutable structure bindings support direct and nested field assignment (`student.age = 21`, `student.address.city = "Abuja"`); the root binding must be declared with `mut`, and field values are checked against their declared types.
- A tree-walking interpreter and an experimental stack-based IR/VM execution path for the implemented subset. The VM is not a native compiler backend.
- The CLI executes top-level statements; declaring `fn main()` does not automatically invoke it yet.

Execution paths include resource limits and defensive checks, but they are experimental and do not provide production security guarantees. Local-first package modules are implemented for function and structure declarations, direct-dependency imports, package-aware semantic/type checking, interpreter execution and experimental VM linking. The source-importable standard-library namespaces currently include std.math, std.strings and std.encoding; collection and UTC time helpers remain host-library APIs. Remote package registries, native-code generation and production-grade cross-platform backends remain unimplemented. The tests in the repository are the source of truth for executable behavior.



The implementation status in this section changes as the repository evolves. For installation, runnable commands, and the current supported/unsupported boundaries, use [docs/GETTING_STARTED.md](docs/GETTING_STARTED.md) and the repository README. The syntax examples elsewhere in this specification remain design illustrations unless confirmed by executable examples and tests.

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

## 7. Execution targets and target registry (roadmap)

The prototype now has a declarative target registry in `src/target.rs`, exposed through `qorvexa targets`. It records target identity, current support level, whether a platform SDK is required, and intended output kinds. The registry is planning metadata only: all entries remain `Planned`, and it does not generate code or claim a working backend.

Initial target identities are `browser`, `wasm`, `android`, `ios`, `desktop`, `server`, and `embedded`. The Android and iOS targets explicitly require their real platform SDKs and native build/signing paths. Future operating systems can be added as new target descriptors without changing the language syntax. Each target must later provide a compiler backend, runtime/API adapter, reproducible packaging, and target-specific conformance tests before its support level can be raised.

Potential future targets also include GPU compute and additional device classes. No target is supported merely because it appears in the registry.

## 8. Frontend UI foundation (early internal module)

`src/ui.rs` currently defines a typed semantic UI tree (`UiNode`, `UiElement`, and `UiTag`) and a validating HTML serializer. The initial element set covers common page landmarks, headings, text, links, images, buttons, forms, labels, and lists. Rendering escapes text and attribute values, rejects attributes outside an explicit allowlist, rejects event-handler attributes, restricts URL schemes, requires image alternative text, and checks accessible names on links and buttons.

This module is an internal compiler foundation. It is not yet exposed through Qorvexa syntax and does not constitute a browser runtime, CSS engine, responsive layout system, state/event model, animation engine, or native Android/iOS UI backend. The next frontend milestones must add a declarative source syntax, typed style/layout primitives with responsive breakpoints, component composition, state and event semantics, and platform adapters. Accessibility and security checks must remain part of compilation rather than optional post-processing.

## 9. Responsive styling foundation (early internal module)

`src/style.rs` defines `DesignTokens`, `StyleRule`, `Declaration`, and `Breakpoint`, with base, small (640px), medium (768px), large (1024px), and extra-large (1280px) viewport tiers. The stylesheet generator emits CSS custom properties and mobile-first media queries. It validates a restricted property allowlist, selector character set, token bounds, and declaration values to prevent straightforward markup/declaration injection.

This module is deliberately a limited compiler foundation. It does not yet parse CSS or a Qorvexa style DSL, calculate layout, provide a component theme system, guarantee browser compatibility, or translate styles to native Android/iOS controls. Those require separate parsing, layout, accessibility, rendering, and platform conformance work.

## 10. Reactive UI and component semantics (early internal module)

`src/reactive.rs` provides a typed state store with stable identifiers, bounded string values, finite decimal checks, and declarative event handlers for click, input, change, and submit events. Its closed action set supports type-checked assignment, boolean toggling, checked integer increments, and bounded string appends; arbitrary code execution is intentionally excluded. Reusable component definitions describe required/defaulted typed props and named slots, and instance creation validates supplied values and slot names. This module is not yet connected to the `.qvx` parser, semantic UI tree, browser event loop, or native mobile controls. Future work must define source-level component/state/event syntax and connect updates to deterministic rendering and platform adapters.

## 10. Declarative component source syntax (early parser)

`src/ui_dsl.rs` parses an isolated first component syntax: `component Name { ... }`, typed `state` declarations for integer/boolean/string values, button labels, event handlers (`click`, `input`, `change`, `submit`), literal state assignment, integer increment (`count = count + 1`), and text bindings. It validates duplicate states, unknown state references, initializer types, and integer-only increment targets. The parser currently accepts one component per source unit and a restricted action grammar. It is not wired into the general parser, type checker, interpreter, reactive state store, or renderer. The next integration milestone must share AST/type semantics with the main compiler rather than leave a parallel parser indefinitely.

## 10. Standard-library domains (roadmap)

- Text, collections, mathematics, time, files, and processes.
- Networking, HTTP, TLS, serialization, and databases.
- Concurrency and asynchronous I/O.
- Testing, logging, diagnostics, and observability.
- Graphics, audio, media, and UI.
- Numerical computing and AI integrations.
- Native system and embedded interfaces.

The core standard library should stay coherent; specialized domains may live in versioned packages.

## 11. Security requirements

- Never commit credentials or secrets.
- Package dependencies must be versioned and auditable.
- Builds should become reproducible as the toolchain matures.
- Untrusted code execution must be isolated and resource-limited.
- Networking APIs should validate TLS certificates by default.
- Platform permissions must be explicit.
- Compiler and package-manager inputs require adversarial testing.
- Security-sensitive features need threat models and regression tests.

## 12. Compatibility and versioning

Before a stable release, the project must define semantic versioning, language editions, deprecation rules, package compatibility, and a conformance suite. Until then, syntax and APIs may change.

## 13. Defensive security tooling

The current `security <file>` CLI command is an early, dependency-free heuristic scanner for common source/config mistakes. The `trace <logfile>` command performs offline, read-only log triage for repeated authentication failures from a single IPv4 address and common path-traversal, SQL-injection, script-injection, and encoded PowerShell indicators. The source/config scanner checks for likely hard-coded secrets, disabled TLS verification, plain HTTP URLs, overly broad permissions, dynamic evaluation/shell use, private-key markers, services bound to every network interface, wildcard CORS policies, disabled authentication settings, debug mode, and MD5/SHA-1 usage. The `security-json <file>` and `trace-json <logfile>` variants emit dependency-free JSON reports for downstream automation, including stable finding fields and a summary count. JSON output is a reporting format, not a stronger detection engine. The scanners do not execute inspected files, perform network probing, prove a system is secure, or replace specialist security testing. Future defensive tooling should prioritize authorized asset inventory, safe configuration audits, log/trace analysis, incident timelines, detection rules, and human-reviewed response actions. Any future network or system-control features must have explicit scope and authorization safeguards.

## 14. Initial milestone

The first implementation milestone is a small, testable compiler foundation. The project should add one layer at a time and demonstrate each with automated tests. It must not claim support for AI, mobile, graphics, robotics, space, or operating-system development until the corresponding implementation and libraries exist.

## 15. Open design decisions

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


## Enum and pattern-matching support

The parser accepts module-level unit enums and exhaustive match statements. Enum declarations lower to immutable structure namespaces with qualified string tags; match subjects are evaluated once into a generated temporary and arms become conditional branches. This transitional representation uses existing interpreter and VM structure, string, equality, and jump operations. Dedicated nominal enum runtime values, enum-specific static types, payload variants, and guards remain future work. Independent compilation and runtime validation are still pending.


## Initial enum and match support

The parser accepts module-level unit enums and exhaustive match statements. Enum declarations are currently lowered into immutable structure namespaces whose variant fields contain qualified string tags; match subjects are evaluated once into a generated temporary and arms become conditional branches. This keeps interpreter and VM execution aligned with existing structure/string/equality/jump support. The current representation is transitional: dedicated nominal enum runtime values, enum-specific static types, payload variants, and guards remain future work.


## 11.1 Component compiler bridge (early executable slice)

The isolated component parser is now connected to the reactive state store and semantic HTML renderer through `src/ui_compile.rs`. The bridge initializes typed state, translates declared event actions into the closed reactive action model, dispatches events by component element index, and renders current state through the existing escaping/accessibility validator. CLI entry points are `ui-check` and `ui-html`. This is an executable compiler slice, not a complete frontend framework: generated HTML has no browser event hydration or runtime event listener, and there is no CSS-to-native layout backend, Android/iOS widget adapter, or cross-platform package toolchain yet. The core-language commands remain separate until the grammars and type systems are unified.


## 11.2 Responsive component stylesheet output

The UI compiler exposes `ui-css` and `ui-css-dark` CLI commands. They validate the component source and emit a responsive stylesheet using the existing design-token and CSS validation layer. The generated rules include mobile-first layout, light/dark token palettes, keyboard focus indication, text wrapping, and medium/large viewport constraints. This is a starter HTML/CSS output path, not a complete styling DSL, browser runtime, or native styling backend.


## Qorvexa-owned frontend intermediate representation

The frontend architecture is now explicitly platform-neutral. `src/qx_ui.rs` defines Qorvexa widgets, layout modes, typed values and bindings, and semantic event bindings. The initial `ui-tree` command lowers the current component AST into this representation. This model is the intended source of truth for all frontend targets.

HTML and CSS generation are optional experimental adapters, not language primitives and not required runtime dependencies. A future browser backend may choose a browser-specific output strategy; Android and iOS backends must map the Qorvexa UI model to actual native platform views and event/lifecycle APIs. Native backends, browser runtime, full layout engine, accessibility adapters, animation engine, and target packaging are not implemented yet. No native or browser target should be marked supported until those paths are built and tested independently.

## Qorvexa Framework architecture (experimental)

Qorvexa is intended to ship with a first-party full-stack framework as part of the language ecosystem. Framework APIs and contracts are Qorvexa-owned; browser, operating-system, database, network, and cloud SDKs may be integrated as host capabilities but do not define the developer-facing framework model.

The initial framework core (`src/framework.rs`) defines platform-neutral module domains and application route contracts. The module catalog includes `qx.ui`, `qx.navigation`, `qx.state`, `qx.server`, `qx.api`, `qx.data`, `qx.net`, `qx.identity`, `qx.realtime`, `qx.ai`, `qx.cloud`, and `qx.test`. Application validation rejects invalid names, unknown or duplicate modules, malformed route paths, duplicate method/path pairs, and empty route handlers.

This stage is a framework architecture foundation only. It does not yet parse framework application declarations from `.qvx`, execute server routes, provide a production dependency container, connect databases, implement authentication providers, or render native/browser interfaces. Such capabilities must be implemented and tested before being described as supported.

CLI inspection command: `qorvexa framework`.
