//! Qorvexa's built-in reusable frontend component contracts.
//!
//! These are language-level component definitions, not wrappers around a
//! third-party UI framework or a platform's widget classes.

use crate::reactive::{ComponentDefinition, ComponentProp, UiValue, ValueType};

fn prop(name: &str, value_type: ValueType, default: Option<UiValue>, required: bool) -> ComponentProp {
    ComponentProp { name: name.into(), value_type, default, required }
}

fn component(name: &str, props: Vec<ComponentProp>, slots: &[&str]) -> ComponentDefinition {
    ComponentDefinition {
        name: name.into(),
        props,
        slots: slots.iter().map(|slot| (*slot).into()).collect(),
    }
}

/// The initial standard library of reusable Qorvexa UI components.
/// Contracts are platform-neutral; each renderer owns their visual realization.
pub fn standard_components() -> Vec<ComponentDefinition> {
    vec![
        component("QxButton", vec![
            prop("label", ValueType::String, None, true),
            prop("disabled", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
            prop("busy", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
            prop("kind", ValueType::String, Some(UiValue::String("primary".into())), false),
        ], &["leading", "trailing"]),
        component("QxCard", vec![
            prop("title", ValueType::String, None, false),
            prop("elevated", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &["header", "content", "footer"]),
        component("QxNavigationBar", vec![
            prop("title", ValueType::String, None, false),
            prop("back_enabled", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &["leading", "actions"]),
        component("QxTextInput", vec![
            prop("value", ValueType::String, Some(UiValue::String(String::new())), false),
            prop("placeholder", ValueType::String, Some(UiValue::String(String::new())), false),
            prop("disabled", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
            prop("multiline", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &["label", "supporting", "leading", "trailing"]),
        component("QxForm", vec![
            prop("submit_label", ValueType::String, Some(UiValue::String("Submit".into())), false),
            prop("busy", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &["fields", "actions"]),
        component("QxStack", vec![
            prop("direction", ValueType::String, Some(UiValue::String("vertical".into())), false),
            prop("spacing", ValueType::Integer, Some(UiValue::Integer(8)), false),
        ], &["content"]),
        component("QxScreen", vec![
            prop("scrollable", ValueType::Boolean, Some(UiValue::Boolean(true)), false),
            prop("safe_area", ValueType::Boolean, Some(UiValue::Boolean(true)), false),
        ], &["content", "overlay"]),
    ]
}

pub fn find_component(name: &str) -> Option<ComponentDefinition> {
    standard_components().into_iter().find(|item| item.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn standard_library_exposes_reusable_platform_neutral_components() {
        let library = standard_components();
        for name in ["QxButton", "QxCard", "QxNavigationBar", "QxTextInput", "QxForm", "QxStack", "QxScreen"] {
            assert!(library.iter().any(|item| item.name == name), "missing {name}");
        }
    }

    #[test]
    fn button_contract_applies_defaults_and_named_slots() {
        let button = find_component("QxButton").unwrap();
        let mut props = BTreeMap::new();
        props.insert("label".into(), UiValue::String("Continue".into()));
        let mut slots = BTreeMap::new();
        slots.insert("leading".into(), vec!["arrow".into()]);
        let instance = button.instantiate(props, slots).unwrap();
        assert_eq!(instance.props.get("disabled"), Some(&UiValue::Boolean(false)));
        assert_eq!(instance.props.get("kind"), Some(&UiValue::String("primary".into())));
        assert!(instance.slots.contains_key("leading"));
    }

    #[test]
    fn standard_components_reject_unknown_properties() {
        let button = find_component("QxButton").unwrap();
        let mut props = BTreeMap::new();
        props.insert("label".into(), UiValue::String("Save".into()));
        props.insert("onclick_js".into(), UiValue::String("alert(1)".into()));
        assert!(button.instantiate(props, BTreeMap::new()).is_err());
    }
}
