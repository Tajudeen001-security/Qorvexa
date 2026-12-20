# Qorvexa Academy — first-party source

The Academy now has Qorvexa source files alongside its existing public website:

- academy_home.qvx — first-party Qorvexa component source for the Academy landing experience.
- academy_app.qvx — Qorvexa full-stack application and route declaration.

## Validate and inspect

Run these commands from the repository root:

```sh
cargo run -- ui-check website/qorvexa/academy_home.qvx
cargo run -- ui-tree website/qorvexa/academy_home.qvx
cargo run -- ui-html website/qorvexa/academy_home.qvx
cargo run -- ui-css-dark website/qorvexa/academy_home.qvx
cargo run -- app-check website/qorvexa/academy_app.qvx
```

The component uses the currently implemented Qorvexa UI DSL: typed state, nested surface/column/row layouts, text, buttons and click actions. The compiler can validate the component, lower its platform-neutral UI tree, and render its initial safe HTML/CSS representation.

## Integration status — read before deployment

This is a real Qorvexa source component and application declaration, but the current public Academy pages are still served by the existing HTML/CSS/JavaScript shell. The current UI compiler emits initial markup and the platform-neutral runtime can dispatch typed events, but a browser hydration/event adapter and full page composition system are not yet connected to the public site. The route declaration is a framework contract, not a deployed HTTP server.

Do not describe the whole public website as fully Qorvexa-native until those integration milestones are implemented and tested. The Qorvexa source is the language-owned starting point; the next milestone is a reproducible build step that compiles .qvx components and a browser adapter that connects Qorvexa state/events to rendered components without making HTML or JavaScript the source language.
