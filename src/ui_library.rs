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
        component("QxImage", vec![
            prop("source", ValueType::String, None, true),
            prop("alt", ValueType::String, None, true),
            prop("fit", ValueType::String, Some(UiValue::String("contain".into())), false),
            prop("decorative", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &[]),
        component("QxCheckbox", vec![
            prop("label", ValueType::String, None, true),
            prop("checked", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
            prop("disabled", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &["supporting"]),
        component("QxSelect", vec![
            prop("value", ValueType::String, Some(UiValue::String(String::new())), false),
            prop("placeholder", ValueType::String, Some(UiValue::String("Choose an option".into())), false),
            prop("disabled", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &["label", "options", "supporting"]),
        component("QxDialog", vec![
            prop("title", ValueType::String, None, true),
            prop("open", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
            prop("modal", ValueType::Boolean, Some(UiValue::Boolean(true)), false),
        ], &["content", "actions"]),
        component("QxProgress", vec![
            prop("value", ValueType::Integer, Some(UiValue::Integer(0)), false),
            prop("maximum", ValueType::Integer, Some(UiValue::Integer(100)), false),
            prop("label", ValueType::String, None, false),
        ], &[]),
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
        for name in ["QxButton", "QxCard", "QxNavigationBar", "QxTextInput", "QxForm", "QxStack", "QxScreen", "QxImage", "QxCheckbox", "QxSelect", "QxDialog", "QxProgress"] {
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
    fn image_contract_requires_accessible_text_and_exposes_fit_defaults() {
        let image = find_component("QxImage").unwrap();
        assert!(image.instantiate(BTreeMap::new(), BTreeMap::new()).is_err());
        let mut props = BTreeMap::new();
        props.insert("source".into(), UiValue::String("https://example.test/photo.png".into()));
        props.insert("alt".into(), UiValue::String("Mountain at sunrise".into()));
        let instance = image.instantiate(props, BTreeMap::new()).unwrap();
        assert_eq!(instance.props.get("fit"), Some(&UiValue::String("contain".into())));
        assert_eq!(instance.props.get("decorative"), Some(&UiValue::Boolean(false)));
    }

    #[test]
    fn form_controls_and_dialog_have_typed_safe_defaults() {
        let checkbox = find_component("QxCheckbox").unwrap();
        let mut checkbox_props = BTreeMap::new();
        checkbox_props.insert("label".into(), UiValue::String("Accept terms".into()));
        let checkbox_instance = checkbox.instantiate(checkbox_props, BTreeMap::new()).unwrap();
        assert_eq!(checkbox_instance.props.get("checked"), Some(&UiValue::Boolean(false)));

        let dialog = find_component("QxDialog").unwrap();
        let mut dialog_props = BTreeMap::new();
        dialog_props.insert("title".into(), UiValue::String("Confirm".into()));
        let dialog_instance = dialog.instantiate(dialog_props, BTreeMap::new()).unwrap();
        assert_eq!(dialog_instance.props.get("open"), Some(&UiValue::Boolean(false)));
        assert_eq!(dialog_instance.props.get("modal"), Some(&UiValue::Boolean(true)));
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
