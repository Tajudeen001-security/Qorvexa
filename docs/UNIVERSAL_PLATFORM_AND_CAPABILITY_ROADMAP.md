# Qorvexa Universal Platform and Capability Roadmap

**Product direction:** One language. One project. Shared application logic. Many deployment targets.
**Owner:** JagX and JRILICENSE.
**Status:** Engineering roadmap for an experimental language/framework prototype. This document is a target specification, not a claim that every item is implemented.

## 1. Product promise

Qorvexa is intended to be a general-purpose language, compiler, runtime, standard library and first-party framework. A developer should be able to keep domain logic, data models, validation, application state and UI declarations in one Qorvexa project, then select web, Android, iOS, desktop, server or other deployment targets.

The same source does not mean identical platform behavior. Filesystem access, notifications, camera, secure storage, background work, networking and hardware features have different operating-system permissions and APIs. Qorvexa should expose one stable API where semantics match and explicit capability adapters where they do not. Compile-time checks and a capability report must identify unsupported features instead of silently generating broken applications.

Qorvexa must not require HTML, CSS, JavaScript, React, Flutter, Swift or Kotlin as the developer's source language. Browser output may use web-native artifacts because browsers require them; native targets must use native rendering and platform integration. Host SDKs are integration boundaries, not the language or framework itself.

## 2. Single-project, multi-target architecture

A future Qorvexa project should have these logical layers:

1. **Shared application core:** domain types, business rules, algorithms, validation, state machines and reusable services.
2. **Shared UI declaration:** Qorvexa-owned components, layout, navigation, accessibility, themes and interaction.
3. **Backend services:** routes, APIs, authorization, jobs, events, database access, caching and observability.
4. **Capability declarations:** camera, location, files, notifications, cryptography, GPU, sensors, network and other permissions.
5. **Platform adapters:** browser, Android, iOS, Windows, macOS, Linux, server, WebAssembly and embedded hosts.
6. **Build graph:** dependency resolution, target selection, compilation, linking, asset processing, signing, packaging and reproducible artifacts.
7. **Test graph:** language tests, shared-core tests, platform adapter tests, integration tests, security checks and conformance suites.

A target build must compile shared modules once per target configuration, substitute only explicitly declared platform adapters, and report conditional code paths. Shared code must not be copied into unrelated platform-specific implementations.

### Intended target matrix

| Target | Intended artifacts | Current maturity |
|---|---|---|
| Web | Websites, browser apps, progressive web apps | Experimental static browser builder |
| WebAssembly | Browser compute modules, portable WASM modules | Planned |
| Android | APK, AAB, Android libraries | Planned; JNI/accessibility foundation only |
| iOS/iPadOS | IPA, Apple frameworks | Planned |
| Windows | Desktop apps, libraries, services | Planned |
| macOS | Desktop apps, libraries, services | Planned |
| Linux | Desktop apps, libraries, services | Planned |
| Server | APIs, web services, workers, CLI services | Experimental HTTP/backend vertical slice |
| WASM component | Component-model modules | Planned |
| Embedded/IoT | Firmware and device applications | Planned |
| Game/graphics hosts | Games, simulations, rendering applications | Planned; built on graphics/platform targets |
| Cloud/edge | Serverless functions, edge services, distributed workers | Planned adapters over server/WASM targets |

The current `web` and `browser` target descriptors refer to the experimental browser path. The current `target-plan` command validates a requested target set; it does not build every target.

## 3. Language and compiler capabilities

The language should ultimately provide:

