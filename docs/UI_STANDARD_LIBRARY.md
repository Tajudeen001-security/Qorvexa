# Qorvexa standard UI library

Qorvexa includes its own platform-neutral component contracts. The initial
standard library is defined in `src/ui_library.rs` and uses the typed
component/property/slot model in `src/reactive.rs`.

## Initial components

- `QxButton`: label, disabled, busy, kind; leading and trailing slots.
- `QxCard`: optional title and elevation; header, content and footer slots.
- `QxNavigationBar`: optional title and back navigation; leading and actions slots.
- `QxTextInput`: value, placeholder, disabled and multiline; label, supporting,
  leading and trailing slots.
- `QxForm`: submit label and busy state; fields and actions slots.
- `QxStack`: direction and spacing; content slot.
- `QxScreen`: scrollable and safe-area behavior; content and overlay slots.

Properties have explicit types, defaults and required/optional status. Unknown
properties and slots are rejected by the existing component contract validator.
The library is not an adapter around HTML, CSS, React, Flutter, SwiftUI or
Android Views. Platform renderers will consume these contracts and realize the
same Qorvexa component semantics using their own backend implementations.

## Inspecting the library

Run:

```sh
qorvexa ui-library
```

## Current scope

This milestone establishes reusable component contracts and a discoverable
standard library. It does not yet add nested component syntax to `.qvx`, visual
renderers, native Android/iOS backends, or a production browser runtime. Those
are separate compiler/runtime milestones and must be implemented and tested
before their targets are called supported.
