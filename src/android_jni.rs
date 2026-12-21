//! JNI entry points for Android-hosted Qorvexa UI sessions.
//!
//! Each handle owns one UI session. Calls are serialized through a registry
//! mutex; Android hosts should still invoke them from their chosen UI/runtime
//! thread so native view snapshots and session state stay ordered.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicI64, Ordering};

use jni::objects::{JClass, JLongArray, JString};
use jni::sys::{jboolean, jfloat, jint, jlong, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

use crate::qx_raster::QxRasterRenderer;
use crate::qx_ui::{
    lower_component, QxAccessibilityAction, QxLayoutConfig, QxRect, QxUiSession,
};
use crate::ui_dsl::parse_component_source;

static NEXT_HANDLE: AtomicI64 = AtomicI64::new(1);
static SESSIONS: OnceLock<Mutex<HashMap<i64, QxUiSession>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<i64, QxUiSession>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn bool_result(value: bool) -> jboolean {
    if value { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_dev_qorvexa_accessibility_QorvexaJniNativeActionPort_nativeCreateSession(
    mut env: JNIEnv,
    _class: JClass,
    source: JString,
    width: jfloat,
    height: jfloat,
) -> jlong {
    if !width.is_finite() || !height.is_finite()
        || width <= 0.0 || height <= 0.0 || width > 4096.0 || height > 4096.0 {
        return 0;
    }
    let source: String = match env.get_string(&source) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    if source.len() > 4 * 1024 * 1024 {
        return 0;
    }
    let component = match parse_component_source(&source) {
        Ok(component) => component,
        Err(_) => return 0,
    };
    let document = lower_component(&component);
    let viewport = QxRect { x: 0.0, y: 0.0, width, height };
    let session = match QxUiSession::new(document, viewport, QxLayoutConfig::default()) {
        Ok(session) => session,
        Err(_) => return 0,
    };
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    if handle <= 0 {
        return 0;
    }
    match sessions().lock() {
        Ok(mut registry) => {
            registry.insert(handle, session);
            handle as jlong
        }
        Err(_) => 0,
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_qorvexa_accessibility_QorvexaJniNativeActionPort_nativeDispatch(
    mut env: JNIEnv,
    _this: jni::objects::JObject,
    handle: jlong,
    kind: jint,
    path: JLongArray,
    text: JString,
    checked: jboolean,
) -> jboolean {
    if handle <= 0 { return JNI_FALSE; }
    let path_len = match env.get_array_length(&path) {
        Ok(length) if length >= 0 && length <= 1024 => length as usize,
        _ => return JNI_FALSE,
    };
    let mut raw_path = vec![0i64; path_len];
    if env.get_long_array_region(&path, 0, &mut raw_path).is_err() {
        return JNI_FALSE;
    }
    let mut widget_path = Vec::with_capacity(path_len);
    for index in raw_path {
        if index < 0 { return JNI_FALSE; }
        let Ok(index) = usize::try_from(index) else { return JNI_FALSE; };
        widget_path.push(index);
    }
    let action = match kind {
        1 => QxAccessibilityAction::Focus,
        2 => QxAccessibilityAction::ClearFocus,
        3 => QxAccessibilityAction::Activate,
        4 => {
            let value: String = match env.get_string(&text) {
                Ok(value) => value.into(),
                Err(_) => return JNI_FALSE,
            };
            if value.len() > 1_048_576 { return JNI_FALSE; }
            QxAccessibilityAction::SetText(value)
        }
        5 => match checked {
            JNI_FALSE => QxAccessibilityAction::SetChecked(false),
            JNI_TRUE => QxAccessibilityAction::SetChecked(true),
            _ => return JNI_FALSE,
        },
        _ => return JNI_FALSE,
    };
    let Ok(mut registry) = sessions().lock() else { return JNI_FALSE; };
    let Some(session) = registry.get_mut(&(handle as i64)) else { return JNI_FALSE; };
    let mut renderer = QxRasterRenderer::default();
    match session.dispatch_accessibility_action(&widget_path, action, &mut renderer) {
        Ok(handled) => bool_result(handled),
        Err(_) => JNI_FALSE,
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_qorvexa_accessibility_QorvexaJniNativeActionPort_nativeDestroySession(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if handle <= 0 { return; }
    if let Ok(mut registry) = sessions().lock() {
        registry.remove(&(handle as i64));
    }
}
