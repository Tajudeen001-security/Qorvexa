# Qorvexa Android accessibility adapter

This source module contains the first Android-side adapter for Qorvexa's semantic UI tree.

## Integration contract

- QorvexaAccessibilityHostView exposes an AccessibilityNodeProvider.
- QorvexaAccessibilityProvider.submitSnapshot publishes virtual nodes with stable positive IDs, parent/child relationships, semantic roles, labels, values, descriptions, hints, state flags, widget paths, and host-relative bounds.
- QorvexaAccessibilityActionSink sends TalkBack actions back to the Qorvexa host: focus, clear focus, activate, set text, and set checkbox state.
- The native host must keep virtual IDs stable for a widget's lifetime and publish fresh snapshots after layout/state changes.
- Snapshot updates invalidate the host and notify Android that its accessibility content changed.

The action sink must marshal calls onto the Qorvexa runtime's owning thread. QorvexaNativeAccessibilityActionSink now adapts Android actions to a typed QorvexaNativeActionPort. Implement that port with JNI or another native transport, encode the versioned QxNativeAccessibilityActionV1 payload from include/qorvexa_accessibility_v1.h, and pass it through decode_native_accessibility_action_v1 before dispatching it to QxUiSession::dispatch_accessibility_action. The Rust decoder validates ABI version, structure size, path length, null pointers, UTF-8 text and Boolean flags. Clear-focus is represented as an explicit Qorvexa action.

## Current limits

This is now a standalone Android library module with Gradle settings, Android library configuration, and a manifest. The typed Kotlin-to-native port and Rust action decoder are present, but the concrete JNI implementation, runtime-handle ownership, integration into a consuming app, emulator build, and device verification are still outstanding. Invalid state maps to Android's content-invalid flag, live-region modes map to Android live-region constants, and required state is exposed as a namespaced node extra for host-specific tooling. TalkBack behavior must be tested on an emulator or real device before claiming support.
