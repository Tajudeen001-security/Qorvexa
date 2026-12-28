# Qorvexa

**One Language. Every Possibility.**  
*By JagX and JRILICENSE*

Qorvexa is an experimental programming language and first-party development ecosystem. The repository contains a usable CLI for the implemented language subset, lexer/parser, semantic and static type checkers, tree-walking interpreter, intermediate representation (IR) lowerer, experimental bytecode VM, local package graph and package execution. It also contains early framework, networking, data, security and platform UI foundations.

> **Status: Experimental developer preview, not production-ready.** The core source subset and local package execution can be built and used from the repository with Cargo. The bytecode VM is not a native-code compiler; most cross-platform backends remain planned or experimental; some framework and systems modules are host-integration contracts rather than turnkey services. The hosted playground is fail-closed until its deployment security prerequisites are configured and verified. See [Getting Started](docs/GETTING_STARTED.md) and [the capability roadmap](docs/UNIVERSAL_PLATFORM_AND_CAPABILITY_ROADMAP.md).

## Core boolean expressions

Qorvexa supports boolean negation (`!`), logical AND (`&&`) and logical OR (`||`). AND binds more tightly than OR, and both logical operators short-circuit: `false && expression` does not evaluate the right side, while `true || expression` skips it. Both operands must be boolean values.

```qvx
let authenticated = true
let has_access = authenticated && (false || true)
let show_private_data = authenticated || false
print(has_access)
```





## Qorvexa standard library foundation

The first-party standard library now has native foundations for strings, checked mathematics, deterministic collections, UTC date/time conversion and hexadecimal encoding. Inspect the module inventory with:

```sh
qorvexa stdlib
```

Qualified `std.math`, `std.strings`, `std.collections`, `std.time`, and `std.encoding` functions are available directly in `.qvx` programs through both the tree-walking interpreter and experimental bytecode VM, with semantic and type-checker validation. The shared API includes checked arithmetic, Unicode-aware string operations, immutable list helpers, UTC calendar conversion, and hexadecimal encoding. See `docs/STANDARD_LIBRARY.md` for callable functions, limits, and APIs that are still host-only.
## Qorvexa local package manager

Create a runnable local starter with:

    qorvexa new hello-world
    cd hello-world
    qorvexa pkg-check qorvexa.package.json
    qorvexa pkg-run qorvexa.package.json
    qorvexa pkg-vm qorvexa.package.json

The package manager resolves exact-version local dependencies. `qorvexa pkg-check` validates the graph, imports, exports, semantic rules and type correctness of all declared source modules without execution. `pkg-run` and `pkg-vm` use that same check pipeline before interpreting or executing bytecode. Package calls and structures work across declared direct dependencies in both engines. It does not download or publish packages. Remote registries, signed package verification and production-grade binary caching are not implemented yet. See [Getting Started](docs/GETTING_STARTED.md) and [the package guide](docs/PACKAGES.md).

## Versioned schema migrations

`src/migration.rs` provides storage-neutral migration definitions with monotonically numbered versions, ordered pending-migration planning, applied-version history validation, and automatically generated rollback operations. Operations cover model creation/deletion, column addition/removal, and index creation/removal. Rollback metadata preserves the full schema, column, or index definition and reverses operation order.

Migration planning does not execute SQL, connect to a database, or record applied versions. A database adapter must execute each operation transactionally where supported, persist migration history, and verify destructive-operation safety. The planner is not a substitute for backups or production migration review.

## Qorvexa database API foundation

`src/database.rs` introduces Qorvexa-owned database contracts: typed bound values, parameterized SQL statements, result rows, a host-driver interface, transaction orchestration, and a PostgreSQL SQL dialect for positional placeholders and validated identifiers. The PostgreSQL insert builder binds all values separately from SQL text. Transaction handling commits successful work, rolls back failed work, attempts rollback after commit failure, and reports rollback failures.

The database module now also compiles migration operations into validated PostgreSQL DDL, creates a `qorvexa_migrations` history table, applies each migration's DDL and history insert in one transaction, reads ordered applied-version history, and rolls back operations while deleting the corresponding history row in a transaction. `QxPostgresDriver` now supplies a concrete synchronous PostgreSQL connection using the `postgres` client and `native-tls`: TLS is required, the platform trust store validates certificates, connection attempts are bounded, and the driver supports bound scalar/JSON parameters, common scalar/JSONB result decoding, and transaction commands. It deliberately rejects unsupported PostgreSQL result types rather than silently coercing them. `QxPostgresPool` adds bounded lazy connection reuse: it accepts pool sizes from 1 to 128, opens connections only when needed, waits up to 15 seconds for a lease, validates idle connections before reuse, and returns healthy connections when their driver is dropped. If a driver is dropped with an active transaction, it attempts rollback; connections that fail rollback are discarded. The synchronous pool remains available for blocking callers; async callers should use the separate asynchronous pool described below. The synchronous pool does not provide async acquisition or query cancellation. Schema plans currently record only whether a default exists, not its typed value, so DDL generation rejects defaulted columns rather than silently losing their defaults. Connection strings must be supplied by the host application; credentials are not embedded in Qorvexa.

## Asynchronous database driver contract

The database module defines `QxAsyncDatabaseDriver` and `QxAsyncDatabase` as a non-blocking host integration boundary. Async drivers receive a shared `QxCancellationToken` on query and transaction operations. The facade checks cancellation before and after operations; concrete drivers are responsible for observing the token during I/O and interrupting an in-flight query. Rollback remains callable after cancellation for cleanup. Transactions are explicit (`begin` / `execute` / `commit` / `rollback`) and the facade offers structured `transaction_async` orchestration. The synchronous `QxPostgresDriver` and bounded `QxPostgresPool` remain available alongside the concrete asynchronous `QxAsyncPostgresDriver`.

