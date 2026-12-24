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


/// Update a live session's logical viewport after Android layout or rotation.
#[no_mangle]
pub extern "system" fn Java_dev_qorvexa_accessibility_QorvexaJniNativeActionPort_nativeResizeSession(
    _env: JNIEnv,
    _this: jni::objects::JObject,
    handle: jlong,
    width: jfloat,
    height: jfloat,
) -> jboolean {
    if handle <= 0 || !width.is_finite() || !height.is_finite()
        || width <= 0.0 || height <= 0.0 || width > 4096.0 || height > 4096.0 {
        return JNI_FALSE;
    }
    let Ok(mut registry) = sessions().lock() else { return JNI_FALSE; };
    let Some(session) = registry.get_mut(&(handle as i64)) else { return JNI_FALSE; };
    let viewport = QxRect { x: 0.0, y: 0.0, width, height };
    match session.resize(viewport) {
        Ok(()) => JNI_TRUE,
        Err(_) => JNI_FALSE,
    }
}


/// Minimal backend used to obtain the current semantic frame without drawing.
struct SnapshotBackend;

impl crate::qx_ui::QxRenderBackend for SnapshotBackend {
    fn submit_frame(&mut self, _frame: &crate::qx_ui::QxRenderFrame) -> Result<(), String> {
        Ok(())
    }
}

fn stable_virtual_id(path: &[usize]) -> Result<i32, String> {
    // FNV-1a over each path index in little-endian form. Keep IDs positive
    // and reserve Android's NO_ID (which is -1).
    let mut hash: u32 = 2_166_136_261;
    for index in path {
        let value = u64::try_from(*index).map_err(|_| "widget path index is too large")?;
        for byte in value.to_le_bytes() {
            hash ^= u32::from(byte);
            hash = hash.wrapping_mul(16_777_619);
        }
    }
    let id = (hash & 0x7fff_ffff) as i32;
    Ok(if id == 0 { 1 } else { id })
}

fn accessibility_snapshot_json(
    frame: &crate::qx_ui::QxRenderFrame,
) -> Result<String, String> {
    use crate::qx_ui::{AccessibilityRole, QxLiveRegion, QxRenderPrimitive};
    use std::collections::{HashMap, HashSet};

    if frame.accessibility_nodes.len() > 10_000 {
        return Err("accessibility snapshot exceeds 10000 nodes".into());
    }
    let mut ids = HashMap::new();
    let mut unique = HashSet::new();
    for node in &frame.accessibility_nodes {
        let id = stable_virtual_id(&node.path)?;
        if !unique.insert(id) {
            return Err("stable Android virtual ID collision".into());
        }
        ids.insert(node.path.clone(), id);
    }

    let commands = frame.commands.iter()
        .map(|command| (command.path.as_slice(), command))
        .collect::<HashMap<_, _>>();
    let mut output = Vec::with_capacity(frame.accessibility_nodes.len());
    for node in &frame.accessibility_nodes {
        let command = commands.get(node.path.as_slice())
            .ok_or_else(|| "accessibility node has no matching render command".to_string())?;
        let parent_path = if node.path.is_empty() {
            None
        } else {
            Some(&node.path[..node.path.len() - 1])
        };
        let parent_id = parent_path.and_then(|path| ids.get(path)).copied();
        let child_ids = frame.accessibility_nodes.iter()
            .filter(|candidate| candidate.path.len() == node.path.len() + 1
                && candidate.path.starts_with(&node.path))
            .filter_map(|candidate| ids.get(&candidate.path).copied())
            .collect::<Vec<_>>();
        let role = match node.role {
            AccessibilityRole::Application => "APPLICATION",
            AccessibilityRole::Group => "GROUP",
            AccessibilityRole::Button => "BUTTON",
            AccessibilityRole::Text => "TEXT",
            AccessibilityRole::TextInput => "TEXT_INPUT",
            AccessibilityRole::Checkbox => "CHECKBOX",
            AccessibilityRole::Image => "IMAGE",
            AccessibilityRole::Link => "LINK",
            AccessibilityRole::ProgressBar => "PROGRESS_BAR",
            AccessibilityRole::Separator => "SEPARATOR",
        };
        let live_region = match node.live_region {
            QxLiveRegion::Off => "OFF",
            QxLiveRegion::Polite => "POLITE",
            QxLiveRegion::Assertive => "ASSERTIVE",
        };
        let (clickable, checkable, checked, editable) = match &command.primitive {
            QxRenderPrimitive::Button { .. } => (true, false, false, false),
            QxRenderPrimitive::Checkbox { checked, .. } => (true, true, *checked, false),
            QxRenderPrimitive::TextInput { .. } => (false, false, false, true),
            QxRenderPrimitive::Link { .. } => (true, false, false, false),
            _ => (false, false, false, false),
        };
        let bounds = &command.bounds;
        output.push(serde_json::json!({
            "virtualId": ids[&node.path],
            "path": node.path,
            "parentVirtualId": parent_id,
            "childVirtualIds": child_ids,
            "role": role,
            "label": node.label,
            "value": node.value,
            "description": node.description,
            "hint": node.hint,
            "left": bounds.x.floor() as i32,
            "top": bounds.y.floor() as i32,
            "right": (bounds.x + bounds.width).ceil() as i32,
            "bottom": (bounds.y + bounds.height).ceil() as i32,
            "focusable": node.focusable,
            "focused": node.focused,
            "enabled": node.enabled,
            "clickable": clickable,
            "checkable": checkable,
            "checked": checked,
            "editable": editable,
            "password": false,
            "selected": false,
            "required": node.required,
            "invalid": node.invalid,
            "liveRegion": live_region
        }));
    }
    let json = serde_json::json!({
        "version": 1,
        "component": frame.component_name,
        "width": frame.viewport.width,
        "height": frame.viewport.height,
        "nodes": output
    });
    let encoded = serde_json::to_string(&json).map_err(|error| error.to_string())?;
    if encoded.len() > 4 * 1024 * 1024 {
        return Err("accessibility snapshot exceeds 4 MiB".into());
    }
    Ok(encoded)
}

#[no_mangle]
pub extern "system" fn Java_dev_qorvexa_accessibility_QorvexaJniNativeActionPort_nativeAccessibilitySnapshot(
    env: JNIEnv,
    _this: jni::objects::JObject,
    handle: jlong,
) -> jni::sys::jstring {
    if handle <= 0 { return std::ptr::null_mut(); }
    let Ok(mut registry) = sessions().lock() else { return std::ptr::null_mut(); };
    let Some(session) = registry.get_mut(&(handle as i64)) else { return std::ptr::null_mut(); };
    let mut backend = SnapshotBackend;
    let frame = match session.present(&mut backend) {
        Ok(frame) => frame,
        Err(_) => return std::ptr::null_mut(),
    };
    let json = match accessibility_snapshot_json(&frame) {
        Ok(json) => json,
        Err(_) => return std::ptr::null_mut(),
    };
    match env.new_string(json) {
        Ok(value) => value.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}
