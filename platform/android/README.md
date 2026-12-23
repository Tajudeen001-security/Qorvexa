# Qorvexa Android accessibility adapter

This source module contains the first Android-side adapter for Qorvexa's semantic UI tree.

## Integration contract

- QorvexaAccessibilityHostView exposes an AccessibilityNodeProvider.
- QorvexaAccessibilityProvider.submitSnapshot publishes virtual nodes with stable positive IDs, parent/child relationships, semantic roles, labels, values, descriptions, hints, state flags, widget paths, and host-relative bounds.
- QorvexaAccessibilityActionSink sends TalkBack actions back to the Qorvexa host: focus, clear focus, activate, set text, and set checkbox state.
- The native host must keep virtual IDs stable for a widget's lifetime and publish fresh snapshots after layout/state changes.
- Snapshot updates invalidate the host and notify Android that its accessibility content changed.

The action sink must marshal calls onto the Qorvexa runtime's owning thread. QorvexaNativeAccessibilityActionSink adapts Android actions to QorvexaNativeActionPort. QorvexaJniNativeActionPort is the concrete JNI implementation: create it with QorvexaJniNativeActionPort.create(source, width, height), then pass it to QorvexaAccessibilityProvider. The Rust nativeCreateSession entry point parses the component source and creates a QxUiSession; nativeDispatch routes the five action IDs into that live session; nativeDestroySession releases the handle. Calls are serialized by the native session registry. The versioned C ABI action decoder remains available for non-JNI hosts.

## Current limits

This is now a standalone Android library module with Gradle settings, Android library configuration, and a manifest. The JNI symbols and opaque runtime-handle lifecycle are now implemented. The consuming app must package libqorvexa.so for its Android ABIs and provide the same component source used to build the accessibility snapshot. Semantic snapshot export is implemented: call QorvexaJniNativeActionPort.publishAccessibilitySnapshot(provider) after session creation and after each successful action or layout/state change. Rust builds the current frame, maps widget paths to deterministic positive virtual IDs, includes parent/child relationships, semantic roles, state flags, and host-relative bounds, then returns a bounded versioned JSON snapshot for the Kotlin adapter. Snapshot publication is explicit rather than automatic so the host controls its UI-thread refresh timing. The Rust library has not been compiled for Android, and emulator build, app integration, and TalkBack device verification remain outstanding. Invalid state maps to Android's content-invalid flag, live-region modes map to Android live-region constants, and required state is exposed as a namespaced node extra for host-specific tooling. TalkBack behavior must be tested on an emulator or real device before claiming support.
