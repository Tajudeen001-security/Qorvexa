# Qorvexa local packages

Qorvexa supports a local-first package graph with optional source entrypoints. Each package has a `qorvexa.package.json` manifest. Dependencies use explicit local directory paths and exact versions; remote registry resolution is not implemented.

## Package manifest

```json
{
  "schemaVersion": 1,
  "name": "my-app",
  "version": "1.0.0",
  "source": "src/lib.qvx",
  "dependencies": {
    "math-kit": { "path": "packages/math-kit", "version": "2.1.0" }
  }
}
```

The optional `source` field declares the package's Qorvexa module entrypoint. It must be a relative path ending in `.qvx`, resolve to a regular file inside that package, and be no larger than 4 MiB. Symlinks escaping the package directory, absolute paths, parent traversal, missing files and non-Qorvexa extensions are rejected. Packages without a `source` field remain valid graph-only packages.

Dependency paths are relative to the package containing the manifest. The resolver rejects symlinks escaping the root package directory, invalid names, missing packages, version mismatches and dependency cycles.

## Commands

```sh
qorvexa pkg-check qorvexa.package.json
qorvexa pkg-lock qorvexa.package.json
qorvexa pkg-verify-lock qorvexa.package.json
qorvexa pkg-modules qorvexa.package.json
qorvexa pkg-link qorvexa.package.json
qorvexa pkg-run qorvexa.package.json
qorvexa pkg-vm qorvexa.package.json
```

`pkg-check` validates the complete local dependency graph. When the root manifest declares a source entrypoint, it also parses the root application and every declared dependency module, validates direct-dependency imports and exports, checks semantic rules, and type-checks the root and package function bodies without executing the program. If the root manifest has no source entrypoint, it reports graph-only validation. `pkg-lock` writes a deterministic `qorvexa.lock.json` containing package names, exact versions, manifest paths, optional source entrypoints and dependency relationships. Commit the lockfile with the project. `pkg-verify-lock` recomputes the graph and rejects a missing, modified or stale lockfile. `pkg-modules` resolves the graph, parses each declared `.qvx` entrypoint and indexes its top-level function and structure declarations in deterministic package order. Module files may contain only top-level functions and structures; executable statements are rejected.

## Current boundaries

The package manager is local-first. It resolves exact local versions, creates deterministic lockfiles, parses dependency sources, indexes exports, and builds a package-qualified symbol table. Both the interpreter and bytecode VM have experimental package execution paths. Lockfile version 2 records stable FNV-1a 64-bit fingerprints for each manifest and source plus a transitive build fingerprint that changes when a dependency changes. These non-cryptographic fingerprints are for incremental invalidation only; they are not signatures, authenticity proofs or a supply-chain security mechanism. Compiled-artifact caching, remote downloads, publishing, install scripts, cryptographic content integrity and semantic-version ranges are not implemented.



## Incremental build invalidation

Run `qorvexa pkg-check qorvexa.package.json` to validate the graph and all declared source modules without executing code. Run `qorvexa pkg-lock qorvexa.package.json` after changing package manifests or source files. The lockfile stores a per-package build fingerprint derived from its manifest, optional source entrypoint, exact version and transitive dependency fingerprints. A dependency source change therefore changes the build fingerprint of the packages above it in the dependency graph. `qorvexa pkg-verify-lock` detects stale fingerprints and asks you to regenerate the lockfile. Fingerprints are deterministic non-cryptographic FNV-1a 64-bit values; they must not be used to authenticate third-party packages or protect against a maliciously modified cache. Persistent compiled-module cache artifacts are a separate future feature.

## Package symbol/link planning

The `qorvexa pkg-link qorvexa.package.json` command resolves and parses the package graph, then emits a deterministic symbol table. Each exported function and structure receives a package-qualified name such as `math.double` or `math.Point`, preventing same-named exports in different packages from colliding. The plan records direct dependencies, function arities and typed structure fields. The interpreter and VM use the plan for import validation and symbol resolution.

## Executing package functions

A root package can declare a `.qvx` application entrypoint and local dependencies with `.qvx` sources. Run it with:

```bash
qorvexa pkg-run qorvexa.package.json
qorvexa pkg-vm qorvexa.package.json
```

Use `pkg-run` for the tree-walking interpreter or `pkg-vm` for the bytecode VM. Both commands resolve the same local dependency graph and validate imports and references for the root application and every dependency module before execution. The package loader parses each dependency source once per command and retains its declarations and import aliases. The interpreter, validators, type checker and VM linker reuse that parsed AST rather than lexing and parsing each source repeatedly. The VM linker combines dependency bytecode and root application bytecode into one validated program, rewrites package function names and package-local structure constructors, and offsets labels so independently lowered modules do not collide.

The loader registers dependency exports under package-qualified names. The root application may import its direct dependencies with `use math` (or an alias such as `use math as arithmetic`) and call exports as `math.double(21)` or `arithmetic.double(21)`. A dependency module may also import its own direct dependencies, for example `use text as words` inside the `math` package. The parser resolves those aliases to canonical package names, allowing package functions and structure types to call across module boundaries. Package modules are loaded without executing their top-level bodies; only function and structure declarations are accepted. The root application is then executed by the selected engine: the tree-walking interpreter or the bytecode VM.

Before execution, both commands validate every module's imports against the linked package graph and export table. Each package may import and reference only its own direct dependencies; sibling and transitive-only package references are rejected even if those packages are present elsewhere in the graph. Imported function calls are checked for exported-name existence and argument count. Imported structure initializers are checked for exported-name existence, duplicate/unknown fields, and missing fields. Qualified package types in variable annotations, function signatures and structure fields are subject to the same direct-dependency visibility rule. Every package module is now checked independently before application execution. The semantic checker validates local variables, function calls, structure names and dependency exports. The type checker validates each package's function bodies against its declared parameter/return types, structure fields and imported dependency signatures. The root application is checked against the same package export registry. Unannotated signatures remain `unknown` and are permissive.

Current scope: package-qualified calls and structures are supported by both execution engines, including calls from one package into another declared dependency. Package-local helper calls and package-local structure construction are rewritten in VM bytecode. Dependency visibility is enforced for validated imports, qualified calls, structure initializers and qualified type annotations. Imported annotated signatures participate in root-app type checking, and package function bodies receive semantic and type checking. Lockfile fingerprints detect changed manifests, module sources and transitive dependencies, and one command reuses parsed module ASTs in memory. Persistent compiled-module artifacts, skipping compilation of unchanged dependencies across separate commands, and a disk cache are not yet implemented. Remote packages are not yet supported. The package loader and execution path remain experimental; run untrusted code only in an appropriately isolated environment.
