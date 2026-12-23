# Qorvexa local packages

Qorvexa currently supports a local-first package graph. Each package has a qorvexa.package.json manifest. Dependencies use explicit local directory paths and exact versions; remote registry resolution is not implemented.

## Package manifest

```json
{
  "schemaVersion": 1,
  "name": "my-app",
  "version": "1.0.0",
  "dependencies": {
    "math-kit": { "path": "packages/math-kit", "version": "2.1.0" }
  }
}
```

The dependency path is relative to the package containing the manifest. Parent-directory traversal, absolute paths, symlinks escaping the root package directory, invalid names, missing packages, version mismatches and dependency cycles are rejected.

## Commands

```sh
qorvexa pkg-check qorvexa.package.json
qorvexa pkg-lock qorvexa.package.json
qorvexa pkg-verify-lock qorvexa.package.json
```

pkg-check validates the complete local dependency graph. pkg-lock writes a deterministic qorvexa.lock.json containing package names, exact versions, manifest paths and dependency relationships. Commit the lockfile with the project. pkg-verify-lock recomputes the graph and rejects a missing, modified or stale lockfile.

## Current boundaries

This is a package graph and lockfile foundation, not yet a complete package distribution service. It does not download remote packages, publish packages, run install scripts, compile dependencies, or claim cryptographic integrity of package contents. The lockfile records deterministic resolution metadata, not content hashes. Registry authentication, signed packages, content-addressed integrity, semantic-version ranges, caching and publishing remain future work.
