# Qorvexa project manifest (schema version 1)

A `qorvexa.project.json` file is the entry point for a shared-source Qorvexa application. It names the app declaration, optional backend handlers, browser runtime directory and requested targets.

## Example

```json
{
  "schemaVersion": 1,
  "name": "Acme",
  "version": "1.0.0",
  "appSource": "src/app.qvx",
  "handlersSource": "src/handlers.qvx",
  "runtimeDir": "website/runtime",
  "targets": ["web", "server", "android", "ios", "desktop"]
}
```

`handlersSource` and `runtimeDir` are optional. If `web` is selected and `runtimeDir` is omitted, it defaults to `website/runtime`; non-web projects do not need a browser runtime directory. If `runtimeDir` is explicitly supplied, it must exist inside the project. At least one target must be selected. Target names currently include `web`, `wasm`, `wasm-component`, `android`, `ios`, `desktop`, `server` and `embedded`.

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

This command re-validates the manifest, requires the `web` target, uses the manifest's app source and runtime directory, and writes the existing experimental static browser bundle to `dist`. It does not build the other targets in the manifest. The build still uses the existing Qorvexa page-component manifests and browser runtime.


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
