# Qorvexa Academy — first-party source

The Academy now has Qorvexa source files alongside its existing public website:

- academy_home.qvx — first-party Qorvexa component source for the Academy landing experience.
- academy_app.qvx — Qorvexa full-stack application and route declaration.
- academy_lessons.qvx and academy_playground.qvx — source components compiled into the `/learn` and `/playground` browser manifests.

## Validate and inspect

Run these commands from the repository root:

```sh
cargo run -- ui-check website/qorvexa/academy_home.qvx
cargo run -- ui-tree website/qorvexa/academy_home.qvx
cargo run -- ui-html website/qorvexa/academy_home.qvx
cargo run -- ui-css-dark website/qorvexa/academy_home.qvx
cargo run -- page-manifest website/qorvexa/academy_lessons.qvx
cargo run -- page-manifest website/qorvexa/academy_playground.qvx
cargo run -- app-check website/qorvexa/academy_app.qvx
```

The component uses the currently implemented Qorvexa UI DSL: typed state, nested surface/column/row layouts, text, buttons and click actions. The compiler can validate the component, lower its platform-neutral UI tree, and render its initial safe HTML/CSS representation.

## Integration status — read before deployment

This is a real Qorvexa source component and application declaration, but the current public Academy pages are still served by the existing HTML/CSS/JavaScript shell. The current UI compiler emits initial markup and the platform-neutral runtime can dispatch typed events, but a browser hydration/event adapter and full page composition system are not yet connected to the public site. The route declaration is a framework contract, not a deployed HTTP server.

Do not describe the whole public website as fully Qorvexa-native until the remaining hosting, hydration and target integration milestones are implemented and tested. Qorvexa source remains the language-owned starting point; the builder below now packages route components into deterministic artifacts.

## Browser runtime v1

The first-party browser adapter lives in `website/runtime/qorvexa-web.js` with presentation defaults in `website/runtime/qorvexa-web.css`.

The compiler's `ui-manifest` command exports the platform-neutral UI document as typed JSON. CI is configured to compare the committed `academy_home.manifest.json` with fresh compiler output. The public homepage loads that manifest from the same origin and mounts it into `#qvx-academy-demo`; the compiler-to-manifest parity check still needs a successful CI runner.

The runtime currently supports surface/layout nodes, text, buttons, images, text inputs, checkboxes, typed state, and the closed event operations emitted by the compiler. It uses DOM APIs and text nodes only; it does not evaluate source strings or inject HTML. Browser-side routing, server calls, hydration of arbitrary pages, and native mobile targets remain future milestones.

To try the browser adapter in another page, add a mount element and a JSON manifest script:

```html
<div id="my-qorvexa-component"></div>
<script type="application/json"
        data-qvx-manifest
        data-qvx-target="#my-qorvexa-component"
        data-qvx-src="/qorvexa/my-component.manifest.json"></script>
<script src="/runtime/qorvexa-web.js" defer></script>
```

## Browser navigation runtime v1

`website/runtime/qorvexa-navigation.js` adds a Qorvexa-owned browser route resolver and History API adapter. The Academy route manifest is stored in `academy.routes.json` and mirrors the route declarations in `academy_app.qvx`.

The runtime supports:
- Exact GET/POST/PUT/PATCH/DELETE route matching and named path parameters such as `/users/:userId`.
- Duplicate-route and malformed-parameter validation.
- Query-string access, same-origin programmatic navigation, browser back/forward handling, and optional interception of anchors marked `data-qx-link`.
- `qorvexa:navigate` and `qorvexa:not-found` DOM events so a page renderer can respond without coupling the language to a particular UI framework.

The public Academy homepage loads its route manifest and exposes the active page identifier on `document.documentElement.dataset.qorvexaPage`. This milestone provides route resolution and navigation events; it does not yet compile page handlers into HTML, provide server-side route hosting, or automatically render the `academy_lessons` and `academy_playground` page identifiers. Direct static-page hosting and the existing site shell remain in place until page composition and server integration are completed.

## Browser page composition v1

Qorvexa now has a first-party page composition adapter in `website/runtime/qorvexa-pages.js`. The Academy declares page routes in `academy_app.qvx`, mirrors those route targets in `academy.routes.json`, and supplies typed page manifests for the lessons and playground pages.

- `/learn` and `/playground` are static-hosted route shells that load the Qorvexa UI runtime, navigation runtime and page adapter.
- The page adapter maps route page identifiers to same-origin manifest URLs, fetches the selected page manifest, and mounts it through `QorvexaWeb`.
- Stale asynchronous page responses are ignored; load failures are shown as text in an accessible alert.
- The homepage links into the Qorvexa routes using the History API. Static route folders provide refresh/deep-link entry points.

This is an initial composition layer: page manifests are committed build artifacts, but are now generated reproducibly from page-level `.qvx` component declarations using `qorvexa page-manifest`. CI checks that the committed artifacts match compiler output. The playground route currently explains and links to the existing isolated compiler panel; it is not yet a separate full editor implementation.


## Application build bundle v1

The CLI now provides a reproducible, host-neutral application bundle command:

```sh
cargo run -- build website/qorvexa/academy_app.qvx dist/qorvexa-academy
```

