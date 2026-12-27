//! Qorvexa's platform-neutral frontend representation and reactive UI runtime.
//!
//! This is the language-owned UI model. Platform backends consume this tree
//! directly; HTML/CSS are optional adapters, never the source of truth.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;

use crate::form_validation::{validate_form, FieldRules, FormErrors, FormValues};
use crate::qx_text::{QxTextLayout, QxTextLayoutMetrics};
use std::fmt;

use crate::ui_dsl::{Component, UiElement, UiLayoutKind, UiLiteral, UiLiteralOrBinding};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QxValue {
    Integer(i64),
    Boolean(bool),
    String(String),
    Binding(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetKind { Surface, Button, Text, Image, TextInput, Checkbox, Badge, Avatar, Divider, Link, Progress }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode { Flow, Row, Column, Overlay, Card, Grid, Scroll }

/// A rectangle in logical, device-independent UI coordinates.
/// A measured intrinsic size in logical UI units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QxSize {
    pub width: f32,
    pub height: f32,
}
/// A bounded virtual-list model for large feeds, inboxes and data tables.
/// It computes the small visible row window without allocating one widget per item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QxVirtualListConfig {
    pub total_count: usize,
    pub row_height: f32,
    pub viewport_height: f32,
    pub scroll_offset: f32,
    pub overscan: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QxVirtualListWindow {
    pub start: usize,
    pub end: usize,
    pub total_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QxVirtualListItemGeometry {
    pub index: usize,
    pub y: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QxVirtualList {
    config: QxVirtualListConfig,
}

impl QxVirtualList {
    pub const MAX_ITEMS: usize = 1_000_000;

    pub fn new(total_count: usize, row_height: f32, viewport_height: f32, overscan: usize) -> Result<Self, QxUiError> {
        if total_count > Self::MAX_ITEMS {
            return Err(QxUiError("virtual list exceeds the maximum item count".into()));
        }
        if !row_height.is_finite() || row_height <= 0.0 {
            return Err(QxUiError("virtual list row height must be finite and greater than zero".into()));
        }
        if !viewport_height.is_finite() || viewport_height < 0.0 {
            return Err(QxUiError("virtual list viewport height must be finite and non-negative".into()));
        }
        let mut value = Self {
            config: QxVirtualListConfig {
                total_count, row_height, viewport_height, scroll_offset: 0.0, overscan: overscan.min(100),
            },
        };
        value.set_scroll_offset(0.0)?;
        Ok(value)
    }

    pub fn config(&self) -> QxVirtualListConfig { self.config }

    pub fn set_total_count(&mut self, total_count: usize) -> Result<(), QxUiError> {
        if total_count > Self::MAX_ITEMS {
            return Err(QxUiError("virtual list exceeds the maximum item count".into()));
        }
        self.config.total_count = total_count;
        self.set_scroll_offset(self.config.scroll_offset)
    }

    pub fn set_viewport_height(&mut self, viewport_height: f32) -> Result<(), QxUiError> {
        if !viewport_height.is_finite() || viewport_height < 0.0 {
            return Err(QxUiError("virtual list viewport height must be finite and non-negative".into()));
        }
        self.config.viewport_height = viewport_height;
        self.set_scroll_offset(self.config.scroll_offset)
    }

    pub fn set_scroll_offset(&mut self, scroll_offset: f32) -> Result<(), QxUiError> {
        if !scroll_offset.is_finite() {
            return Err(QxUiError("virtual list scroll offset must be finite".into()));
        }
        let content_height = self.config.total_count as f64 * self.config.row_height as f64;
        let max_offset = (content_height - self.config.viewport_height as f64).max(0.0);
        self.config.scroll_offset = (scroll_offset.max(0.0) as f64).min(max_offset) as f32;
        Ok(())
    }

    pub fn window(&self) -> QxVirtualListWindow {
        let first_visible = (self.config.scroll_offset / self.config.row_height).floor() as usize;
        let visible_count = (self.config.viewport_height / self.config.row_height).ceil() as usize;
        let start = first_visible.saturating_sub(self.config.overscan);
        let end = first_visible.saturating_add(visible_count)
            .saturating_add(self.config.overscan)
            .min(self.config.total_count);
        QxVirtualListWindow { start: start.min(self.config.total_count), end, total_count: self.config.total_count }
    }

    /// Return viewport-relative row geometry. The index must be in range.
    pub fn item_geometry(&self, index: usize) -> Result<QxVirtualListItemGeometry, QxUiError> {
        if index >= self.config.total_count {
            return Err(QxUiError("virtual list item index is out of range".into()));
        }
        Ok(QxVirtualListItemGeometry {
            index,
            y: index as f32 * self.config.row_height - self.config.scroll_offset,
            height: self.config.row_height,
        })
    }
}


/// Deterministic fallback text metrics. Native renderers can supply measured
/// sizes from their actual font engine through the intrinsic_sizes layout map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QxTextMetrics {
    pub glyph_advance: f32,
    pub line_height: f32,
    pub max_width: Option<f32>,
}

/// Measure text using a predictable glyph-advance model with explicit newlines
/// and optional width-based wrapping. This is a layout estimate, not shaping.
pub fn measure_text(text: &str, metrics: QxTextMetrics) -> Result<QxSize, QxUiError> {
    if !metrics.glyph_advance.is_finite() || metrics.glyph_advance <= 0.0
        || !metrics.line_height.is_finite() || metrics.line_height <= 0.0
        || metrics.max_width.is_some_and(|width| !width.is_finite() || width <= 0.0)
    {
        return Err(QxUiError("text metrics must be finite and positive".into()));
    }
    let max_columns = metrics.max_width.map(|width| (width / metrics.glyph_advance).floor().max(1.0) as usize);
    let mut lines = 0usize;
    let mut widest = 0usize;
    for line in text.split('\n') {
        let columns = line.chars().count();
        let wrapped_lines = max_columns.map(|limit| (columns.max(1) + limit - 1) / limit).unwrap_or(1);
        lines += wrapped_lines;
        widest = widest.max(columns.min(max_columns.unwrap_or(usize::MAX)));
    }
    Ok(QxSize {
        width: widest as f32 * metrics.glyph_advance,
        height: lines.max(1) as f32 * metrics.line_height,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QxRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Geometry assigned to one widget. Paths are child indexes from the root.
#[derive(Debug, Clone, PartialEq)]
pub struct QxLayoutBox {
    pub path: Vec<usize>,
    pub bounds: QxRect,
}

/// Result of laying out a complete UI document in a logical viewport.
#[derive(Debug, Clone, PartialEq)]
pub struct QxLayoutResult {
    pub viewport: QxRect,
    pub boxes: Vec<QxLayoutBox>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QxMainAlignment { Start, Center, End, SpaceBetween }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QxCrossAlignment { Stretch, Start, Center, End }

/// Shared logical layout policy for a complete Qorvexa layout pass.
#[derive(Debug, Clone, PartialEq)]
pub struct QxLayoutConfig {
    pub padding: f32,
    pub gap: f32,
    pub main_alignment: QxMainAlignment,
    pub cross_alignment: QxCrossAlignment,
    /// Optional fixed cross-axis size; `None` stretches to the available space.
    pub cross_size: Option<f32>,
    /// Optional fixed size along the row/column direction.
    pub main_size: Option<f32>,
    /// Per-container flex weights, keyed by the container's child-index path.
    pub flex_weights: BTreeMap<Vec<usize>, Vec<f32>>,
    /// Optional host-measured intrinsic sizes, keyed by widget child-index path.
    pub intrinsic_sizes: BTreeMap<Vec<usize>, QxSize>,
}

impl Default for QxLayoutConfig {
    fn default() -> Self {
        Self {
            padding: 0.0,
            gap: 8.0,
            main_alignment: QxMainAlignment::Start,
            cross_alignment: QxCrossAlignment::Stretch,
            cross_size: None,
            main_size: None,
            flex_weights: BTreeMap::new(),
            intrinsic_sizes: BTreeMap::new(),
        }
    }
}

/// Calculate layout using the standard Qorvexa spacing policy.
pub fn layout_document(document: &QxUiDocument, viewport: QxRect) -> Result<QxLayoutResult, QxUiError> {
    layout_document_with_config(document, viewport, QxLayoutConfig::default())
}

/// A responsive layout rule activated at or above a viewport width.
#[derive(Debug, Clone, PartialEq)]
pub struct QxResponsiveBreakpoint {
    pub min_width: f32,
    pub config: QxLayoutConfig,
}

/// Select the matching breakpoint with the greatest minimum width, then lay
/// out the document. Rules are independent of platform pixel density.
pub fn layout_document_responsive(
    document: &QxUiDocument,
    viewport: QxRect,
    base: QxLayoutConfig,
    breakpoints: &[QxResponsiveBreakpoint],
) -> Result<QxLayoutResult, QxUiError> {
    if breakpoints.iter().any(|rule| !rule.min_width.is_finite() || rule.min_width < 0.0) {
        return Err(QxUiError("responsive breakpoint widths must be finite and non-negative".into()));
    }
    let selected = breakpoints.iter()
        .filter(|rule| viewport.width >= rule.min_width)
        .max_by(|left, right| left.min_width.total_cmp(&right.min_width))
        .map(|rule| rule.config.clone())
        .unwrap_or(base);
    layout_document_with_config(document, viewport, selected)
}

/// Calculate deterministic device-independent geometry with explicit padding,
/// gaps, main-axis distribution, and cross-axis alignment.
pub fn layout_document_with_config(
    document: &QxUiDocument,
    viewport: QxRect,
    config: QxLayoutConfig,
) -> Result<QxLayoutResult, QxUiError> {
    if !viewport.x.is_finite() || !viewport.y.is_finite()
        || !viewport.width.is_finite() || !viewport.height.is_finite()
        || viewport.width < 0.0 || viewport.height < 0.0
    {
        return Err(QxUiError("layout viewport must contain finite coordinates and non-negative dimensions".into()));
    }
    if !config.padding.is_finite() || config.padding < 0.0
        || !config.gap.is_finite() || config.gap < 0.0
        || config.cross_size.is_some_and(|size| !size.is_finite() || size < 0.0)
        || config.main_size.is_some_and(|size| !size.is_finite() || size < 0.0)
    {
        return Err(QxUiError("layout padding and gap must be finite and non-negative".into()));
    }
    if config.intrinsic_sizes.values().any(|size| {
        !size.width.is_finite() || !size.height.is_finite() || size.width < 0.0 || size.height < 0.0
    }) {
        return Err(QxUiError("intrinsic sizes must be finite and non-negative".into()));
    }
    let mut boxes = Vec::new();
    layout_widget(&document.root, viewport, &config, &mut Vec::new(), &mut boxes)?;
    Ok(QxLayoutResult { viewport, boxes })
}

fn layout_widget(
    widget: &QxWidget,
    bounds: QxRect,
    config: &QxLayoutConfig,
    path: &mut Vec<usize>,
    output: &mut Vec<QxLayoutBox>,
) -> Result<(), QxUiError> {
    output.push(QxLayoutBox { path: path.clone(), bounds });
    let inner = QxRect {
        x: bounds.x + config.padding,
        y: bounds.y + config.padding,
        width: (bounds.width - config.padding * 2.0).max(0.0),
        height: (bounds.height - config.padding * 2.0).max(0.0),
    };
    let count = widget.children.len();
    if count == 0 { return Ok(()); }

    if widget.layout == LayoutMode::Overlay {
        for (index, child) in widget.children.iter().enumerate() {
            path.push(index);
            layout_widget(child, inner, config, path, output)?;
            path.pop();
        }
        return Ok(());
    }

    if widget.layout == LayoutMode::Grid {
        let columns = 2usize.min(count);
        let rows = (count + columns - 1) / columns;
        let cell_width = (inner.width - config.gap * columns.saturating_sub(1) as f32) / columns as f32;
        let cell_height = (inner.height - config.gap * rows.saturating_sub(1) as f32) / rows as f32;
        if !cell_width.is_finite() || !cell_height.is_finite() || cell_width < 0.0 || cell_height < 0.0 {
            return Err(QxUiError("grid geometry is invalid".into()));
        }
        for (index, child) in widget.children.iter().enumerate() {
            let column = index % columns;
            let row = index / columns;
            let child_bounds = QxRect {
                x: inner.x + column as f32 * (cell_width + config.gap),
                y: inner.y + row as f32 * (cell_height + config.gap),
                width: cell_width,
                height: cell_height,
            };
            path.push(index);
            layout_widget(child, child_bounds, config, path, output)?;
            path.pop();
        }
        return Ok(());
    }

    let horizontal = widget.layout == LayoutMode::Row;
    let extent = if horizontal { inner.width } else { inner.height };
    let cross_extent = if horizontal { inner.height } else { inner.width };
    let gaps = config.gap * count.saturating_sub(1) as f32;
    let available = (extent - gaps).max(0.0);
    let weights = config.flex_weights.get(path);
    if let Some(weights) = weights {
        if weights.len() != count || weights.iter().any(|weight| !weight.is_finite() || *weight <= 0.0) {
            return Err(QxUiError(format!("invalid flex weights for layout path {:?}", path)));
        }
    }
    let weight_total = weights.map(|items| items.iter().sum::<f32>()).unwrap_or(0.0);
    if !weight_total.is_finite() {
        return Err(QxUiError("flex weight total must be finite".into()));
    }
    let intrinsic_main: Vec<Option<f32>> = (0..count).map(|index| {
        let mut child_path = path.clone();
        child_path.push(index);
        config.intrinsic_sizes.get(&child_path).map(|size| if horizontal { size.width } else { size.height })
    }).collect();
    let sizes: Vec<f32> = if let Some(items) = weights {
        (0..count).map(|index| available * items[index] / weight_total).collect()
    } else if let Some(fixed) = config.main_size {
        vec![fixed.min(extent); count]
    } else {
        let fixed_total = intrinsic_main.iter().flatten().sum::<f32>();
        let flexible_count = intrinsic_main.iter().filter(|size| size.is_none()).count();
        let flexible_slot = if flexible_count == 0 { 0.0 } else {
            (available - fixed_total).max(0.0) / flexible_count as f32
        };
        intrinsic_main.iter().map(|size| size.unwrap_or(flexible_slot)).collect()
    };
    let used = sizes.iter().sum::<f32>() + gaps;
    let leading = match config.main_alignment {
        QxMainAlignment::Start | QxMainAlignment::SpaceBetween => 0.0,
        QxMainAlignment::Center => (extent - used).max(0.0) / 2.0,
        QxMainAlignment::End => (extent - used).max(0.0),
    };
    let effective_gap = if config.main_alignment == QxMainAlignment::SpaceBetween && count > 1 {
        config.gap + (extent - sizes.iter().sum::<f32>() - gaps).max(0.0) / (count - 1) as f32
    } else { config.gap };

    for (index, child) in widget.children.iter().enumerate() {
        let main_offset = leading + sizes.iter().take(index).sum::<f32>() + effective_gap * index as f32;
        let child_main = sizes[index];
        let mut child_path = path.clone();
        child_path.push(index);
        let intrinsic = config.intrinsic_sizes.get(&child_path);
        let intrinsic_cross = intrinsic.map(|size| if horizontal { size.height } else { size.width });
        let child_cross = if config.cross_alignment == QxCrossAlignment::Stretch {
            cross_extent
        } else {
            config.cross_size.or(intrinsic_cross).unwrap_or(cross_extent).min(cross_extent)
        };
        let cross_offset = match config.cross_alignment {
            QxCrossAlignment::Stretch | QxCrossAlignment::Start => 0.0,
            QxCrossAlignment::Center => (cross_extent - child_cross) / 2.0,
            QxCrossAlignment::End => cross_extent - child_cross,
        };
        let child_bounds = if horizontal {
            QxRect { x: inner.x + main_offset, y: inner.y + cross_offset, width: child_main, height: child_cross }
        } else {
            QxRect { x: inner.x + cross_offset, y: inner.y + main_offset, width: child_cross, height: child_main }
        };
        path.push(index);
        layout_widget(child, child_bounds, config, path, output)?;
        path.pop();
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessibilityRole { Application, Group, Button, Text, TextInput, Checkbox, Image, Link, ProgressBar, Separator }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxAccessibility {
    pub role: AccessibilityRole,
    pub label: Option<String>,
    pub description: Option<String>,
    pub hint: Option<String>,
    pub required: bool,
    pub invalid: bool,
    pub live_region: QxLiveRegion,
    pub focusable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QxLiveRegion {
    #[default]
    Off,
    Polite,
    Assertive,
}

impl Default for QxAccessibility {
    fn default() -> Self {
        Self {
            role: AccessibilityRole::Group,
            label: None,
            description: None,
            hint: None,
            required: false,
            invalid: false,
            live_region: QxLiveRegion::Off,
            focusable: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxWidget {
    pub kind: WidgetKind,
    pub layout: LayoutMode,
    pub role: &'static str,
    pub accessibility: QxAccessibility,
    pub value: Option<QxValue>,
    pub children: Vec<QxWidget>,
    pub event_bindings: Vec<QxEventBinding>,
}

/// Normalized keyboard keys supplied by native desktop/mobile hosts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QxKey {
    Character(String), Tab, Enter, Escape, Backspace, Delete,
    ArrowLeft, ArrowRight, ArrowUp, ArrowDown, Home, End,
    A, C, X, V, Z, Y,
}

/// Modifier state for a normalized Qorvexa keyboard event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QxKeyModifiers {
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Host integration point for Android, iOS, and desktop accessibility APIs.
pub trait QxAccessibilityBridge {
    fn publish(&mut self, event: &QxAccessibilityEvent) -> Result<(), String>;
}

/// Actions exposed to native assistive-technology adapters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QxAccessibilityAction {
    Focus,
    ClearFocus,
    Activate,
    SetText(String),
    SetChecked(bool),
}

/// Semantic notifications for host screen-reader/event bridges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QxAccessibilityEventKind { Focused, FocusCleared, Activated, ValueChanged }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxAccessibilityEvent {
    pub kind: QxAccessibilityEventKind,
    pub path: Vec<usize>,
    pub label: Option<String>,
    pub value: Option<String>,
}

/// A single host key event. Platform adapters translate native key codes
/// and platform command shortcuts into this stable representation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxKeyEvent {
    pub key: QxKey,
    pub modifiers: QxKeyModifiers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QxEventKind { Activate, Input, Change, Submit }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxEventBinding {
    pub event: QxEventKind,
    pub state_name: String,
    pub operation: QxStateOperation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QxStateOperation {
    Set(QxValue),
    SetFromEvent,
    Increment(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxStateDefinition {
    pub name: String,
    pub initial: QxValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxUiDocument {
    pub component_name: String,
    pub states: Vec<QxStateDefinition>,
    pub form_rules: BTreeMap<String, FieldRules>,
    pub root: QxWidget,
}

/// Host-independent lifecycle for a submitted Qorvexa form. Network execution
/// belongs to the platform/server adapter; this state records its outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QxSubmissionStatus {
    Idle,
    Rejected,
    Ready,
    Submitting,
    Succeeded,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxUiError(pub String);

impl fmt::Display for QxUiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
}

impl std::error::Error for QxUiError {}

/// A running instance of a platform-neutral Qorvexa UI document.
/// Event dispatch and binding resolution happen before a platform adapter
/// receives the updated tree, so native/browser hosts share identical semantics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxUiRuntime {
    document: QxUiDocument,
    state: HashMap<String, QxValue>,
    form_errors: FormErrors,
    submission_status: QxSubmissionStatus,
}

impl QxUiRuntime {
    pub fn new(document: QxUiDocument) -> Result<Self, QxUiError> {
        let mut state = HashMap::new();
        for definition in &document.states {
            if state.insert(definition.name.clone(), definition.initial.clone()).is_some() {
                return Err(QxUiError(format!("state '{}' is declared more than once", definition.name)));
            }
        }
        validate_widget(&document.root, &state)?;
        Ok(Self { document, state, form_errors: FormErrors::new(), submission_status: QxSubmissionStatus::Idle })
    }

    pub fn component_name(&self) -> &str { &self.document.component_name }

    pub fn state(&self, name: &str) -> Option<&QxValue> { self.state.get(name) }

    /// Dispatch an event to a direct child of the component root.
    pub fn dispatch(&mut self, element_index: usize, event: QxEventKind) -> Result<usize, QxUiError> {
        self.dispatch_path(&[element_index], event)
    }

    /// Dispatch an event to a nested widget using child indexes from the root.
    /// The full event is applied atomically, even when the target is deeply nested.
    pub fn dispatch_path(&mut self, path: &[usize], event: QxEventKind) -> Result<usize, QxUiError> {
        self.dispatch_path_with_value(path, event, None)
    }

    /// Dispatch a control event with its typed input payload.
    pub fn dispatch_path_with_value(&mut self, path: &[usize], event: QxEventKind, event_value: Option<QxValue>) -> Result<usize, QxUiError> {
        if path.is_empty() {
            return Err(QxUiError("UI event path cannot be empty".into()));
        }
        let mut widget = &self.document.root;
        for index in path {
            widget = widget.children.get(*index)
                .ok_or_else(|| QxUiError(format!("UI element path index {index} is out of range")))?;
        }
        let bindings = widget.event_bindings.iter()
            .filter(|binding| binding.event == event)
            .cloned()
            .collect::<Vec<_>>();
        let mut candidate = self.state.clone();
        let mut applied = 0;
        for binding in bindings {
            let current = candidate.get(&binding.state_name).cloned()
                .ok_or_else(|| QxUiError(format!("event references unknown state '{}'", binding.state_name)))?;
            let next = match binding.operation {
                QxStateOperation::Set(value) => {
                    if !same_value_type(&current, &value) {
                        return Err(QxUiError(format!("event assignment type does not match state '{}'", binding.state_name)));
                    }
                    value
                }
                QxStateOperation::SetFromEvent => {
                    let value = event_value.clone().ok_or_else(|| QxUiError("event requires a value payload".into()))?;
                    if !same_value_type(&current, &value) {
                        return Err(QxUiError(format!("event value type does not match state '{}'", binding.state_name)));
                    }
                    value
                }
                QxStateOperation::Increment(amount) => match current {
                    QxValue::Integer(value) => QxValue::Integer(value.checked_add(amount)
                        .ok_or_else(|| QxUiError(format!("integer state '{}' overflowed", binding.state_name)))?),
                    _ => return Err(QxUiError(format!("increment requires integer state '{}'", binding.state_name))),
                },
            };
            candidate.insert(binding.state_name, next);
            applied += 1;
        }
        self.state = candidate;
        for binding in widget.event_bindings.iter().filter(|binding| binding.event == event) {
            self.form_errors.remove(&binding.state_name);
        }
        if applied > 0 {
            self.submission_status = QxSubmissionStatus::Idle;
        }
        Ok(applied)
    }

    /// Return a platform-neutral tree with all state bindings resolved.
    pub fn resolved_document(&self) -> Result<QxUiDocument, QxUiError> {
        let mut document = self.document.clone();
        for definition in &mut document.states {
            if let Some(value) = self.state.get(&definition.name) {
                definition.initial = value.clone();
            }
        }
        resolve_widget(&mut document.root, &self.state)?;
        Ok(document)
    }

    /// Validate the current string states as a form submission.
    /// Invalid submissions are rejected and their field errors remain available
    /// to every platform adapter through form_errors().
    pub fn validate_submission(&mut self, rules: &BTreeMap<String, FieldRules>) -> Result<bool, QxUiError> {
        for name in rules.keys() {
            match self.state.get(name) {
                Some(QxValue::String(_)) => {}
                Some(_) => return Err(QxUiError(format!("form field '{name}' must bind to string state"))),
                None => return Err(QxUiError(format!("form validation references unknown state '{name}'"))),
            }
        }
        let values: FormValues = rules.keys().filter_map(|name| {
            self.state.get(name).and_then(|value| match value {
                QxValue::String(text) => Some((name.clone(), text.clone())),
                _ => None,
            })
        }).collect();
        self.form_errors = validate_form(rules, &values);
        Ok(self.form_errors.is_empty())
    }

    /// Validate using rules declared directly in the Qorvexa component source.
    /// This is the standard form submission entry point for platform hosts.
    pub fn submit_form(&mut self) -> Result<bool, QxUiError> {
        let rules = self.document.form_rules.clone();
        let valid = self.validate_submission(&rules)?;
        self.submission_status = if valid { QxSubmissionStatus::Ready } else { QxSubmissionStatus::Rejected };
        Ok(valid)
    }

    /// Current lifecycle state. `Ready` means validation passed and the host
    /// may now perform the actual application/network action.
    pub fn submission_status(&self) -> &QxSubmissionStatus { &self.submission_status }

    /// Validate a form and await a host-provided application action. The host
    /// may call the Qorvexa HTTP client from this closure. Qorvexa tracks the
    /// Submitting state while the future is pending and records its outcome.
    pub async fn submit_form_with<F, Fut>(&mut self, action: F) -> Result<(), QxUiError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<(), String>>,
    {
        if !self.submit_form()? {
            return Err(QxUiError("form validation failed".into()));
        }
        self.submission_status = QxSubmissionStatus::Submitting;
        match action().await {
            Ok(()) => {
                self.submission_status = QxSubmissionStatus::Succeeded;
                Ok(())
            }
            Err(message) => {
                let message = if message.trim().is_empty() {
                    "submission failed without an error detail".to_string()
                } else { message };
                self.submission_status = QxSubmissionStatus::Failed(message.clone());
                Err(QxUiError(message))
            }
        }
    }

    /// Report a successful host-side operation after a validated submission.
    pub fn succeed_submission(&mut self) -> Result<(), QxUiError> {
        if self.submission_status != QxSubmissionStatus::Ready {
            return Err(QxUiError("submission can succeed only after a valid form is ready".into()));
        }
        self.submission_status = QxSubmissionStatus::Succeeded;
        Ok(())
    }

    /// Report a failed host-side operation after a validated submission.
    pub fn fail_submission(&mut self, message: impl Into<String>) -> Result<(), QxUiError> {
        if self.submission_status != QxSubmissionStatus::Ready {
            return Err(QxUiError("submission can fail only after a valid form is ready".into()));
        }
        let message = message.into();
        if message.trim().is_empty() {
            return Err(QxUiError("submission failure message cannot be empty".into()));
        }
        self.submission_status = QxSubmissionStatus::Failed(message);
        Ok(())
    }

    /// Return the form lifecycle to Idle and clear validation feedback.
    pub fn reset_submission(&mut self) {
        self.submission_status = QxSubmissionStatus::Idle;
        self.form_errors.clear();
    }

    /// Field errors from the most recent validation attempt.
    pub fn form_errors(&self) -> &FormErrors { &self.form_errors }

    /// Clear validation feedback after a form is reset.
    pub fn clear_form_errors(&mut self) { self.form_errors.clear(); }

    pub fn state_snapshot(&self) -> HashMap<String, QxValue> { self.state.clone() }
}

/// A host-driven application session that joins state, layout and rendering.
/// Desktop/mobile hosts own the native window and input loop; they call these
/// methods when the viewport changes or the user interacts with a widget.
pub struct QxUiSession {
    runtime: QxUiRuntime,
    viewport: QxRect,
    layout: QxLayoutConfig,
    focused_path: Option<Vec<usize>>,
    cursor_byte: usize,
    preferred_column: Option<usize>,
    text_scroll_lines: usize,
    preserve_text_scroll: bool,
    selection_anchor: Option<usize>,
    clipboard: Option<String>,
    undo_stack: Vec<(Vec<usize>, String, usize, Option<usize>)>,
    redo_stack: Vec<(Vec<usize>, String, usize, Option<usize>)>,
    accessibility_events: Vec<QxAccessibilityEvent>,
}

impl QxUiSession {
    pub fn new(document: QxUiDocument, viewport: QxRect, layout: QxLayoutConfig) -> Result<Self, QxUiError> {
        layout_document_with_config(&document, viewport, layout.clone())?;
        Ok(Self { runtime: QxUiRuntime::new(document)?, viewport, layout, focused_path: None, cursor_byte: 0, preferred_column: None, text_scroll_lines: 0, preserve_text_scroll: false, selection_anchor: None, clipboard: None, undo_stack: Vec::new(), redo_stack: Vec::new(), accessibility_events: Vec::new() })
    }

    pub fn runtime(&self) -> &QxUiRuntime { &self.runtime }
    pub fn viewport(&self) -> QxRect { self.viewport }
    pub fn focused_path(&self) -> Option<&[usize]> {
        self.focused_path.as_deref()
    }

    /// Drain semantic accessibility events for a native screen-reader bridge.
    pub fn take_accessibility_events(&mut self) -> Vec<QxAccessibilityEvent> {
        std::mem::take(&mut self.accessibility_events)
    }

    /// Deliver queued semantic events to a host accessibility bridge.
    /// If the bridge fails, the failed event and all later events remain queued.
    pub fn flush_accessibility_events<B: QxAccessibilityBridge>(
        &mut self, bridge: &mut B,
    ) -> Result<usize, QxUiError> {
        let events = std::mem::take(&mut self.accessibility_events);
        for (index, event) in events.iter().enumerate() {
            if let Err(error) = bridge.publish(event) {
                self.accessibility_events.extend(events[index..].iter().cloned());
                return Err(QxUiError(format!("accessibility bridge failed: {error}")));
            }
        }
        Ok(events.len())
    }

    /// Apply an assistive-technology action to a widget path and submit the
    /// resulting frame. Unsupported role/action combinations return Ok(false).
    pub fn dispatch_accessibility_action<B: QxRenderBackend>(
        &mut self, path: &[usize], action: QxAccessibilityAction, backend: &mut B,
    ) -> Result<bool, QxUiError> {
        let widget = widget_at_path(&self.runtime.document.root, path)
            .cloned()
            .ok_or_else(|| QxUiError("accessibility action path does not exist".into()))?;
        let label = widget.accessibility.label.clone();
        match action {
            QxAccessibilityAction::ClearFocus => {
                if self.focused_path.as_deref() != Some(path) { return Ok(false); }
                self.focused_path = None;
                self.selection_anchor = None;
                self.preferred_column = None;
                self.text_scroll_lines = 0;
                self.preserve_text_scroll = false;
                self.accessibility_events.push(QxAccessibilityEvent {
                    kind: QxAccessibilityEventKind::FocusCleared, path: path.to_vec(), label, value: None,
                });
            }
            QxAccessibilityAction::Focus => {
                if !widget.accessibility.focusable { return Ok(false); }
                if self.focused_path.as_deref() != Some(path) {
                    self.focused_path = Some(path.to_vec());
                    self.selection_anchor = None;
                    self.preferred_column = None;
                    self.text_scroll_lines = 0;
                    self.preserve_text_scroll = false;
                    self.cursor_byte = match widget.value.as_ref() {
                        Some(QxValue::Binding(name)) => match self.runtime.state(name) {
                            Some(QxValue::String(value)) => value.len(), _ => 0,
                        },
                        _ => 0,
                    };
                    self.accessibility_events.push(QxAccessibilityEvent {
                        kind: QxAccessibilityEventKind::Focused, path: path.to_vec(), label, value: None,
                    });
                }
            }
            QxAccessibilityAction::Activate => match widget.kind {
                WidgetKind::Button => {
                    self.dispatch_and_present(path, QxEventKind::Activate, None, backend)?;
                    return Ok(true);
                }
                WidgetKind::Checkbox => {
                    let Some(QxValue::Binding(name)) = widget.value.as_ref() else { return Ok(false); };
                    let checked = match self.runtime.state(name) {
                        Some(QxValue::Boolean(value)) => !value,
                        _ => return Err(QxUiError("checkbox state is not boolean".into())),
                    };
                    self.dispatch_and_present(path, QxEventKind::Change, Some(QxValue::Boolean(checked)), backend)?;
                    return Ok(true);
                }
                _ => return Ok(false),
            },
            QxAccessibilityAction::SetText(value) => {
                if widget.kind != WidgetKind::TextInput { return Ok(false); }
                let Some(QxValue::Binding(name)) = widget.value.as_ref() else {
                    return Err(QxUiError("text input has no string state binding".into()));
                };
                if !matches!(self.runtime.state(name), Some(QxValue::String(_))) {
                    return Err(QxUiError("text input state is not a string".into()));
                }
                self.focused_path = Some(path.to_vec());
                self.runtime.dispatch_path_with_value(path, QxEventKind::Input, Some(QxValue::String(value.clone())))?;
                self.cursor_byte = value.len();
                self.selection_anchor = None;
                self.preferred_column = None;
                self.undo_stack.retain(|(entry_path, _, _, _)| entry_path != path);
                self.redo_stack.retain(|(entry_path, _, _, _)| entry_path != path);
                self.present(backend)?;
                self.accessibility_events.push(QxAccessibilityEvent {
                    kind: QxAccessibilityEventKind::ValueChanged, path: path.to_vec(), label, value: Some(value),
                });
                return Ok(true);
            }
            QxAccessibilityAction::SetChecked(checked) => {
                if widget.kind != WidgetKind::Checkbox { return Ok(false); }
                let Some(QxValue::Binding(name)) = widget.value.as_ref() else {
                    return Err(QxUiError("checkbox has no boolean state binding".into()));
                };
                let current = match self.runtime.state(name) {
                    Some(QxValue::Boolean(value)) => *value,
                    _ => return Err(QxUiError("checkbox state is not boolean".into())),
                };
                if current != checked {
                    self.dispatch_and_present(path, QxEventKind::Change, Some(QxValue::Boolean(checked)), backend)?;

                }
                return Ok(true);
            }
        }
        self.present(backend)?;
        Ok(true)
    }

    /// Move keyboard focus through focusable controls in document order.
    /// Shift+Tab behavior is represented by reverse=true.
    pub fn focus_next(&mut self, reverse: bool) -> Option<Vec<usize>> {
        let mut paths = Vec::new();
        collect_focusable_paths(&self.runtime.document.root, &mut Vec::new(), &mut paths);
        if paths.is_empty() {
            self.focused_path = None;
            return None;
        }
        let current = self.focused_path.as_ref()
            .and_then(|path| paths.iter().position(|candidate| candidate == path));
        let next = match (current, reverse) {
            (Some(0), true) => paths.len() - 1,
            (Some(index), true) => index - 1,
            (Some(index), false) => (index + 1) % paths.len(),
            (None, true) => paths.len() - 1,
            (None, false) => 0,
        };
        let next_path = paths[next].clone();
        if self.focused_path.as_ref() != Some(&next_path) {
            self.cursor_byte = widget_at_path(&self.runtime.document.root, &next_path)
                .and_then(|widget| match widget.value.as_ref() {
                    Some(QxValue::Binding(name)) => self.runtime.state(name),
                    _ => None,
                })
                .and_then(|value| match value { QxValue::String(text) => Some(text.len()), _ => None })
                .unwrap_or(0);
            self.selection_anchor = None;
            self.preferred_column = None;
        }
        let changed = self.focused_path.as_ref() != Some(&next_path);
        self.focused_path = Some(next_path.clone());
        if changed {
            let widget = widget_at_path(&self.runtime.document.root, &next_path);
            self.accessibility_events.push(QxAccessibilityEvent {
                kind: QxAccessibilityEventKind::Focused,
                path: next_path.clone(),
                label: widget.and_then(|item| item.accessibility.label.clone()),
                value: widget.and_then(|item| match item.value.as_ref() {
                    Some(QxValue::Binding(name)) => self.runtime.state(name).map(|value| match value {
                        QxValue::String(text) => text.clone(),
                        QxValue::Boolean(checked) => if *checked { "checked".into() } else { "not checked".into() },
                        QxValue::Integer(number) => number.to_string(),
                        QxValue::Binding(_) => String::new(),
                    }),
                    _ => None,
                }),
            });
        }
        self.focused_path.clone()
    }

    /// Move vertically by one explicit text line, preserving the preferred column.
    pub fn move_cursor_up(&mut self, extend_selection: bool) {
        self.move_cursor_vertical(true, extend_selection);
    }

    pub fn move_cursor_down(&mut self, extend_selection: bool) {
        self.move_cursor_vertical(false, extend_selection);
    }

    fn move_cursor_vertical(&mut self, upward: bool, extend_selection: bool) {
        let previous = self.cursor_byte;
        if let Some(value) = self.focused_text_value() {
            let cursor = self.cursor_byte;
            if let Some((_, visual)) = self.focused_text_layout(&value) {
                if let Some(point) = visual.caret_point(cursor) {
                    let column = self.preferred_column.unwrap_or_else(|| (point.x / visual.glyph_advance).round() as usize);
                    self.preferred_column = Some(column);
                    let target_y = point.y + if upward { -visual.line_height } else { visual.line_height };
                    if let Some(target) = visual.hit_test(column as f32 * visual.glyph_advance, target_y) {
                        self.cursor_byte = target;
                    }
                }
            } else {
            let column = match self.preferred_column {
                Some(column) => column,
                None => {
                    let column = text_line_column(&value, cursor);
                    self.preferred_column = Some(column);
                    column
                }
            };
            if let Some(target) = vertical_text_cursor(&value, cursor, column, upward) {
                self.cursor_byte = target;
            }
            }
        }
        self.update_selection_anchor(extend_selection, previous);
    }

    /// Move to the start/end of the current explicit line.
    pub fn move_cursor_line_home(&mut self, extend_selection: bool) {
        let previous = self.cursor_byte;
        if let Some(value) = self.focused_text_value() {
            self.cursor_byte = value[..self.cursor_byte.min(value.len())]
                .rfind('\n').map(|index| index + 1).unwrap_or(0);
        }
        self.preferred_column = None;
        self.update_selection_anchor(extend_selection, previous);
    }

    pub fn move_cursor_line_end(&mut self, extend_selection: bool) {
        let previous = self.cursor_byte;
        if let Some(value) = self.focused_text_value() {
            let cursor = self.cursor_byte.min(value.len());
            self.cursor_byte = value[cursor..]
                .find('\n').map(|offset| cursor + offset).unwrap_or(value.len());
        }
        self.preferred_column = None;
        self.update_selection_anchor(extend_selection, previous);
    }

    /// Move across whitespace-delimited words without splitting UTF-8 characters.
    pub fn move_cursor_word_left(&mut self, extend_selection: bool) {
        let previous = self.cursor_byte;
        if let Some(value) = self.focused_text_value() {
            self.cursor_byte = previous_word_boundary(&value, self.cursor_byte);
        }
        self.preferred_column = None;
        self.update_selection_anchor(extend_selection, previous);
    }

    pub fn move_cursor_word_right(&mut self, extend_selection: bool) {
        let previous = self.cursor_byte;
        if let Some(value) = self.focused_text_value() {
            self.cursor_byte = next_word_boundary(&value, self.cursor_byte);
        }
        self.preferred_column = None;
        self.update_selection_anchor(extend_selection, previous);
    }

    /// Current text selection as a UTF-8 byte range, if non-empty.
    pub fn text_selection(&self) -> Option<std::ops::Range<usize>> {
        let anchor = self.selection_anchor?;
        (anchor != self.cursor_byte).then(|| anchor.min(self.cursor_byte)..anchor.max(self.cursor_byte))
    }

    /// Move the focused text cursor by one Unicode scalar value.
    pub fn move_cursor_left(&mut self, extend_selection: bool) {
        let previous_cursor = self.cursor_byte;
        self.preferred_column = None;
        if let Some(path) = self.focused_path.as_ref() {
            if let Some(widget) = widget_at_path(&self.runtime.document.root, path) {
                if let Some(QxValue::Binding(name)) = widget.value.as_ref() {
                    if let Some(QxValue::String(value)) = self.runtime.state(name) {
                        self.cursor_byte = previous_char_boundary(value, self.cursor_byte);
                    }
                }
            }
        }
        self.update_selection_anchor(extend_selection, previous_cursor);
    }

    pub fn move_cursor_right(&mut self, extend_selection: bool) {
        let previous_cursor = self.cursor_byte;
        self.preferred_column = None;
        if let Some(path) = self.focused_path.as_ref() {
            if let Some(widget) = widget_at_path(&self.runtime.document.root, path) {
                if let Some(QxValue::Binding(name)) = widget.value.as_ref() {
                    if let Some(QxValue::String(value)) = self.runtime.state(name) {
                        self.cursor_byte = next_char_boundary(value, self.cursor_byte);
                    }
                }
            }
        }
        self.update_selection_anchor(extend_selection, previous_cursor);
    }

    pub fn select_all_focused_text(&mut self) {
        if let Some(path) = self.focused_path.as_ref() {
            if let Some(widget) = widget_at_path(&self.runtime.document.root, path) {
                if let Some(QxValue::Binding(name)) = widget.value.as_ref() {
                    if let Some(QxValue::String(value)) = self.runtime.state(name) {
                        self.selection_anchor = Some(0);
                        self.cursor_byte = value.len();
                        self.preferred_column = None;
                    }
                }
            }
        }
    }

    fn update_selection_anchor(&mut self, extend_selection: bool, previous_cursor: usize) {
        self.preserve_text_scroll = false;
        if extend_selection {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(previous_cursor);
            }
        } else {
            self.selection_anchor = None;
        }
    }

    /// Move the cursor to the beginning of the focused text.
    pub fn move_cursor_home(&mut self, extend_selection: bool) {
        let previous = self.cursor_byte;
        self.cursor_byte = 0;
        self.preferred_column = None;
        self.update_selection_anchor(extend_selection, previous);
    }

    /// Move the cursor to the end of the focused text.
    pub fn move_cursor_end(&mut self, extend_selection: bool) {
        let previous = self.cursor_byte;
        if let Some(value) = self.focused_text_value() {
            self.cursor_byte = value.len();
        }
        self.preferred_column = None;
        self.update_selection_anchor(extend_selection, previous);
    }

    /// Copy the current selection into the session clipboard.
    /// A platform adapter can read clipboard_contents() and synchronize the OS clipboard.
    pub fn copy_focused_text(&mut self) -> Option<String> {
        let range = self.text_selection()?;
        let value = self.focused_text_value()?;
        let copied = value.get(range)?.to_owned();
        self.clipboard = Some(copied.clone());
        Some(copied)
    }

    pub fn clipboard_contents(&self) -> Option<&str> {
        self.clipboard.as_deref()
    }

    /// Cut the current selection, returning the copied text.
    pub fn cut_focused_text<B: QxRenderBackend>(
        &mut self, backend: &mut B,
    ) -> Result<Option<(String, usize, QxRenderFrame)>, QxUiError> {
        let copied = match self.copy_focused_text() {
            Some(value) => value,
            None => return Ok(None),
        };
        let result = self.delete_focused_range(backend)?;
        Ok(result.map(|(count, frame)| (copied, count, frame)))
    }

    /// Paste text from the session clipboard at the cursor or over the selection.
    pub fn paste_focused_text<B: QxRenderBackend>(
        &mut self, backend: &mut B,
    ) -> Result<Option<(usize, QxRenderFrame)>, QxUiError> {
        let value = match self.clipboard.clone() {
            Some(value) => value,
            None => return Ok(None),
        };
        self.dispatch_focused_text(&value, backend)
    }

    /// Delete the selected range, or the next Unicode scalar value when no selection exists.
    pub fn delete_focused_text<B: QxRenderBackend>(
        &mut self, backend: &mut B,
    ) -> Result<Option<(usize, QxRenderFrame)>, QxUiError> {
        let path = match self.focused_path.clone() {
            Some(path) => path,
            None => return Ok(None),
        };
        let current = match self.focused_text_value() {
            Some(value) => value,
            None => return Ok(None),
        };
        let range = self.text_selection().unwrap_or_else(|| {
            self.cursor_byte..next_char_boundary(&current, self.cursor_byte)
        });
        self.apply_text_deletion(path, current, range, backend)
    }

    fn delete_focused_range<B: QxRenderBackend>(
        &mut self, backend: &mut B,
    ) -> Result<Option<(usize, QxRenderFrame)>, QxUiError> {
        let path = match self.focused_path.clone() {
            Some(path) => path,
            None => return Ok(None),
        };
        let current = match self.focused_text_value() {
            Some(value) => value,
            None => return Ok(None),
        };
        let range = match self.text_selection() {
            Some(range) => range,
            None => return Ok(None),
        };
        self.apply_text_deletion(path, current, range, backend)
    }

    fn apply_text_deletion<B: QxRenderBackend>(
        &mut self, path: Vec<usize>, current: String, range: std::ops::Range<usize>,
        backend: &mut B,
    ) -> Result<Option<(usize, QxRenderFrame)>, QxUiError> {
        if range.is_empty() { return Ok(None); }
        self.record_undo(&path, &current);
        let mut updated = current;
        updated.replace_range(range.clone(), "");
        self.cursor_byte = range.start;
        self.preferred_column = None;
        self.selection_anchor = None;
        self.dispatch_and_present(&path, QxEventKind::Input, Some(QxValue::String(updated)), backend).map(Some)
    }

    /// Undo the most recent text edit in this UI session.
    pub fn undo_focused_text<B: QxRenderBackend>(
        &mut self, backend: &mut B,
    ) -> Result<Option<(usize, QxRenderFrame)>, QxUiError> {
        let (path, value, cursor, anchor) = match self.undo_stack.pop() {
            Some(snapshot) => snapshot,
            None => return Ok(None),
        };
        if self.focused_path.as_ref() != Some(&path) {
            self.undo_stack.push((path, value, cursor, anchor));
            return Ok(None);
        }
        let current = match self.focused_text_value() {
            Some(value) => value,
            None => { self.undo_stack.push((path, value, cursor, anchor)); return Ok(None); }
        };
        self.redo_stack.push((path.clone(), current, self.cursor_byte, self.selection_anchor));
        self.cursor_byte = cursor;
        self.selection_anchor = anchor;
        self.dispatch_and_present(&path, QxEventKind::Input, Some(QxValue::String(value)), backend).map(Some)
    }

    /// Redo the most recently undone text edit.
    pub fn redo_focused_text<B: QxRenderBackend>(
        &mut self, backend: &mut B,
    ) -> Result<Option<(usize, QxRenderFrame)>, QxUiError> {
        let (path, value, cursor, anchor) = match self.redo_stack.pop() {
            Some(snapshot) => snapshot,
            None => return Ok(None),
        };
        if self.focused_path.as_ref() != Some(&path) {
            self.redo_stack.push((path, value, cursor, anchor));
            return Ok(None);
        }
        let current = match self.focused_text_value() {
            Some(value) => value,
            None => { self.redo_stack.push((path, value, cursor, anchor)); return Ok(None); }
        };
        self.undo_stack.push((path.clone(), current, self.cursor_byte, self.selection_anchor));
        self.cursor_byte = cursor;
        self.selection_anchor = anchor;
        self.dispatch_and_present(&path, QxEventKind::Input, Some(QxValue::String(value)), backend).map(Some)
    }

    fn focused_text_value(&self) -> Option<String> {
        let path = self.focused_path.as_ref()?;
        let widget = widget_at_path(&self.runtime.document.root, path)?;
        let name = match widget.value.as_ref()? {
            QxValue::Binding(name) if widget.kind == WidgetKind::TextInput => name,
            _ => return None,
        };
        match self.runtime.state(name)? {
            QxValue::String(value) => Some(value.clone()),
            _ => None,
        }
    }

    fn record_undo(&mut self, path: &[usize], current: &str) {
        self.undo_stack.push((path.to_vec(), current.to_owned(), self.cursor_byte, self.selection_anchor));
        self.redo_stack.clear();
    }

    /// Deliver committed text to the focused text input using its Input binding.
    pub fn dispatch_focused_text<B: QxRenderBackend>(
        &mut self, text: &str, backend: &mut B,
    ) -> Result<Option<(usize, QxRenderFrame)>, QxUiError> {
        if text.is_empty() { return Ok(None); }
        let path = match self.focused_path.clone() {
            Some(path) => path,
            None => return Ok(None),
        };
        let widget = widget_at_path(&self.runtime.document.root, &path)
            .ok_or_else(|| QxUiError("focused widget path is invalid".into()))?;
        if widget.kind != WidgetKind::TextInput {
            return Ok(None);
        }
        let state_name = match widget.value.as_ref() {
            Some(QxValue::Binding(name)) => name,
            _ => return Err(QxUiError("focused text input has no state binding".into())),
        };
        let current = match self.runtime.state(state_name) {
            Some(QxValue::String(value)) => value.clone(),
            _ => return Err(QxUiError("focused text input state is not a string".into())),
        };
        let range = self.text_selection().unwrap_or(self.cursor_byte..self.cursor_byte);
        let mut updated = current.clone();
        updated.replace_range(range.clone(), text);
        self.record_undo(&path, &current);
        self.cursor_byte = range.start + text.len();
        self.preferred_column = None;
        self.selection_anchor = None;
        let next = QxValue::String(updated);
        self.dispatch_and_present(&path, QxEventKind::Input, Some(next), backend).map(Some)
    }

    /// Remove the final Unicode scalar value from the focused text input.
    pub fn backspace_focused_text<B: QxRenderBackend>(
        &mut self, backend: &mut B,
    ) -> Result<Option<(usize, QxRenderFrame)>, QxUiError> {
        let path = match self.focused_path.clone() {
            Some(path) => path,
            None => return Ok(None),
        };
        let widget = widget_at_path(&self.runtime.document.root, &path)
            .ok_or_else(|| QxUiError("focused widget path is invalid".into()))?;
        if widget.kind != WidgetKind::TextInput { return Ok(None); }
        let state_name = match widget.value.as_ref() {
            Some(QxValue::Binding(name)) => name,
            _ => return Err(QxUiError("focused text input has no state binding".into())),
        };
        let current = match self.runtime.state(state_name) {
            Some(QxValue::String(value)) => value.clone(),
            _ => return Err(QxUiError("focused text input state is not a string".into())),
        };
        let range = if let Some(selection) = self.text_selection() {
            selection
        } else {
            let start = previous_char_boundary(&current, self.cursor_byte);
            start..self.cursor_byte
        };
        if range.is_empty() { return Ok(None); }
        self.record_undo(&path, &current);
        let mut next = current.clone();
        next.replace_range(range.clone(), "");
        self.cursor_byte = range.start;
        self.preferred_column = None;
        self.selection_anchor = None;
        self.dispatch_and_present(&path, QxEventKind::Input, Some(QxValue::String(next)), backend).map(Some)
    }

    /// Invalid resize attempts leave the last valid viewport untouched.
    pub fn resize(&mut self, viewport: QxRect) -> Result<(), QxUiError> {
        layout_document_with_config(&self.runtime.resolved_document()?, viewport, self.layout.clone())?;
        self.viewport = viewport;
        Ok(())
    }

    /// Scroll the focused text input by visual lines. Positive values move
    /// toward later content; negative values move toward the beginning.
    /// The caret is kept visible if scrolling would otherwise hide it.
    pub fn scroll_focused_text_lines<B: QxRenderBackend>(
        &mut self, delta: i32, backend: &mut B,
    ) -> Result<Option<QxRenderFrame>, QxUiError> {
        if delta == 0 { return Ok(None); }
        let Some(path) = self.focused_path.clone() else { return Ok(None); };
        let Some(value) = self.focused_text_value() else { return Ok(None); };
        let document = self.runtime.resolved_document()?;
        let layout = layout_document_with_config(&document, self.viewport, self.layout.clone())?;
        let Some((bounds, visual)) = self.text_layout_for_path(&path, &value, &layout) else {
            return Ok(None);
        };
        let visible = ((bounds.height - 8.0).max(0.0) / visual.line_height).floor().max(1.0) as usize;
        let maximum = visual.lines.len().saturating_sub(visible);
        self.text_scroll_lines = if delta < 0 {
            self.text_scroll_lines.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            self.text_scroll_lines.saturating_add(delta as usize).min(maximum)
        }.min(maximum);
        self.preserve_text_scroll = true;
        self.present(backend).map(Some)
    }

    /// Dispatch one normalized keyboard event. Returns true when Qorvexa
    /// handled it; native hosts remain responsible for key-code translation,
    /// IME composition and synchronizing the session clipboard with the OS.
    pub fn dispatch_key<B: QxRenderBackend>(
        &mut self, event: QxKeyEvent, backend: &mut B,
    ) -> Result<bool, QxUiError> {
        use QxKey::*;
        let shift = event.modifiers.shift;
        let control = event.modifiers.control;
        if event.modifiers.alt { return Ok(false); }

        if control {
            match event.key {
                A => {
                    if self.focused_text_value().is_some() { self.select_all_focused_text(); self.present(backend)?; return Ok(true); }
                    return Ok(false);
                }
                C => return Ok(self.copy_focused_text().is_some()),
                X => return Ok(self.cut_focused_text(backend)?.is_some()),
                V => return Ok(self.paste_focused_text(backend)?.is_some()),
                Z if shift => return Ok(self.redo_focused_text(backend)?.is_some()),
                Z => return Ok(self.undo_focused_text(backend)?.is_some()),
                Y => return Ok(self.redo_focused_text(backend)?.is_some()),
                ArrowLeft => { self.move_cursor_word_left(shift); self.present(backend)?; return Ok(true); }
                ArrowRight => { self.move_cursor_word_right(shift); self.present(backend)?; return Ok(true); }
                Home => { self.move_cursor_home(shift); self.present(backend)?; return Ok(true); }
                End => { self.move_cursor_end(shift); self.present(backend)?; return Ok(true); }
                _ => return Ok(false),
            }
        }

        match event.key {
            Tab => {
                self.focus_next(shift);
                self.present(backend)?;
                Ok(true)
            }
            Escape => {
                if let Some(previous_path) = self.focused_path.take() {
                    let label = widget_at_path(&self.runtime.document.root, &previous_path)
                        .and_then(|widget| widget.accessibility.label.clone());
                    self.accessibility_events.push(QxAccessibilityEvent {
                        kind: QxAccessibilityEventKind::FocusCleared,
                        path: previous_path,
                        label,
                        value: None,
                    });
                }
                self.selection_anchor = None;
                self.preferred_column = None;
                self.text_scroll_lines = 0;
                self.preserve_text_scroll = false;
                self.present(backend)?;
                Ok(true)
            }
            Enter => {
                let Some(path) = self.focused_path.clone() else { return Ok(false); };
                let Some(widget) = widget_at_path(&self.runtime.document.root, &path) else { return Ok(false); };
                match widget.kind {
                    WidgetKind::Button => { self.dispatch_and_present(&path, QxEventKind::Activate, None, backend)?; Ok(true) }
                    WidgetKind::Checkbox => {
                        let Some(QxValue::Binding(name)) = widget.value.as_ref() else { return Ok(false); };
                        let checked = match self.runtime.state(name) { Some(QxValue::Boolean(value)) => !value, _ => return Ok(false) };
                        self.dispatch_and_present(&path, QxEventKind::Change, Some(QxValue::Boolean(checked)), backend)?;
                        Ok(true)
                    }
                    WidgetKind::TextInput => Ok(self.dispatch_focused_text("\n", backend)?.is_some()),
                    _ => Ok(false),
                }
            }
            Backspace => Ok(self.backspace_focused_text(backend)?.is_some()),
            Delete => Ok(self.delete_focused_text(backend)?.is_some()),
            ArrowLeft => { self.move_cursor_left(shift); self.present(backend)?; Ok(true) }
            ArrowRight => { self.move_cursor_right(shift); self.present(backend)?; Ok(true) }
            ArrowUp => { self.move_cursor_up(shift); self.present(backend)?; Ok(true) }
            ArrowDown => { self.move_cursor_down(shift); self.present(backend)?; Ok(true) }
            Home => { self.move_cursor_line_home(shift); self.present(backend)?; Ok(true) }
            End => { self.move_cursor_line_end(shift); self.present(backend)?; Ok(true) }
            Character(value) if !value.is_empty() => Ok(self.dispatch_focused_text(&value, backend)?.is_some()),
            A | C | X | V | Z | Y => Ok(false),
            Character(_) => Ok(false),
        }
    }

    /// Resolve state, calculate layout, build a frame and submit it to a host.
    pub fn present<B: QxRenderBackend>(&mut self, backend: &mut B) -> Result<QxRenderFrame, QxUiError> {
        let document = self.runtime.resolved_document()?;
        let layout = layout_document_with_config(&document, self.viewport, self.layout.clone())?;
        let mut frame = build_render_frame(&document, &layout)?;
        if let Some(path) = self.focused_path.as_ref() {
            frame.focused_path = Some(path.clone());
            for node in &mut frame.accessibility_nodes {
                node.focused = node.path == *path;
            }
            if widget_at_path(&self.runtime.document.root, path)
                .is_some_and(|widget| widget.kind == WidgetKind::TextInput)
            {
                frame.cursor_byte = Some(self.cursor_byte);
                frame.selection = self.text_selection();
                if let Some(value) = self.focused_text_value() {
                    if !self.preserve_text_scroll {
                        if let Some((bounds, visual)) = self.text_layout_for_path(path, &value, &layout) {
                            self.text_scroll_lines = visual.scroll_to_caret(
                                self.cursor_byte, self.text_scroll_lines, (bounds.height - 8.0).max(0.0),
                            );
                        }
                    }
                }
                frame.text_scroll_lines = self.text_scroll_lines;
            }
        }
        render_frame(backend, &frame)?;
        Ok(frame)
    }

    /// Hit-test a logical pointer release. Buttons activate, checkboxes toggle,
    /// and text inputs receive focus with a caret placed at the nearest character.
    /// Returns None when no actionable control is hit.
    pub fn dispatch_pointer_release<B: QxRenderBackend>(
        &mut self, x: f32, y: f32, backend: &mut B,
    ) -> Result<Option<(usize, QxRenderFrame)>, QxUiError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(QxUiError("pointer coordinates must be finite".into()));
        }
        let document = self.runtime.resolved_document()?;
        let layout = layout_document_with_config(&document, self.viewport, self.layout.clone())?;
        for item in layout.boxes.iter().rev() {
            let bounds = item.bounds;
            if x < bounds.x || y < bounds.y || x >= bounds.x + bounds.width || y >= bounds.y + bounds.height {
                continue;
            }
            let widget = widget_at_path(&self.runtime.document.root, &item.path)
                .ok_or_else(|| QxUiError("layout path does not exist in UI document".into()))?;
            if widget.kind == WidgetKind::TextInput {
                let name = match widget.value.as_ref() {
                    Some(QxValue::Binding(name)) => name,
                    _ => return Err(QxUiError("text input has no string state binding".into())),
                };
                let text = match self.runtime.state(name) {
                    Some(QxValue::String(value)) => value,
                    _ => return Err(QxUiError("text input state is not a string".into())),
                };
                if self.focused_path.as_ref() != Some(&item.path) {
                    self.accessibility_events.push(QxAccessibilityEvent {
                        kind: QxAccessibilityEventKind::Focused,
                        path: item.path.clone(),
                        label: widget.accessibility.label.clone(),
                        value: Some(text.clone()),
                    });
                }
                self.focused_path = Some(item.path.clone());
                self.text_scroll_lines = 0;
                self.preserve_text_scroll = false;
                self.cursor_byte = self.text_layout_for_path(&item.path, text, &layout)
                    .and_then(|(_, visual)| visual.hit_test(x - bounds.x - 6.0, y - bounds.y - 4.0))
                    .unwrap_or_else(|| text_byte_at_pointer(text, bounds, x));
                self.preferred_column = None;
                self.selection_anchor = None;
                self.undo_stack.retain(|(path, _, _, _)| path != &item.path);
                self.redo_stack.retain(|(path, _, _, _)| path != &item.path);
                let frame = self.present(backend)?;
                return Ok(Some((0, frame)));
            }
            let (event, value) = match widget.kind {
                WidgetKind::Button => (QxEventKind::Activate, None),
                WidgetKind::Checkbox => {
                    let name = match widget.value.as_ref() {
                        Some(QxValue::Binding(name)) => name,
                        Some(QxValue::Boolean(_)) => {
                            return Err(QxUiError("resolved checkbox unexpectedly contains a literal value".into()));
                        }
                        _ => return Err(QxUiError("checkbox has no boolean state binding".into())),
                    };
                    let checked = match self.runtime.state(name) {
                        Some(QxValue::Boolean(value)) => *value,
                        _ => return Err(QxUiError("checkbox state is not boolean".into())),
                    };
                    (QxEventKind::Change, Some(QxValue::Boolean(!checked)))
                }
                _ => continue,
            };
            if self.focused_path.as_ref() != Some(&item.path) {
                self.focused_path = Some(item.path.clone());
                self.cursor_byte = 0;
                self.selection_anchor = None;
                self.preferred_column = None;
                self.accessibility_events.push(QxAccessibilityEvent {
                    kind: QxAccessibilityEventKind::Focused,
                    path: item.path.clone(),
                    label: widget.accessibility.label.clone(),
                    value: match widget.value.as_ref() {
                        Some(QxValue::Binding(name)) => self.runtime.state(name).map(|current| match current {
                            QxValue::Boolean(checked) => if *checked { "checked".into() } else { "not checked".into() },
                            QxValue::String(text) => text.clone(),
                            QxValue::Integer(number) => number.to_string(),
                            QxValue::Binding(_) => String::new(),
                        }),
                        _ => None,
                    },
                });
            }
            let result = self.dispatch_and_present(&item.path, event, value, backend)?;
            return Ok(Some(result));
        }
        Ok(None)
    }

    /// Extend a text selection from the current pointer-established caret.
    /// Hosts should call this while the primary pointer button is held.
    pub fn dispatch_pointer_drag<B: QxRenderBackend>(
        &mut self, x: f32, y: f32, backend: &mut B,
    ) -> Result<Option<QxRenderFrame>, QxUiError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(QxUiError("pointer coordinates must be finite".into()));
        }
        let Some(path) = self.focused_path.clone() else { return Ok(None); };
        let widget = widget_at_path(&self.runtime.document.root, &path)
            .ok_or_else(|| QxUiError("focused UI path does not exist".into()))?;
        if widget.kind != WidgetKind::TextInput {
            return Ok(None);
        }
        let name = match widget.value.as_ref() {
            Some(QxValue::Binding(name)) => name,
            _ => return Err(QxUiError("text input has no string state binding".into())),
        };
        let text = match self.runtime.state(name) {
            Some(QxValue::String(value)) => value,
            _ => return Err(QxUiError("text input state is not a string".into())),
        };
        let document = self.runtime.resolved_document()?;
        let layout = layout_document_with_config(&document, self.viewport, self.layout.clone())?;
        let bounds = layout.boxes.iter()
            .find(|item| item.path == path)
            .map(|item| item.bounds)
            .ok_or_else(|| QxUiError("focused text input has no layout bounds".into()))?;
        if self.selection_anchor.is_none() {
            self.selection_anchor = Some(self.cursor_byte);
        }
        let scroll = self.text_scroll_lines;
        self.cursor_byte = self.text_layout_for_path(&path, text, &layout)
            .and_then(|(_, visual)| visual.hit_test(
                x - bounds.x - 6.0,
                y - bounds.y - 4.0 + scroll as f32 * 9.0,
            ))
            .unwrap_or_else(|| text_byte_at_pointer(text, bounds, x));
        self.preferred_column = None;
        self.present(backend).map(Some)
    }

    fn focused_text_layout(&self, value: &str) -> Option<(QxRect, QxTextLayout)> {
        let path = self.focused_path.as_ref()?;
        let document = self.runtime.resolved_document().ok()?;
        let layout = layout_document_with_config(&document, self.viewport, self.layout.clone()).ok()?;
        self.text_layout_for_path(path, value, &layout)
    }

    fn text_layout_for_path(
        &self, path: &[usize], value: &str, layout: &QxLayoutResult,
    ) -> Option<(QxRect, QxTextLayout)> {
        let bounds = layout.boxes.iter().find(|item| item.path == path)?.bounds;
        let visual = QxTextLayout::new(value, QxTextLayoutMetrics {
            glyph_advance: 6.0,
            line_height: 9.0,
            max_width: (bounds.width - 12.0).max(6.0),
        }).ok()?;
        Some((bounds, visual))
    }

    /// Dispatch a host input event and immediately present the updated frame.
    pub fn dispatch_and_present<B: QxRenderBackend>(
        &mut self, path: &[usize], event: QxEventKind, value: Option<QxValue>,
        backend: &mut B,
    ) -> Result<(usize, QxRenderFrame), QxUiError> {
        let widget = widget_at_path(&self.runtime.document.root, path)
            .cloned()
            .ok_or_else(|| QxUiError("event path does not exist in UI document".into()))?;
        let applied = self.runtime.dispatch_path_with_value(path, event, value)?;
        let accessibility_value = match widget.value.as_ref() {
            Some(QxValue::Binding(name)) => self.runtime.state(name).map(|current| match current {
                QxValue::String(text) => text.clone(),
                QxValue::Boolean(checked) => if *checked { "checked".into() } else { "not checked".into() },
                QxValue::Integer(number) => number.to_string(),
                QxValue::Binding(_) => String::new(),
            }),
            _ => None,
        };
        let kind = match event {
            QxEventKind::Activate => Some(QxAccessibilityEventKind::Activated),
            QxEventKind::Input | QxEventKind::Change => Some(QxAccessibilityEventKind::ValueChanged),
            QxEventKind::Submit => None,
        };
        if let Some(kind) = kind {
            self.accessibility_events.push(QxAccessibilityEvent {
                kind,
                path: path.to_vec(),
                label: widget.accessibility.label.clone(),
                value: accessibility_value,
            });
        }
        let frame = self.present(backend)?;
        Ok((applied, frame))
    }
}

fn text_line_column(text: &str, cursor: usize) -> usize {
    let cursor = cursor.min(text.len());
    let start = text[..cursor].rfind('\n').map(|index| index + 1).unwrap_or(0);
    text[start..cursor].chars().count()
}

fn vertical_text_cursor(text: &str, cursor: usize, column: usize, upward: bool) -> Option<usize> {
    let cursor = cursor.min(text.len());
    let current_start = text[..cursor].rfind('\n').map(|index| index + 1).unwrap_or(0);
    let current_end = text[cursor..].find('\n').map(|offset| cursor + offset).unwrap_or(text.len());
    let target_start = if upward {
        if current_start == 0 { return None; }
        text[..current_start - 1].rfind('\n').map(|index| index + 1).unwrap_or(0)
    } else {
        if current_end == text.len() { return None; }
        current_end + 1
    };
    let target_end = text[target_start..].find('\n')
        .map(|offset| target_start + offset).unwrap_or(text.len());
    text[target_start..target_end].char_indices()
        .nth(column)
        .map(|(offset, _)| target_start + offset)
        .or(Some(target_end))
}

fn previous_word_boundary(text: &str, cursor: usize) -> usize {
    let prefix = &text[..cursor.min(text.len())];
    let mut boundaries: Vec<(usize, char)> = prefix.char_indices().collect();
    while boundaries.last().is_some_and(|(_, ch)| ch.is_whitespace()) {
        boundaries.pop();
    }
    while boundaries.last().is_some_and(|(_, ch)| !ch.is_whitespace()) {
        boundaries.pop();
    }
    boundaries.last().map(|(index, ch)| index + ch.len_utf8()).unwrap_or(0)
}

fn next_word_boundary(text: &str, cursor: usize) -> usize {
    let start = cursor.min(text.len());
    let suffix = &text[start..];
    let mut iter = suffix.char_indices().peekable();
    while iter.peek().is_some_and(|(_, ch)| !ch.is_whitespace()) { iter.next(); }
    while iter.peek().is_some_and(|(_, ch)| ch.is_whitespace()) { iter.next(); }
    iter.peek().map(|(index, _)| start + index).unwrap_or(text.len())
}

fn text_byte_at_pointer(text: &str, bounds: QxRect, x: f32) -> usize {
    let relative = ((x - bounds.x - 6.0) / 6.0).max(0.0);
    let target = (relative + 0.5).floor() as usize;
    text.char_indices()
        .nth(target)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

fn previous_char_boundary(value: &str, cursor: usize) -> usize {
    value.char_indices().map(|(index, _)| index).take_while(|index| *index < cursor).last().unwrap_or(0)
}

fn next_char_boundary(value: &str, cursor: usize) -> usize {
    value.char_indices().map(|(index, ch)| index + ch.len_utf8())
        .find(|end| *end > cursor).unwrap_or(value.len())
}

fn collect_focusable_paths(widget: &QxWidget, path: &mut Vec<usize>, output: &mut Vec<Vec<usize>>) {
    if widget.accessibility.focusable {
        output.push(path.clone());
    }
    for (index, child) in widget.children.iter().enumerate() {
        path.push(index);
        collect_focusable_paths(child, path, output);
        path.pop();
    }
}

fn widget_at_path<'a>(root: &'a QxWidget, path: &[usize]) -> Option<&'a QxWidget> {
    let mut current = root;
    for index in path {
        current = current.children.get(*index)?;
    }
    Some(current)
}

fn validate_widget(widget: &QxWidget, state: &HashMap<String, QxValue>) -> Result<(), QxUiError> {
    if let Some(QxValue::Binding(name)) = &widget.value {
        if !state.contains_key(name) {
            return Err(QxUiError(format!("widget references unknown state '{name}'")));
        }
    }
    for binding in &widget.event_bindings {
        let initial = state.get(&binding.state_name)
            .ok_or_else(|| QxUiError(format!("event references unknown state '{}'", binding.state_name)))?;
        match &binding.operation {
            QxStateOperation::Set(value) if !same_value_type(initial, value) => {
                return Err(QxUiError(format!("event assignment type does not match state '{}'", binding.state_name)));
            }
            QxStateOperation::SetFromEvent => {}
            QxStateOperation::Increment(_) if !matches!(initial, QxValue::Integer(_)) => {
                return Err(QxUiError(format!("increment requires integer state '{}'", binding.state_name)));
            }
            _ => {}
        }
    }
    for child in &widget.children { validate_widget(child, state)?; }
    Ok(())
}

fn same_value_type(left: &QxValue, right: &QxValue) -> bool {
    matches!(
        (left, right),
        (QxValue::Integer(_), QxValue::Integer(_))
            | (QxValue::Boolean(_), QxValue::Boolean(_))
            | (QxValue::String(_), QxValue::String(_))
    )
}

fn resolve_widget(widget: &mut QxWidget, state: &HashMap<String, QxValue>) -> Result<(), QxUiError> {
    let binding = match &widget.value {
        Some(QxValue::Binding(name)) => Some(name.clone()),
        _ => None,
    };
    if let Some(name) = binding {
        widget.value = Some(state.get(&name)
            .cloned()
            .ok_or_else(|| QxUiError(format!("widget references unknown state '{name}'")))?);
    }
    for child in &mut widget.children { resolve_widget(child, state)?; }
    Ok(())
}

/// Lower the declarative component AST into Qorvexa-owned UI IR.
pub fn lower_component(component: &Component) -> QxUiDocument {
    let states = component.states.iter().map(|state| QxStateDefinition {
        name: state.name.clone(), initial: literal(state.initial.clone()),
    }).collect();
    QxUiDocument {
        component_name: component.name.clone(), states,
        form_rules: collect_form_rules(&component.elements),
        root: QxWidget { kind: WidgetKind::Surface, layout: LayoutMode::Column,
            role: "component-root", accessibility: QxAccessibility { role: AccessibilityRole::Application, label: Some(component.name.clone()), focusable: false, ..QxAccessibility::default() }, value: None,
            children: lower_elements(&component.elements), event_bindings: Vec::new() },
    }
}

fn collect_form_rules(elements: &[UiElement]) -> BTreeMap<String, FieldRules> {
    let mut rules = BTreeMap::new();
    for element in elements {
        match element {
            UiElement::TextInput { state, rules: field_rules, .. } => {
                if *field_rules != FieldRules::default() { rules.insert(state.clone(), field_rules.clone()); }
            }
            UiElement::Container { children, .. } => rules.extend(collect_form_rules(children)),
            _ => {}
        }
    }
    rules
}

fn lower_elements(elements: &[UiElement]) -> Vec<QxWidget> {
    elements.iter().map(|element| match element {
        UiElement::Button { label, handlers } => {
            let event_bindings = handlers.iter().map(|handler| QxEventBinding {
                event: match handler.event {
                    crate::ui_dsl::UiEventKind::Click => QxEventKind::Activate,
                    crate::ui_dsl::UiEventKind::Input => QxEventKind::Input,
                    crate::ui_dsl::UiEventKind::Change => QxEventKind::Change,
                    crate::ui_dsl::UiEventKind::Submit => QxEventKind::Submit,
                },
                state_name: match &handler.action {
                    crate::ui_dsl::UiAction::Set { name, .. } | crate::ui_dsl::UiAction::Increment { name, .. } => name.clone(),
                },
                operation: match &handler.action {
                    crate::ui_dsl::UiAction::Set { value, .. } => QxStateOperation::Set(literal(value.clone())),
                    crate::ui_dsl::UiAction::Increment { amount, .. } => QxStateOperation::Increment(*amount),
                },
            }).collect();
            QxWidget { kind: WidgetKind::Button, layout: LayoutMode::Flow, role: "action", accessibility: QxAccessibility { role: AccessibilityRole::Button, label: Some(label.clone()), focusable: true, ..QxAccessibility::default() },
                value: Some(QxValue::String(label.clone())), children: Vec::new(), event_bindings }
        }
        UiElement::TextInput { label, placeholder, state, .. } => QxWidget {
            kind: WidgetKind::TextInput, layout: LayoutMode::Flow, role: "text-input",
            accessibility: QxAccessibility { role: AccessibilityRole::TextInput, label: Some(label.clone()), focusable: true, ..QxAccessibility::default() },
            value: Some(QxValue::Binding(state.clone())),
            children: vec![QxWidget {
                kind: WidgetKind::Text, layout: LayoutMode::Flow, role: "placeholder",
                accessibility: QxAccessibility { role: AccessibilityRole::Text, label: Some(placeholder.clone()), focusable: false, ..QxAccessibility::default() },
                value: Some(QxValue::String(placeholder.clone())), children: Vec::new(), event_bindings: Vec::new(),
            }],
            event_bindings: vec![QxEventBinding { event: QxEventKind::Input, state_name: state.clone(), operation: QxStateOperation::SetFromEvent }],
        },
        UiElement::Checkbox { label, state } => QxWidget {
            kind: WidgetKind::Checkbox, layout: LayoutMode::Flow, role: "checkbox",
            accessibility: QxAccessibility { role: AccessibilityRole::Checkbox, label: Some(label.clone()), focusable: true, ..QxAccessibility::default() },
            value: Some(QxValue::Binding(state.clone())), children: Vec::new(),
            event_bindings: vec![QxEventBinding { event: QxEventKind::Change, state_name: state.clone(), operation: QxStateOperation::SetFromEvent }],
        },
        UiElement::Image { source, alt } => QxWidget {
            kind: WidgetKind::Image, layout: LayoutMode::Flow, role: "image",
            accessibility: QxAccessibility { role: AccessibilityRole::Image, label: Some(alt.clone()), focusable: false, ..QxAccessibility::default() },
            value: Some(QxValue::String(source.clone())), children: Vec::new(), event_bindings: Vec::new(),
        },
        UiElement::Text(value) => {
            let value = match value {
                UiLiteralOrBinding::Literal(value) => literal(value.clone()),
                UiLiteralOrBinding::Binding(name) => QxValue::Binding(name.clone()),
            };
            QxWidget { kind: WidgetKind::Text, layout: LayoutMode::Flow, role: "text", accessibility: QxAccessibility { role: AccessibilityRole::Text, label: match &value { QxValue::String(text) => Some(text.clone()), _ => None }, focusable: false, ..QxAccessibility::default() },
                value: Some(value), children: Vec::new(), event_bindings: Vec::new() }
        }
        UiElement::Badge { label } => QxWidget {
            kind: WidgetKind::Badge, layout: LayoutMode::Flow, role: "badge",
            accessibility: QxAccessibility { role: AccessibilityRole::Text, label: Some(label.clone()), focusable: false, ..QxAccessibility::default() },
            value: Some(QxValue::String(label.clone())), children: Vec::new(), event_bindings: Vec::new(),
        },
        UiElement::Avatar { label, source } => QxWidget {
            kind: WidgetKind::Avatar, layout: LayoutMode::Flow, role: "avatar",
            accessibility: QxAccessibility { role: AccessibilityRole::Image, label: Some(label.clone()), focusable: false, ..QxAccessibility::default() },
            value: source.clone().map(QxValue::String), children: Vec::new(), event_bindings: Vec::new(),
        },
        UiElement::Divider => QxWidget {
            kind: WidgetKind::Divider, layout: LayoutMode::Flow, role: "divider",
            accessibility: QxAccessibility { role: AccessibilityRole::Separator, label: Some("Section divider".into()), focusable: false, ..QxAccessibility::default() },
            value: None, children: Vec::new(), event_bindings: Vec::new(),
        },
        UiElement::Link { label, href } => QxWidget {
            kind: WidgetKind::Link, layout: LayoutMode::Flow, role: "link",
            accessibility: QxAccessibility { role: AccessibilityRole::Link, label: Some(label.clone()), focusable: true, ..QxAccessibility::default() },
            value: Some(QxValue::String(href.clone())), children: Vec::new(), event_bindings: Vec::new(),
        },
        UiElement::Progress { value } => QxWidget {
            kind: WidgetKind::Progress, layout: LayoutMode::Flow, role: "progress",
            accessibility: QxAccessibility { role: AccessibilityRole::ProgressBar, label: Some("Progress".into()), focusable: false, ..QxAccessibility::default() },
            value: Some(QxValue::Integer(*value)), children: Vec::new(), event_bindings: Vec::new(),
        },
        UiElement::Container { layout, children } => QxWidget {
            kind: WidgetKind::Surface,
            layout: match layout {
                UiLayoutKind::Surface => LayoutMode::Flow,
                UiLayoutKind::Row => LayoutMode::Row,
                UiLayoutKind::Column => LayoutMode::Column,
                UiLayoutKind::Overlay => LayoutMode::Overlay,
                UiLayoutKind::Card => LayoutMode::Card,
                UiLayoutKind::Grid => LayoutMode::Grid,
                UiLayoutKind::Scroll => LayoutMode::Scroll,
            },
            role: if *layout == UiLayoutKind::Card { "card" } else { "layout-container" },
            accessibility: QxAccessibility { role: AccessibilityRole::Group, label: None, focusable: false, ..QxAccessibility::default() }, value: None,
            children: lower_elements(children), event_bindings: Vec::new(),
        },
    }).collect()
}

fn literal(value: UiLiteral) -> QxValue {
    match value {
        UiLiteral::Integer(value) => QxValue::Integer(value),
        UiLiteral::Boolean(value) => QxValue::Boolean(value),
        UiLiteral::String(value) => QxValue::String(value),
    }
}


/// Semantic drawing primitive consumed by native or browser rendering adapters.
#[derive(Debug, Clone, PartialEq)]
pub enum QxRenderPrimitive {
    Surface,
    Text { text: String },
    Button { label: String },
    Image { source: String, alt: String },
    TextInput { value: String, label: String, placeholder: Option<String> },
    Checkbox { checked: bool, label: String },
    Badge { label: String },
    Avatar { source: Option<String>, label: String },
    Divider,
    Link { label: String, href: String },
    Progress { value: u8 },
}

/// One positioned, accessible node in a renderer-independent frame.
#[derive(Debug, Clone, PartialEq)]
pub struct QxRenderCommand {
    pub path: Vec<usize>,
    pub bounds: QxRect,
    pub primitive: QxRenderPrimitive,
    pub accessibility: QxAccessibility,
}

/// A screen-reader-ready semantic node derived from a positioned UI command.
/// Native adapters map these stable fields to Android accessibility nodes,
/// iOS UIAccessibility elements, or desktop accessibility APIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxAccessibilityNode {
    pub path: Vec<usize>,
    pub role: AccessibilityRole,
    pub label: Option<String>,
    pub description: Option<String>,
    pub hint: Option<String>,
    pub value: Option<String>,
    pub required: bool,
    pub invalid: bool,
    pub live_region: QxLiveRegion,
    pub focusable: bool,
    pub focused: bool,
    pub enabled: bool,
}

/// Complete frame submitted to a platform renderer.
#[derive(Debug, Clone, PartialEq)]
pub struct QxRenderFrame {
    pub component_name: String,
    pub viewport: QxRect,
    pub commands: Vec<QxRenderCommand>,
    /// Semantic accessibility tree in visual/document traversal order.
    pub accessibility_nodes: Vec<QxAccessibilityNode>,
    /// Focus and text-editing metadata consumed by renderers that support it.
    pub focused_path: Option<Vec<usize>>,
    pub cursor_byte: Option<usize>,
    pub selection: Option<std::ops::Range<usize>>,
    /// Number of visual text lines scrolled above the focused input viewport.
    pub text_scroll_lines: usize,
}

/// Platform boundary: native Android/iOS/desktop adapters implement this
/// trait and translate Qorvexa semantic commands into host drawing operations.
pub trait QxRenderBackend {
    fn submit_frame(&mut self, frame: &QxRenderFrame) -> Result<(), String>;
}

/// Build a validated semantic render frame from a resolved UI document and
/// its matching logical layout result. This performs no HTML/CSS generation.
pub fn build_render_frame(
    document: &QxUiDocument,
    layout: &QxLayoutResult,
) -> Result<QxRenderFrame, QxUiError> {
    if !layout.viewport.x.is_finite() || !layout.viewport.y.is_finite()
        || !layout.viewport.width.is_finite() || !layout.viewport.height.is_finite()
        || layout.viewport.width < 0.0 || layout.viewport.height < 0.0
    {
        return Err(QxUiError("render viewport is invalid".into()));
    }
    let mut bounds_by_path = BTreeMap::new();
    for item in &layout.boxes {
        let bounds = item.bounds;
        if !bounds.x.is_finite() || !bounds.y.is_finite()
            || !bounds.width.is_finite() || !bounds.height.is_finite()
            || bounds.width < 0.0 || bounds.height < 0.0
        {
            return Err(QxUiError(format!("invalid render bounds at path {:?}", item.path)));
        }
        if bounds_by_path.insert(item.path.clone(), bounds).is_some() {
            return Err(QxUiError(format!("duplicate layout path {:?}", item.path)));
        }
    }
    let mut commands = Vec::new();
    fn lower(
        widget: &QxWidget,
        path: &mut Vec<usize>,
        bounds: &BTreeMap<Vec<usize>, QxRect>,
        commands: &mut Vec<QxRenderCommand>,
    ) -> Result<(), QxUiError> {
        let rect = bounds.get(path).copied()
            .ok_or_else(|| QxUiError(format!("layout is missing widget path {:?}", path)))?;
        let label = widget.accessibility.label.clone().unwrap_or_default();
        let primitive = match widget.kind {
            WidgetKind::Surface => QxRenderPrimitive::Surface,
            WidgetKind::Text => {
                let text = match &widget.value {
                    Some(QxValue::String(text)) => text.clone(),
                    Some(QxValue::Integer(value)) => value.to_string(),
                    Some(QxValue::Boolean(value)) => value.to_string(),
                    Some(QxValue::Binding(name)) => return Err(QxUiError(format!("unresolved text binding '{name}'"))),
                    None => String::new(),
                };
                QxRenderPrimitive::Text { text }
            }
            WidgetKind::Button => {
                let value_label = match &widget.value {
                    Some(QxValue::String(value)) => value.clone(),
                    _ => label.clone(),
                };
                QxRenderPrimitive::Button { label: if label.is_empty() { value_label } else { label.clone() } }
            }
            WidgetKind::Image => {
                let source = match &widget.value {
                    Some(QxValue::String(source)) => source.clone(),
                    _ => return Err(QxUiError("image widget is missing its source".into())),
                };
                QxRenderPrimitive::Image { source, alt: label.clone() }
            }
            WidgetKind::TextInput => {
                let value = match &widget.value {
                    Some(QxValue::String(value)) => value.clone(),
                    Some(QxValue::Binding(name)) => return Err(QxUiError(format!("unresolved text-input binding '{name}'"))),
                    _ => String::new(),
                };
                let placeholder = widget.children.first().and_then(|child| child.accessibility.label.clone());
                QxRenderPrimitive::TextInput { value, label, placeholder }
            }
            WidgetKind::Checkbox => {
                let checked = match &widget.value {
                    Some(QxValue::Boolean(value)) => *value,
                    Some(QxValue::Binding(name)) => return Err(QxUiError(format!("unresolved checkbox binding '{name}'"))),
                    _ => false,
                };
                QxRenderPrimitive::Checkbox { checked, label }
            }
            WidgetKind::Badge => QxRenderPrimitive::Badge {
                label: widget.value.as_ref().and_then(|value| match value { QxValue::String(text) => Some(text.clone()), _ => None }).unwrap_or(label),
            },
            WidgetKind::Avatar => QxRenderPrimitive::Avatar {
                source: widget.value.as_ref().and_then(|value| match value { QxValue::String(source) => Some(source.clone()), _ => None }),
                label,
            },
            WidgetKind::Divider => QxRenderPrimitive::Divider,
            WidgetKind::Link => {
                let href = widget.value.as_ref().and_then(|value| match value { QxValue::String(href) => Some(href.clone()), _ => None })
                    .ok_or_else(|| QxUiError("link widget is missing its destination".into()))?;
                QxRenderPrimitive::Link { label, href }
            }
            WidgetKind::Progress => {
                let value = match &widget.value {
                    Some(QxValue::Integer(value)) if (0..=100).contains(value) => *value as u8,
                    _ => return Err(QxUiError("progress widget value must be an integer from 0 to 100".into())),
                };
                QxRenderPrimitive::Progress { value }
            }
        };
        commands.push(QxRenderCommand {
            path: path.clone(),
            bounds: rect,
            primitive,
            accessibility: widget.accessibility.clone(),
        });
        for (index, child) in widget.children.iter().enumerate() {
            path.push(index);
            lower(child, path, bounds, commands)?;
            path.pop();
        }
        Ok(())
    }
    lower(&document.root, &mut Vec::new(), &bounds_by_path, &mut commands)?;
    if commands.len() != bounds_by_path.len() {
        return Err(QxUiError("layout contains boxes that do not match the UI document".into()));
    }
    let accessibility_nodes = commands.iter().map(|command| {
        let value = match &command.primitive {
            QxRenderPrimitive::Text { text } => Some(text.clone()),
            QxRenderPrimitive::Button { label } => Some(label.clone()),
            QxRenderPrimitive::TextInput { value, .. } => Some(value.clone()),
            QxRenderPrimitive::Checkbox { checked, .. } => Some(if *checked { "checked" } else { "not checked" }.to_owned()),
            QxRenderPrimitive::Badge { label } | QxRenderPrimitive::Avatar { label, .. } | QxRenderPrimitive::Link { label, .. } => Some(label.clone()),
            QxRenderPrimitive::Progress { value } => Some(format!("{value}%")),
            QxRenderPrimitive::Divider | QxRenderPrimitive::Image { .. } | QxRenderPrimitive::Surface => None,
        };
        QxAccessibilityNode {
            path: command.path.clone(),
            role: command.accessibility.role,
            label: command.accessibility.label.clone(),
            description: command.accessibility.description.clone(),
            hint: command.accessibility.hint.clone(),
            value,
            required: command.accessibility.required,
            invalid: command.accessibility.invalid,
            live_region: command.accessibility.live_region,
            focusable: command.accessibility.focusable,
            focused: false,
            enabled: true,
        }
    }).collect();
    Ok(QxRenderFrame {
        component_name: document.component_name.clone(),
        viewport: layout.viewport,
        commands,
        accessibility_nodes,
        focused_path: None,
        cursor_byte: None,
        selection: None,
        text_scroll_lines: 0,
    })
}

/// Submit a validated frame to a platform-provided rendering backend.
pub fn render_frame<B: QxRenderBackend>(
    backend: &mut B,
    frame: &QxRenderFrame,
) -> Result<(), QxUiError> {
    backend.submit_frame(frame).map_err(|message| {
        QxUiError(if message.trim().is_empty() {
            "render backend failed without an error detail".into()
        } else {
            format!("render backend failed: {message}")
        })
    })
}

/// Export a typed UI document for the Qorvexa browser adapter.
/// This is a data contract, not executable JavaScript or HTML.
pub fn document_to_json(document: &QxUiDocument) -> Result<String, QxUiError> {
    fn value(value: &QxValue) -> serde_json::Value {
        match value {
            QxValue::Integer(number) => serde_json::json!({"type":"integer","value":number}),
            QxValue::Boolean(boolean) => serde_json::json!({"type":"boolean","value":boolean}),
            QxValue::String(text) => serde_json::json!({"type":"string","value":text}),
            QxValue::Binding(name) => serde_json::json!({"type":"binding","name":name}),
        }
    }
    fn event_name(event: QxEventKind) -> &'static str {
        match event {
            QxEventKind::Activate => "activate",
            QxEventKind::Input => "input",
            QxEventKind::Change => "change",
            QxEventKind::Submit => "submit",
        }
    }
    fn widget(node: &QxWidget) -> serde_json::Value {
        let kind = match node.kind {
            WidgetKind::Surface => "surface",
            WidgetKind::Button => "button",
            WidgetKind::Text => "text",
            WidgetKind::Image => "image",
            WidgetKind::TextInput => "textInput",
            WidgetKind::Checkbox => "checkbox",
            WidgetKind::Badge => "badge",
            WidgetKind::Avatar => "avatar",
            WidgetKind::Divider => "divider",
            WidgetKind::Link => "link",
            WidgetKind::Progress => "progress",
        };
        let layout = match node.layout {
            LayoutMode::Flow => "flow",
            LayoutMode::Row => "row",
            LayoutMode::Column => "column",
            LayoutMode::Overlay => "overlay",
            LayoutMode::Card => "card",
            LayoutMode::Grid => "grid",
            LayoutMode::Scroll => "scroll",
        };
        let accessibility_role = match node.accessibility.role {
            AccessibilityRole::Application => "application",
            AccessibilityRole::Group => "group",
            AccessibilityRole::Button => "button",
            AccessibilityRole::Text => "text",
            AccessibilityRole::TextInput => "textInput",
            AccessibilityRole::Checkbox => "checkbox",
            AccessibilityRole::Image => "image",
            AccessibilityRole::Link => "link",
            AccessibilityRole::ProgressBar => "progressbar",
            AccessibilityRole::Separator => "separator",
        };
        let events = node.event_bindings.iter().map(|binding| {
            let operation = match &binding.operation {
                QxStateOperation::Set(value_to_set) => serde_json::json!({"kind":"set","value":value(value_to_set)}),
                QxStateOperation::SetFromEvent => serde_json::json!({"kind":"eventValue"}),
                QxStateOperation::Increment(amount) => serde_json::json!({"kind":"increment","amount":amount}),
            };
            serde_json::json!({
                "event": event_name(binding.event),
                "state": binding.state_name,
                "operation": operation
            })
        }).collect::<Vec<_>>();
        serde_json::json!({
            "kind": kind,
            "layout": layout,
            "role": node.role,
            "accessibility": {
                "role": accessibility_role,
                "label": node.accessibility.label,
                "focusable": node.accessibility.focusable
            },
            "value": node.value.as_ref().map(value),
            "events": events,
            "children": node.children.iter().map(widget).collect::<Vec<_>>()
        })
    }
    let manifest = serde_json::json!({
        "schemaVersion": 1,
        "runtime": "qorvexa-web",
        "component": document.component_name,
        "states": document.states.iter().map(|state| serde_json::json!({
            "name": state.name,
            "initial": value(&state.initial)
        })).collect::<Vec<_>>(),
        "root": widget(&document.root)
    });
    serde_json::to_string_pretty(&manifest)
        .map_err(|error| QxUiError(format!("could not serialize Qorvexa UI manifest: {error}")))
}

#[cfg(test)]
mod web_manifest_tests {
    use super::*;
    use crate::ui_dsl::parse_component_source;

    #[test]
    fn exports_typed_manifest_with_nested_events_and_state_bindings() {
        let source = r#"
            component Counter {
                state count: integer = 0
                surface {
                    row {
                        button("Increase") { on click { count = count + 1 } }
                        text(count)
                    }
                }
            }
        "#;
        let component = parse_component_source(source).unwrap();
        let manifest = document_to_json(&lower_component(&component)).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(parsed["schemaVersion"], 1);
        assert_eq!(parsed["runtime"], "qorvexa-web");
        assert_eq!(parsed["component"], "Counter");
        assert_eq!(parsed["states"][0]["initial"]["value"], 0);
        assert_eq!(parsed["root"]["children"][0]["children"][0]["children"][0]["events"][0]["operation"]["kind"], "increment");
        assert_eq!(parsed["root"]["children"][0]["children"][0]["children"][1]["value"]["name"], "count");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_dsl::parse_component_source;

    #[test]
    fn lowers_component_and_preserves_typed_state_declarations() {
        let source = r#"
            component Counter {
                state count: integer = 0
                button("Increase") { on click { count = count + 1 } }
                text(count)
            }
        "#;
        let component = parse_component_source(source).unwrap();
        let document = lower_component(&component);
        assert_eq!(document.component_name, "Counter");
        assert_eq!(document.root.kind, WidgetKind::Surface);
        assert_eq!(document.root.layout, LayoutMode::Column);
        assert_eq!(document.states, vec![QxStateDefinition { name: "count".into(), initial: QxValue::Integer(0) }]);
        assert_eq!(document.root.children[0].kind, WidgetKind::Button);
        assert_eq!(document.root.children[0].event_bindings[0].event, QxEventKind::Activate);
        assert_eq!(document.root.children[0].event_bindings[0].operation, QxStateOperation::Increment(1));
        assert_eq!(document.root.children[1].value, Some(QxValue::Binding("count".into())));
    }

    #[test]
    fn logical_layout_engine_assigns_nested_row_and_column_geometry() {
        let source = r#"
            component Dashboard {
                surface {
                    row {
                        text("Left")
                        column {
                            text("Top")
                            text("Bottom")
                        }
                    }
                }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let result = layout_document(&document, QxRect {
            x: 10.0, y: 20.0, width: 400.0, height: 200.0,
        }).unwrap();
        assert_eq!(result.boxes[0].bounds, result.viewport);
        let left = result.boxes.iter().find(|item| item.path == vec![0, 0, 0]).unwrap();
        let right = result.boxes.iter().find(|item| item.path == vec![0, 0, 1]).unwrap();
        assert_eq!(left.bounds.width, 196.0);
        assert_eq!(right.bounds.x, 214.0);
        assert_eq!(right.bounds.width, 196.0);
        let top = result.boxes.iter().find(|item| item.path == vec![0, 0, 1, 0]).unwrap();
        let bottom = result.boxes.iter().find(|item| item.path == vec![0, 0, 1, 1]).unwrap();
        assert_eq!(top.bounds.height, 96.0);
        assert_eq!(bottom.bounds.y, 124.0);
    }

    #[test]
    fn configurable_layout_applies_padding_gaps_and_alignment() {
        let source = r#"
            component Pair {
                row { text("A") text("B") }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let config = QxLayoutConfig {
            padding: 10.0,
            gap: 20.0,
            main_alignment: QxMainAlignment::SpaceBetween,
            cross_alignment: QxCrossAlignment::Center,
            cross_size: Some(40.0),
            main_size: Some(60.0),
            flex_weights: BTreeMap::new(),
            intrinsic_sizes: BTreeMap::new(),
        };
        let result = layout_document_with_config(&document, QxRect {
            x: 0.0, y: 0.0, width: 300.0, height: 100.0,
        }, config).unwrap();
        let first = result.boxes.iter().find(|item| item.path == vec![0]).unwrap();
        let second = result.boxes.iter().find(|item| item.path == vec![1]).unwrap();
        assert_eq!(first.bounds.x, 10.0);
        assert_eq!(first.bounds.width, 60.0);
        assert_eq!(first.bounds.y, 30.0);
        assert_eq!(first.bounds.height, 40.0);
        assert_eq!(second.bounds.x, 230.0);
        assert_eq!(second.bounds.width, 60.0);
        assert_eq!(second.bounds.y, 30.0);
    }

    #[test]
    fn flex_weights_distribute_main_axis_space_proportionally() {
        let source = r#"
            component Pair {
                row { text("A") text("B") }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut config = QxLayoutConfig { gap: 10.0, ..QxLayoutConfig::default() };
        config.flex_weights.insert(vec![], vec![1.0, 2.0]);
        let result = layout_document_with_config(&document, QxRect {
            x: 0.0, y: 0.0, width: 310.0, height: 80.0,
        }, config).unwrap();
        let first = result.boxes.iter().find(|item| item.path == vec![0]).unwrap();
        let second = result.boxes.iter().find(|item| item.path == vec![1]).unwrap();
        assert_eq!(first.bounds.width, 100.0);
        assert_eq!(second.bounds.width, 200.0);
        assert_eq!(second.bounds.x, 110.0);
    }

    #[test]
    fn invalid_flex_weights_are_rejected() {
        let source = r#"
            component Pair {
                row { text("A") text("B") }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut config = QxLayoutConfig::default();
        config.flex_weights.insert(vec![], vec![1.0, f32::NAN]);
        assert!(layout_document_with_config(&document, QxRect {
            x: 0.0, y: 0.0, width: 200.0, height: 80.0,
        }, config).is_err());
    }

    #[test]
    fn responsive_layout_selects_the_largest_matching_breakpoint() {
        let source = r#"
            component Pair {
                row { text("A") text("B") }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let base = QxLayoutConfig { gap: 4.0, ..QxLayoutConfig::default() };
        let compact = QxLayoutConfig { gap: 12.0, ..QxLayoutConfig::default() };
        let wide = QxLayoutConfig { gap: 30.0, ..QxLayoutConfig::default() };
        let rules = [
            QxResponsiveBreakpoint { min_width: 400.0, config: compact },
            QxResponsiveBreakpoint { min_width: 800.0, config: wide },
        ];
        let result = layout_document_responsive(&document, QxRect {
            x: 0.0, y: 0.0, width: 900.0, height: 100.0,
        }, base, &rules).unwrap();
        let first = result.boxes.iter().find(|item| item.path == vec![0]).unwrap();
        let second = result.boxes.iter().find(|item| item.path == vec![1]).unwrap();
        assert_eq!(second.bounds.x - (first.bounds.x + first.bounds.width), 30.0);
    }

    #[test]
    fn intrinsic_sizes_drive_child_geometry_and_cross_alignment() {
        let source = r#"
            component Pair {
                row { text("Short") text("Longer") }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut config = QxLayoutConfig {
            cross_alignment: QxCrossAlignment::Center,
            ..QxLayoutConfig::default()
        };
        config.intrinsic_sizes.insert(vec![0], QxSize { width: 70.0, height: 20.0 });
        config.intrinsic_sizes.insert(vec![1], QxSize { width: 100.0, height: 30.0 });
        let result = layout_document_with_config(&document, QxRect {
            x: 0.0, y: 0.0, width: 300.0, height: 100.0,
        }, config).unwrap();
        let first = result.boxes.iter().find(|item| item.path == vec![0]).unwrap();
        let second = result.boxes.iter().find(|item| item.path == vec![1]).unwrap();
        assert_eq!(first.bounds.width, 70.0);
        assert_eq!(first.bounds.height, 20.0);
        assert_eq!(first.bounds.y, 40.0);
        assert_eq!(second.bounds.width, 100.0);
        assert_eq!(second.bounds.height, 30.0);
        assert_eq!(second.bounds.x, 78.0);
        assert_eq!(second.bounds.y, 35.0);
    }

    #[test]
    fn text_measurement_supports_newlines_and_wrapping() {
        let measured = measure_text("Qorvexa UI", QxTextMetrics {
            glyph_advance: 8.0,
            line_height: 18.0,
            max_width: Some(40.0),
        }).unwrap();
        assert_eq!(measured.width, 40.0);
        assert_eq!(measured.height, 36.0);
        let multiline = measure_text("Qorvexa\nUI", QxTextMetrics {
            glyph_advance: 8.0,
            line_height: 18.0,
            max_width: None,
        }).unwrap();
        assert_eq!(multiline.height, 36.0);
    }

    #[test]
    fn invalid_text_metrics_are_rejected() {
        assert!(measure_text("text", QxTextMetrics {
            glyph_advance: 0.0, line_height: 18.0, max_width: None,
        }).is_err());
    }

    #[test]
    fn render_frame_lowers_widgets_to_semantic_primitives() {
        let source = r#"
            component RenderDemo {
                state email: string = ""
                state accepted: boolean = false
                text("Hello Qorvexa")
                button("Continue")
                image("/assets/logo.png", "Qorvexa logo")
                text_input("Email", "you@example.com", email)
                checkbox("Accept", accepted)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut runtime = QxUiRuntime::new(document).unwrap();
        runtime.dispatch_path_with_value(&[3], QxEventKind::Input, Some(QxValue::String("a@b.com".into()))).unwrap();
        runtime.dispatch_path_with_value(&[4], QxEventKind::Change, Some(QxValue::Boolean(true))).unwrap();
        let resolved = runtime.resolved_document().unwrap();
        let layout = layout_document(&resolved, QxRect {
            x: 0.0, y: 0.0, width: 400.0, height: 600.0,
        }).unwrap();
        let frame = build_render_frame(&resolved, &layout).unwrap();
        assert_eq!(frame.component_name, "RenderDemo");
        assert!(frame.commands.iter().any(|command| matches!(
            &command.primitive, QxRenderPrimitive::Text { text } if text == "Hello Qorvexa"
        )));
        assert!(frame.commands.iter().any(|command| matches!(
            &command.primitive, QxRenderPrimitive::Button { label } if label == "Continue"
        )));
        assert!(frame.commands.iter().any(|command| matches!(
            &command.primitive, QxRenderPrimitive::TextInput { value, .. } if value == "a@b.com"
        )));
        assert!(frame.commands.iter().any(|command| matches!(
            &command.primitive, QxRenderPrimitive::Checkbox { checked: true, .. }
        )));
        let email_node = frame.accessibility_nodes.iter().find(|node| node.label.as_deref() == Some("Email")).unwrap();
        assert_eq!(email_node.role, AccessibilityRole::TextInput);
        assert_eq!(email_node.value.as_deref(), Some("a@b.com"));
        assert!(email_node.focusable);
        let checkbox_node = frame.accessibility_nodes.iter().find(|node| node.label.as_deref() == Some("Accept")).unwrap();
        assert_eq!(checkbox_node.value.as_deref(), Some("checked"));
    }

    #[test]
    fn accessibility_actions_focus_activate_set_text_and_emit_events() {
        struct RecordingBackend;
        impl QxRenderBackend for RecordingBackend {
            fn submit_frame(&mut self, _frame: &QxRenderFrame) -> Result<(), String> { Ok(()) }
        }
        let source = r#"
            component AccessibleActions {
                state email: string = "old"
                state accepted: boolean = false
                text_input("Email", "name@example.com", email)
                checkbox("Accept terms", accepted)
                button("Continue") {}
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(document, QxRect {
            x: 0.0, y: 0.0, width: 320.0, height: 180.0,
        }, QxLayoutConfig::default()).unwrap();
        let mut backend = RecordingBackend;
        assert!(session.dispatch_accessibility_action(&[0], QxAccessibilityAction::Focus, &mut backend).unwrap());
        assert_eq!(session.focused_path(), Some(&[0][..]));
        let focused = session.take_accessibility_events();
        assert_eq!(focused[0].kind, QxAccessibilityEventKind::Focused);
        assert_eq!(focused[0].label.as_deref(), Some("Email"));

        assert!(session.dispatch_accessibility_action(&[0], QxAccessibilityAction::SetText("new@example.com".into()), &mut backend).unwrap());
        assert_eq!(session.runtime().state("email"), Some(&QxValue::String("new@example.com".into())));
        assert_eq!(session.take_accessibility_events()[0].kind, QxAccessibilityEventKind::ValueChanged);

        assert!(session.dispatch_accessibility_action(&[1], QxAccessibilityAction::SetChecked(true), &mut backend).unwrap());
        assert_eq!(session.runtime().state("accepted"), Some(&QxValue::Boolean(true)));
        assert_eq!(session.take_accessibility_events()[0].value.as_deref(), Some("checked"));

        assert!(session.dispatch_accessibility_action(&[2], QxAccessibilityAction::Activate, &mut backend).unwrap());
        assert_eq!(session.take_accessibility_events()[0].kind, QxAccessibilityEventKind::Activated);
    }

    #[test]
    fn accessibility_bridge_flushes_events_and_preserves_them_on_failure() {
        struct RecordingBridge { received: Vec<QxAccessibilityEvent>, fail_after: usize }
        impl QxAccessibilityBridge for RecordingBridge {
            fn publish(&mut self, event: &QxAccessibilityEvent) -> Result<(), String> {
                if self.received.len() >= self.fail_after { return Err("host unavailable".into()); }
                self.received.push(event.clone());
                Ok(())
            }
        }
        struct RecordingBackend;
        impl QxRenderBackend for RecordingBackend {
            fn submit_frame(&mut self, _frame: &QxRenderFrame) -> Result<(), String> { Ok(()) }
        }
        let source = r#"component BridgeDemo {
            state accepted: boolean = false
            checkbox("Accept", accepted)
        }"#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(document, QxRect {
            x: 0.0, y: 0.0, width: 200.0, height: 100.0,
        }, QxLayoutConfig::default()).unwrap();
        let mut backend = RecordingBackend;
        session.focus_next(false);
        session.dispatch_accessibility_action(&[0], QxAccessibilityAction::SetChecked(true), &mut backend).unwrap();
        let mut bridge = RecordingBridge { received: Vec::new(), fail_after: 1 };
        assert!(session.flush_accessibility_events(&mut bridge).is_err());
        assert_eq!(bridge.received.len(), 1);
        assert_eq!(session.take_accessibility_events().len(), 1);
    }

    #[test]
    fn ordinary_keyboard_and_pointer_interactions_emit_accessibility_events() {
        struct RecordingBackend;
        impl QxRenderBackend for RecordingBackend {
            fn submit_frame(&mut self, _frame: &QxRenderFrame) -> Result<(), String> { Ok(()) }
        }
        let source = r#"
            component NativeAccessibility {
                state email: string = ""
                state accepted: boolean = false
                text_input("Email", "name@example.com", email)
                checkbox("Accept terms", accepted)
                button("Continue") {}
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(document, QxRect {
            x: 0.0, y: 0.0, width: 320.0, height: 180.0,
        }, QxLayoutConfig::default()).unwrap();
        let mut backend = RecordingBackend;

        assert_eq!(session.focus_next(false), Some(vec![0]));
        assert_eq!(session.take_accessibility_events()[0].kind, QxAccessibilityEventKind::Focused);
        session.dispatch_focused_text("a", &mut backend).unwrap();
        let changed = session.take_accessibility_events();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].kind, QxAccessibilityEventKind::ValueChanged);
        assert_eq!(changed[0].value.as_deref(), Some("a"));

        assert_eq!(session.focus_next(false), Some(vec![1]));
        session.take_accessibility_events();
        assert!(session.dispatch_key(QxKeyEvent {
            key: QxKey::Enter,
            modifiers: QxKeyModifiers { control: false, shift: false, alt: false },
        }, &mut backend).unwrap());
        let toggled = session.take_accessibility_events();
        assert_eq!(toggled.len(), 1);
        assert_eq!(toggled[0].kind, QxAccessibilityEventKind::ValueChanged);
        assert_eq!(toggled[0].value.as_deref(), Some("checked"));

        let document = session.runtime().resolved_document().unwrap();
        let layout = layout_document_with_config(&document, session.viewport(), QxLayoutConfig::default()).unwrap();
        let button = layout.boxes.iter().find(|item| item.path == vec![2]).unwrap().bounds;
        let x = button.x + button.width / 2.0;
        let y = button.y + button.height / 2.0;
        session.dispatch_pointer_release(x, y, &mut backend).unwrap();
        let activated = session.take_accessibility_events();
        assert_eq!(activated.len(), 2);
        assert_eq!(activated[0].kind, QxAccessibilityEventKind::Focused);
        assert_eq!(activated[1].kind, QxAccessibilityEventKind::Activated);
        assert_eq!(activated[1].label.as_deref(), Some("Continue"));
    }

    #[test]
    fn accessibility_metadata_survives_semantic_frame_lowering() {
        let source = r#"
            component AccessibleForm {
                state email: string = ""
                text_input("Email", "name@example.com", email)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut runtime = QxUiRuntime::new(document).unwrap();
        let input = &mut runtime.document.root.children[0];
        input.accessibility.description = Some("Enter the address used for account recovery.".into());
        input.accessibility.hint = Some("name@example.com".into());
        input.accessibility.required = true;
        input.accessibility.invalid = true;
        input.accessibility.live_region = QxLiveRegion::Assertive;
        let resolved = runtime.resolved_document().unwrap();
        let layout = layout_document(&resolved, QxRect {
            x: 0.0, y: 0.0, width: 320.0, height: 120.0,
        }).unwrap();
        let frame = build_render_frame(&resolved, &layout).unwrap();
        let node = frame.accessibility_nodes.iter().find(|node| node.label.as_deref() == Some("Email")).unwrap();
        assert_eq!(node.description.as_deref(), Some("Enter the address used for account recovery."));
        assert_eq!(node.hint.as_deref(), Some("name@example.com"));
        assert!(node.required);
        assert!(node.invalid);
        assert_eq!(node.live_region, QxLiveRegion::Assertive);
    }

    #[test]
    fn rich_social_widgets_lower_to_accessible_semantic_render_primitives() {
        let source = r#"
            component FeedCard {
                avatar("Jane Doe", "/avatars/jane.png")
                badge("Verified")
                link("Open profile", "/users/jane")
                progress(75)
                divider()
            }
        "#;
        let component = crate::ui_dsl::parse_component_source(source).unwrap();
        let document = lower_component(&component);
        let runtime = QxUiRuntime::new(document).unwrap();
        let resolved = runtime.resolved_document().unwrap();
        let layout = layout_document(&resolved, QxRect { x: 0.0, y: 0.0, width: 360.0, height: 240.0 }).unwrap();
        let frame = build_render_frame(&resolved, &layout).unwrap();
        assert!(frame.commands.iter().any(|command| matches!(&command.primitive,
            QxRenderPrimitive::Avatar { source: Some(source), label } if source == "/avatars/jane.png" && label == "Jane Doe")));
        assert!(frame.commands.iter().any(|command| matches!(&command.primitive,
            QxRenderPrimitive::Badge { label } if label == "Verified")));
        assert!(frame.commands.iter().any(|command| matches!(&command.primitive,
            QxRenderPrimitive::Link { label, href } if label == "Open profile" && href == "/users/jane")));
        assert!(frame.commands.iter().any(|command| matches!(&command.primitive,
            QxRenderPrimitive::Progress { value: 75 })));
        assert!(frame.commands.iter().any(|command| matches!(&command.primitive, QxRenderPrimitive::Divider)));
        assert!(frame.accessibility_nodes.iter().any(|node| node.role == AccessibilityRole::Link && node.focusable));
    }

    #[test]
    fn grid_layout_places_items_in_two_columns() {
        let component = crate::ui_dsl::parse_component_source(
            "component Dashboard { grid { card { text(\"A\") } card { text(\"B\") } card { text(\"C\") } } }"
        ).unwrap();
        let document = lower_component(&component);
        let layout = layout_document(&document, QxRect { x: 0.0, y: 0.0, width: 300.0, height: 300.0 }).unwrap();
        let first = layout.boxes.iter().find(|item| item.path == vec![0, 0]).unwrap();
        let second = layout.boxes.iter().find(|item| item.path == vec![0, 1]).unwrap();
        let third = layout.boxes.iter().find(|item| item.path == vec![0, 2]).unwrap();
        assert!(second.bounds.x > first.bounds.x);
        assert!(third.bounds.y > first.bounds.y);
    }

    #[test]
    fn render_frame_rejects_missing_and_duplicate_layout_paths() {
        let source = r#"
            component RenderDemo { text("Hello") }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let layout = layout_document(&document, QxRect {
            x: 0.0, y: 0.0, width: 100.0, height: 100.0,
        }).unwrap();
        let mut missing = layout.clone();
        missing.boxes.pop();
        assert!(build_render_frame(&document, &missing).is_err());
        let mut duplicate = layout;
        duplicate.boxes.push(duplicate.boxes[0].clone());
        assert!(build_render_frame(&document, &duplicate).is_err());
    }

    #[test]
    fn render_backend_receives_complete_frame() {
        struct RecordingBackend { received: bool }
        impl QxRenderBackend for RecordingBackend {
            fn submit_frame(&mut self, frame: &QxRenderFrame) -> Result<(), String> {
                self.received = !frame.commands.is_empty();
                Ok(())
            }
        }
        let source = r#"component RenderDemo { text("Ready") }"#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let layout = layout_document(&document, QxRect {
            x: 0.0, y: 0.0, width: 100.0, height: 100.0,
        }).unwrap();
        let frame = build_render_frame(&document, &layout).unwrap();
        let mut backend = RecordingBackend { received: false };
        render_frame(&mut backend, &frame).unwrap();
        assert!(backend.received);
    }

    #[test]
    fn ui_session_presents_resizes_and_dispatches_interactive_state() {
        struct RecordingBackend { frames: Vec<QxRenderFrame> }
        impl QxRenderBackend for RecordingBackend {
            fn submit_frame(&mut self, frame: &QxRenderFrame) -> Result<(), String> {
                self.frames.push(frame.clone());
                Ok(())
            }
        }
        let source = r#"
            component Counter {
                state count: integer = 0
                button("Increase") { on click { count = count + 1 } }
                text(count)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 120.0, height: 80.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        let mut backend = RecordingBackend { frames: Vec::new() };
        let first = session.present(&mut backend).unwrap();
        assert_eq!(first.viewport.width, 120.0);
        assert_eq!(session.runtime().state("count"), Some(&QxValue::Integer(0)));
        let (applied, second) = session.dispatch_and_present(
            &[0], QxEventKind::Activate, None, &mut backend,
        ).unwrap();
        assert_eq!(applied, 1);
        assert_eq!(session.runtime().state("count"), Some(&QxValue::Integer(1)));
        assert_eq!(second.commands[2].primitive, QxRenderPrimitive::Text { text: "1".into() });
        session.resize(QxRect { x: 0.0, y: 0.0, width: 320.0, height: 200.0 }).unwrap();
        let third = session.present(&mut backend).unwrap();
        assert_eq!(third.viewport.width, 320.0);
        assert_eq!(backend.frames.len(), 3);
    }

    #[test]
    fn presented_frame_carries_focus_cursor_and_selection_metadata() {
        struct CaptureBackend { frame: Option<QxRenderFrame> }
        impl QxRenderBackend for CaptureBackend {
            fn submit_frame(&mut self, frame: &QxRenderFrame) -> Result<(), String> {
                self.frame = Some(frame.clone());
                Ok(())
            }
        }
        let source = r#"
            component Form {
                state value: string = "hello"
                text_input("Value", "Type", value)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 240.0, height: 80.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        session.focus_next(false);
        session.move_cursor_left(true);
        let mut backend = CaptureBackend { frame: None };
        session.present(&mut backend).unwrap();
        let frame = backend.frame.unwrap();
        assert_eq!(frame.focused_path, Some(vec![0]));
        assert_eq!(frame.cursor_byte, Some(4));
        assert_eq!(frame.selection, Some(4..5));
        let focused = frame.accessibility_nodes.iter().find(|node| node.focused).unwrap();
        assert_eq!(focused.path, vec![0]);
        assert_eq!(focused.label.as_deref(), Some("Value"));
        assert_eq!(focused.value.as_deref(), Some("hello"));
    }

    #[test]
    fn text_editing_supports_clipboard_navigation_delete_and_history() {
        struct RecordingBackend;
        impl QxRenderBackend for RecordingBackend {
            fn submit_frame(&mut self, _frame: &QxRenderFrame) -> Result<(), String> { Ok(()) }
        }
        let source = r#"
            component Form {
                state value: string = "alpha beta"
                text_input("Value", "Type here", value)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 240.0, height: 80.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        let mut backend = RecordingBackend;
        session.focus_next(false);
        session.move_cursor_home(false);
        session.move_cursor_right(false);
        session.move_cursor_right(true);
        assert_eq!(session.copy_focused_text().as_deref(), Some("l"));
        assert_eq!(session.clipboard_contents(), Some("l"));
        session.cut_focused_text(&mut backend).unwrap();
        assert_eq!(session.runtime().state("value"), Some(&QxValue::String("apha beta".into())));
        session.undo_focused_text(&mut backend).unwrap();
        assert_eq!(session.runtime().state("value"), Some(&QxValue::String("alpha beta".into())));
        session.redo_focused_text(&mut backend).unwrap();
        assert_eq!(session.runtime().state("value"), Some(&QxValue::String("apha beta".into())));
        session.paste_focused_text(&mut backend).unwrap();
        assert_eq!(session.runtime().state("value"), Some(&QxValue::String("alpha beta".into())));
        session.move_cursor_end(false);
        session.delete_focused_text(&mut backend).unwrap();
        assert_eq!(session.runtime().state("value"), Some(&QxValue::String("alpha beta".into())));
        session.move_cursor_home(false);
        session.delete_focused_text(&mut backend).unwrap();
        assert_eq!(session.runtime().state("value"), Some(&QxValue::String("lpha beta".into())));
    }

    #[test]
    fn text_cursor_selection_and_replacement_are_unicode_safe() {
        struct RecordingBackend;
        impl QxRenderBackend for RecordingBackend {
            fn submit_frame(&mut self, _frame: &QxRenderFrame) -> Result<(), String> { Ok(()) }
        }
        let source = r#"
            component Form {
                state email: string = "ab😀cd"
                text_input("Email", "Enter email", email)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 240.0, height: 80.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        let mut backend = RecordingBackend;
        session.focus_next(false);
        session.move_cursor_left(false);
        session.move_cursor_left(true);
        assert_eq!(session.text_selection(), Some(4..8));
        session.dispatch_focused_text("X", &mut backend).unwrap();
        assert_eq!(session.runtime().state("email"), Some(&QxValue::String("abXcd".into())));
        session.select_all_focused_text();
        assert_eq!(session.text_selection(), Some(0..5));
        session.dispatch_focused_text("done", &mut backend).unwrap();
        assert_eq!(session.runtime().state("email"), Some(&QxValue::String("done".into())));
        session.move_cursor_left(false);
        session.backspace_focused_text(&mut backend).unwrap();
        assert_eq!(session.runtime().state("email"), Some(&QxValue::String("don".into())));
    }

    #[test]
    fn keyboard_focus_traverses_controls_and_edits_text_input() {
        struct RecordingBackend;
        impl QxRenderBackend for RecordingBackend {
            fn submit_frame(&mut self, _frame: &QxRenderFrame) -> Result<(), String> { Ok(()) }
        }
        let source = r#"
            component Form {
                state email: string = ""
                state accepted: boolean = false
                text_input("Email", "Enter email", email)
                checkbox("Accept", accepted)
                button("Send") { }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 320.0, height: 180.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        let mut backend = RecordingBackend;
        assert_eq!(session.focus_next(false), Some(vec![0]));
        session.dispatch_focused_text("taj", &mut backend).unwrap();
        session.dispatch_focused_text("😀", &mut backend).unwrap();
        assert_eq!(session.runtime().state("email"), Some(&QxValue::String("taj😀".into())));
        session.backspace_focused_text(&mut backend).unwrap();
        assert_eq!(session.runtime().state("email"), Some(&QxValue::String("taj".into())));
        assert_eq!(session.focus_next(false), Some(vec![1]));
        assert_eq!(session.focus_next(false), Some(vec![2]));
        assert_eq!(session.focus_next(false), Some(vec![0]));
        assert_eq!(session.focus_next(true), Some(vec![2]));
    }

    #[test]
    fn pointer_release_hit_tests_buttons_and_toggles_checkboxes() {
        struct RecordingBackend { frames: usize }
        impl QxRenderBackend for RecordingBackend {
            fn submit_frame(&mut self, _frame: &QxRenderFrame) -> Result<(), String> {
                self.frames += 1;
                Ok(())
            }
        }
        let source = r#"
            component Controls {
                state accepted: boolean = false
                checkbox("Accept", accepted)
                button("Continue") { }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 200.0, height: 100.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        let mut backend = RecordingBackend { frames: 0 };
        let layout = layout_document_with_config(
            &session.runtime().resolved_document().unwrap(), session.viewport(),
            QxLayoutConfig::default(),
        ).unwrap();
        let checkbox = layout.boxes.iter().find(|item| item.path == vec![0]).unwrap().bounds;
        let result = session.dispatch_pointer_release(
            checkbox.x + checkbox.width / 2.0, checkbox.y + checkbox.height / 2.0, &mut backend,
        ).unwrap();
        assert!(result.is_some());
        assert_eq!(session.runtime().state("accepted"), Some(&QxValue::Boolean(true)));
        assert_eq!(backend.frames, 1);

        let button = layout.boxes.iter().find(|item| item.path == vec![1]).unwrap().bounds;
        let result = session.dispatch_pointer_release(
            button.x + button.width / 2.0, button.y + button.height / 2.0, &mut backend,
        ).unwrap();
        assert!(result.is_some());
        assert_eq!(backend.frames, 2);
        assert!(session.dispatch_pointer_release(-1.0, -1.0, &mut backend).unwrap().is_none());
        assert!(session.dispatch_pointer_release(f32::NAN, 0.0, &mut backend).is_err());
    }

    #[test]
    fn pointer_release_focuses_text_input_and_places_unicode_safe_caret() {
        struct CaptureBackend { frame: Option<QxRenderFrame> }
        impl QxRenderBackend for CaptureBackend {
            fn submit_frame(&mut self, frame: &QxRenderFrame) -> Result<(), String> {
                self.frame = Some(frame.clone());
                Ok(())
            }
        }
        let source = r#"
            component Form {
                state email: string = "a😀bc"
                text_input("Email", "Type email", email)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 220.0, height: 80.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        let layout = layout_document_with_config(
            &session.runtime().resolved_document().unwrap(), session.viewport(),
            QxLayoutConfig::default(),
        ).unwrap();
        let input = layout.boxes.iter().find(|item| item.path == vec![0]).unwrap().bounds;
        let mut backend = CaptureBackend { frame: None };
        let result = session.dispatch_pointer_release(
            input.x + 6.0 + 12.0, input.y + input.height / 2.0, &mut backend,
        ).unwrap();
        assert!(result.is_some());
        assert_eq!(session.focused_path(), Some(&[0][..]));
        assert_eq!(backend.frame.unwrap().cursor_byte, Some(5));
        assert_eq!(session.text_selection(), None);
    }

    #[test]
    fn multiline_cursor_navigation_and_word_selection_are_unicode_safe() {
        let source = r#"
            component Form {
                state value: string = "one 😀\ntwo\nthree-long"
                text_input("Value", "Type", value)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 240.0, height: 120.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        session.focus_next(false);
        session.move_cursor_end(false);
        session.move_cursor_up(false);
        assert_eq!(session.cursor_byte, "one 😀\ntwo".len());
        session.move_cursor_up(false);
        assert_eq!(session.cursor_byte, "one 😀".len());
        session.move_cursor_line_home(false);
        session.move_cursor_word_right(false);
        assert_eq!(&session.focused_text_value().unwrap()[..session.cursor_byte], "one ");
        session.move_cursor_word_right(true);
        assert_eq!(session.text_selection().map(|range| range.end - range.start), Some(5));
        session.move_cursor_line_end(false);
        assert_eq!(session.cursor_byte, "one 😀\ntwo".len());
    }

    #[test]
    fn keyboard_dispatcher_handles_selection_editing_and_history_shortcuts() {
        struct CaptureBackend;
        impl QxRenderBackend for CaptureBackend {
            fn submit_frame(&mut self, _frame: &QxRenderFrame) -> Result<(), String> { Ok(()) }
        }
        let source = r#"
            component Form {
                state value: string = "hello"
                text_input("Value", "Type", value)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 240.0, height: 80.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        let mut backend = CaptureBackend;
        session.focus_next(false);
        let ctrl = QxKeyModifiers { control: true, ..QxKeyModifiers::default() };
        let shift = QxKeyModifiers { shift: true, ..QxKeyModifiers::default() };
        let key = |key, modifiers| QxKeyEvent { key, modifiers };

        assert!(session.dispatch_key(key(QxKey::A, ctrl), &mut backend).unwrap());
        assert_eq!(session.text_selection(), Some(0..5));
        assert!(session.dispatch_key(key(QxKey::Character("world".into()), QxKeyModifiers::default()), &mut backend).unwrap());
        assert_eq!(session.focused_text_value().as_deref(), Some("world"));
        assert!(session.dispatch_key(key(QxKey::Z, ctrl), &mut backend).unwrap());
        assert_eq!(session.focused_text_value().as_deref(), Some("hello"));
        assert!(session.dispatch_key(key(QxKey::Y, ctrl), &mut backend).unwrap());
        assert_eq!(session.focused_text_value().as_deref(), Some("world"));
        assert!(session.dispatch_key(key(QxKey::Home, QxKeyModifiers::default()), &mut backend).unwrap());
        assert!(session.dispatch_key(key(QxKey::ArrowRight, shift), &mut backend).unwrap());
        assert_eq!(session.text_selection(), Some(0..1));
        assert!(session.dispatch_key(key(QxKey::C, ctrl), &mut backend).unwrap());
        assert_eq!(session.clipboard_contents(), Some("w"));
        assert!(!session.dispatch_key(key(QxKey::Escape, QxKeyModifiers { alt: true, ..QxKeyModifiers::default() }), &mut backend).unwrap());
    }

    #[test]
    fn focused_text_wheel_scrolls_and_clamps_to_content() {
        struct CaptureBackend { frame: Option<QxRenderFrame> }
        impl QxRenderBackend for CaptureBackend {
            fn submit_frame(&mut self, frame: &QxRenderFrame) -> Result<(), String> {
                self.frame = Some(frame.clone());
                Ok(())
            }
        }
        let source = r#"
            component Form {
                state value: string = "abcdefghijklmnopqrstuvwx"
                text_input("Value", "Type", value)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 54.0, height: 27.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        let mut backend = CaptureBackend { frame: None };
        session.focus_next(false);
        session.cursor_byte = 0;
        session.present(&mut backend).unwrap();
        let frame = session.scroll_focused_text_lines(2, &mut backend).unwrap().unwrap();
        assert_eq!(frame.text_scroll_lines, 2);
        let frame = session.scroll_focused_text_lines(100, &mut backend).unwrap().unwrap();
        assert!(frame.text_scroll_lines <= 6);
        let frame = session.scroll_focused_text_lines(-100, &mut backend).unwrap().unwrap();
        assert_eq!(frame.text_scroll_lines, 0);
    }

    #[test]
    fn visual_wrapping_drives_pointer_caret_vertical_navigation_and_scroll_metadata() {
        struct CaptureBackend { frame: Option<QxRenderFrame> }
        impl QxRenderBackend for CaptureBackend {
            fn submit_frame(&mut self, frame: &QxRenderFrame) -> Result<(), String> {
                self.frame = Some(frame.clone());
                Ok(())
            }
        }
        let source = r#"
            component Form {
                state value: string = "abcdefghijklmnopqrst"
                text_input("Value", "Type", value)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 54.0, height: 27.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        let layout = layout_document_with_config(
            &session.runtime().resolved_document().unwrap(), session.viewport(),
            QxLayoutConfig::default(),
        ).unwrap();
        let bounds = layout.boxes.iter().find(|item| item.path == vec![0]).unwrap().bounds;
        let mut backend = CaptureBackend { frame: None };
        session.dispatch_pointer_release(
            bounds.x + 6.0 + 6.0, bounds.y + 4.0 + 9.0, &mut backend,
        ).unwrap();
        assert_eq!(session.cursor_byte, 8);
        session.move_cursor_end(false);
        let frame = session.present(&mut backend).unwrap();
        assert!(frame.text_scroll_lines > 0);
        assert_eq!(frame.cursor_byte, Some(20));
        session.move_cursor_up(false);
        assert_eq!(session.cursor_byte, 13);
    }

    #[test]
    fn pointer_drag_extends_text_selection_from_clicked_caret() {
        struct CaptureBackend;
        impl QxRenderBackend for CaptureBackend {
            fn submit_frame(&mut self, _frame: &QxRenderFrame) -> Result<(), String> { Ok(()) }
        }
        let source = r#"
            component Form {
                state value: string = "abcdef"
                text_input("Value", "Type", value)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 220.0, height: 80.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        let layout = layout_document_with_config(
            &session.runtime().resolved_document().unwrap(), session.viewport(),
            QxLayoutConfig::default(),
        ).unwrap();
        let bounds = layout.boxes.iter().find(|item| item.path == vec![0]).unwrap().bounds;
        let mut backend = CaptureBackend;
        session.dispatch_pointer_release(
            bounds.x + 6.0 + 6.0, bounds.y + 4.0, &mut backend,
        ).unwrap();
        session.dispatch_pointer_drag(
            bounds.x + 6.0 + 24.0, bounds.y + 4.0, &mut backend,
        ).unwrap();
        assert_eq!(session.text_selection(), Some(1..4));
    }

    #[test]
    fn ui_session_rejects_invalid_resize_without_losing_previous_viewport() {
        let document = lower_component(&parse_component_source(
            r#"component Panel { text("Ready") }"#,
        ).unwrap());
        let mut session = QxUiSession::new(
            document, QxRect { x: 0.0, y: 0.0, width: 100.0, height: 80.0 },
            QxLayoutConfig::default(),
        ).unwrap();
        assert!(session.resize(QxRect { x: 0.0, y: 0.0, width: f32::NAN, height: 80.0 }).is_err());
        assert_eq!(session.viewport().width, 100.0);
    }

    #[test]
    fn logical_layout_rejects_invalid_viewports() {
        let document = lower_component(&parse_component_source("component Empty { text(\"Hi\") }").unwrap());
        assert!(layout_document(&document, QxRect {
            x: 0.0, y: 0.0, width: f32::NAN, height: 100.0,
        }).is_err());
        assert!(layout_document(&document, QxRect {
            x: 0.0, y: 0.0, width: -1.0, height: 100.0,
        }).is_err());
    }

    #[test]
    fn native_ui_tree_preserves_specific_accessibility_roles() {
        let source = r#"
            component Profile {
                state display_name: string = "Ada"
                state accepted: boolean = false
                text_input("Display name", "Your name", display_name)
                checkbox("Accept terms", accepted)
                image("https://example.test/avatar.png", "Profile portrait")
            }
        "#;
        let component = parse_component_source(source).unwrap();
        let document = lower_component(&component);
        assert_eq!(document.root.children[0].accessibility.role, AccessibilityRole::TextInput);
        assert_eq!(document.root.children[1].accessibility.role, AccessibilityRole::Checkbox);
        assert_eq!(document.root.children[2].accessibility.role, AccessibilityRole::Image);

        let manifest: serde_json::Value =
            serde_json::from_str(&document_to_json(&document).unwrap()).unwrap();
        assert_eq!(manifest["root"]["children"][0]["accessibility"]["role"], "textInput");
        assert_eq!(manifest["root"]["children"][1]["accessibility"]["role"], "checkbox");
        assert_eq!(manifest["root"]["children"][2]["accessibility"]["role"], "image");
    }

    #[test]
    fn runtime_dispatch_updates_state_and_resolves_native_tree_bindings() {
        let source = r#"
            component Counter {
                state count: integer = 0
                button("Increase") { on click { count = count + 1 } }
                text(count)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut runtime = QxUiRuntime::new(document).unwrap();
        assert_eq!(runtime.dispatch(0, QxEventKind::Activate).unwrap(), 1);
        assert_eq!(runtime.state("count"), Some(&QxValue::Integer(1)));
        let resolved = runtime.resolved_document().unwrap();
        assert_eq!(resolved.root.children[1].value, Some(QxValue::Integer(1)));
        assert_eq!(resolved.states[0].initial, QxValue::Integer(1));
        assert_eq!(runtime.dispatch(0, QxEventKind::Input).unwrap(), 0);
    }


    #[test]
    fn declarative_text_input_rules_flow_into_native_form_submission() {
        let source = r#"
            component Signup {
                state email: string = "not-an-email"
                text_input("Email", "name@example.com", email) {
                    required;
                    email;
                    min_length(6);
                    max_length(80);
                }
            }
        "#;
        let component = parse_component_source(source).unwrap();
        let document = lower_component(&component);
        assert_eq!(document.form_rules["email"].required, true);
        assert_eq!(document.form_rules["email"].email, true);
        assert_eq!(document.form_rules["email"].min_length, Some(6));
        let mut runtime = QxUiRuntime::new(document).unwrap();
        assert!(!runtime.submit_form().unwrap());
        assert!(runtime.form_errors().contains_key("email"));
    }

    #[test]
    fn async_form_action_sets_success_and_failure_states() {
        use std::future::Future;
        use std::task::{Context, Poll, Wake, Waker};
        use std::sync::Arc;

        struct NoopWake;
        impl Wake for NoopWake { fn wake(self: Arc<Self>) {} }
        fn block_on<F: Future>(future: F) -> F::Output {
            let waker = Waker::from(Arc::new(NoopWake));
            let mut context = Context::from_waker(&waker);
            let mut future = Box::pin(future);
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => value,
                Poll::Pending => panic!("test future unexpectedly required an external executor"),
            }
        }

        let source = r#"
            component Signup {
                state email: string = "person@example.com"
                text_input("Email", "name@example.com", email) { required; email; }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let mut success = QxUiRuntime::new(document.clone()).unwrap();
        assert!(block_on(success.submit_form_with(|| async { Ok(()) })).is_ok());
        assert_eq!(success.submission_status(), &QxSubmissionStatus::Succeeded);

        let mut failure = QxUiRuntime::new(document).unwrap();
        let error = block_on(failure.submit_form_with(|| async { Err("server rejected request".into()) }));
        assert!(error.unwrap_err().to_string().contains("server rejected"));
        assert_eq!(failure.submission_status(), &QxSubmissionStatus::Failed("server rejected request".into()));
    }

    #[test]
    fn async_form_action_does_not_run_when_validation_fails() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let source = r#"
            component Signup {
                state email: string = "invalid"
                text_input("Email", "name@example.com", email) { required; email; }
            }
        "#;
        let mut runtime = QxUiRuntime::new(lower_component(&parse_component_source(source).unwrap())).unwrap();
        let called = Arc::new(AtomicBool::new(false));
        let flag = called.clone();
        let result = {
            let future = runtime.submit_form_with(|| async move {
                flag.store(true, Ordering::SeqCst);
                Ok(())
            });
            use std::future::Future;
            use std::task::{Context, Poll, Wake, Waker};
            struct NoopWake;
            impl Wake for NoopWake { fn wake(self: Arc<Self>) {} }
            let waker = Waker::from(Arc::new(NoopWake));
            let mut context = Context::from_waker(&waker);
            let mut future = Box::pin(future);
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => value,
                Poll::Pending => panic!("test future unexpectedly required an external executor"),
            }
        };
        assert!(result.is_err());
        assert!(!called.load(Ordering::SeqCst));
        assert_eq!(runtime.submission_status(), &QxSubmissionStatus::Rejected);
    }

    #[test]
    fn form_submission_lifecycle_tracks_rejection_ready_and_success() {
        let source = r#"
            component Signup {
                state email: string = "invalid"
                text_input("Email", "name@example.com", email) { required; email; }
            }
        "#;
        let mut runtime = QxUiRuntime::new(lower_component(&parse_component_source(source).unwrap())).unwrap();
        assert_eq!(runtime.submission_status(), &QxSubmissionStatus::Idle);
        assert!(!runtime.submit_form().unwrap());
        assert_eq!(runtime.submission_status(), &QxSubmissionStatus::Rejected);
        assert!(runtime.succeed_submission().is_err());

        runtime.dispatch_path_with_value(
            &[0], QxEventKind::Input, Some(QxValue::String("person@example.com".into()))
        ).unwrap();
        assert_eq!(runtime.submission_status(), &QxSubmissionStatus::Idle);
        assert!(runtime.form_errors().is_empty());
        assert!(runtime.submit_form().unwrap());
        assert_eq!(runtime.submission_status(), &QxSubmissionStatus::Ready);
        runtime.succeed_submission().unwrap();
        assert_eq!(runtime.submission_status(), &QxSubmissionStatus::Succeeded);
    }

    #[test]
    fn host_submission_failure_requires_validated_ready_state() {
        let source = r#"
            component Signup {
                state email: string = "person@example.com"
                text_input("Email", "name@example.com", email) { required; email; }
            }
        "#;
        let mut runtime = QxUiRuntime::new(lower_component(&parse_component_source(source).unwrap())).unwrap();
        assert!(runtime.fail_submission("network unavailable").is_err());
        assert!(runtime.submit_form().unwrap());
        assert!(runtime.fail_submission("  ").is_err());
        runtime.fail_submission("network unavailable").unwrap();
        assert_eq!(runtime.submission_status(), &QxSubmissionStatus::Failed("network unavailable".into()));
        runtime.reset_submission();
        assert_eq!(runtime.submission_status(), &QxSubmissionStatus::Idle);
        assert!(runtime.form_errors().is_empty());
    }

    #[test]
    fn form_submission_rejects_invalid_values_and_exposes_field_errors() {
        let source = r#"
            component Signup {
                state email: string = "bad"
                state name: string = ""
                text_input("Email", "name@example.com", email)
                text_input("Name", "Your name", name)
            }
        "#;
        let mut runtime = QxUiRuntime::new(lower_component(&parse_component_source(source).unwrap())).unwrap();
        let rules = BTreeMap::from([
            ("email".into(), FieldRules { required: true, email: true, ..FieldRules::default() }),
            ("name".into(), FieldRules { required: true, min_length: Some(2), ..FieldRules::default() }),
        ]);
        assert!(!runtime.validate_submission(&rules).unwrap());
        assert_eq!(runtime.form_errors()["email"][0].code, "email");
        assert_eq!(runtime.form_errors()["name"][0].code, "required");
        assert!(runtime.validate_submission(&BTreeMap::new()).unwrap());
        assert!(runtime.form_errors().is_empty());
    }

    #[test]
    fn form_validation_rejects_unknown_or_non_string_state_bindings() {
        let source = "component A { state enabled: boolean = true }";
        let mut runtime = QxUiRuntime::new(lower_component(&parse_component_source(source).unwrap())).unwrap();
        let wrong_type = BTreeMap::from([("enabled".into(), FieldRules::default())]);
        assert!(runtime.validate_submission(&wrong_type).unwrap_err().0.contains("string state"));
        let unknown = BTreeMap::from([("missing".into(), FieldRules::default())]);
        assert!(runtime.validate_submission(&unknown).unwrap_err().0.contains("unknown state"));
    }

    #[test]
    fn runtime_rejects_bad_indices_and_integer_overflow() {
        let source = r#"
            component Counter {
                state count: integer = 9223372036854775807
                button("Increase") { on click { count = count + 1 } }
                text(count)
            }
        "#;
        let mut runtime = QxUiRuntime::new(lower_component(&parse_component_source(source).unwrap())).unwrap();
        assert!(runtime.dispatch(9, QxEventKind::Activate).is_err());
        assert!(runtime.dispatch(0, QxEventKind::Activate).unwrap_err().0.contains("overflowed"));
    }

    #[test]
    fn runtime_rejects_unknown_state_bindings_during_construction() {
        let mut document = lower_component(&parse_component_source(r#"
            component Counter {
                state count: integer = 0
                text(count)
            }
        "#).unwrap());
        document.root.children[0].value = Some(QxValue::Binding("missing".into()));
        assert!(QxUiRuntime::new(document).unwrap_err().0.contains("unknown state 'missing'"));
    }

    #[test]
    fn event_dispatch_is_atomic_when_a_later_binding_fails() {
        let mut document = lower_component(&parse_component_source(r#"
            component Counter {
                state count: integer = 0
                state ceiling: integer = 9223372036854775807
                button("Run") { on click { count = count + 1 } }
            }
        "#).unwrap());
        document.root.children[0].event_bindings.push(QxEventBinding {
            event: QxEventKind::Activate,
            state_name: "ceiling".into(),
            operation: QxStateOperation::Increment(1),
        });
        let mut runtime = QxUiRuntime::new(document).unwrap();
        assert!(runtime.dispatch(0, QxEventKind::Activate).unwrap_err().0.contains("overflowed"));
        assert_eq!(runtime.state("count"), Some(&QxValue::Integer(0)));
        assert_eq!(runtime.state("ceiling"), Some(&QxValue::Integer(i64::MAX)));
    }

    #[test]
    fn runtime_rejects_invalid_event_bindings_before_first_dispatch() {
        let mut document = lower_component(&parse_component_source(r#"
            component Counter {
                state enabled: boolean = false
                button("Run") { on click { enabled = true } }
            }
        "#).unwrap());
        document.root.children[0].event_bindings[0].operation = QxStateOperation::Increment(1);
        assert!(QxUiRuntime::new(document).unwrap_err().0.contains("increment requires integer state 'enabled'"));
    }

    #[test]
    fn nested_layouts_lower_to_platform_neutral_tree_and_resolve_bindings() {
        let source = r#"
            component Dashboard {
                state count: integer = 3
                column {
                    text("Overview")
                    row {
                        text(count)
                        button("Add") { on click { count = count + 1 } }
                    }
                }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let column = &document.root.children[0];
        assert_eq!(column.layout, LayoutMode::Column);
        assert_eq!(column.role, "layout-container");
        assert_eq!(column.children[1].layout, LayoutMode::Row);
        let mut runtime = QxUiRuntime::new(document).unwrap();
        assert_eq!(runtime.dispatch_path(&[0, 1, 1], QxEventKind::Activate).unwrap(), 1);
        assert_eq!(runtime.state("count"), Some(&QxValue::Integer(4)));
        let resolved = runtime.resolved_document().unwrap();
        assert_eq!(resolved.root.children[0].children[1].children[0].value, Some(QxValue::Integer(4)));
        let row_button = &resolved.root.children[0].children[1].children[1];
        assert_eq!(row_button.kind, WidgetKind::Button);
        assert!(runtime.dispatch_path(&[0, 9], QxEventKind::Activate).is_err());
    }

    #[test]
    fn lowering_emits_accessibility_semantics_for_native_adapters() {
        let source = r#"
            component AccessiblePanel {
                text("Account settings")
                button("Save changes") { }
                row { text("Status") }
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        assert_eq!(document.root.accessibility.role, AccessibilityRole::Application);
        assert_eq!(document.root.accessibility.label.as_deref(), Some("AccessiblePanel"));
        let heading = &document.root.children[0];
        assert_eq!(heading.accessibility.role, AccessibilityRole::Text);
        assert_eq!(heading.accessibility.label.as_deref(), Some("Account settings"));
        let button = &document.root.children[1];
        assert_eq!(button.accessibility.role, AccessibilityRole::Button);
        assert!(button.accessibility.focusable);
        assert_eq!(button.accessibility.label.as_deref(), Some("Save changes"));
        let group = &document.root.children[2];
        assert_eq!(group.accessibility.role, AccessibilityRole::Group);
        assert!(!group.accessibility.focusable);
    }

    #[test]
    fn image_elements_lower_to_accessible_platform_neutral_widgets() {
        let component = parse_component_source(r#"component Gallery { column { image("assets/hero.png", "JagX landscape") } }"#).unwrap();
        let document = lower_component(&component);
        let image = &document.root.children[0].children[0];
        assert_eq!(image.kind, WidgetKind::Image);
        assert_eq!(image.role, "image");
        assert_eq!(image.value, Some(QxValue::String("assets/hero.png".into())));
        assert_eq!(image.accessibility.label.as_deref(), Some("JagX landscape"));
        assert!(!image.accessibility.focusable);
        assert!(QxUiRuntime::new(document).is_ok());
    }

    #[test]
    fn text_input_and_checkbox_events_update_bound_state_with_type_safety() {
        let source = r#"component Signup {
            state email: string = ""
            state accepted: boolean = false
            text_input("Email", "name@example.com", email)
            checkbox("I agree", accepted)
            text(email)
            text(accepted)
        }"#;
        let mut runtime = QxUiRuntime::new(lower_component(&parse_component_source(source).unwrap())).unwrap();
        assert_eq!(runtime.dispatch_path_with_value(&[0], QxEventKind::Input, Some(QxValue::String("person@example.com".into()))).unwrap(), 1);
        assert_eq!(runtime.dispatch_path_with_value(&[1], QxEventKind::Change, Some(QxValue::Boolean(true))).unwrap(), 1);
        assert_eq!(runtime.state("email"), Some(&QxValue::String("person@example.com".into())));
        assert_eq!(runtime.state("accepted"), Some(&QxValue::Boolean(true)));
        assert!(runtime.dispatch_path_with_value(&[0], QxEventKind::Input, Some(QxValue::Boolean(false))).is_err());
        assert_eq!(runtime.state("email"), Some(&QxValue::String("person@example.com".into())));
    }

    #[test]
    fn runtime_applies_typed_set_actions() {
        let source = r#"
            component Toggle {
                state enabled: boolean = false
                button("Enable") { on click { enabled = true } }
                text(enabled)
            }
        "#;
        let mut runtime = QxUiRuntime::new(lower_component(&parse_component_source(source).unwrap())).unwrap();
        runtime.dispatch(0, QxEventKind::Activate).unwrap();
        assert_eq!(runtime.resolved_document().unwrap().root.children[1].value, Some(QxValue::Boolean(true)));
    }
}

#[cfg(test)]
mod virtual_list_tests {
    use super::*;

    #[test]
    fn virtual_list_only_exposes_visible_rows_and_overscan() {
        let mut list = QxVirtualList::new(10_000, 50.0, 300.0, 2).unwrap();
        assert_eq!(list.window(), QxVirtualListWindow { start: 0, end: 8, total_count: 10_000 });

        list.set_scroll_offset(5_025.0).unwrap();
        assert_eq!(list.window(), QxVirtualListWindow { start: 98, end: 108, total_count: 10_000 });
        let row = list.item_geometry(101).unwrap();
        assert_eq!(row, QxVirtualListItemGeometry { index: 101, y: 25.0, height: 50.0 });
        assert!(list.item_geometry(10_000).is_err());
    }

    #[test]
    fn virtual_list_clamps_scroll_when_collection_or_viewport_changes() {
        let mut list = QxVirtualList::new(100, 20.0, 100.0, 1).unwrap();
        list.set_scroll_offset(10_000.0).unwrap();
        assert_eq!(list.config().scroll_offset, 1_900.0);
        list.set_total_count(5).unwrap();
        assert_eq!(list.config().scroll_offset, 0.0);
        list.set_total_count(100).unwrap();
        list.set_scroll_offset(1_000.0).unwrap();
        list.set_viewport_height(1_500.0).unwrap();
        assert_eq!(list.config().scroll_offset, 500.0);
    }

    #[test]
    fn virtual_list_rejects_non_finite_geometry_and_unbounded_counts() {
        assert!(QxVirtualList::new(1, 0.0, 100.0, 0).is_err());
        assert!(QxVirtualList::new(1, f32::NAN, 100.0, 0).is_err());
        assert!(QxVirtualList::new(1, 20.0, f32::INFINITY, 0).is_err());
        assert!(QxVirtualList::new(QxVirtualList::MAX_ITEMS + 1, 20.0, 100.0, 0).is_err());
        let mut list = QxVirtualList::new(1, 20.0, 100.0, 0).unwrap();
        assert!(list.set_scroll_offset(f32::NAN).is_err());
    }
}