- Lexing, parsing, syntax trees, source maps and precise diagnostics.
- Static typing, inference, generics, traits/interfaces, modules and packages.
- Structs, enums, algebraic data types, pattern matching and exhaustive checks.
- Functions, closures, async/await, concurrency, structured tasks and cancellation.
- Error handling, exceptions or typed result propagation, and resource-safe cleanup.
- Ownership/borrowing or an equally strong memory-safety model; explicit unsafe boundaries.
- Compile-time evaluation, macros/metaprogramming with sandboxed expansion.
- Intermediate representation, optimization passes, bytecode and native code generation.
- Incremental compilation, caching, parallel compilation and reproducible builds.
- Debug information, stack traces, profilers, symbolication and debugger protocols.
- Foreign-function interfaces and stable C ABI, with safe wrappers.
- Package manager, lockfiles, semantic versioning, dependency auditing and offline caches.
- Formatter, linter, language server, editor support, refactoring and documentation generation.
- Test runner, benchmarks, coverage and fuzz-test integration.
- Cross-compilation, target triples, feature flags and conditional compilation.
- Stable language specification, compatibility policy and compiler conformance tests.

## 4. Web, mobile and desktop application framework

### Shared UI and experience

- Component model, slots, properties, typed events and state.
- Declarative and imperative UI composition.
- Layout: row, column, grid, flow, overlay, constraints, flex, intrinsic sizing and responsive breakpoints.
- Styling: themes, tokens, typography, spacing, motion, transitions and adaptive appearance.
- Navigation: routes, nested navigation, deep links, tabs, dialogs and history.
- Forms: validation, accessibility errors, keyboard/IME integration and submission states.
- Lists, virtualized collections, tables, charts, media and rich text.
- Accessibility tree, screen-reader semantics, keyboard navigation, focus and high contrast.
- Localization, internationalization, right-to-left layout, time zones and currency formatting.
- Offline-first state, persistence, synchronization and conflict handling.
- Animation, gesture recognition, pointer/touch/pen, drag-and-drop and haptics.
- Native menus, notifications, share sheets, file pickers and platform dialogs.
- Image, audio, video, camera and media pipeline abstractions.

### Platform integration

- Browser DOM/canvas/WebGPU/WebGL adapter and browser storage/worker integration.
- Android native view, lifecycle, permissions, intents, services, notifications and Play packaging.
- iOS/iPadOS native view, lifecycle, permissions, background tasks, notifications and App Store packaging.
- Windows, macOS and Linux windowing, input, filesystem, process and native packaging.
- Device capabilities exposed through typed permissions and explicit runtime checks.
- Platform-specific implementation escape hatches with clear boundaries and testable contracts.

## 5. Backend and distributed systems

- HTTP/HTTPS server and client, routing, middleware, request parsing and response serialization.
- REST, RPC, GraphQL and typed API schema generation.
- WebSocket, server-sent events, publish/subscribe and streaming.
- Authentication, sessions, OAuth/OIDC, passkeys, MFA and token handling.
- Authorization: role-based, attribute-based and policy-based access control.
- Input validation, output encoding, rate limiting, quotas, idempotency and abuse controls.
- SQL and non-SQL database interfaces, query builder, migrations and transactions.
- Connection pooling, retries, timeouts, cancellation and backpressure.
- Caching, queues, scheduled jobs, background workers and workflow orchestration.
- Object/file storage, multipart upload, signed URLs and lifecycle policies.
- Email, SMS, push notifications and webhook delivery adapters.
- Search, indexing, analytics, audit trails and event sourcing.
- Distributed tracing, structured logs, metrics, health checks and alert hooks.
- Configuration, secrets management, TLS, key rotation and deployment profiles.
- Multi-tenancy, tenant isolation, data residency and privacy controls.
- Service discovery, load balancing, circuit breakers and graceful shutdown.
- Cloud, edge, container and self-hosted deployment adapters.

## 6. AI and machine learning

- Tensor and multidimensional array primitives.
- CPU/GPU/NPU compute abstraction and memory transfer.
- Automatic differentiation and gradient computation.
- Neural-network layers, optimizers, loss functions and training loops.
- Model loading, serialization, quantization and inference runtimes.
- Tokenizers, embeddings, vector search and retrieval-augmented generation.
- Structured generation, tool calling, agent orchestration and evaluation.
- Dataset ingestion, cleaning, batching, augmentation and reproducible experiments.
- Model serving, batching, streaming output, caching and observability.
- ONNX and other model-format import/export adapters where licensing permits.
- Privacy-aware local inference and secure model artifact handling.
- AI safety evaluations, prompt-injection defenses and tool permission boundaries.

