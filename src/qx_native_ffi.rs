//! Versioned C ABI boundary for native Qorvexa accessibility hosts.
//!
//! The callback is synchronous. All pointers in an event are borrowed and are
//! valid only until the callback returns. Hosts must copy data they retain.

use std::ffi::c_void;
use crate::qx_ui::{QxAccessibilityBridge, QxAccessibilityEvent, QxAccessibilityEventKind};

pub const QX_NATIVE_ACCESSIBILITY_ABI_VERSION: u32 = 1;
pub const QX_NATIVE_EVENT_FOCUSED: u32 = 1;
pub const QX_NATIVE_EVENT_FOCUS_CLEARED: u32 = 2;
pub const QX_NATIVE_EVENT_ACTIVATED: u32 = 3;
pub const QX_NATIVE_EVENT_VALUE_CHANGED: u32 = 4;

/// C-compatible event payload. Strings are UTF-8 byte slices and may contain
/// embedded NUL bytes. A null pointer with length zero represents no value.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct QxNativeAccessibilityEventV1 {
    pub abi_version: u32,
    pub struct_size: u32,
    pub kind: u32,
    pub path: *const u64,
    pub path_len: usize,
    pub label_utf8: *const u8,
    pub label_len: usize,
    pub value_utf8: *const u8,
    pub value_len: usize,
}

/// Native callback signature. Return zero for success and nonzero on failure.
pub type QxNativeAccessibilityCallback = unsafe extern "C" fn(
    user_data: *mut c_void,
    event: *const QxNativeAccessibilityEventV1,
) -> i32;

/// Adapter from the Qorvexa event queue to a host-provided C ABI callback.
pub struct QxNativeAccessibilityBridge {
    callback: QxNativeAccessibilityCallback,
    user_data: *mut c_void,
}

impl QxNativeAccessibilityBridge {
    /// Construct a callback bridge.
    ///
    /// # Safety
    /// user_data must remain valid whenever callback is invoked. The callback
    /// must obey the event's borrowed-pointer lifetime and must not unwind
    /// across the C ABI boundary.
    pub unsafe fn new(callback: QxNativeAccessibilityCallback, user_data: *mut c_void) -> Self {
        Self { callback, user_data }
    }
}

impl QxAccessibilityBridge for QxNativeAccessibilityBridge {
    fn publish(&mut self, event: &QxAccessibilityEvent) -> Result<(), String> {
        let path: Vec<u64> = event.path.iter().map(|index| *index as u64).collect();
        let label = event.label.as_deref().unwrap_or("").as_bytes();
        let value = event.value.as_deref().unwrap_or("").as_bytes();
        let kind = match event.kind {
            QxAccessibilityEventKind::Focused => QX_NATIVE_EVENT_FOCUSED,
            QxAccessibilityEventKind::FocusCleared => QX_NATIVE_EVENT_FOCUS_CLEARED,
            QxAccessibilityEventKind::Activated => QX_NATIVE_EVENT_ACTIVATED,
            QxAccessibilityEventKind::ValueChanged => QX_NATIVE_EVENT_VALUE_CHANGED,
        };
        let payload = QxNativeAccessibilityEventV1 {
            abi_version: QX_NATIVE_ACCESSIBILITY_ABI_VERSION,
            struct_size: std::mem::size_of::<QxNativeAccessibilityEventV1>() as u32,
            kind,
            path: if path.is_empty() { std::ptr::null() } else { path.as_ptr() },
            path_len: path.len(),
            label_utf8: if event.label.is_none() { std::ptr::null() } else { label.as_ptr() },
            label_len: if event.label.is_none() { 0 } else { label.len() },
            value_utf8: if event.value.is_none() { std::ptr::null() } else { value.as_ptr() },
            value_len: if event.value.is_none() { 0 } else { value.len() },
        };
        // SAFETY: pointers reference local buffers alive for this synchronous call.
        let status = unsafe { (self.callback)(self.user_data, &payload) };
        if status == 0 { Ok(()) } else {
            Err(format!("native accessibility callback returned status {status}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_event_kind_numbers_are_stable() {
        assert_eq!(QX_NATIVE_EVENT_FOCUSED, 1);
        assert_eq!(QX_NATIVE_EVENT_FOCUS_CLEARED, 2);
        assert_eq!(QX_NATIVE_EVENT_ACTIVATED, 3);
        assert_eq!(QX_NATIVE_EVENT_VALUE_CHANGED, 4);
        assert_eq!(QX_NATIVE_ACCESSIBILITY_ABI_VERSION, 1);
    }

    #[test]
    fn native_event_layout_is_c_compatible() {
        assert_eq!(std::mem::align_of::<QxNativeAccessibilityEventV1>(), std::mem::align_of::<usize>());
        assert!(std::mem::size_of::<QxNativeAccessibilityEventV1>() >= 12 + 6 * std::mem::size_of::<usize>());
    }
}
