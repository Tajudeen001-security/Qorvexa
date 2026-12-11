//! Bridge from declarative component source to the reactive store and safe HTML tree.
use std::collections::HashMap;

use crate::reactive::{Action, EventHandler, EventKind, StateId, StateStore, UiEvent, UiValue};
use crate::ui::{render_html, UiElement as HtmlElement, UiNode, UiTag};
use crate::ui_dsl::{parse_component_source, Component, UiAction, UiElement, UiEventKind, UiLiteral, UiLiteralOrBinding, UiDslError};

#[derive(Debug)]
pub struct CompiledComponent {
    component: Component,
    state_ids: HashMap<String, StateId>,
    store: StateStore,
}

#[derive(Debug)]
pub enum UiCompileError {
    Parse(UiDslError),
    Runtime(String),
    Render(String),
}

impl std::fmt::Display for UiCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(error) => write!(f, "{}:{}: {}", error.line, error.column, error.message),
            Self::Runtime(message) | Self::Render(message) => f.write_str(message),
        }
    }
}

impl CompiledComponent {
    pub fn name(&self) -> &str { &self.component.name }

    /// Dispatch one event to a component element. Returns the number of handlers run.
    pub fn dispatch(&mut self, element_index: usize, event: UiEvent) -> Result<usize, UiCompileError> {
        let Some(UiElement::Button { handlers, .. }) = self.component.elements.get(element_index) else {
            return Err(UiCompileError::Runtime("event target is not a button element".into()));
        };
        let handlers = handlers.clone();
        let mut dispatched = 0;
        for handler in handlers {
            let state_name = match &handler.action {
                UiAction::Set { name, .. } | UiAction::Increment { name, .. } => name,
            };
            let state_id = *self.state_ids.get(state_name)
                .ok_or_else(|| UiCompileError::Runtime(format!("unknown state '{state_name}'")))?;
            let action = match handler.action {
                UiAction::Set { value, .. } => Action::Set(literal_to_value(value)),
                UiAction::Increment { amount, .. } => Action::Increment(amount),
            };
            let reactive_handler = EventHandler { event: event_kind(handler.event), action };
            if self.store.dispatch(state_id, &reactive_handler, &event)
                .map_err(|error| UiCompileError::Runtime(error.to_string()))? {
                dispatched += 1;
            }
        }
        Ok(dispatched)
    }

    pub fn render_html(&self) -> Result<String, UiCompileError> {
        let mut root = HtmlElement::new(UiTag::Div)
            .attr("class", "qorvexa-component")
            .attr("data-qvx-component", self.component.name.clone());
        for element in &self.component.elements {
            match element {
                UiElement::Button { label, .. } => {
                    root = root.child(UiNode::Element(
                        HtmlElement::new(UiTag::Button).attr("type", "button").text(label.clone())
                    ));
                }
                UiElement::Text(value) => {
                    let text = match value {
                        UiLiteralOrBinding::Literal(literal) => literal_to_string(literal.clone()),
                        UiLiteralOrBinding::Binding(name) => {
                            let id = self.state_ids.get(name)
                                .ok_or_else(|| UiCompileError::Runtime(format!("unknown state '{name}'")))?;
                            value_to_string(self.store.get(*id)
                                .map_err(|error| UiCompileError::Runtime(error.to_string()))?)
                        }
                    };
                    root = root.child(UiNode::Element(HtmlElement::new(UiTag::Span).text(text)));
                }
            }
        }
        render_html(&UiNode::Element(root)).map_err(|error| UiCompileError::Render(error.to_string()))
    }
}

pub fn compile_component_source(source: &str) -> Result<CompiledComponent, UiCompileError> {
    let component = parse_component_source(source).map_err(UiCompileError::Parse)?;
    let mut store = StateStore::new();
    let mut state_ids = HashMap::new();
    for state in &component.states {
        let id = store.define(literal_to_value(state.initial.clone()))
            .map_err(|error| UiCompileError::Runtime(error.to_string()))?;
        state_ids.insert(state.name.clone(), id);
    }
    Ok(CompiledComponent { component, state_ids, store })
}

fn literal_to_value(value: UiLiteral) -> UiValue {
    match value {
        UiLiteral::Integer(value) => UiValue::Integer(value),
        UiLiteral::Boolean(value) => UiValue::Boolean(value),
        UiLiteral::String(value) => UiValue::String(value),
    }
}

fn literal_to_string(value: UiLiteral) -> String {
    value_to_string(&literal_to_value(value))
}

fn value_to_string(value: &UiValue) -> String {
    match value {
        UiValue::Integer(value) => value.to_string(),
        UiValue::Boolean(value) => value.to_string(),
        UiValue::Decimal(value) => value.to_string(),
        UiValue::String(value) => value.clone(),
    }
}

fn event_kind(kind: UiEventKind) -> EventKind {
    match kind {
        UiEventKind::Click => EventKind::Click,
        UiEventKind::Input => EventKind::Input,
        UiEventKind::Change => EventKind::Change,
        UiEventKind::Submit => EventKind::Submit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COUNTER: &str = r#"
        component Counter {
            state count: integer = 0
            button("Increase") { on click { count = count + 1 } }
            text(count)
        }
    "#;

    #[test]
    fn component_compiles_renders_and_updates_reactive_state() {
        let mut component = compile_component_source(COUNTER).unwrap();
        assert_eq!(component.name(), "Counter");
        assert_eq!(component.render_html().unwrap(),
            "<div class=\"qorvexa-component\" data-qvx-component=\"Counter\"><button type=\"button\">Increase</button><span>0</span></div>");
        assert_eq!(component.dispatch(0, UiEvent::new(EventKind::Click)).unwrap(), 1);
        assert!(component.render_html().unwrap().ends_with("<span>1</span></div>"));
    }

    #[test]
    fn non_matching_events_do_not_change_component_state() {
        let mut component = compile_component_source(COUNTER).unwrap();
        assert_eq!(component.dispatch(0, UiEvent::new(EventKind::Input)).unwrap(), 0);
        assert!(component.render_html().unwrap().ends_with("<span>0</span></div>"));
    }

    #[test]
    fn rendering_escapes_user_visible_text() {
        let source = r#"component Safe { text("<script>") }"#;
        let component = compile_component_source(source).unwrap();
        assert!(component.render_html().unwrap().contains("&lt;script&gt;"));
    }
}