The async facade also provides \`transaction_async\`: it begins the transaction, awaits a caller-supplied operation, commits on success, and attempts rollback on operation or commit failure. If both the primary operation and rollback fail, both errors are preserved in the returned error.

\`QxAsyncPostgresDriver\` is now a concrete non-blocking PostgreSQL adapter built on \`tokio-postgres\`. The host passes an existing Tokio runtime handle to \`QxAsyncPostgresDriver::connect\`; Qorvexa does not create or block a runtime. The adapter requires TLS with native certificate validation, runs the PostgreSQL protocol task on the supplied runtime, binds scalar/JSON/byte parameters, decodes nullable common scalar and JSONB values, and implements async begin/commit/rollback. In-flight query cancellation polls the shared cancellation token and issues PostgreSQL's out-of-band cancel request; cancellation is inherently racy at the server protocol level, so the adapter waits for the query future to settle before returning. Rollback remains available after cancellation for transaction cleanup. `QxAsyncPostgresPool` adds bounded lazy asynchronous connection reuse (1–128 leases), a 15-second wait for pool capacity, a separate 10-second connection setup timeout, bounded five-second idle-connection health checks, explicit close, and safe lease return. `QxAsyncPostgresLease` implements the async driver contract directly and can be wrapped in `QxAsyncDatabase`. A lease dropped with an active transaction is discarded; explicit `release()` attempts rollback before reuse. The pool currently uses one PostgreSQL connection per lease and does not yet expose pool metrics or live-server stress/cancellation tests. Richer PostgreSQL types remain outstanding.

## Storage-neutral persistence planning

`src/persistence.rs` adds persistence metadata without binding Qorvexa models to a specific database. A model can declare a required string or integer primary key and named single- or multi-field indexes, including unique indexes. Validation rejects unknown fields, duplicate index names/fields, and invalid primary-key types. The deterministic schema plan exposes column types, nullability, defaults, primary-key markers, and indexes for a future SQL or non-SQL adapter.

The migration layer in `src/migration.rs` adds versioned up/down operations, automatically derives inverse operations in reverse order, validates migration history, plans pending migrations, and plans rollback in reverse applied order. Schema snapshots can be diffed into ordered index/column operations; implicit column alterations are rejected until an explicit safe operation is implemented.

This remains a driver-neutral planning contract. It does not connect to a database, execute DDL, persist migration history, guarantee transactional DDL, or run rollback against a live store. A database adapter must execute each plan and record history atomically where the backend supports it.

## Native JSON and typed API responses

Qorvexa now parses and serializes JSON directly into its native runtime \`Value\` types. JSON objects become \`Struct\` values, arrays become \`List\` values, and primitive JSON values map to their matching Qorvexa types. The parser rejects duplicate object keys, malformed escapes, invalid number syntax, trailing data, and excessively deep input.

Typed response contracts use \`JsonObjectSchema\` and explicit field declarations. Required fields, primitive/object/array types, and unknown-field policy are checked with a path-aware error such as \`$.account_id\`.

The HTTP client exposes \`decode_json\` and \`decode_typed_json\`. These reject non-2xx responses before treating a body as application data. They do not infer a schema from untrusted server responses: applications declare the expected fields and types.

## First-party asynchronous networking

The Qorvexa runtime exposes a transport-neutral asynchronous HTTP client in \`src/network.rs\`. Qorvexa owns request validation, response validation, and response-size policy; a platform host implements \`HttpTransport\` to provide the actual HTTP engine.

\`\`\`rust
use qorvexa::framework::{HttpMethod, HttpRequest};
use qorvexa::network::{HttpClientPolicy, QxHttpClient};

// Implement HttpTransport using the host's approved HTTP/TLS stack.
let client = QxHttpClient::new(host_transport, HttpClientPolicy {
    max_response_bytes: 1024 * 1024,
})?;
let mut request = HttpRequest::new(HttpMethod::Get, "/v1/profile");
request.headers.push(("Accept".into(), "application/json".into()));
let response = client.send(request).await?;
\`\`\`

The client rejects malformed paths/headers before transport execution and rejects responses above its configured byte limit. The transport adapter remains responsible for DNS, TLS certificate verification, connection pooling, redirect policy, cancellation, and hard request timeouts. No concrete socket implementation or default network permissions are silently enabled by the language.

Validated UI forms can await a host action through \`QxUiRuntime::submit_form_with\`. The runtime moves through \`Rejected\`, \`Submitting\`, \`Succeeded\`, or \`Failed(message)\`; invalid forms never invoke the action. The host action can call the Qorvexa HTTP client and translate its response into the form action result. This is an integration contract, not a built-in production HTTP backend or server-side validation service.

## Project goals

- A readable language with a carefully specified type system.
- A compiler architecture that can target multiple execution environments.
- Strong diagnostics and automated tests from the beginning.
- Safe-by-default APIs, with explicit lower-level capabilities when needed.
- Interoperability with existing platforms and libraries rather than rebuilding every ecosystem from scratch.
- One consistent language core with domain-specific libraries and tooling.

## Full-stack platform vision

Qorvexa is being designed as a full-stack language and ecosystem: world-class frontend websites and web apps; native Android and iOS apps; extensible targets for future operating systems and devices; backend services and cloud systems; and AI, data, and scientific workloads. Frontend quality is a core requirement, including responsive layouts, reusable design systems, accessibility, polished interactions, and performance—not merely the ability to render a page. Native mobile support requires real platform toolchains and APIs, not a WebView-only wrapper. These are roadmap goals, not current support claims. See [Platform Ecosystem](docs/PLATFORM_ECOSYSTEM.md) for the architecture principles, staged plan, and definition of done.

## Advanced application framework

The experimental UI compiler now includes cards, responsive grids, scroll regions, avatars, badges, dividers, links and progress indicators, alongside typed component state, events, forms and accessibility metadata. See the [social feed component](examples/social_feed.qvx), [AI workspace component](examples/ai_workspace.qvx), and [five-route social platform starter](examples/social-platform/README.md).

Provider-neutral contracts have also been added for AI requests/tool calls (`src/ai.rs`) and allowlisted realtime events (`src/realtime.rs`). They define validation and host-adapter boundaries; they do not include a hosted model provider, automatic tool execution, WebSocket/SSE service or production identity system.

See [Advanced Applications](docs/ADVANCED_APPLICATIONS.md) for runnable checks, example architecture, and the exact implemented-versus-planned capability matrix. The rich UI and service contracts remain experimental and should not be treated as a production-ready social/AI platform stack.

## Editor support
GitHub's repository language statistics are maintained separately by Linguist; see [GitHub language detection](docs/GITHUB_LANGUAGE_SUPPORT.md) for the current Qorvexa status and adoption requirements.\n\n
A first-party Visual Studio Code language extension is provided in [`editors/vscode`](editors/vscode/README.md). It registers `.qvx` files as Qorvexa and supplies syntax highlighting, bracket matching and comment toggling. Semantic language-server features are not included yet.

## Frontend and web target (experimental)

Qorvexa now includes a declarative component syntax in `src/ui_dsl.rs`, a platform-neutral widget/state/event model in `src/qx_ui.rs`, and compiler integration in `src/build.rs`. The web build lowers `.qvx` page components into typed manifests, packages a compiler-bundled browser adapter, and records `sourceLanguage: "Qorvexa"` in its build metadata. Application repositories do not need to copy or maintain JavaScript runtime files. The generated browser output contains JavaScript because that is the browser execution target; it is generated target output, not the source language developers author.

The browser target is experimental. The UI DSL currently covers a deliberately small component set and state/event model; it is not yet a complete general-purpose UI language, production-grade browser framework, or full native mobile renderer. Accessibility checks, safe rendering, form validation, layout primitives and design-token foundations are present, but animations, richer component composition, SSR, hydration, WebAssembly execution, full native platform adapters and production browser testing remain future milestones.

## Planned development areas

- **Qorvexa Core:** syntax, types, functions, modules, errors, collections.
- **Compiler:** lexer, parser, semantic analysis, intermediate representation, optimization, backends.
- **Runtime and standard library:** memory/resource management, collections, files, networking, concurrency.
- **Web and mobile:** UI, APIs, platform integration, packaging.
- **AI and science:** numerical computing, tensors, model inference, training integrations, scientific libraries.
- **Visual and games:** 2D/3D graphics, animation, physics, audio, asset tooling.
- **Systems and devices:** native interfaces, embedded targets, robotics, simulation.

These are roadmap areas, not claims of current support.

## Try the prototype

Install the stable Rust toolchain, then run these commands from the repository root:

```sh
cargo test --all-targets
cargo run -- --version
cargo run -- targets
cargo run -- lex examples/hello.qvx
cargo run -- check examples/hello.qvx
cargo run -- ir examples/hello.qvx
cargo run -- vm examples/hello.qvx
cargo run -- run examples/hello.qvx
cargo run -- check examples/structures.qvx
cargo run -- run examples/structures.qvx
cargo run -- vm examples/structures.qvx
```

The prototype supports integer/decimal/string/boolean/null literals, list literals and zero-based list indexing, arithmetic, comparisons, immutable `let` bindings, mutable `mut` bindings, variable assignment (`count = count + 1`), print statements, blocks, if/else, while loops, named functions with parameters and return values, typed variables and function signatures, and the built-ins `len(value)`, `type_of(value)`, and `to_string(value)`. Structures can contain primitive, list, or other declared structure fields. Constructors require every declared field exactly once with a compatible value, and dot access supports nested fields. Both the tree-walking interpreter and experimental IR VM execute structure values. Mutable structure bindings support direct and nested field updates (for example, `student.age = 21` and `student.profile.city = "Abuja"`); field mutation through an immutable `let` binding is rejected. `len` counts Unicode characters in strings and elements in lists, returns an integer, and rejects unsupported argument types. List indexes must be integers within bounds; invalid indexes produce errors. `print` and `len` are reserved built-in names. The `security <file>` command runs a dependency-free heuristic scan for common source/config risks, including hard-coded credential patterns, disabled TLS verification, plain HTTP URLs, broad permissions, dynamic evaluation/shell use, private-key markers, public-interface binding, wildcard CORS policies, disabled authentication, debug-mode settings, and MD5/SHA-1 usage. It reports rule IDs, line numbers, and remediation guidance without printing matched credential values. The `security-json <file>` and `trace-json <logfile>` commands emit machine-readable JSON reports (scanner name, file path, findings with rule/severity/line/message/remediation, and a count summary) for scripts and dashboards; JSON strings are escaped without adding dependencies. `security-json` still exits unsuccessfully when high-severity findings are detected, so automation can use the exit code as well as parse stdout. The `trace <logfile>` command performs offline, read-only log triage for repeated authentication failures and common web-attack probe patterns; it never connects to a host or executes commands, and it avoids echoing raw log lines or detected IP addresses. These scanners are early defensive tools: it can miss issues and produce false positives, and it is not a certified security audit. The language is still incomplete: compound assignment/update syntax, modules, a native compiler backend, and most standard-library features are not implemented. Check the implementation and tests before relying on any feature.

## Repository layout

The CLI rejects source files larger than 4 MiB before loading them. The prototype now includes a built-in defensive source-security scanner and a static type-checking pass for primitive, list, and structure types, a stack-oriented intermediate representation (IR) lowerer, an IR validator that blocks cross-function jumps and rejects malformed structure operands, and a bytecode virtual machine with operand-stack, scope-depth, string-size, and finite-decimal safeguards. The `ir` command validates and displays lowered instructions; `vm` executes those instructions, while `run` uses the tree-walking interpreter as a separate execution path. Regression tests now compare VM output with interpreter output across arithmetic, loops, conditionals, functions, and string assignment, and check that reusing a VM does not leak variables between runs. The VM is experimental and does not generate native machine code. Its current resource limits are defensive safeguards, not a security certification; hostile-input fuzzing and successful CI runs are still required before production use. Run `cargo test --all-targets` to execute the suite; successful execution still needs to be confirmed in CI. The implementation will continue growing in small, testable steps.

## Getting involved

1. Read [SPECIFICATION.md](SPECIFICATION.md) for current language-design direction.
2. Check the issue tracker and roadmap before starting a major feature.
3. Submit focused changes with tests and clear explanations.
4. Do not include credentials, private keys, or other secrets in commits.

## License

A project license has not yet been selected. Until a license is added, do not assume that this repository grants permission to redistribute or reuse its contents.

## Attribution

Qorvexa — by JagX and JRILICENSE.

## Lists

Qorvexa supports list literals, including empty lists, nested expressions, and a trailing comma:

```qvx
let values = [10, 20, 30]
print(values[0]) // 10
print(values[2]) // 30
print([])
```

The `len` built-in returns the number of list elements (and counts Unicode characters in strings). List indexes are zero-based. Indexes must be integers and must be within bounds; negative and out-of-range indexes produce runtime errors instead of silently reading invalid memory. List construction and indexing are supported by both the tree-walking interpreter and the experimental IR virtual machine.



## Structures

Structures can contain primitive fields, lists, or other declared structures. Every field must be supplied exactly once:

```qvx
struct Address {
    city: string,
    country: string
}

