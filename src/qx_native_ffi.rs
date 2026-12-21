//! Versioned C ABI boundary for native Qorvexa accessibility hosts.
//!
//! The callback is synchronous. All pointers in an event are borrowed and are
//! valid only until the callback returns. Hosts must copy data they retain.

use std::ffi::c_void;
use crate::qx_ui::{QxAccessibilityAction, QxAccessibilityBridge, QxAccessibilityEvent, QxAccessibilityEventKind};

pub const QX_NATIVE_ACCESSIBILITY_ABI_VERSION: u32 = 1;
pub const QX_NATIVE_EVENT_FOCUSED: u32 = 1;
pub const QX_NATIVE_EVENT_FOCUS_CLEARED: u32 = 2;
pub const QX_NATIVE_EVENT_ACTIVATED: u32 = 3;
pub const QX_NATIVE_EVENT_VALUE_CHANGED: u32 = 4;


pub const QX_NATIVE_ACTION_FOCUS: u32 = 1;
pub const QX_NATIVE_ACTION_CLEAR_FOCUS: u32 = 2;
pub const QX_NATIVE_ACTION_ACTIVATE: u32 = 3;
pub const QX_NATIVE_ACTION_SET_TEXT: u32 = 4;
pub const QX_NATIVE_ACTION_SET_CHECKED: u32 = 5;
pub const QX_NATIVE_MAX_ACTION_PATH: usize = 1024;
pub const QX_NATIVE_MAX_ACTION_TEXT_BYTES: usize = 1_048_576;

/// Versioned action payload sent from a native host into Qorvexa.
/// All pointers are borrowed for the duration of the receiving call.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct QxNativeAccessibilityActionV1 {
    pub abi_version: u32,
    pub struct_size: u32,
    pub kind: u32,
    pub path: *const u64,
    pub path_len: usize,
    pub text_utf8: *const u8,
    pub text_len: usize,
    pub checked: u8,
}

