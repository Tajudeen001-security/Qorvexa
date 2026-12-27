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
        component("QxAvatar", vec![
            prop("name", ValueType::String, None, true),
            prop("source", ValueType::String, Some(UiValue::String(String::new())), false),
            prop("size", ValueType::Integer, Some(UiValue::Integer(40)), false),
            prop("verified", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
            prop("status", ValueType::String, Some(UiValue::String("offline".into())), false),
        ], &[]),
        component("QxBadge", vec![
            prop("label", ValueType::String, None, true),
            prop("tone", ValueType::String, Some(UiValue::String("neutral".into())), false),
        ], &[]),
        component("QxTabs", vec![
            prop("active_tab", ValueType::String, None, true),
            prop("orientation", ValueType::String, Some(UiValue::String("horizontal".into())), false),
        ], &["tabs", "panels"]),
        component("QxFeedCard", vec![
            prop("author", ValueType::String, None, true),
            prop("timestamp", ValueType::String, None, false),
            prop("liked", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
            prop("like_count", ValueType::Integer, Some(UiValue::Integer(0)), false),
            prop("comment_count", ValueType::Integer, Some(UiValue::Integer(0)), false),
        ], &["header", "content", "media", "actions", "replies"]),
        component("QxChatMessage", vec![
            prop("author", ValueType::String, None, true),
            prop("message", ValueType::String, None, true),
            prop("timestamp", ValueType::String, None, false),
            prop("own_message", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
            prop("delivery_state", ValueType::String, Some(UiValue::String("sent".into())), false),
        ], &["attachments", "reactions"]),
        component("QxMessageComposer", vec![
            prop("value", ValueType::String, Some(UiValue::String(String::new())), false),
            prop("placeholder", ValueType::String, Some(UiValue::String("Write a message".into())), false),
            prop("sending", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &["leading_tools", "attachments", "send_action"]),
        component("QxSidebar", vec![
            prop("collapsed", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
            prop("label", ValueType::String, None, false),
        ], &["brand", "navigation", "footer"]),
        component("QxTopBar", vec![
            prop("title", ValueType::String, None, false),
            prop("sticky", ValueType::Boolean, Some(UiValue::Boolean(true)), false),
        ], &["leading", "actions"]),
        component("QxStatCard", vec![
            prop("label", ValueType::String, None, true),
            prop("value", ValueType::String, None, true),
            prop("trend", ValueType::String, None, false),
            prop("positive", ValueType::Boolean, Some(UiValue::Boolean(true)), false),
        ], &["details"]),
        component("QxDataTable", vec![
            prop("empty_label", ValueType::String, Some(UiValue::String("No records found".into())), false),
            prop("loading", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
            prop("selectable", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &["toolbar", "columns", "rows", "empty_state", "footer"]),
        component("QxVirtualList", vec![
            prop("total_count", ValueType::Integer, Some(UiValue::Integer(0)), false),
            prop("row_height", ValueType::Integer, Some(UiValue::Integer(56)), false),
            prop("viewport_height", ValueType::Integer, Some(UiValue::Integer(600)), false),
            prop("overscan", ValueType::Integer, Some(UiValue::Integer(4)), false),
            prop("item_key", ValueType::String, Some(UiValue::String("id".into())), false),
        ], &["row"]),
        component("QxModelSelector", vec![
            prop("model", ValueType::String, None, true),
            prop("provider", ValueType::String, None, false),
            prop("availability", ValueType::String, Some(UiValue::String("unknown".into())), false),
        ], &["model_details"]),
        component("QxPromptComposer", vec![
            prop("value", ValueType::String, Some(UiValue::String(String::new())), false),
            prop("placeholder", ValueType::String, Some(UiValue::String("Ask the assistant".into())), false),
            prop("max_length", ValueType::Integer, Some(UiValue::Integer(12000)), false),
            prop("generating", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &["context", "attachments", "tools", "submit"]),
        component("QxToolCallCard", vec![
            prop("tool_name", ValueType::String, None, true),
            prop("status", ValueType::String, Some(UiValue::String("pending_approval".into())), false),
        ], &["arguments", "approval_actions", "result"]),
        component("QxCodeBlock", vec![
            prop("language", ValueType::String, Some(UiValue::String("text".into())), false),
            prop("copyable", ValueType::Boolean, Some(UiValue::Boolean(true)), false),
            prop("wrap", ValueType::Boolean, Some(UiValue::Boolean(false)), false),
        ], &["code"]),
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
        for name in ["QxButton", "QxCard", "QxNavigationBar", "QxTextInput", "QxForm", "QxStack", "QxScreen", "QxImage", "QxCheckbox", "QxSelect", "QxDialog", "QxProgress", "QxAvatar", "QxBadge", "QxTabs", "QxFeedCard", "QxChatMessage", "QxMessageComposer", "QxSidebar", "QxTopBar", "QxStatCard", "QxDataTable", "QxVirtualList", "QxModelSelector", "QxPromptComposer", "QxToolCallCard", "QxCodeBlock"] {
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
    fn social_components_expose_typed_defaults_and_named_slots() {
        let feed = find_component("QxFeedCard").unwrap();
        let mut props = BTreeMap::new();
        props.insert("author".into(), UiValue::String("Jane".into()));
        let mut slots = BTreeMap::new();
        slots.insert("media".into(), vec!["photo".into()]);
        slots.insert("actions".into(), vec!["like".into()]);
        let instance = feed.instantiate(props, slots).unwrap();
        assert_eq!(instance.props.get("liked"), Some(&UiValue::Boolean(false)));
        assert_eq!(instance.props.get("like_count"), Some(&UiValue::Integer(0)));
        assert!(instance.slots.contains_key("media"));
        assert!(instance.slots.contains_key("actions"));

        let message = find_component("QxChatMessage").unwrap();
        let mut props = BTreeMap::new();
        props.insert("author".into(), UiValue::String("Jane".into()));
        props.insert("message".into(), UiValue::String("Hello".into()));
        let instance = message.instantiate(props, BTreeMap::new()).unwrap();
        assert_eq!(instance.props.get("own_message"), Some(&UiValue::Boolean(false)));
        assert_eq!(instance.props.get("delivery_state"), Some(&UiValue::String("sent".into())));
    }

    #[test]
    fn ai_workspace_components_expose_approval_and_prompt_slots() {
        let prompt = find_component("QxPromptComposer").unwrap();
        let prompt_instance = prompt.instantiate(BTreeMap::new(), BTreeMap::new()).unwrap();
        assert_eq!(prompt_instance.props.get("max_length"), Some(&UiValue::Integer(12000)));
        assert_eq!(prompt_instance.props.get("generating"), Some(&UiValue::Boolean(false)));
        for slot in ["context", "attachments", "tools", "submit"] {
            assert!(prompt.slots.contains(&slot.to_string()));
        }

        let tool = find_component("QxToolCallCard").unwrap();
        let mut props = BTreeMap::new();
        props.insert("tool_name".into(), UiValue::String("search_posts".into()));
        let tool_instance = tool.instantiate(props, BTreeMap::new()).unwrap();
        assert_eq!(tool_instance.props.get("status"), Some(&UiValue::String("pending_approval".into())));
        assert!(tool.slots.contains(&"approval_actions".to_string()));
    }

    #[test]
    fn virtual_list_component_exposes_typed_windowing_contract() {
        let list = find_component("QxVirtualList").unwrap();
        let instance = list.instantiate(BTreeMap::new(), BTreeMap::new()).unwrap();
        assert_eq!(instance.props.get("row_height"), Some(&UiValue::Integer(56)));
        assert_eq!(instance.props.get("viewport_height"), Some(&UiValue::Integer(600)));
        assert_eq!(instance.props.get("overscan"), Some(&UiValue::Integer(4)));
        assert!(list.slots.contains(&"row".to_string()));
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