struct Student {
    name: string,
    age: integer,
    address: Address
}

let student = Student {
    name: "Ada",
    age: 20,
    address: Address {
        city: "Lagos",
        country: "Nigeria"
    }
}

print(student.name)
print(student.address.city)

// Update fields only through a mutable binding.
mut editable = Student {
    name: "Ada",
    age: 20,
    address: Address { city: "Lagos", country: "Nigeria" }
}
editable.age = 21
editable.address.city = "Abuja"
print(editable.age)
print(editable.address.city)
```

Run `cargo run -- run examples/structures.qvx` to execute the complete example. The `check`, `ir`, `vm`, and `run` commands all perform semantic and type validation before execution or lowering.


## Enums and pattern matching

Qorvexa accepts module-level unit enum declarations and exhaustive statement matches. See [examples/enums_match.qvx](examples/enums_match.qvx) and [docs/ENUMS_AND_MATCH.md](docs/ENUMS_AND_MATCH.md). The current frontend lowers enum namespaces to immutable structure constants containing qualified string tags, and lowers match statements to a temporary plus conditional branches. This is an initial compatible representation, not yet a dedicated nominal enum value in the runtime or bytecode. Independent compilation and runtime validation are still pending.


## Enums and pattern matching

Qorvexa now accepts unit enum declarations and exhaustive statement matches. See [examples/enums_match.qvx](examples/enums_match.qvx). The current frontend lowers enum namespaces to immutable structure constants containing qualified string tags, and lowers match statements to a temporary plus conditional branches. This is an initial compatible representation, not yet a dedicated nominal enum value in the runtime or bytecode.


## Reactive UI foundation (early internal module)

`src/reactive.rs` introduces typed state values and stable state identifiers, a bounded state store, and declarative event handlers for click, input, change, and submit events. The initial closed action set supports typed assignment, boolean toggling, checked integer increments, and bounded string appends; it does not execute arbitrary JavaScript. Reusable component contracts define required/defaulted props and named slots, with validation when an instance is created. This is runtime groundwork only: it is not yet connected to `.qvx` syntax, the semantic HTML tree, a browser event loop, or native Android/iOS widgets. Unit tests are included, but they have not been executed on this revision.


## Declarative component syntax parser (early milestone)

`src/ui_dsl.rs` introduces an isolated parser for the first `.qvx`-style component declaration subset: typed integer/boolean/string state, button labels, click/input/change/submit handler declarations, literal state assignments, integer increments, and text bindings. It validates duplicate state declarations, state references, assignment types, increment types, and trailing malformed source. For example:

```qvx
component Counter {
    state count: integer = 0
    button("Increase") {
        on click { count = count + 1 }
    }
    text(count)
}
```

This parser currently handles one component declaration per input and a deliberately small action grammar. It is not yet integrated with the main `qorvexa check/run` pipeline, reactive state store, semantic HTML renderer, or a browser/native renderer. Its unit tests are committed but have not been executed on this revision.


## Component compilation (early executable slice)

The component DSL now has an initial compiler bridge. Run `qorvexa ui-check examples/counter.qvx` to parse and validate a component, or `qorvexa ui-html examples/counter.qvx` to render its initial state as escaped, accessibility-validated HTML. The compiled component also dispatches its closed set of declared events into the bounded reactive state store and re-renders from updated state in library-level tests. This is not yet browser hydration, a browser event loop, client-side event wiring, CSS compilation, or a native mobile renderer. The general-purpose `check`, `run`, `ir`, and `vm` commands still use the separate core-language grammar.


## Responsive component styling

The component compiler can emit validated light or dark responsive CSS:
- `qorvexa ui-css examples/ui_counter.qvx`
- `qorvexa ui-css-dark examples/ui_counter.qvx`

The initial stylesheet includes mobile-first component layout, design-token variables, accessible keyboard focus styling, text wrapping, and medium/large viewport sizing. These are starter styles for the current HTML component subset; custom style syntax, browser interaction hydration, animation semantics, and native Android/iOS style adapters are not implemented yet.


## Qorvexa-owned frontend architecture

The frontend's source of truth is Qorvexa's platform-neutral UI model in `src/qx_ui.rs`, not HTML, CSS, React Native, Swift, or Kotlin. The current `ui-tree` command lowers the initial component DSL into Qorvexa widgets, layout modes, typed values, state bindings, and event bindings. Platform backends are intended to consume this model directly and implement their own layout, rendering, input, accessibility, animation, and lifecycle behavior. The rendering boundary now exposes `QxRenderPrimitive`, `QxRenderCommand`, and `QxRenderFrame`; `build_render_frame` combines a resolved UI tree with logical layout geometry and validates path/rectangle consistency. `QxRenderBackend` defines the host adapter contract, and `render_frame` submits a completed frame while normalizing backend errors. These are renderer-independent semantic drawing commands, not yet a concrete Android, iOS, desktop, or browser renderer. `QxUiSession` now joins the runtime, logical viewport, layout configuration, event dispatch, and backend presentation into one host-driven application loop: a desktop/mobile host can call `present` for the first frame, `resize` when its window changes, and `dispatch_and_present` for native input events. Invalid resize attempts preserve the previous valid viewport. This is the integration point for native window adapters, not itself a window system or device backend. Pointer-driven hosts can also call `dispatch_pointer_release(x, y, backend)`: Qorvexa hit-tests the current logical layout, activates buttons, toggles bound checkboxes, and focuses text inputs with a caret placed at the nearest fixed-width character position. `dispatch_pointer_drag(x, y, backend)` extends a UTF-8-safe text selection while the primary pointer button is held. Dragging is currently horizontal and uses the raster renderer's six-pixel character-cell approximation; native font metrics, multiline selection, autoscroll, and platform pointer capture remain future host-integration work. Multiline text state can contain explicit newline characters. `move_cursor_up` and `move_cursor_down` navigate explicit lines while preserving the preferred character column across short lines; `move_cursor_line_home` and `move_cursor_line_end` navigate within a line. `move_cursor_word_left` and `move_cursor_word_right` move across whitespace-delimited words, and all cursor offsets remain UTF-8 byte boundaries. These operations do not yet model visual soft-wrapped lines or a scroll viewport. Keyboard hosts can now use `focus_next(false)` / `focus_next(true)` for Tab and Shift+Tab traversal, `dispatch_focused_text(text, backend)` for committed text input, and `backspace_focused_text(backend)` for Unicode-safe backspace. Text editing now also exposes `move_cursor_left(extend_selection)`, `move_cursor_right(extend_selection)`, `select_all_focused_text()`, and `text_selection()`. Home/End navigation, forward Delete, and session clipboard operations (`copy_focused_text`, `cut_focused_text`, `paste_focused_text`, `clipboard_contents`) are available. The session clipboard is an in-memory bridge: native hosts must synchronize it with the operating-system clipboard themselves. Undo/redo are provided by `undo_focused_text` and `redo_focused_text`, with history scoped to the focused text field. This is a basic editing model; keyboard shortcut interpretation, OS clipboard permissions, rich text, and IME behavior remain host responsibilities. Render frames now carry optional `focused_path`, `cursor_byte`, and UTF-8 `selection` metadata. The CPU raster renderer uses this to draw a focus border, selected-text highlight, and cursor for focused single-line text inputs. This is a simple fixed-cell visual approximation; font shaping, cursor blinking, multi-line caret geometry, scrolling, and native accessibility focus rings are not yet implemented. Insertions replace an active selection; Backspace deletes the selection or the preceding Unicode scalar value. Selection offsets are UTF-8 byte ranges suitable for Rust string slicing, not visual glyph positions. Focus follows the document's accessibility focusable order. This provides host-independent focus and text-editing behavior; native key-event capture, font-accurate cursor positioning, IME composition, and platform-specific focus indication still belong to platform adapters. `src/qx_raster.rs` now supplies `QxRasterRenderer`, a dependency-free CPU backend that creates bounded RGBA framebuffers, paints surfaces and controls, and draws text with a compact built-in 5x7 bitmap font. The default theme is configurable. Hosts can register in-memory RGBA assets or decode PPM P3/P6 assets for image widgets; unavailable assets retain a labelled placeholder. Unicode shaping, high-DPI scaling, GPU acceleration, and native window/device presentation are not implemented yet.

`ui-html` and `ui-css` are retained as experimental compatibility/export paths only. They are not required by the Qorvexa language model and are not evidence of a completed browser or native runtime. Android and iOS still require real native renderers, SDK integration, packaging, and device-level conformance tests.

### Connected Qorvexa UI runtime

The platform-neutral UI path now carries typed state declarations into the Qorvexa UI document and executes declared events through `QxUiRuntime`. The runtime applies typed state assignments and checked integer increments, then resolves state bindings into an updated Qorvexa widget tree. A host renderer receives the same resolved document regardless of whether it is a browser, Android, iOS, or desktop adapter.

Try the complete parser → UI IR → state runtime → event dispatch → resolved-tree path:

```sh
cargo run -- ui-tree examples/counter.qvx
cargo run -- ui-event examples/counter.qvx 0 click
```

The element index is zero-based and refers to a direct child of the component root. Supported events are `click`, `input`, `change`, and `submit`. This is now a connected, executable platform-neutral UI runtime slice; native platform drawing/input adapters and the broader general-language module/import integration are still separate milestones. The UI IR now distinguishes button, text, text-input, checkbox, image, group, and application accessibility roles; these roles are preserved in the typed JSON manifest so native adapters do not have to infer control semantics from visual widget names. The first platform-neutral logical layout engine is also available through `qx_ui::layout_document`: it validates finite, non-negative viewport dimensions and assigns deterministic device-independent rectangles to every widget path. Rows divide width evenly, columns and flow containers divide height evenly, and overlays share their parent's bounds. The initial engine intentionally uses a fixed 8-unit gap and does not yet perform text measurement, intrinsic sizing, wrapping, flex weights, or device-pixel conversion. Call `layout_document_with_config` to supply a shared layout policy with uniform padding, configurable gap, main-axis distribution (`Start`, `Center`, `End`, `SpaceBetween`), cross-axis alignment (`Stretch`, `Start`, `Center`, `End`), an optional fixed cross-axis size, and an optional fixed main-axis child size. Path-scoped `flex_weights` distribute the available main-axis space proportionally among a container's children. `layout_document_responsive` selects the matching breakpoint with the greatest `min_width`, allowing layout policies to change with logical viewport width. Invalid negative or non-finite dimensions, spacing, and flex weights are rejected. Intrinsic child sizes can be supplied through `QxLayoutConfig::intrinsic_sizes`, keyed by widget paths; fixed intrinsic dimensions are preserved while unspecified children share remaining main-axis space. `measure_text` provides a deterministic fallback measurement using explicit glyph advance, line height, newline handling, and optional width wrapping. It is an estimate rather than full font shaping: native renderers should provide actual font-engine measurements through the intrinsic-size map. Per-widget style declarations, advanced font shaping, device-pixel conversion, and native renderers remain future work.


## Qorvexa Framework (first-party full-stack framework)

Qorvexa is being built as both a programming language and a first-party application framework. The framework is designed around Qorvexa-owned contracts and APIs rather than requiring developers to adopt another framework's component model.

The initial framework core lives in `src/framework.rs` and defines:

- Frontend domains: `qx.ui`, `qx.navigation`, and `qx.state`.
- Backend domains: `qx.server` and `qx.api`.
- Data and infrastructure: `qx.data`, `qx.net`, `qx.identity`, `qx.realtime`, and `qx.cloud`.
- AI and quality: `qx.ai` and `qx.test`.
- Application and route contracts with validation for identifiers, module names, route paths, duplicate routes, and empty handlers.

Inspect the current first-party module catalog with:

```sh
qorvexa framework
qorvexa ui-library
```

The runtime now includes an initial `ServiceRegistry` API for application-lifetime dependencies. Host/runtime code can register a named service with an explicit Qorvexa type tag, retrieve it only when the expected type matches, and detect missing or duplicate registrations. A duplicate registration never replaces the original value. This is currently a Rust runtime API; application-file declarations do not themselves construct services. Host lifecycle callbacks can construct and release registered service values through `ApplicationRuntime`. These are early framework contracts and module boundaries, not a claim that all listed services, native renderers, or deployment backends are already operational. The next stages are to connect these contracts to Qorvexa source syntax, implement the runtime services, and build verified browser, Android, iOS, desktop, and server targets. Existing platform SDKs may be used as host integration layers, but they do not define Qorvexa's language or framework APIs.

## Framework application declarations (experimental)

The framework can now parse a small first-party application declaration format:

```qvx
application JagXService {
    use qx.server
    use qx.api
    use qx.data
    middleware request_audit
    middleware access_policy
    route GET "/users" => list_users
    route POST "/users" => create_user
}
```

Validate and inspect an application declaration with:

```sh
qorvexa app-check examples/framework_app.qvx
```

Bind every declared route to a real top-level Qorvexa function in a separate source module:

```sh
qorvexa app-check examples/framework_app.qvx examples/framework_handlers.qvx
```

The two-file check parses the handler module with the core Qorvexa lexer/parser, rejects malformed modules and duplicate function declarations, and reports any route or middleware function that is missing. Middleware declarations execute in their listed order before the route handler.

The framework also now defines transport-neutral `HttpRequest` and `HttpResponse` contracts. Requests validate paths and headers, response construction validates status codes and headers, and the application router resolves exact method/path pairs while distinguishing a missing path from a disallowed method. Inspect a route with:

```sh
qorvexa app-route examples/framework_app.qvx GET /users
```

The in-process execution bridge loads a handler module without running arbitrary top-level statements, resolves the requested route, invokes its Qorvexa function, and converts its return value into a validated response. Each function receives one \\`request\\` argument with \\`method\\`, \\`path\\`, \\`headers\\`, \\`body\\`, and a nested \\`context\\` value. \\`request.context.application\\` identifies the application, while \\`request.context.request_id\\` is a process-local request identifier shared by middleware and the route handler for that request. The identifier is suitable for in-process correlation only; distributed tracing and host-supplied IDs are not implemented yet. Middleware returns \`null\` to continue; returning a string or \`QxResponse\` short-circuits the chain. The route handler may return a string (HTTP 200 text/plain) or a \`QxResponse\` structure containing integer \`status\`, string \`body\`, and optional \`headers\` list of \`QxHeader { name, value }\` values. See [examples/framework_handlers.qvx](examples/framework_handlers.qvx) for the source contract. Execute a single in-process request (optional body is the final argument) with:

\`\`\`sh
qorvexa app-exec examples/framework_app.qvx examples/framework_handlers.qvx GET /users
qorvexa app-exec examples/framework_app.qvx examples/framework_handlers.qvx POST /users '{"name":"Ada"}'
\`\`\`

This bridge does not open a socket, parse raw HTTP bytes, or run a production HTTP server. Middleware is currently in-process function chaining, not yet a configurable socket-server pipeline.

### Experimental HTTP host adapter

The `qorvexa serve <app.qvx> <handlers.qvx> [address]` command starts the current minimal HTTP/1.x TCP host adapter. It validates application handlers before binding, defaults to loopback (`127.0.0.1:3000`), limits concurrent connections with a semaphore, and closes each connection after one request. The adapter currently accepts UTF-8 request bodies up to 1 MiB and headers up to 16 KiB / 100 fields. The synchronous library API exposes `serve_with_shutdown` for an atomic shutdown flag; the async API exposes `serve_async_with_shutdown` for a caller-supplied shutdown future. Both stop accepting new connections and drain accepted work before returning. The CLI handles Ctrl-C on supported platforms and both SIGINT and SIGTERM on Unix. The async host enforces its connection limit at admission: excess accepted sockets receive a bounded-time HTTP 503 response with `Retry-After: 1`, without spawning unbounded rejection tasks. Regression tests exercise eight concurrent requests, in-flight draining during shutdown, overload rejection at a one-connection test limit, slow-header timeout (408), incomplete-body rejection (400), oversized-body rejection (413), and oversized-header rejection (431). Before either sync or async serialization, the host also validates response status codes and header names/values, rejects CR/LF and control-character injection, reserves framing/security headers (`Content-Length`, `Connection`, `Transfer-Encoding`, and `X-Content-Type-Options`), and rejects duplicate `Content-Type` fields. Writer-level regression tests confirm both sync and async serializers emit zero bytes for an invalid response, while repeated `Set-Cookie` fields and horizontal tabs in header values remain supported. Invalid response headers are rejected before any response bytes are serialized. It requires exactly one non-empty Host header for HTTP/1.1, rejects duplicate Content-Length and all Transfer-Encoding until a chunked parser exists, and rejects Expect: 100-continue with 417 rather than leaving clients waiting. Read and write operations have a five-second socket timeout.

This is an experimental development host, not a production-ready internet-facing server: it does not provide TLS termination, keep-alive, chunked transfer decoding, reverse-proxy trust policy, request streaming, or full HTTP conformance. Put it behind a separately configured TLS/reverse-proxy layer for controlled testing; do not expose it directly to the public internet.


## Application service declarations

Application files can declare named, typed dependencies:

```qvx
application JagXService {
    use qx.server
    service cache: CacheClient depends database
    service database: DatabasePool
    route GET "/health" => health_check
}
```

The parser validates service identifiers, rejects duplicate names, and accepts comma-separated dependencies with `depends`. Dependencies must name declared services; self-dependencies, repeated dependencies, and dependency cycles are rejected. The runtime calculates a stable dependency-first startup order, even when a dependent service appears earlier in the file. Independent services retain declaration order. The example declarations are contracts, not live database/cache connections.


### Accessing registered services from handlers

Host integrations can pass a populated `ServiceRegistry` to `execute_application_request_with_services`. The framework validates every declared service before invoking middleware or a route, then exposes the registered values under the request context:

```qvx
fn health_check(request) {
    return request.context.services.database
}
```

The handler can access a service using `request.context.services.<name>`. The service's declared type tag is checked against the host registration before execution. Values are passed as Qorvexa runtime values; the framework does not create network connections or infer constructors from type names.


### Application startup and graceful shutdown

The host runtime can manage declared service lifetimes through a synchronous lifecycle adapter:

```rust
let mut runtime = ApplicationRuntime::start(&app, &mut host_services)?;

