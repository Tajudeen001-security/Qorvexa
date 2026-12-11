//! Qorvexa's platform-neutral frontend representation.
//!
//! This is the language-owned UI model. Platform backends will consume this
//! tree directly; HTML/CSS are optional adapters, never the source of truth.

use crate::ui_dsl::{Component, UiElement, UiLiteral, UiLiteralOrBinding};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QxValue {
    Integer(i64),
    Boolean(bool),
    String(String),
    Binding(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetKind {
    Surface,
    Button,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode {
    Flow,
    Row,
    Column,
    Overlay,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxWidget {
    pub kind: WidgetKind,
    pub layout: LayoutMode,
    pub role: &'static str,
    pub value: Option<QxValue>,
    pub children: Vec<QxWidget>,
    pub event_bindings: Vec<QxEventBinding>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QxEventKind {
    Activate,
    Input,
    Change,
    Submit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxEventBinding {
    pub event: QxEventKind,
    pub state_name: String,
    pub operation: QxStateOperation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QxStateOperation {
    Set(QxValue),
    Increment(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxUiDocument {
    pub component_name: String,
    pub root: QxWidget,
}

/// Lower the current declarative component AST into Qorvexa-owned UI IR.
/// No browser markup, CSS selectors, or platform widget classes appear here.
pub fn lower_component(component: &Component) -> QxUiDocument {
    let mut children = Vec::with_capacity(component.elements.len());
    for element in &component.elements {
        match element {
            UiElement::Button { label, handlers } => {
                let event_bindings = handlers.iter().map(|handler| QxEventBinding {
                    event: match handler.event {
                        crate::ui_dsl::UiEventKind::Click => QxEventKind::Activate,
                        crate::ui_dsl::UiEventKind::Input => QxEventKind::Input,
                        crate::ui_dsl::UiEventKind::Change => QxEventKind::Change,
                        crate::ui_dsl::UiEventKind::Submit => QxEventKind::Submit,
                    },
                    state_name: match &handler.action {
                        crate::ui_dsl::UiAction::Set { name, .. }
                        | crate::ui_dsl::UiAction::Increment { name, .. } => name.clone(),
                    },
                    operation: match &handler.action {
                        crate::ui_dsl::UiAction::Set { value, .. } => QxStateOperation::Set(literal(value.clone())),
                        crate::ui_dsl::UiAction::Increment { amount, .. } => QxStateOperation::Increment(*amount),
                    },
                }).collect();
                children.push(QxWidget {
                    kind: WidgetKind::Button,
                    layout: LayoutMode::Flow,
                    role: "action",
                    value: Some(QxValue::String(label.clone())),
                    children: Vec::new(),
                    event_bindings,
                });
            }
            UiElement::Text(value) => {
                let value = match value {
                    UiLiteralOrBinding::Literal(value) => literal(value.clone()),
                    UiLiteralOrBinding::Binding(name) => QxValue::Binding(name.clone()),
                };
                children.push(QxWidget {
                    kind: WidgetKind::Text,
                    layout: LayoutMode::Flow,
                    role: "text",
                    value: Some(value),
                    children: Vec::new(),
                    event_bindings: Vec::new(),
                });
            }
        }
    }
    QxUiDocument {
        component_name: component.name.clone(),
        root: QxWidget {
            kind: WidgetKind::Surface,
            layout: LayoutMode::Column,
            role: "component-root",
            value: None,
            children,
            event_bindings: Vec::new(),
        },
    }
}

fn literal(value: UiLiteral) -> QxValue {
    match value {
        UiLiteral::Integer(value) => QxValue::Integer(value),
        UiLiteral::Boolean(value) => QxValue::Boolean(value),
        UiLiteral::String(value) => QxValue::String(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_dsl::parse_component_source;

    #[test]
    fn lowers_component_to_platform_neutral_qorvexa_widgets() {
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
        assert_eq!(document.root.children[0].kind, WidgetKind::Button);
        assert_eq!(document.root.children[0].event_bindings[0].event, QxEventKind::Activate);
        assert_eq!(document.root.children[0].event_bindings[0].operation, QxStateOperation::Increment(1));
        assert_eq!(document.root.children[1].value, Some(QxValue::Binding("count".into())));
    }
}
