# Qorvexa Android accessibility adapter

This source module contains the first Android-side adapter for Qorvexa's semantic UI tree.

## Integration contract

- QorvexaAccessibilityHostView exposes an AccessibilityNodeProvider.
- QorvexaAccessibilityProvider.submitSnapshot publishes virtual nodes with stable positive IDs, parent/child relationships, semantic roles, labels, values, descriptions, hints, state flags, widget paths, and host-relative bounds.
- QorvexaAccessibilityActionSink sends TalkBack actions back to the Qorvexa host: focus, clear focus, activate, set text, and set checkbox state.
- The native host must keep virtual IDs stable for a widget's lifetime and publish fresh snapshots after layout/state changes.
- Snapshot updates invalidate the host and notify Android that its accessibility content changed.

The action sink must marshal calls onto the Qorvexa runtime's owning thread. Connect it to the C ABI in include/qorvexa_accessibility_v1.h using JNI or another native bridge.

## Current limits

This is now a standalone Android library module with Gradle settings, Android library configuration, and a manifest. JNI implementation, integration into a consuming app, emulator build, and device verification are still outstanding. Invalid state maps to Android's content-invalid flag, live-region modes map to Android live-region constants, and required state is exposed as a namespaced node extra for host-specific tooling. TalkBack behavior must be tested on an emulator or real device before claiming support.