// Serve requests using runtime.services() and
// execute_application_request_with_services(...).

runtime.shutdown(&mut host_services)?;
```

Implement `ServiceLifecycle` in the host. Its `start` callback receives each `ServiceDefinition` in dependency order and returns the corresponding Qorvexa `Value`; its `stop` callback receives that service and value during cleanup. Startup stops at the first failure and rolls back already-started services in reverse order. Explicit shutdown also proceeds in reverse order, attempts every cleanup even if one stop fails, and reports collected errors. The runtime exposes the populated `ServiceRegistry` for request injection.

This is a synchronous, in-process lifecycle contract. The host remains responsible for real resource construction, configuration, network clients, and calling `shutdown` during its own termination path. There is no async lifecycle executor, automatic process signal handling, or implicit cleanup on `Drop` yet.

The original `execute_application_request` remains available for applications with no declared services. If an application declares services, use the `_with_services` entry point and register them first. The CLI's simple `app-exec` command does not yet offer host-service configuration, so the main [framework app example](examples/framework_app.qvx) remains service-free and runnable through that command. See [framework_services.qvx](examples/framework_services.qvx) for the declaration-only example.


## Typed application configuration (framework runtime core)

Qorvexa's first-party configuration core is implemented in \`src/config.rs\`. Hosts define a \`ConfigSchema\` with typed keys (\`String\`, \`Integer\`, \`Decimal\`, \`Boolean\`, or \`Secret\`), mark required values, and optionally supply defaults. They then provide shared values plus a selected \`Development\`, \`Testing\`, or \`Production\` profile override to \`ConfigSchema::resolve\`.

Profile values take precedence over shared values; shared values take precedence over schema defaults. Unknown keys, missing required keys, duplicate schema definitions, invalid key names, type mismatches, and non-finite decimals are rejected. Secret values have redacted \`Debug\` output and are retrieved only through the explicit \`get_secret\` accessor.

The host supplies configuration explicitly through \`ConfigInput\`; Qorvexa does not silently read process environment variables, local files, or cloud secret stores. This keeps tests deterministic and lets deployment adapters decide how secrets are loaded. The resolved configuration is currently a Rust framework API and is not yet parsed from \`.qvx\` application declarations or automatically injected into service constructors.


### Injecting resolved configuration during service startup

After resolving a ConfigSchema for a deployment profile, hosts can call `ApplicationRuntime::start_with_config(&app, &mut lifecycle, &resolved)`. Implement `ConfiguredServiceLifecycle` and read typed values from the immutable `ResolvedConfig` passed to each `start_with_config` callback. The same validated snapshot is shared across dependency-ordered service startup; service shutdown and startup rollback retain the existing reverse-order guarantees.

Secrets are intentionally accessible to trusted host constructors through `get_secret`, but remain redacted in debug output. This API does not log configuration values or automatically expose them to request handlers. The original `ServiceLifecycle` and `ApplicationRuntime::start` APIs remain supported for applications that do not need configuration injection.


### Configuration in application files

Declare settings inside an application block with `config key: type = default`. Supported types are `string`, `integer`, `decimal`, `boolean`, and `secret required`. Append `required` to any non-secret type when a value must be supplied. Secret declarations cannot have source-code defaults:

```qvx
application JagXService {
    use qx.server
    config server.port: integer = 8080
    config server.debug: boolean = false
    config app.name: string = "JagX"
    config database.url: secret required
}
```

The application parser rejects duplicate keys, unsupported types, malformed literals, and secret defaults. `describe_application` lists names, types, required/optional status, and non-secret defaults; it never prints runtime secret values. Hosts populate `ConfigInput` and call `app.resolve_config(profile, shared, profile_overrides)`, or use `ApplicationRuntime::start_for_profile` to resolve the schema and construct services in one operation. The profile override wins over shared input, which wins over a declared default. Configuration-aware services receive the same immutable resolved snapshot during startup and can be released with `runtime.shutdown_configured(&mut lifecycle)`; secret values are available only through the explicit `get_secret` accessor. Configuration is not automatically exposed to request handlers.


### Deployment profiles in application files

An application may provide safe, non-secret defaults for each deployment profile using one setting per line:

```qvx
application JagXService {
    config server.port: integer = 8080
    config server.debug: boolean = false
    config database.url: secret required

    profile development server.port = 3000
    profile development server.debug = true
    profile testing server.port = 18080
    profile production server.port = 443
    profile production server.debug = false
}
```

The supported profile names are `development`, `testing`, and `production`. A profile setting must follow its `config` declaration, match its declared type, and may not contain secret material. Resolution precedence is: explicit host profile values, explicit shared host values, application-declared defaults for the selected profile, then the schema's base default. Missing required settings still fail resolution. Use `app.resolve_config(ConfigProfile::Production, &shared, &production_values)` or `ApplicationRuntime::start_for_profile` to select a profile. Profile declarations are defaults, not a deployment system: Qorvexa does not yet load environment variables, secret managers, files, or cloud deployment metadata automatically.

### Application readiness and service health probes

A running `ApplicationRuntime` can produce a health report without exposing host resources to Qorvexa source code:

```rust
let report = runtime.health_report(&mut host_health_checks);
if !report.is_healthy() {
    // The host decides whether to remove the instance from service.
}
```

Implement `RuntimeHealthCheck` to inspect each service value. Checks run in dependency-first startup order; one failure does not prevent later checks from running. The report contains an overall `Healthy` or `Unhealthy` status and a named result for each started service, including failure details. An application with no started services reports healthy with an empty check list.

This is an in-process readiness API, not a network health endpoint or an automatic orchestrator integration. The host remains responsible for scheduling probes, publishing a health endpoint, restarting unhealthy processes, and coordinating shutdown. The runtime does not create background probe threads or install operating-system signal handlers.
### Application runtime state and repeat-safe shutdown

`ApplicationRuntime::state()` exposes the runtime lifecycle as `Created`, `Starting`, `Running`, `Stopping`, `Stopped`, or `Failed`. A successfully returned runtime is in `Running`. Calling `shutdown` moves it through `Stopping` and then to `Stopped`, or to `Failed` if one or more service cleanup callbacks fail.

Shutdown now borrows the runtime mutably instead of consuming it. This lets the host inspect the terminal state and safely call shutdown again: a `Stopped` runtime returns success without repeating cleanup, while a `Failed` runtime returns the recorded cleanup errors and does not stop resources twice. `shutdown_configured` follows the same state rules while retaining the configuration snapshot for service cleanup.

Startup still validates the application before constructing services. Services start in dependency order; a failure triggers reverse-order rollback. The state machine is synchronous and process-local. It does not install OS signal handlers, coordinate multiple processes, or provide async cancellation.
### Environment preflight before service startup

Call `app.validate_environment(profile, shared, profile_overrides)` to perform a side-effect-free startup preflight. It validates the application declaration and dependency graph, resolves all required and optional configuration values using the selected profile's precedence rules, and returns an `EnvironmentValidationReport` containing the application name, selected profile, dependency-first service startup order, and resolved typed configuration.

`ApplicationRuntime::start_for_profile` uses this same preflight before invoking any service lifecycle callback. A missing required setting or invalid application therefore fails before the host starts opening database pools, sockets, model sessions, or other resources. The report's debug representation redacts secret values; trusted host code can access a secret only through `report.config.get_secret(...)`.

Preflight is synchronous and in-process. It does not test whether external services are reachable, construct resources, read environment variables or secret stores, or verify that a deployment platform can run the application. Those checks remain responsibilities of host adapters and deployment tooling.


### Host service capability preflight

Hosts can implement \`ServiceCapabilityCatalog\` to report which declared service types they know how to construct. Use \`app.validate_environment_with_capabilities(...)\` to validate application structure, resolve configuration, calculate dependency order, and reject unavailable service types before any lifecycle callback runs. \`ApplicationRuntime::start_for_profile_with_capabilities\` applies this check before constructing services.

The catalog is a read-only capability inventory. Its \`supports\` method must not create connections or other resources. A positive result means the host has an implementation path for that service type; it does not prove that a remote database, API, or model endpoint is reachable. Hosts still own connection construction and runtime health checks.


### Interpreter execution budgets

The interpreter exposes `ExecutionLimits` so a trusted host can set per-instance limits for statement/loop steps, function-call depth, and emitted output bytes:

```rust
let limits = ExecutionLimits {
    max_steps: 20_000,
    max_call_depth: 32,
    max_output_bytes: 64 * 1024,
};
let mut interpreter = Interpreter::with_limits(limits);
let output = interpreter.run(&statements)?;
```

`Interpreter::new()` uses conservative defaults of one million statement/loop steps, 128 nested function calls, and 1 MiB of output. A new `run` clears prior output and resets its statement-step counter. Hosts should create a fresh interpreter for each untrusted playground request and set smaller limits appropriate to the product.

These budgets are defence-in-depth, not a complete sandbox: the current interpreter has no wall-clock timeout, process isolation, memory quota, filesystem/network permission model, or cancellation mechanism. The Academy's browser preview is still a small illustrative subset and is not connected to this Rust interpreter yet. A public execution endpoint must not be exposed until it runs in a separately constrained worker with request limits, hard timeouts, memory limits, and no ambient host capabilities.


### Real Qorvexa playground execution pipeline

The Rust runtime now exposes a reusable, capability-free playground pipeline and a machine-readable local command:

```bash
qorvexa playground-run examples/hello.qvx
```

The command runs source through the actual lexer, parser, semantic checker, type checker, and interpreter, then emits one JSON result with `success`, `phase`, `output`, `error`, and `steps_used`. Failed runs identify the stage (`input`, `lex`, `parse`, `check`, `type`, or `runtime`) and include a diagnostic. The playground pipeline rejects source larger than 256 KiB before parsing.

The local playground command applies tighter defaults than the general interpreter: 50,000 statement/loop steps, 32 nested function calls, and 64 KiB of emitted output. Hosts can call `playground::run_source` with explicit `ExecutionLimits` and receive the same structured result.

This is an execution core and local CLI interface, not yet a public hosted execution API. The Vercel Academy site is a static frontend and cannot directly invoke this Rust module. Do not connect arbitrary browser source to a public endpoint until the runtime is hosted in a separate constrained worker with hard wall-clock and memory limits, per-request process isolation, rate limiting, and no filesystem, network, or process capabilities. The existing browser preview remains labelled as a limited component preview until that secure bridge is deployed.


### Bounded stdin worker mode

The runtime can now be invoked as a one-program stdin worker:

```bash
printf 'print("Hello from Qorvexa")' | qorvexa playground-stdin
```

The process reads at most 256 KiB plus one sentinel byte, rejects oversized and invalid UTF-8 input with a structured JSON result, and emits exactly one JSON result on stdout for validly framed requests. The worker uses 50,000 statement/loop steps, 32 nested function calls, and 64 KiB of output. A non-successful program exits non-zero; diagnostics remain in the JSON stdout result while the CLI also writes a short process error to stderr.

A future HTTP gateway can pass a single request body to a fresh worker process over stdin, read its JSON stdout, enforce a hard wall-clock timeout, cap stderr, terminate the process on timeout, and discard the process after the response. Never run multiple users' programs in a shared long-lived interpreter. The stdin worker itself is not an HTTP server and does not create OS-level sandboxing, memory limits, filesystem restrictions, network restrictions, or rate limiting. Those must be enforced by the host/container boundary before exposing it publicly.

The Vercel HTTP gateway now uses a shared Upstash Redis sliding-window limiter (20 executions per minute per hashed client IP) and fails closed if Redis is unavailable. The Upstash free database is provisioned and its REST credentials are stored as encrypted/sensitive Vercel project environment variables. The worker still runs in a fresh, network-denied Vercel Sandbox.

**Public execution remains disabled.** The gateway also requires `QORVEXA_FIREWALL_READY=true`, `QORVEXA_SANDBOX_IMAGE`, and a narrowly scoped read-only `GITHUB_TOKEN`; `QORVEXA_PLAYGROUND_ENABLED` must remain unset/false until all of those are verified. The Vercel Firewall connection currently denies configuration access, and the custom VCR runner image has not yet been built. Do not set the readiness flags to bypass these gates. See [Hosted Playground Setup](docs/PLAYGROUND_DEPLOYMENT.md) for the exact remaining steps.


## Typed application data models

`src/data_model.rs` adds storage-neutral model definitions on top of Qorvexa's native runtime values and JSON type contracts. A model declares named fields, primitive/object/array types, required or optional status, default values, string length bounds, numeric bounds, and whether unknown fields are accepted. Definitions reject duplicate fields, invalid ranges, and defaults with incompatible types.

`QxModelDefinition::materialize` validates an incoming object, applies defaults, and returns a named native `Struct` value. `QxModelRegistry` registers models, rejects duplicate names, and resolves materialization by model name. The HTTP client also exposes `decode_model_json` to decode a successful response directly into a declared model.

This is a model/validation layer, not yet a database engine or migration system. SQL schema generation, relations, indexes, transactions, persistence adapters, nested model validation, and a source-language model declaration syntax remain future work.


The sync and async hosts share one HTTP reason-phrase table, map synchronous read timeouts to 408, validate handler headers before serialization (falling back to a generic 500), and reject bodies for 204, 205, and 304 responses. UTF-8 response lengths are measured in bytes.
\n\nThe HTTP parser also rejects ambiguous request-line whitespace, URI fragments, invalid method tokens, and whitespace before header colons to reduce request-smuggling and parser-differential risks. It rejects control characters other than horizontal tab, DEL, and non-ASCII bytes in request header values; horizontal tab remains permitted.\n

### CPU renderer image assets

The CPU renderer can now decode bounded Netpbm P3 (ASCII) and P6 (binary) RGB images without a third-party image crate. Hosts register an image under the exact source string referenced by an Image widget using `QxRasterRenderer::register_image_ppm` or `register_image`; the renderer scales the decoded RGBA pixels into the widget bounds. PPM dimensions are limited to 4096 by 4096, sample values are validated, and malformed/truncated buffers or unexpected trailing P3 sample data are rejected. Unknown image sources still render the accessible labelled placeholder. PNG, JPEG, animated formats, filesystem/network asset loading, color profiles, and GPU/native presentation are not implemented by this decoder.


### End-to-end CPU UI image export

The CLI can now compile a Qorvexa component source, resolve its initial state, calculate logical layout, build the semantic render frame, rasterize it, and write a binary PPM image:

```bash
qorvexa ui-render-ppm examples/my_component.qvx output.ppm 800 600
```

The command validates dimensions (1–4096 pixels per axis), uses the same Qorvexa UI runtime/layout/render pipeline as the library API, and reports the output path only after the file is written. PPM export preserves RGB pixels and discards alpha because P6 has no alpha channel. Image widgets can use registered in-memory PPM assets through the renderer API; this CLI command does not yet load external image files or resolve filesystem/network asset paths automatically.

### Native text layout primitives

`src/qx_text.rs` provides the shared visual text-layout model for Qorvexa controls. `QxTextLayout` splits text into explicit-newline and width-wrapped visual lines, stores UTF-8 byte boundaries for each caret column, maps caret offsets to visual coordinates, maps pointer coordinates back to safe byte offsets, reports visible line ranges, and calculates a scroll origin that keeps a caret visible.

`QxUiSession` now uses this model for focused text inputs: pointer placement and drag selection use both x and y coordinates across soft-wrapped lines; Up/Down move between visual lines while preserving the preferred column; and `present` calculates `QxRenderFrame::text_scroll_lines` so host renderers can keep the caret in view. The frame metadata is now available to native renderers. The CPU raster renderer consumes this scroll field for focused inputs, clips glyphs, selection backgrounds and the caret to the input content viewport, and keeps all three aligned while scrolling. `QxUiSession::scroll_focused_text_lines` provides a host-neutral wheel/trackpad entry point, clamps the scroll range to available content, preserves deliberate manual scrolling across presentation, and returns to caret-following when keyboard navigation or editing resumes. The raster backend still uses a fixed-cell bitmap font and does not provide font shaping, grapheme-aware editing, IME composition, or native scroll physics. The normalized `QxKeyEvent`/`QxKey` dispatcher connects Tab and Shift+Tab focus traversal, Enter activation/newline insertion, Escape focus clearing, text navigation and selection, Backspace/Delete, and Control-based select/copy/cut/paste/undo/redo shortcuts. Native adapters translate platform key codes and command-key conventions, provide IME composition, and synchronize the session clipboard with the operating-system clipboard.

`QxRenderFrame::accessibility_nodes` exposes a semantic accessibility tree alongside drawing commands. Each node carries its widget path, semantic role, accessible label, current value (including checkbox state), focusability, enabled state, and current focus. Native hosts can translate this stable representation into Android accessibility nodes, iOS accessibility elements, or desktop accessibility APIs; the focused node follows Qorvexa keyboard focus and text-input focus. This is the platform-neutral semantic contract. The Android JNI adapter now exports and publishes virtual-node snapshots, and its action port sends TalkBack actions back into QxUiSession. the Android action sink now refreshes the semantic snapshot after every successfully handled accessibility action, while host-driven layout/state changes still require an explicit refresh call. Focus/value event announcements, native library packaging, and verification with TalkBack on emulator/real devices remain outstanding; iOS VoiceOver and desktop screen-reader adapters are not implemented. The current component DSL supplies labels and image alt text. Rich descriptions, hints, live-region modes, and required/invalid flags are available through the framework accessibility metadata API, but are not yet declared in component DSL syntax.\n\n`QxUiSession::dispatch_accessibility_action` accepts native assistive-technology actions to focus controls, activate buttons, toggle or set checkbox values, and set text-input values. `take_accessibility_events` drains semantic focus, activation, and value-change events for a host bridge to announce through TalkBack, VoiceOver, or desktop accessibility APIs. The core queues semantic events; it does not itself call operating-system screen-reader APIs. Hosts can implement `QxAccessibilityBridge` and call `flush_accessibility_events` to forward queued events into their native accessibility APIs. If a bridge reports an error, the failed event and remaining events stay queued for retry. The bridge is an integration contract; Qorvexa does not claim to ship Android, iOS, or desktop OS adapters yet. The same event stream is now populated by ordinary framework interactions: pointer activation and checkbox changes, keyboard activation and text edits, Tab/Shift+Tab focus traversal, and explicit focus clearing. Event payloads include the widget path, accessible label, and current value where available; hosts can drain the queue after each interaction and translate events into platform announcements. Repeated focus on the already-focused control does not emit duplicate focus events.\n\nThe accessibility metadata contract also carries optional descriptions and hints, required/invalid state, and a `QxLiveRegion` mode (`Off`, `Polite`, or `Assertive`). Framework and host integrations can populate these fields before frame construction; semantic lowering preserves them for native adapters. These fields do not automatically perform validation or announce live-region changes—the application/runtime must set the state, and platform adapters must map the metadata to operating-system accessibility APIs.\n\nThe initial text metrics are fixed-cell and deterministic (six logical units per glyph, nine per line, with available input width). Real font shaping, grapheme-cluster editing, bidirectional text, IME composition, and pixel-perfect native metrics remain future work.

### Native accessibility FFI boundary

src/qx_native_ffi.rs defines a versioned C-compatible event structure and callback adapter for native hosts; include/qorvexa_accessibility_v1.h provides the matching C header. ABI version 1 assigns stable numeric event kinds for focus, focus clearing, activation, and value changes. Paths are arrays of 64-bit child indexes; labels and values are UTF-8 pointer/length pairs, so embedded NUL bytes are preserved and absent values are represented by null pointers with zero lengths.

QxNativeAccessibilityBridge implements the core QxAccessibilityBridge contract and forwards each queued event synchronously to a host callback. All payload pointers are borrowed only for the duration of that callback; native code must copy any data it retains, return zero on success, and never unwind across the C ABI boundary. The constructor is unsafe because the host must keep its callback context alive and valid. A nonzero callback status is returned to the UI session, whose existing queue preserves the failed event and later events for retry.

The Android JNI module now exposes native session lifecycle entry points in src/android_jni.rs. QorvexaJniNativeActionPort.nativeCreateSession parses component source, constructs a live QxUiSession, and returns an opaque handle; nativeDispatch routes focus, clear-focus, activate, set-text, and set-checked actions into that session; nativeDestroySession releases it. The Rust library target is configured as both rlib and cdylib, and the Android JNI method symbols are implemented with the JNI crate. The current action bridge uses QxRasterRenderer as the session's frame backend. nativeAccessibilitySnapshot now builds a fresh QxRenderFrame and exports a bounded versioned JSON snapshot to Kotlin, including deterministic positive virtual IDs, parent/child relationships, semantic roles, values, state flags, and logical bounds. QorvexaJniNativeActionPort.publishAccessibilitySnapshot(provider) publishes that snapshot to the Android AccessibilityNodeProvider; QorvexaJniNativeActionPort.attachAccessibility(sink, provider) installs an automatic refresh callback and publishes the initial tree; host-driven layout/state changes can call publishAccessibilitySnapshot(provider) explicitly. A reproducible cargo-ndk build script and on-demand Gradle task now build libqorvexa.so for arm64-v8a, armeabi-v7a, x86_64, and x86 into the Android jniLibs folders. The binaries have not yet been built or packaged in this repository; emulator/real-device TalkBack verification remains outstanding.

The versioned native ABI now supports both event egress and action ingress. QxNativeAccessibilityActionV1 defines stable action IDs for focus, clear-focus, activate, set-text, and set-checked. decode_native_accessibility_action_v1 validates ABI version, structure size, bounded path length, null-pointer/length consistency, UTF-8 text, and Boolean values before producing a Qorvexa action for QxUiSession::dispatch_accessibility_action. The Android module provides QorvexaNativeAccessibilityActionSink and a typed QorvexaNativeActionPort that a JNI implementation can connect to this contract. The decoder's regression tests cover all action kinds and malformed payloads.

The Android AccessibilityNodeProvider, JNI session/action bridge, and semantic snapshot publisher are now implemented as source modules, but the consuming app still needs to wire the host view, build/package the native libraries, marshal calls on its chosen UI/runtime thread, and pass emulator/real-device TalkBack tests. iOS UIAccessibility and desktop screen-reader adapters remain future platform work.


Android JNI sessions now expose a bounded viewport-resize operation. The host
can call it after Android view measurement or rotation; Qorvexa recomputes its
logical layout and refreshes accessibility-node bounds. This is a source-level
integration step: native library compilation and emulator/physical-device
rotation tests are still pending.


## Qorvexa-authored web applications\n\nWeb applications are authored in `.qvx` source and lowered by the Qorvexa compiler into typed UI manifests. The default browser adapter is bundled with the compiler, so application repositories do not need to copy or maintain the JavaScript runtime. A web build may contain generated JavaScript in its output because browsers execute JavaScript; generated target assets are not the source language. The build metadata identifies `sourceLanguage` as `Qorvexa`. The browser backend remains experimental; see [Project Manifest](docs/PROJECT_MANIFEST.md) for the exact workflow and maturity limits.\n\n## Shared application project manifest

Qorvexa now has a versioned JSON project manifest so one project can declare its shared application source, optional backend handlers, an optional browser-runtime override and intended targets.

Example:

```json
{
  "schemaVersion": 1,
  "name": "Acme",
  "version": "1.0.0",
  "appSource": "src/app.qvx",
  "handlersSource": "src/handlers.qvx",
  "targets": ["web", "server", "android", "ios", "desktop"]
}
```

Validate it with:

```bash
qorvexa project-check qorvexa.project.json
qorvexa project-build-web qorvexa.project.json dist
qorvexa project-serve qorvexa.project.json
qorvexa dev qorvexa.project.json
```

The validator checks manifest fields, target names, application declarations, optional handler bindings and project-contained paths (including symlink escape checks). The compiler bundles the default browser runtime; set `runtimeDir` only to override it. It produces a target plan; it does not claim to build all selected targets. See [docs/PROJECT_MANIFEST.md](docs/PROJECT_MANIFEST.md) for the schema and current target maturity. The manifest-driven backend command runs the declared server handlers through the experimental HTTP host; it defaults to loopback and retains graceful shutdown. See the project manifest guide for its safety limits. The `dev` command builds the browser bundle and runs a local static frontend host alongside the backend, stopping both together on Ctrl-C. It watches app and route-component files (plus browser-runtime files when a project override is configured), rebuilds and refreshes the browser automatically without restarting the API. Backend handler and route declaration edits are validated and swapped into the running API for subsequent requests without rebinding the listener; invalid edits leave the last valid API version active. This remains a development host without production hardening.

## Universal, single-source application direction

Qorvexa's intended application model is one project with shared language modules,
business logic, data contracts, validation, state and UI descriptions. A build
selects one or more targets; each target uses a Qorvexa-owned backend adapter.
The web target is the first experimental UI packaging path. Android has a
native accessibility/JNI integration foundation. iOS, desktop, WebAssembly,
embedded and several other backends remain planned.

The target planner is available as:

```sh
qorvexa targets
qorvexa target-plan web,android,ios,desktop,server
```

The planner validates target names, preserves selection order, identifies when
platform SDK adapters are required, and clearly labels experimental/planned
backends. It is not a multi-platform compiler yet: it does not generate Android,
iOS, desktop, WebAssembly or embedded binaries. The current browser builder
continues to emit an experimental web bundle from Qorvexa component manifests.
HTML/CSS are browser-host output formats only; they are not Qorvexa's source
language or the native UI model.

For the full capability inventory, architectural boundaries, shared-code
contract, security rules and staged implementation plan, see
`docs/UNIVERSAL_PLATFORM_AND_CAPABILITY_ROADMAP.md`.


**Executable local packages (experimental):** declare a root `source` entrypoint and local dependency `.qvx` sources in `qorvexa.package.json`, then run `qorvexa pkg-run qorvexa.package.json` (interpreter) or `qorvexa pkg-vm qorvexa.package.json` (bytecode VM). Import direct package namespaces with `use package_name`; dependency modules can import their own direct dependencies as well. Package visibility, function/structure exports and qualified type references are validated before execution. Each dependency's function bodies are checked against local and imported signatures, and the root app is checked against the same package registry. Lockfile fingerprints detect source/dependency changes, and each package command reuses parsed module ASTs within that run; persistent compiled-artifact caching and remote packages remain future work.

## GitHub language recognition

Qorvexa application source uses the .qvx extension. GitHub's language breakdown is provided by Linguist, whose built-in language catalog does not yet include Qorvexa. Repositories that contain .qvx source alongside recognized build tooling may therefore show the build-tool language rather than Qorvexa. That badge is not a description of the application's source language or its compiler. The demo application documents this distinction and excludes its deployment helper from its language breakdown while Qorvexa support is not yet in Linguist. GitHub's Linguist contribution policy (https://github.com/github-linguist/linguist/blob/main/CONTRIBUTING.md#adding-a-language) requires representative public usage before a new language can be added.
