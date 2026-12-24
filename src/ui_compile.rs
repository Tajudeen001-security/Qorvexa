//! Bridge from declarative component source to the reactive store and safe HTML tree.
use std::collections::HashMap;

use crate::reactive::{Action, EventHandler, EventKind, StateId, StateStore, UiEvent, UiValue};
use crate::ui::{render_html, UiElement as HtmlElement, UiNode, UiTag};
use crate::style::{render_stylesheet, Breakpoint, Declaration, DesignTokens, StyleRule};
use crate::ui_dsl::{parse_component_source, Component, UiAction, UiElement, UiEventKind, UiLayoutKind, UiLiteral, UiLiteralOrBinding, UiDslError};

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
                UiElement::Image { source, alt } => {
                    root = root.child(UiNode::Element(HtmlElement::new(UiTag::Image).attr("src", source.clone()).attr("alt", alt.clone())));
                }
                UiElement::TextInput { label, placeholder, state, .. } => {
                    let id = self.state_ids.get(state).ok_or_else(|| UiCompileError::Runtime(format!("unknown state '{state}'")))?;
                    let value = value_to_string(self.store.get(*id).map_err(|error| UiCompileError::Runtime(error.to_string()))?);
                    let field = HtmlElement::new(UiTag::Input).attr("type", "text").attr("aria-label", label.clone()).attr("placeholder", placeholder.clone()).attr("value", value);
                    root = root.child(UiNode::Element(field));
                }
                UiElement::Checkbox { label, state } => {
                    let id = self.state_ids.get(state).ok_or_else(|| UiCompileError::Runtime(format!("unknown state '{state}'")))?;
                    let checked = matches!(self.store.get(*id).map_err(|error| UiCompileError::Runtime(error.to_string()))?, UiValue::Boolean(true));
                    let mut field = HtmlElement::new(UiTag::Input).attr("type", "checkbox").attr("aria-label", label.clone());
                    if checked { field = field.attr("checked", ""); }
                    root = root.child(UiNode::Element(field));
                }
                UiElement::Container { layout, children } => {
                    root = root.child(render_legacy_container(*layout, children, &self.state_ids, &self.store)?);
                }
                UiElement::Badge { label } => {
                    root = root.child(UiNode::Element(HtmlElement::new(UiTag::Span).attr("class", "qvx-badge").text(label.clone())));
                }
                UiElement::Avatar { label, source } => {
                    let node = if let Some(source) = source {
                        HtmlElement::new(UiTag::Image).attr("class", "qvx-avatar").attr("src", source.clone()).attr("alt", label.clone())
                    } else {
                        HtmlElement::new(UiTag::Span).attr("class", "qvx-avatar qvx-avatar-initials").attr("role", "img").attr("aria-label", label.clone()).text(label.chars().take(2).collect::<String>())
                    };
                    root = root.child(UiNode::Element(node));
                }
                UiElement::Divider => {
                    root = root.child(UiNode::Element(HtmlElement::new(UiTag::Div).attr("class", "qvx-divider").attr("role", "separator")));
                }
                UiElement::Link { label, href } => {
                    root = root.child(UiNode::Element(HtmlElement::new(UiTag::Anchor).attr("class", "qvx-link").attr("href", href.clone()).text(label.clone())));
                }
                UiElement::Progress { value } => {
                    root = root.child(UiNode::Element(HtmlElement::new(UiTag::Div).attr("class", "qvx-progress").attr("role", "progressbar").attr("aria-valuemin", "0").attr("aria-valuemax", "100").attr("aria-valuenow", value.to_string()).text(format!("{value}%"))));
                }

            }
        }
        render_html(&UiNode::Element(root)).map_err(|error| UiCompileError::Render(error.to_string()))
    }
}

