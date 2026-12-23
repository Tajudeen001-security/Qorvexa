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

This is now a standalone Android library module with Gradle settings, Android library configuration, and a manifest. The JNI symbols and opaque runtime-handle lifecycle are now implemented. The consuming app must package libqorvexa.so for its Android ABIs and provide the same component source used to build the accessibility snapshot. Semantic snapshot export and post-action refresh are implemented. After constructing the port, sink, and host view, call port.attachAccessibility(sink, hostView.qorvexaProvider). This installs a refresh callback and publishes the initial snapshot. Each successfully handled TalkBack action then refreshes the provider from the latest native frame. For host-driven layout or state changes that do not originate from an accessibility action, call port.publishAccessibilitySnapshot(hostView.qorvexaProvider) explicitly. Rust maps widget paths to deterministic positive virtual IDs and exports parent/child relationships, semantic roles, values, state flags, and host-relative bounds in a bounded versioned JSON snapshot. The Rust library has not been compiled for Android, and emulator build, app integration, and TalkBack device verification remain outstanding. Invalid state maps to Android's content-invalid flag, live-region modes map to Android live-region constants, and required state is exposed as a namespaced node extra for host-specific tooling. TalkBack behavior must be tested on an emulator or real device before claiming support.


## Minimal wiring example

```kotlin
val port = QorvexaJniNativeActionPort.create(componentSource, width, height)
    ?: error("Could not create Qorvexa session")
val sink = QorvexaNativeAccessibilityActionSink(port)
val hostView = QorvexaAccessibilityHostView(context, sink)
check(port.attachAccessibility(sink, hostView.qorvexaProvider)) {
    "Could not publish initial Qorvexa accessibility snapshot"
}

// After host-driven viewport/layout changes:
port.publishAccessibilitySnapshot(hostView.qorvexaProvider)

// When the screen is disposed:
port.close()
```

Keep session calls on the host's chosen UI/runtime thread. The native registry serializes access to each session, but it does not automatically marshal calls onto Android's main thread. The consuming view must also expose the provider through its normal Android accessibility host integration.


## Building the JNI libraries

The Android module now includes an on-demand native build task. On a machine with Rust/Cargo, `cargo-ndk`, the Android NDK, and the Android SDK installed, set `ANDROID_NDK_HOME` (or `ANDROID_NDK_ROOT`) and run from the repository root:

```bash
cargo install cargo-ndk
bash platform/android/build-native.sh
```

Or, from the Android Gradle project directory, run the Gradle task `buildQorvexaNative`. It invokes the same script and writes `libqorvexa.so` into the module's `src/main/jniLibs/<abi>/` folders for `arm64-v8a`, `armeabi-v7a`, `x86_64`, and `x86`. The task is deliberately not wired into every Gradle build, so Android Studio sync and ordinary Kotlin builds do not require Rust to be installed. The script checks that every expected ABI library was actually produced.

This repository change adds the reproducible build path; it does not mean the native binaries have already been built or checked in. Build and runtime verification still require a machine with the Android NDK and Rust toolchain.


### Viewport resize and rotation

The JNI action port exposes `resize(width, height, provider)`. Android hosts
should call it from the owning view's `onSizeChanged` callback after measuring
the view. It validates the logical dimensions, asks the native Qorvexa session
to recompute layout, and publishes refreshed accessibility bounds only when
the resize succeeds. Dimensions outside 1..4096 logical units are rejected;
a rejected resize leaves the last valid native viewport unchanged.

```kotlin
override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
    super.onSizeChanged(w, h, oldw, oldh)
    if (w > 0 && h > 0) {
        nativePort.resize(w.toFloat(), h.toFloat(), qorvexaProvider)
    }
}
```

The host remains responsible for calling this on the UI thread and for
redrawing its native surface. Native compilation and device rotation testing
remain outstanding.
