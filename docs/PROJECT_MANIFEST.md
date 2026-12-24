# Qorvexa project manifest (schema version 1)

A `qorvexa.project.json` file is the entry point for a shared-source Qorvexa application. It names the app declaration, optional backend handlers, optional browser-runtime override and requested targets.

## Example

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

`handlersSource` and `runtimeDir` are optional. The Qorvexa compiler bundles the default browser runtime, so a normal web project should omit `runtimeDir`. Set `runtimeDir` only to override the compiler-bundled runtime; an explicit directory must exist inside the project. At least one target must be selected. Target names currently include `web`, `wasm`, `wasm-component`, `android`, `ios`, `desktop`, `server` and `embedded`.

## Validate

Run from the repository or project directory:

```sh
qorvexa project-check qorvexa.project.json
```

The validator checks the JSON schema version, required metadata, selected targets, application declaration, optional backend handler bindings and project-local source paths. Source files and the configured runtime directory must exist. Absolute paths, parent-directory traversal and symlinks that resolve outside the project root are rejected.

## Important maturity note

`project-check` validates a shared project configuration and produces a target plan. It does **not** compile every selected platform. The browser and server targets remain experimental; Android has JNI/accessibility integration foundations; iOS, desktop, WebAssembly and embedded code generators remain planned.

## Build the web target from the manifest

If `web` is selected, build the browser application using the project configuration:

```sh
qorvexa project-build-web qorvexa.project.json dist
```

This command re-validates the manifest, requires the `web` target, uses the manifest's Qorvexa app source and writes the experimental browser bundle to `dist`. Unless `runtimeDir` is explicitly set, browser runtime assets are supplied by the compiler; application repositories do not need to copy or maintain JavaScript runtime files. The compiler-generated browser bundle contains JavaScript because browsers execute JavaScript, but that is target output—not the language developers author. It does not build the other targets in the manifest.


## Run the backend from the manifest

If `server` is selected and `handlersSource` is configured, start the Qorvexa HTTP host with:

```sh
qorvexa project-serve qorvexa.project.json
```

The optional second argument overrides the listen address:

```sh
qorvexa project-serve qorvexa.project.json 127.0.0.1:3000
```

The command revalidates the manifest and handler bindings, loads the same application and handler files declared by the project, and starts the existing experimental async HTTP host. It preserves Ctrl-C/SIGTERM graceful shutdown and drains accepted requests. The default address is loopback-only (`127.0.0.1:3000`); do not expose this experimental host directly to the public internet. Use a separately configured TLS/reverse-proxy boundary for controlled testing. This command runs the backend; it does not build the Android, iOS, desktop or other planned targets.


## Run the web frontend and backend together

For a project that selects both `web` and `server` and defines `handlersSource`, start the local development workflow:

```sh
qorvexa dev qorvexa.project.json
```

By default, the command builds the browser bundle into `.qorvexa/dev-web`, serves it at `http://127.0.0.1:4173`, and starts the Qorvexa API at `http://127.0.0.1:3000`. Override the addresses when needed:

```sh
qorvexa dev qorvexa.project.json 127.0.0.1:4173 127.0.0.1:3000
```

Both local servers stop together on Ctrl-C (and the backend also handles SIGTERM). Qorvexa watches the application declaration and route component files (and project runtime assets when an override is configured); changes trigger a browser rebuild and the page reloads automatically without restarting the API server. File checks run every 500 ms with a short debounce. If a source edit has a compile error, the last successful browser build remains available and the error is printed in the terminal. Changes to `handlersSource` and the application route declarations are validated and swapped into the running API server for subsequent requests; the listening socket stays open and in-flight requests finish with the version they started with. Invalid handler edits are rejected and the last valid API version remains active. The static host supports bounded GET/HEAD requests, common web asset MIME types, single-page route fallback, and a 16 MiB per-asset limit. This is a local development host, not a production web server: it has no TLS, compression, caching strategy, authentication layer or production hardening. Keep the default loopback addresses and do not expose it directly to the public internet.
