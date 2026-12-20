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

Do not describe the whole public website as fully Qorvexa-native until those integration milestones are implemented and tested. The Qorvexa source is the language-owned starting point; the next milestone is a reproducible build step that compiles .qvx components and a browser adapter that connects Qorvexa state/events to rendered components without making HTML or JavaScript the source language.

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