fn render_legacy_container(
    layout: UiLayoutKind,
    children: &[UiElement],
    state_ids: &HashMap<String, StateId>,
    store: &StateStore,
) -> Result<UiNode, UiCompileError> {
    let class_name = match layout {
        UiLayoutKind::Surface => "qvx-surface",
        UiLayoutKind::Row => "qvx-row",
        UiLayoutKind::Column => "qvx-column",
        UiLayoutKind::Overlay => "qvx-overlay",
        UiLayoutKind::Card => "qvx-card",
        UiLayoutKind::Grid => "qvx-grid",
        UiLayoutKind::Scroll => "qvx-scroll",
    };
    let mut node = HtmlElement::new(UiTag::Div).attr("class", class_name);
    for child in children {
        let rendered = match child {
            UiElement::Button { label, .. } =>
                UiNode::Element(HtmlElement::new(UiTag::Button).attr("type", "button").text(label.clone())),
            UiElement::Text(value) => {
                let text = match value {
                    UiLiteralOrBinding::Literal(literal) => literal_to_string(literal.clone()),
                    UiLiteralOrBinding::Binding(name) => {
                        let id = state_ids.get(name).ok_or_else(|| UiCompileError::Runtime(format!("unknown state '{name}'")))?;
                        value_to_string(store.get(*id).map_err(|error| UiCompileError::Runtime(error.to_string()))?)
                    }
                };
                UiNode::Element(HtmlElement::new(UiTag::Span).text(text))
            }
            UiElement::Image { source, alt } => UiNode::Element(HtmlElement::new(UiTag::Image).attr("src", source.clone()).attr("alt", alt.clone())),
            UiElement::TextInput { label, placeholder, state, .. } => {
                let id = state_ids.get(state).ok_or_else(|| UiCompileError::Runtime(format!("unknown state '{state}'")))?;
                let value = value_to_string(store.get(*id).map_err(|error| UiCompileError::Runtime(error.to_string()))?);
                UiNode::Element(HtmlElement::new(UiTag::Input).attr("type", "text").attr("aria-label", label.clone()).attr("placeholder", placeholder.clone()).attr("value", value))
            }
            UiElement::Checkbox { label, state } => {
                let id = state_ids.get(state).ok_or_else(|| UiCompileError::Runtime(format!("unknown state '{state}'")))?;
                let checked = matches!(store.get(*id).map_err(|error| UiCompileError::Runtime(error.to_string()))?, UiValue::Boolean(true));
                let mut field = HtmlElement::new(UiTag::Input).attr("type", "checkbox").attr("aria-label", label.clone());
                if checked { field = field.attr("checked", ""); }
                UiNode::Element(field)
            },
            UiElement::Badge { label } =>
                UiNode::Element(HtmlElement::new(UiTag::Span).attr("class", "qvx-badge").text(label.clone())),
            UiElement::Avatar { label, source } => {
                let node = if let Some(source) = source {
                    HtmlElement::new(UiTag::Image).attr("class", "qvx-avatar").attr("src", source.clone()).attr("alt", label.clone())
                } else {
                    HtmlElement::new(UiTag::Span).attr("class", "qvx-avatar qvx-avatar-initials").attr("role", "img").attr("aria-label", label.clone()).text(label.chars().take(2).collect::<String>())
                };
                UiNode::Element(node)
            }
            UiElement::Divider =>
                UiNode::Element(HtmlElement::new(UiTag::Div).attr("class", "qvx-divider").attr("role", "separator")),
            UiElement::Link { label, href } =>
                UiNode::Element(HtmlElement::new(UiTag::Anchor).attr("class", "qvx-link").attr("href", href.clone()).text(label.clone())),
            UiElement::Progress { value } =>
                UiNode::Element(HtmlElement::new(UiTag::Div).attr("class", "qvx-progress").attr("role", "progressbar").attr("aria-valuemin", "0").attr("aria-valuemax", "100").attr("aria-valuenow", value.to_string()).text(format!("{value}%"))),
            UiElement::Container { layout, children } => render_legacy_container(*layout, children, state_ids, store)?,
        };
        node = node.child(rendered);
    }
    Ok(UiNode::Element(node))
}

