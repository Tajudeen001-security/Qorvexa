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
```

`pkg-check` validates the complete local dependency graph. `pkg-lock` writes a deterministic `qorvexa.lock.json` containing package names, exact versions, manifest paths, optional source entrypoints and dependency relationships. Commit the lockfile with the project. `pkg-verify-lock` recomputes the graph and rejects a missing, modified or stale lockfile. `pkg-modules` resolves the graph, parses each declared `.qvx` entrypoint and indexes its top-level function and structure declarations in deterministic package order. Module files may contain only top-level functions and structures; executable statements are rejected.

## Current boundaries

This milestone provides safe source discovery, parsing and export indexing, not executable cross-package imports. The loader does not yet link or namespace dependency exports, type-check calls against imported signatures, or execute imported functions; the existing `use` syntax still supports only built-in standard-library modules. Remote downloads, publishing, install scripts, cryptographic content integrity, semantic-version ranges and package caching are also not implemented. The lockfile records deterministic resolution metadata, not content hashes.

## Package symbol/link planning

The `qorvexa pkg-link qorvexa.package.json` command resolves and parses the package graph, then emits a deterministic symbol table. Each exported function and structure receives a package-qualified name such as `math.double` or `math.Point`, preventing same-named exports in different packages from colliding. The plan records direct dependencies, function arities and typed structure fields. The interpreter consumes this table during import validation and package-aware type checking.

## Executing package functions

A root package can declare a `.qvx` application entrypoint and local dependencies with `.qvx` sources. Run it with:

```bash
qorvexa pkg-run qorvexa.package.json
```

The loader registers dependency exports under package-qualified names. Import a direct dependency in the root source with `use math` (or an alias such as `use math as arithmetic`) and call its exports as `math.double(21)` or `arithmetic.double(21)`. Package modules are loaded without executing their top-level bodies; only function and structure declarations are accepted. Root application code is then executed by the tree-walking interpreter.

Before execution, `pkg-run` validates package imports against the linked export table. Only direct dependencies may be imported by the root application. Imported function calls are checked for exported-name existence and argument count. Imported structure initializers are checked for exported-name existence, duplicate/unknown fields, and missing fields. The package-aware type checker also registers package function parameter/return annotations and structure field types, so the root application gets argument, field-value and returned-structure type checks when declarations are annotated. Unannotated signatures remain `unknown` and are permissive.

Current scope: package-qualified calls and structures are supported by the interpreter, including package-local structures used inside package functions. Cross-package calls from one dependency to another still require that dependency to be loaded in the graph; dependency-module visibility is not yet sandboxed or fully enforced. Package function bodies are not independently type-checked yet. Bytecode VM linking and remote packages are not yet supported. The package loader and execution path remain experimental; run untrusted code only in an appropriately isolated environment.