AI integrations must not make network calls, transmit data or execute tools without an explicit application policy and user/administrator permission.

## 7. Ethical hacking and defensive security engineering

Qorvexa should make defensive security work fast, repeatable and developer-friendly, with authorization and safety controls built in.

- Static application security testing (SAST) and secure-code linting.
- Dependency, package and license vulnerability audits.
- Secret detection, credential hygiene and rotation guidance.
- Software bill of materials (SBOM) generation and provenance.
- Threat modeling, attack-surface inventory and security architecture checks.
- Secure configuration, TLS, certificate and HTTP header validation.
- Authentication, authorization and access-control test harnesses.
- Input-validation, injection, path traversal and deserialization checks.
- Fuzzing, property-based testing, mutation testing and regression corpus support.
- Dynamic application testing against explicitly authorized local/staging targets.
- API security testing, schema checks, rate-limit and abuse-case validation.
- Container, infrastructure-as-code and cloud configuration scanning.
- Log analysis, incident triage, evidence preservation and forensic timelines.
- Security patch impact analysis, dependency update proposals and regression tests.
- Security policy packs, severity scoring, remediation plans and machine-readable reports.
- Fast, bounded remediation workflows with human approval, rollback and audit logging.

Safety boundary: security tools are for systems the operator owns or is explicitly authorized to assess. The language should not ship stealth, credential theft, persistence, destructive exploitation or unauthorized intrusion features. Active testing must require explicit target scope, rate limits and a safe test profile.

## 8. Mathematics, scientific computing and quantum technology

### Mathematics and scientific computing

- Arbitrary-precision integers, decimal and rational arithmetic.
- Complex numbers, intervals, units and dimensional analysis.
- Linear algebra: vectors, matrices, decompositions, sparse matrices and solvers.
- Calculus: differentiation, integration, limits and symbolic expressions.
- Algebra: simplification, polynomial systems and equation solving.
- Differential equations and numerical integration.
- Probability, statistics, distributions, regression and Bayesian computation.
- Optimization: linear, nonlinear, constrained and combinatorial methods.
- Geometry, trigonometry, graph theory and discrete mathematics.
- Signal processing, Fourier transforms and numerical simulation.
- Plotting, visualization, scientific data import/export and reproducible notebooks.
- Numerical stability, error bounds, precision controls and benchmarked kernels.
- Computer algebra and optional theorem-proving/SMT solver adapters.

### Quantum computing

- Quantum state, qubit, register and circuit data types.
- Gate libraries, circuit composition and measurement semantics.
- State-vector and density-matrix simulators.
- Noise channels, decoherence models and error analysis.
- Circuit optimization, transpilation and resource estimation.
- Algorithms and workflows for search, phase estimation, simulation and optimization.
- Hybrid quantum/classical execution and parameter optimization.
- Provider-neutral hardware adapter contracts.
- Circuit visualization, verification, reproducibility and simulator/hardware comparisons.
- Quantum cryptography research and post-quantum cryptography libraries, kept distinct from claims of breaking deployed cryptography.

Quantum hardware access depends on external provider APIs and actual quantum processors. Qorvexa can provide its own language, circuit model and simulators without claiming to manufacture or emulate physical quantum hardware perfectly.

## 9. General-purpose and specialist domains

- Systems programming, operating-system components, drivers and low-level runtime work.
- Networking, protocol implementations, sockets and secure transport.
- Databases, storage engines, search engines and data pipelines.
- Game development, 2D/3D graphics, physics, audio and animation.
- CAD, geometry, rendering, visualization and simulation.
- Robotics, motion planning, control systems and sensor fusion.
- IoT, embedded firmware, industrial protocols and edge computing.
- Blockchain, cryptographic applications and distributed ledgers.
- Desktop productivity, office automation and document processing.
- Media processing, image/audio/video codecs and streaming pipelines.
- Browser extensions, developer tools, command-line tools and automation.
- Education, scientific research, finance and business applications.
- Accessibility, localization, privacy engineering and compliance tooling.