/// Generate a responsive stylesheet for Qorvexa component markup.
pub fn component_stylesheet(dark: bool) -> Result<String, UiCompileError> {
    let mut tokens = DesignTokens::default();
    if dark {
        tokens.color_brand = "#9b8cff".into();
        tokens.color_surface = "#171923".into();
        tokens.color_text = "#f7f7fb".into();
        tokens.color_muted = "#a7adbd".into();
        tokens.color_border = "#34394a".into();
    }
    let rules = vec![
        StyleRule { selector: ".qorvexa-component".into(), breakpoint: Breakpoint::Base, declarations: vec![
            Declaration::new("box-sizing", "border-box"),
            Declaration::new("display", "flex"),
            Declaration::new("flex-direction", "column"),
            Declaration::new("gap", "calc(var(--qvx-space-unit) * 3)"),
            Declaration::new("width", "100%"),
            Declaration::new("max-width", "100%"),
            Declaration::new("padding", "calc(var(--qvx-space-unit) * 4)"),
            Declaration::new("color", "var(--qvx-color-text)"),
            Declaration::new("background-color", "var(--qvx-color-surface)"),
            Declaration::new("font-family", "var(--qvx-font-family)"),
        ]},
        StyleRule { selector: ".qorvexa-component button".into(), breakpoint: Breakpoint::Base, declarations: vec![
            Declaration::new("min-height", "44px"),
            Declaration::new("padding", "12px 18px"),
            Declaration::new("border", "1px solid var(--qvx-color-brand)"),
            Declaration::new("border-radius", "var(--qvx-radius-md)"),
            Declaration::new("color", "#ffffff"),
            Declaration::new("background-color", "var(--qvx-color-brand)"),
            Declaration::new("font-weight", "600"),
            Declaration::new("cursor", "pointer"),
            Declaration::new("transition", "transform 160ms ease, opacity 160ms ease"),
        ]},
        StyleRule { selector: ".qorvexa-component button:focus-visible".into(), breakpoint: Breakpoint::Base, declarations: vec![
            Declaration::new("outline", "3px solid var(--qvx-color-brand)"),
            Declaration::new("outline-offset", "3px"),
        ]},
        StyleRule { selector: ".qorvexa-component span".into(), breakpoint: Breakpoint::Base, declarations: vec![
            Declaration::new("line-height", "1.5"),
            Declaration::new("overflow-wrap", "anywhere"),
        ]},
        StyleRule { selector: ".qorvexa-component".into(), breakpoint: Breakpoint::Medium, declarations: vec![
            Declaration::new("max-width", "768px"),
            Declaration::new("margin-left", "auto"),
            Declaration::new("margin-right", "auto"),
            Declaration::new("padding", "calc(var(--qvx-space-unit) * 6)"),
        ]},
        StyleRule { selector: ".qorvexa-component".into(), breakpoint: Breakpoint::Large, declarations: vec![
            Declaration::new("max-width", "1024px"),
        ]},
    ];
    render_stylesheet(&tokens, &rules).map_err(|error| UiCompileError::Render(error.to_string()))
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
        assert_eq!(component.render_html().unwrap(), "<div class=\"qorvexa-component\" data-qvx-component=\"Counter\"><button type=\"button\">Increase</button><span>0</span></div>");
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
    fn emits_responsive_light_and_dark_component_stylesheets() {
        let light = component_stylesheet(false).unwrap();
        let dark = component_stylesheet(true).unwrap();
        assert!(light.contains("@media (min-width: 768px)"));
        assert!(light.contains("button:focus-visible"));
        assert!(light.contains("--qvx-color-surface: #ffffff"));
        assert!(dark.contains("--qvx-color-surface: #171923"));
        assert!(dark.contains("--qvx-color-text: #f7f7fb"));
    }

    #[test]
    fn legacy_html_adapter_renders_image_with_alt_text() {
        let component = compile_component_source(r#"component Gallery { image("/hero.png", "Mountain") }"#).unwrap();
        assert_eq!(component.render_html().unwrap(), "<div class=\"qorvexa-component\" data-qvx-component=\"Gallery\"><img src=\"/hero.png\" alt=\"Mountain\"></div>");
    }

    #[test]
    fn legacy_adapter_renders_bound_input_and_checkbox_state() {
        let source = r#"component Signup {
            state email: string = "person@example.com"
            state accepted: boolean = true
            text_input("Email", "name@example.com", email)
            checkbox("I agree", accepted)
        }"#;
        let component = compile_component_source(source).unwrap();
        let html = component.render_html().unwrap();
        assert!(html.contains("aria-label=\"Email\""));
        assert!(html.contains("value=\"person@example.com\""));
        assert!(html.contains("type=\"checkbox\""));
        assert!(html.contains("checked=\"\""));
    }

    #[test]
    fn rendering_escapes_user_visible_text() {
        let source = r#"component Safe { text("<script>") }"#;
        let component = compile_component_source(source).unwrap();
        assert!(component.render_html().unwrap().contains("&lt;script&gt;"));
    }
}