/// Validate and decode a native action payload into a Qorvexa action.
/// # Safety
/// The payload must point to a readable structure. Its path and text pointers
/// must reference readable buffers of the stated lengths for this call.
/// Null is allowed only for zero length.
pub unsafe fn decode_native_accessibility_action_v1(
    payload: *const QxNativeAccessibilityActionV1,
) -> Result<(Vec<usize>, QxAccessibilityAction), String> {
    if payload.is_null() {
        return Err("native accessibility action is null".to_string());
    }
    // SAFETY: caller guarantees payload points to a readable structure.
    let action = unsafe { &*payload };
    if action.abi_version != QX_NATIVE_ACCESSIBILITY_ABI_VERSION {
        return Err("unsupported native accessibility ABI version".to_string());
    }
    if (action.struct_size as usize) < std::mem::size_of::<QxNativeAccessibilityActionV1>() {
        return Err("native accessibility action structure is truncated".to_string());
    }
    if action.path_len > QX_NATIVE_MAX_ACTION_PATH {
        return Err("native accessibility action path is too long".to_string());
    }
    if action.path_len > 0 && action.path.is_null() {
        return Err("native accessibility action path is null".to_string());
    }
    // SAFETY: caller guarantees the path buffer is valid for path_len entries.
    let raw_path = if action.path_len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(action.path, action.path_len) }
    };
    let mut path = Vec::with_capacity(raw_path.len());
    for index in raw_path {
        let index = usize::try_from(*index)
            .map_err(|_| "native accessibility path index is out of range".to_string())?;
        path.push(index);
    }
    let decoded = match action.kind {
        QX_NATIVE_ACTION_FOCUS => QxAccessibilityAction::Focus,
        QX_NATIVE_ACTION_CLEAR_FOCUS => {
            return Err("clear-focus is a host focus operation, not a widget action".to_string());
        }
        QX_NATIVE_ACTION_ACTIVATE => QxAccessibilityAction::Activate,
        QX_NATIVE_ACTION_SET_TEXT => {
            if action.text_len > QX_NATIVE_MAX_ACTION_TEXT_BYTES {
                return Err("native accessibility text is too long".to_string());
            }
            if action.text_len > 0 && action.text_utf8.is_null() {
                return Err("native accessibility text pointer is null".to_string());
            }
            // SAFETY: caller guarantees text buffer is valid for text_len bytes.
            let bytes = if action.text_len == 0 {
                &[][..]
            } else {
                unsafe { std::slice::from_raw_parts(action.text_utf8, action.text_len) }
            };
            let text = std::str::from_utf8(bytes)
                .map_err(|_| "native accessibility text is not valid UTF-8".to_string())?;
            QxAccessibilityAction::SetText(text.to_string())
        }
        QX_NATIVE_ACTION_SET_CHECKED => {
            if action.checked > 1 {
                return Err("native checked flag must be zero or one".to_string());
            }
            QxAccessibilityAction::SetChecked(action.checked == 1)
        }
        _ => return Err("unknown native accessibility action kind".to_string()),
    };
    Ok((path, decoded))
}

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


    fn action_payload(
        kind: u32,
        path: *const u64,
        path_len: usize,
        text: *const u8,
        text_len: usize,
        checked: u8,
    ) -> QxNativeAccessibilityActionV1 {
        QxNativeAccessibilityActionV1 {
            abi_version: QX_NATIVE_ACCESSIBILITY_ABI_VERSION,
            struct_size: std::mem::size_of::<QxNativeAccessibilityActionV1>() as u32,
            kind, path, path_len, text_utf8: text, text_len, checked,
        }
    }

    #[test]
    fn native_action_decoder_maps_all_supported_actions() {
        let path = [2u64, 4, 1];
        let text = "naïve".as_bytes();
        let cases = [
            (QX_NATIVE_ACTION_FOCUS, QxAccessibilityAction::Focus),
            (QX_NATIVE_ACTION_CLEAR_FOCUS, QxAccessibilityAction::ClearFocus),
            (QX_NATIVE_ACTION_ACTIVATE, QxAccessibilityAction::Activate),
            (QX_NATIVE_ACTION_SET_CHECKED, QxAccessibilityAction::SetChecked(true)),
        ];
        for (kind, expected) in cases {
            let payload = action_payload(kind, path.as_ptr(), path.len(), std::ptr::null(), 0, 1);
            let decoded = unsafe { decode_native_accessibility_action_v1(&payload) }.unwrap();
            assert_eq!(decoded.0, vec![2, 4, 1]);
            assert_eq!(decoded.1, expected);
        }
        let payload = action_payload(
            QX_NATIVE_ACTION_SET_TEXT, path.as_ptr(), path.len(),
            text.as_ptr(), text.len(), 0,
        );
        let decoded = unsafe { decode_native_accessibility_action_v1(&payload) }.unwrap();
        assert_eq!(decoded, (vec![2, 4, 1], QxAccessibilityAction::SetText("naïve".into())));
    }

    #[test]
    fn native_action_decoder_rejects_malformed_payloads() {
        let null_path = action_payload(QX_NATIVE_ACTION_FOCUS, std::ptr::null(), 1, std::ptr::null(), 0, 0);
        assert!(unsafe { decode_native_accessibility_action_v1(&null_path) }.is_err());

        let invalid_checked = action_payload(QX_NATIVE_ACTION_SET_CHECKED, std::ptr::null(), 0, std::ptr::null(), 0, 2);
        assert!(unsafe { decode_native_accessibility_action_v1(&invalid_checked) }.is_err());

        let invalid_utf8 = [0xffu8];
        let invalid_text = action_payload(
            QX_NATIVE_ACTION_SET_TEXT, std::ptr::null(), 0,
            invalid_utf8.as_ptr(), invalid_utf8.len(), 0,
        );
        assert!(unsafe { decode_native_accessibility_action_v1(&invalid_text) }.is_err());

        let mut truncated = action_payload(QX_NATIVE_ACTION_ACTIVATE, std::ptr::null(), 0, std::ptr::null(), 0, 0);
        truncated.struct_size = 4;
        assert!(unsafe { decode_native_accessibility_action_v1(&truncated) }.is_err());
    }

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
