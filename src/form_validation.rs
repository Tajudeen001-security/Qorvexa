//! Deterministic, dependency-free validation for Qorvexa forms.
//! Validation is deliberately separate from rendering so every platform adapter
//! can share the same rules and produce identical field errors.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldRules {
    pub required: bool,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
    pub email: bool,
}

impl Default for FieldRules {
    fn default() -> Self {
        Self { required: false, min_length: None, max_length: None, email: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub code: &'static str,
    pub message: String,
}

pub type FormValues = BTreeMap<String, String>;
pub type FormErrors = BTreeMap<String, Vec<FieldError>>;

/// Validate a set of named string fields. Missing fields are treated as empty.
/// Errors are returned in field-name order and rule order for stable UI output.
pub fn validate_form(
    rules: &BTreeMap<String, FieldRules>,
    values: &FormValues,
) -> FormErrors {
    let mut errors = BTreeMap::new();

    for (name, rule) in rules {
        let value = values.get(name).map(String::as_str).unwrap_or("");
        let trimmed = value.trim();
        let mut field_errors = Vec::new();

        if rule.required && trimmed.is_empty() {
            field_errors.push(FieldError {
                code: "required",
                message: "This field is required.".into(),
            });
        } else if !trimmed.is_empty() {
            let length = value.chars().count();
            if let Some(minimum) = rule.min_length {
                if length < minimum {
                    field_errors.push(FieldError {
                        code: "min_length",
                        message: format!("Enter at least {minimum} characters."),
                    });
                }
            }
            if let Some(maximum) = rule.max_length {
                if length > maximum {
                    field_errors.push(FieldError {
                        code: "max_length",
                        message: format!("Enter no more than {maximum} characters."),
                    });
                }
            }
            if rule.email && !is_valid_email(trimmed) {
                field_errors.push(FieldError {
                    code: "email",
                    message: "Enter a valid email address.".into(),
                });
            }
        }

        if !field_errors.is_empty() {
            errors.insert(name.clone(), field_errors);
        }
    }

    errors
}

/// A practical syntax check, not mailbox/domain existence verification.
pub fn is_valid_email(value: &str) -> bool {
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        return false;
    }
    let mut parts = value.split('@');
    let Some(local) = parts.next() else { return false; };
    let Some(domain) = parts.next() else { return false; };
    if parts.next().is_some() || local.is_empty() || domain.is_empty() {
        return false;
    }
    if local.starts_with('.') || local.ends_with('.') || local.contains("..") {
        return false;
    }
    let mut labels = domain.split('.');
    let labels: Vec<&str> = labels.by_ref().collect();
    if labels.len() < 2 {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    }) && labels.last().is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|ch| ch.is_ascii_alphabetic()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_fields_report_missing_and_whitespace_values() {
        let rules = BTreeMap::from([("name".into(), FieldRules { required: true, ..FieldRules::default() })]);
        assert_eq!(validate_form(&rules, &FormValues::new())["name"][0].code, "required");
        let values = BTreeMap::from([("name".into(), "   ".into())]);
        assert_eq!(validate_form(&rules, &values)["name"][0].code, "required");
    }

    #[test]
    fn length_rules_count_unicode_characters_not_utf8_bytes() {
        let rules = BTreeMap::from([("display".into(), FieldRules {
            min_length: Some(2), max_length: Some(3), ..FieldRules::default()
        })]);
        let short = BTreeMap::from([("display".into(), "😀".into())]);
        assert_eq!(validate_form(&rules, &short)["display"][0].code, "min_length");
        let long = BTreeMap::from([("display".into(), "😀abc".into())]);
        assert_eq!(validate_form(&rules, &long)["display"][0].code, "max_length");
        let valid = BTreeMap::from([("display".into(), "😀ab".into())]);
        assert!(validate_form(&rules, &valid).is_empty());
    }

    #[test]
    fn email_rule_rejects_malformed_addresses_and_accepts_common_valid_shape() {
        assert!(is_valid_email("person@example.com"));
        assert!(is_valid_email("first.last+tag@sub.example.ng"));
        for invalid in ["", "person", "@example.com", "person@", "person@@example.com",
            "person@localhost", "person..name@example.com", "person@-example.com",
            "person@example.c", "person name@example.com"] {
            assert!(!is_valid_email(invalid), "unexpectedly accepted {invalid}");
        }
    }

    #[test]
    fn optional_empty_fields_skip_length_and_email_rules() {
        let rules = BTreeMap::from([("contact".into(), FieldRules {
            min_length: Some(5), email: true, ..FieldRules::default()
        })]);
        assert!(validate_form(&rules, &FormValues::new()).is_empty());
    }

    #[test]
    fn multiple_rules_accumulate_errors_in_a_stable_order() {
        let rules = BTreeMap::from([("email".into(), FieldRules {
            required: true, min_length: Some(10), email: true, ..FieldRules::default()
        })]);
        let values = BTreeMap::from([("email".into(), "bad".into())]);
        let errors = validate_form(&rules, &values);
        assert_eq!(errors["email"].iter().map(|error| error.code).collect::<Vec<_>>(),
            vec!["min_length", "email"]);
    }
}