The builder validates the application declaration, resolves every route handler to a sibling `.qvx` component, compiles each component to a typed UI manifest, and writes:

- `pages/<handler>.manifest.json` — compiled page UI manifests.
- `routes.json` — route method, path and page mapping derived from the application source.
- `build.json` — deterministic build metadata and artifact inventory.

Files are written through temporary files and renamed into place. The build fails if a route component is missing or cannot compile. CI now builds the Academy bundle and checks its route and page artifacts. This is a first build pipeline, not yet a native executable, static-site packager, server deployer or Android/iOS compiler; those require dedicated target backends and conformance tests.


## Static browser target v1

Build the Academy as a static browser application with:

```sh
cargo run -- build-browser website/qorvexa/academy_app.qvx dist/qorvexa-academy website/runtime
```

The browser target extends the core bundle with:

- `index.html` — a generated application shell with the Qorvexa page host, route manifest declaration and compiler-generated page map.
- `runtime/` — the first-party UI, navigation, page-composition JavaScript and CSS assets copied into the output.
- `netlify.toml` and `vercel.json` — single-page application history fallbacks for Netlify and Vercel deployments.
- `browser.json` — target metadata describing the entry point and artifact directories.

The page runtime now accepts a same-origin page map generated from the application route declarations, so the root route and additional Qorvexa pages can resolve to manifests in the compiled bundle. This is a static browser target, not a server runtime: API route execution, authentication, persistence and server-side rendering are not bundled as executable services. Hosting still requires deploying the generated output to a static host with history fallback configured. Browser end-to-end testing and CI success are still required before calling this production-ready.


## Tokio async HTTP host v1

The CLI HTTP server now uses a Tokio multi-thread runtime and a non-blocking TCP listener. Per-connection request parsing and response writing use Tokio asynchronous socket I/O. A semaphore applies backpressure before accepting more connections, with the connection limit capped at eight. Handler execution is dispatched to Tokio's blocking pool because the current Qorvexa interpreter is synchronous; this prevents interpreter work from blocking the async network reactor.

On Ctrl+C or SIGTERM, the CLI stops accepting new connections and gives accepted requests a ten-second shutdown grace period. If the deadline expires, remaining async connection tasks are cancelled and joined before the host exits. A synchronous interpreter operation already running on Tokio's blocking pool cannot be forcibly interrupted; cancellation stops its async connection task from waiting for or replying with that result. The CLI also bounds Tokio runtime teardown to one additional second, so a stuck blocking operation cannot hold process shutdown indefinitely (the operation itself may continue on a detached blocking thread until process exit).

Run it with the same command:

```sh
cargo run -- serve examples/http_app.qvx examples/http_handlers.qvx
```

This is a hybrid async host, not yet an async language interpreter or a complete production server. It still handles one request per connection and has no TLS, chunked transfer decoding, multipart support, persistent connections, authentication/session store, or host-managed external service lifecycle. The CLI wires Ctrl+C and (on Unix) SIGTERM into graceful shutdown. The async host also exposes a shutdown-future API for embedding and tests. Do not expose it directly to untrusted public traffic.

A Tokio TCP integration test exercises the async socket path. Rust CI must pass before describing this milestone as verified.

## HTTP server host v1

Qorvexa now includes an experimental TCP/HTTP host adapter that connects real HTTP/1.x requests to the existing in-process framework executor. It parses a bounded request, resolves the declared application route, constructs a Qorvexa request value, runs declared middleware and the selected handler, then serializes the resulting Qorvexa HTTP response.

Run the example locally:

```sh
cargo run -- serve examples/http_app.qvx examples/http_handlers.qvx
```

The development server listens on `127.0.0.1:3000` by default. Open `http://127.0.0.1:3000/` or `http://127.0.0.1:3000/health`. A different bind address can be supplied as the final argument:

```sh
cargo run -- serve examples/http_app.qvx examples/http_handlers.qvx 0.0.0.0:3000
```

The host currently supports GET, POST, PUT, PATCH and DELETE, one request per connection, UTF-8 request bodies up to 1 MiB, headers up to 16 KiB, a five-second socket timeout, duplicate Content-Length rejection, and explicit rejection of Transfer-Encoding until chunked framing is implemented. It returns 404 and 405 for route misses and does not expose interpreter error details to clients.

The second server milestone adds a bounded worker pool. Worker count is selected from available CPU parallelism and capped at eight; up to 128 accepted connections can wait in the bounded queue. This avoids unbounded thread creation and allows separate requests to execute concurrently. Startup validates every declared middleware and route handler before binding the listener. Handler responses are validated before serialization so invalid header values cannot be written onto the wire.

This remains an experimental development HTTP host, not a production-grade internet server. It closes every connection after one response and does not provide TLS, chunked transfer decoding, multipart parsing, graceful shutdown, configurable rate limiting, persistent service adapters, or authentication/session storage. Declared external application services are rejected until host lifecycle adapters are wired into this server. The current worker pool uses blocking OS threads; this is concurrent, but not yet an async I/O runtime. Put a hardened reverse proxy in front of it for experiments and do not expose it directly to untrusted public traffic. Parser boundary tests and a real local TCP request test exist; CI must pass before treating the implementation as verified.