Specialist hardware and regulated domains still require verified hardware interfaces, domain validation, safety reviews and compliance testing.

## 10. Performance, reliability and security requirements

- Release builds should use optimized native code where available and efficient WASM where appropriate.
- Runtime, compiler and framework performance must be benchmarked against representative workloads.
- No blanket claim that Qorvexa is faster than every language; performance must be measured.
- Memory safety, concurrency safety and capability isolation must be compiler/runtime design goals.
- Network and file operations need bounded resources, timeouts and cancellation.
- Builds must be deterministic where toolchains allow and include artifact provenance.
- Dependencies and compiler plugins must be auditable and sandboxed.
- Security fixes must include regression tests and migration guidance.
- Public API changes require compatibility and deprecation policies.

## 11. Developer experience: the easy path

The intended workflow is:

1. Create one Qorvexa project.
2. Define shared domain logic, data models, UI and backend routes in Qorvexa.
3. Declare platform capabilities and permissions.
4. Run local checks and tests once against shared logic.
5. Select targets such as `web,android,ios,desktop,server`.
6. Let Qorvexa compile shared code and select target-specific adapters.
7. Run target-specific tests, package and sign artifacts.
8. Deploy web/backend targets and distribute mobile/desktop packages.

The future CLI should provide project creation, dependency management, format, lint, check, test, run, dev-server, build, target-plan, package, publish, inspect, profile, security and upgrade commands. Editor tooling should surface errors and fix suggestions while typing.

## 12. Current implementation versus planned work

### Existing experimental foundations in this repository

- Lexer, parser, semantic/type checking, interpreter, IR lowering and an experimental bytecode VM for a language subset.
- Qorvexa component DSL, typed UI tree, state/event runtime, layout engine and semantic render frames.
- CPU raster renderer and PPM image output.
- Experimental browser bundle builder and browser runtime.
- Experimental HTTP server, request/response validation, overload handling and graceful shutdown.
- Database contracts and PostgreSQL adapters/pooling/migrations.
- Initial security source scanner and defensive log-triage rules.
- Android accessibility provider, JNI session/action/snapshot bridge and native build script.

### In progress / not production-ready

- Complete Android native drawing and end-to-end runtime packaging.
- Rust and Kotlin compilation, emulator/device validation and TalkBack verification.
- Complete language grammar, standard library and production compiler.
- Web runtime completeness, browser conformance and real application testing.
- Backend production hardening, broader protocol and database coverage.
- Security scanner depth, false-positive evaluation and safe active-testing framework.

### Planned

- WebAssembly code generation and component model.
- Android APK/AAB build pipeline; iOS native backend and packaging.
- Windows/macOS/Linux native desktop backends.
- Single-source project manifest and true multi-target compiler/build graph.
- Full AI/ML, quantum, mathematics and scientific libraries.
- Robotics, embedded, game/graphics and cloud/edge adapters.
- Complete package manager, language server, debugger, profiler and developer IDE integrations.

No roadmap item should be described as finished until its implementation, automated tests, platform build and relevant real-world validation have passed.

## 13. Engineering acceptance gates

A capability is complete only when all relevant gates pass:

1. Language/API specification and examples exist.
2. Implementation is integrated into the compiler/runtime/framework.
3. Unit, negative, fuzz/property and regression tests pass.
4. Cross-target conformance tests pass where the capability is shared.
5. Native/browser packaging succeeds for the claimed target.
6. Security and performance review is complete where applicable.
7. Documentation states limitations and supported versions.
8. Real device, browser, server or hardware validation is recorded where required.

This roadmap is intentionally ambitious. Delivery must be incremental, evidence-based and honest about what is working.
