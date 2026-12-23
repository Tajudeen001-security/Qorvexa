# Get started with Qorvexa

Qorvexa is an experimental programming language and first-party development ecosystem. The CLI, interpreter, type checker, local package runner and early bytecode VM are usable for the documented language subset. The project is not yet a production-ready general-purpose compiler; target backends and parts of the full-stack framework remain experimental or planned.

## Requirements

- A supported operating system with a working Rust stable toolchain.
- Cargo, installed with Rust. Confirm with rustc --version and cargo --version.
- On Linux, install the system C build tools and OpenSSL development headers required by native TLS dependencies (for Debian/Ubuntu: build-essential pkg-config libssl-dev).

No GitHub Actions run is required to build or use Qorvexa locally.

## Build and run the examples

Clone the repository and build the command-line tool:

    git clone https://github.com/Tajudeen001-security/Qorvexa.git
    cd Qorvexa
    cargo build --release

Run a program directly from the repository:

    cargo run -- run examples/hello.qvx

Check source without executing it:

    cargo run -- check examples/hello.qvx

Run it through the experimental bytecode VM:

    cargo run -- vm examples/hello.qvx

Run the test suite before changing compiler code:

    cargo test

To install the CLI into Cargo's binary directory:

    cargo install --path .
    cd ..

Then use qorvexa directly:

    qorvexa --version
    qorvexa run examples/hello.qvx
    qorvexa check examples/hello.qvx

## Create a project

The CLI can scaffold a local application with a manifest, source entrypoint, README and deterministic lockfile. Run `pkg-check` to validate the dependency graph, source modules, imports, semantic rules and types without executing application code:

    qorvexa new hello-world
    cd hello-world
    qorvexa pkg-check qorvexa.package.json
    qorvexa pkg-run qorvexa.package.json

The generated application can also be executed by the experimental bytecode VM:

    qorvexa pkg-vm qorvexa.package.json

The scaffold command refuses to overwrite an existing directory and rejects path separators, traversal and reserved Windows device names.

## Useful commands

| Command | Purpose |
|---|---|
| qorvexa run file.qvx | Type-check and execute with the tree-walking interpreter |
| qorvexa check file.qvx | Lex, parse, run semantic checks and type checks |
| qorvexa ir file.qvx | Print validated intermediate representation |
| qorvexa vm file.qvx | Execute through the experimental bytecode VM |
| qorvexa stdlib | List standard-library foundations and current source-import support |
| qorvexa framework | List first-party framework module contracts |
| qorvexa targets | Inspect target support levels; listed targets are not automatically implemented |
| qorvexa pkg-check manifest.json | Validate a local package dependency graph |
| qorvexa pkg-run manifest.json | Run a package application in the interpreter |
| qorvexa pkg-vm manifest.json | Run a package application in the bytecode VM |

See the standard library guide, package guide, and platform capability roadmap.

## What is ready and what is not

The currently implemented source subset includes variables, integer/decimal/string/boolean/null values, expressions, functions, typed parameters and return annotations, structures, lists, indexing, field access and mutation, conditionals, loops, enums/matches, and source imports for selected standard-library namespaces. Local package modules support exact local dependency versions, direct-dependency imports, qualified calls and structures, module-level semantic checking and type checking, interpreter execution and experimental VM linking.

Important limitations:
- Package resolution is local-only. There is no public package registry, remote install, package publishing or signed package verification.
- The bytecode VM is not a native-code compiler.
- The target registry includes planned platform targets; it does not mean Android, iOS, desktop, embedded or server binaries can all be generated from one source yet.
- The Qorvexa UI compiler/runtime is an early slice. It is not a finished, production browser or native mobile widget system.
- Some database, networking, AI, security and framework APIs are contracts or host-integration foundations rather than turnkey production services.
- The hosted playground stays disabled until its sandbox image, restricted source access, shared rate limiter and firewall protections are configured and verified.

## Safety

Do not use the experimental interpreter or VM as a security boundary for hostile code. Do not expose credentials to Qorvexa source files. The hosted playground is designed to use fresh isolated sandboxes with network access denied, but it must remain disabled until every deployment control in the playground deployment guide has been verified.