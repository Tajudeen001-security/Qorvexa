//! Typed state, declarative event actions, and reusable component contracts.
//!
//! This is an internal runtime foundation. It deliberately executes a closed set
//! of actions rather than arbitrary JavaScript or user-provided code.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

pub const MAX_STATE_STRING_BYTES: usize = 1_048_576;

#[derive(Debug, Clone, PartialEq)]
pub enum UiValue {
    Boolean(bool),
    Integer(i64),
    Decimal(f64),
    String(String),
}

impl UiValue {
    fn same_type(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Boolean(_), Self::Boolean(_))
                | (Self::Integer(_), Self::Integer(_))
                | (Self::Decimal(_), Self::Decimal(_))
                | (Self::String(_), Self::String(_))
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StateId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Click,
    Input,
    Change,
    Submit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiEvent {
    pub kind: EventKind,
    pub value: Option<UiValue>,
}

impl UiEvent {
    pub fn new(kind: EventKind) -> Self {
        Self { kind, value: None }
    }

    pub fn with_value(kind: EventKind, value: UiValue) -> Self {
        Self { kind, value: Some(value) }
    }
}

/// A deliberately closed action set: handlers cannot execute arbitrary code.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Set(UiValue),
    Toggle,
    Increment(i64),
    AppendEventString,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EventHandler {
    pub event: EventKind,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactiveError(pub String);

impl fmt::Display for ReactiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ReactiveError {}

#[derive(Debug, Default)]
pub struct StateStore {
    next_id: u64,
    values: HashMap<StateId, UiValue>,
}

impl StateStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn define(&mut self, initial: UiValue) -> Result<StateId, ReactiveError> {
        validate_value(&initial)?;
        let id = StateId(self.next_id);
        self.next_id = self.next_id.checked_add(1)
            .ok_or_else(|| ReactiveError("state identifier space exhausted".into()))?;
        self.values.insert(id, initial);
        Ok(id)
    }

    pub fn get(&self, id: StateId) -> Result<&UiValue, ReactiveError> {
        self.values.get(&id)
            .ok_or_else(|| ReactiveError(format!("unknown state id {}", id.0)))
    }

    pub fn dispatch(
        &mut self,
        id: StateId,
        handler: &EventHandler,
        event: &UiEvent,
    ) -> Result<bool, ReactiveError> {
        if handler.event != event.kind {
            return Ok(false);
        }
        let current = self.get(id)?.clone();
        let next = match &handler.action {
            Action::Set(value) => {
                if !current.same_type(value) {
                    return Err(ReactiveError("state update type does not match its declared type".into()));
                }
                value.clone()
            }
            Action::Toggle => match current {
                UiValue::Boolean(value) => UiValue::Boolean(!value),
                _ => return Err(ReactiveError("toggle action requires boolean state".into())),
            },
            Action::Increment(amount) => match current {
                UiValue::Integer(value) => UiValue::Integer(value.checked_add(*amount)
                    .ok_or_else(|| ReactiveError("integer state overflow".into()))?),
                _ => return Err(ReactiveError("increment action requires integer state".into())),
            },
            Action::AppendEventString => {
                let UiValue::String(mut current) = current else {
                    return Err(ReactiveError("append action requires string state".into()));
                };
                let Some(UiValue::String(input)) = &event.value else {
                    return Err(ReactiveError("append action requires a string event value".into()));
                };
                if current.len().saturating_add(input.len()) > MAX_STATE_STRING_BYTES {
                    return Err(ReactiveError("state string exceeds the configured size limit".into()));
                }
                current.push_str(input);
                UiValue::String(current)
            }
        };
        validate_value(&next)?;
        self.values.insert(id, next);
        Ok(true)
    }
}

fn validate_value(value: &UiValue) -> Result<(), ReactiveError> {
    match value {
        UiValue::String(value) if value.len() > MAX_STATE_STRING_BYTES =>
            Err(ReactiveError("state string exceeds the configured size limit".into())),
        UiValue::Decimal(value) if !value.is_finite() =>
            Err(ReactiveError("decimal state must be finite".into())),
        _ => Ok(()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueType {
    Boolean,
    Integer,
    Decimal,
    String,
}

impl ValueType {
    fn accepts(self, value: &UiValue) -> bool {
        matches!(
            (self, value),
            (Self::Boolean, UiValue::Boolean(_))
                | (Self::Integer, UiValue::Integer(_))
                | (Self::Decimal, UiValue::Decimal(_))
                | (Self::String, UiValue::String(_))
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentProp {
    pub name: String,
    pub value_type: ValueType,
    pub default: Option<UiValue>,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentDefinition {
    pub name: String,
    pub props: Vec<ComponentProp>,
    pub slots: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentInstance {
    pub name: String,
    pub props: BTreeMap<String, UiValue>,
    pub slots: BTreeMap<String, Vec<String>>,
}

impl ComponentDefinition {
    /// Resolve caller props and named text slots against a reusable component contract.
    pub fn instantiate(
        &self,
        supplied_props: BTreeMap<String, UiValue>,
        supplied_slots: BTreeMap<String, Vec<String>>,
    ) -> Result<ComponentInstance, ReactiveError> {
        if self.name.trim().is_empty() {
            return Err(ReactiveError("component name cannot be empty".into()));
        }
        let mut resolved = BTreeMap::new();
        for name in supplied_props.keys() {
            if !self.props.iter().any(|prop| prop.name == *name) {
                return Err(ReactiveError(format!("unknown prop '{name}' on component '{}'", self.name)));
            }
        }
        for prop in &self.props {
            match supplied_props.get(&prop.name).or(prop.default.as_ref()) {
                Some(value) => {
                    if !prop.value_type.accepts(value) {
                        return Err(ReactiveError(format!("prop '{}' has the wrong value type", prop.name)));
                    }
                    validate_value(value)?;
                    resolved.insert(prop.name.clone(), value.clone());
                }
                None if prop.required => return Err(ReactiveError(format!("missing required prop '{}'", prop.name))),
                None => {}
            }
        }
        for slot in supplied_slots.keys() {
            if !self.slots.contains(slot) {
                return Err(ReactiveError(format!("unknown slot '{slot}' on component '{}'", self.name)));
            }
        }
        Ok(ComponentInstance { name: self.name.clone(), props: resolved, slots: supplied_slots })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_changes_only_when_event_kind_matches() {
        let mut store = StateStore::new();
        let count = store.define(UiValue::Integer(2)).unwrap();
        let handler = EventHandler { event: EventKind::Click, action: Action::Increment(1) };
        assert!(!store.dispatch(count, &handler, &UiEvent::new(EventKind::Input)).unwrap());
        assert_eq!(store.get(count).unwrap(), &UiValue::Integer(2));
        assert!(store.dispatch(count, &handler, &UiEvent::new(EventKind::Click)).unwrap());
        assert_eq!(store.get(count).unwrap(), &UiValue::Integer(3));
    }

    #[test]
    fn typed_actions_reject_mismatches_and_overflow() {
        let mut store = StateStore::new();
        let flag = store.define(UiValue::Boolean(false)).unwrap();
        let toggle = EventHandler { event: EventKind::Change, action: Action::Toggle };
        store.dispatch(flag, &toggle, &UiEvent::new(EventKind::Change)).unwrap();
        assert_eq!(store.get(flag).unwrap(), &UiValue::Boolean(true));
        let wrong = EventHandler { event: EventKind::Click, action: Action::Increment(1) };
        assert!(store.dispatch(flag, &wrong, &UiEvent::new(EventKind::Click)).is_err());
        let max = store.define(UiValue::Integer(i64::MAX)).unwrap();
        let increment = EventHandler { event: EventKind::Click, action: Action::Increment(1) };
        assert!(store.dispatch(max, &increment, &UiEvent::new(EventKind::Click)).is_err());
    }

    #[test]
    fn input_events_append_bounded_strings() {
        let mut store = StateStore::new();
        let text_id = store.define(UiValue::String("JagX".into())).unwrap();
        let handler = EventHandler { event: EventKind::Input, action: Action::AppendEventString };
        let event = UiEvent::with_value(EventKind::Input, UiValue::String(" Connect".into()));
        store.dispatch(text_id, &handler, &event).unwrap();
        assert_eq!(store.get(text_id).unwrap(), &UiValue::String("JagX Connect".into()));
        let bad_event = UiEvent::with_value(EventKind::Input, UiValue::Integer(1));
        assert!(store.dispatch(text_id, &handler, &bad_event).is_err());
    }

    #[test]
    fn component_contract_resolves_props_defaults_and_slots() {
        let definition = ComponentDefinition {
            name: "PrimaryButton".into(),
            props: vec![
                ComponentProp { name: "label".into(), value_type: ValueType::String, default: None, required: true },
                ComponentProp { name: "disabled".into(), value_type: ValueType::Boolean, default: Some(UiValue::Boolean(false)), required: false },
            ],
            slots: vec!["icon".into()],
        };
        let mut props = BTreeMap::new();
        props.insert("label".into(), UiValue::String("Continue".into()));
        let mut slots = BTreeMap::new();
        slots.insert("icon".into(), vec!["arrow-right".into()]);
        let instance = definition.instantiate(props, slots).unwrap();
        assert_eq!(instance.props.get("disabled"), Some(&UiValue::Boolean(false)));
        assert!(instance.slots.contains_key("icon"));
    }

    #[test]
    fn component_contract_rejects_missing_props_and_unknown_slots() {
        let definition = ComponentDefinition {
            name: "Card".into(),
            props: vec![ComponentProp { name: "title".into(), value_type: ValueType::String, default: None, required: true }],
            slots: vec!["body".into()],
        };
        assert!(definition.instantiate(BTreeMap::new(), BTreeMap::new()).is_err());
        let mut props = BTreeMap::new();
        props.insert("title".into(), UiValue::String("News".into()));
        let mut slots = BTreeMap::new();
        slots.insert("footer".into(), vec![]);
        assert!(definition.instantiate(props, slots).is_err());
        let mut wrong_type = BTreeMap::new();
        wrong_type.insert("title".into(), UiValue::Boolean(true));
        assert!(definition.instantiate(wrong_type, BTreeMap::new()).is_err());
    }

    #[test]
    fn rejects_non_finite_and_oversized_state() {
        let mut store = StateStore::new();
        assert!(store.define(UiValue::Decimal(f64::NAN)).is_err());
        assert!(store.define(UiValue::String("x".repeat(MAX_STATE_STRING_BYTES + 1))).is_err());
    }
}
