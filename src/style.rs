//! Responsive design tokens and CSS generation for Qorvexa's frontend foundation.
//!
//! This is a small, validated CSS foundation. It is not yet a complete CSS
//! language, browser layout engine, or native platform styling adapter.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Breakpoint {
    Base,
    Small,
    Medium,
    Large,
    ExtraLarge,
}

impl Breakpoint {
    fn min_width_px(self) -> Option<u16> {
        match self {
            Self::Base => None,
            Self::Small => Some(640),
            Self::Medium => Some(768),
            Self::Large => Some(1024),
            Self::ExtraLarge => Some(1280),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignTokens {
    pub color_brand: String,
    pub color_surface: String,
    pub color_text: String,
    pub color_muted: String,
    pub color_border: String,
    pub font_family: String,
    pub radius_small: u8,
    pub radius_medium: u8,
    pub radius_large: u8,
    pub spacing_unit: u8,
}

impl Default for DesignTokens {
    fn default() -> Self {
        Self {
            color_brand: "#635bff".into(),
            color_surface: "#ffffff".into(),
            color_text: "#171923".into(),
            color_muted: "#687083".into(),
            color_border: "#e4e7ee".into(),
            font_family: "Inter, system-ui, sans-serif".into(),
            radius_small: 6,
            radius_medium: 12,
            radius_large: 20,
            spacing_unit: 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    pub property: String,
    pub value: String,
}

impl Declaration {
    pub fn new(property: impl Into<String>, value: impl Into<String>) -> Self {
        Self { property: property.into(), value: value.into() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleRule {
    pub selector: String,
    pub breakpoint: Breakpoint,
    pub declarations: Vec<Declaration>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleError(pub String);

impl fmt::Display for StyleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
}
impl std::error::Error for StyleError {}

const SAFE_PROPERTIES: &[&str] = &[
    "display", "position", "inset", "top", "right", "bottom", "left",
    "width", "min-width", "max-width", "height", "min-height", "max-height",
    "margin", "margin-top", "margin-right", "margin-bottom", "margin-left",
    "padding", "padding-top", "padding-right", "padding-bottom", "padding-left",
    "gap", "row-gap", "column-gap", "flex", "flex-direction", "flex-wrap",
    "align-items", "align-content", "justify-content", "grid-template-columns",
    "grid-template-rows", "grid-column", "grid-row", "overflow", "overflow-x",
    "overflow-y", "box-sizing", "color", "background", "background-color",
    "border", "border-color", "border-radius", "box-shadow", "font-family",
    "font-size", "font-weight", "line-height", "letter-spacing", "text-align",
    "text-decoration", "text-transform", "white-space", "overflow-wrap", "outline", "outline-offset", "opacity", "transform",
    "transition", "animation", "cursor", "object-fit", "object-position",
];

fn valid_token_value(value: &str) -> bool {
    !value.trim().is_empty()
        && !value.chars().any(|ch| ch.is_control() || ch == '{' || ch == '}' || ch == '<' || ch == '>' || ch == ';' || ch == '\\')
        && !value.to_ascii_lowercase().contains("expression(")
        && !value.to_ascii_lowercase().contains("javascript:")
}

fn valid_selector(selector: &str) -> bool {
    !selector.trim().is_empty()
        && selector.len() <= 160
        && selector.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '.' | '#' | '-' | '_' | ':' | '>' | '+' | '~' | '[' | ']' | '=' | '"' | '\''))
}

fn validate_tokens(tokens: &DesignTokens) -> Result<(), StyleError> {
    for (name, value) in [
        ("brand color", &tokens.color_brand),
        ("surface color", &tokens.color_surface),
        ("text color", &tokens.color_text),
        ("muted color", &tokens.color_muted),
        ("border color", &tokens.color_border),
        ("font family", &tokens.font_family),
    ] {
        if !valid_token_value(value) {
            return Err(StyleError(format!("invalid {name} token")));
        }
    }
    if tokens.spacing_unit == 0 || tokens.spacing_unit > 32
        || tokens.radius_small > 64 || tokens.radius_medium > 64 || tokens.radius_large > 64 {
        return Err(StyleError("spacing and radius tokens are outside supported bounds".into()));
    }
    Ok(())
}

fn validate_rule(rule: &StyleRule) -> Result<(), StyleError> {
    if !valid_selector(&rule.selector) {
        return Err(StyleError(format!("invalid CSS selector '{}'", rule.selector)));
    }
    if rule.declarations.is_empty() {
        return Err(StyleError(format!("rule '{}' has no declarations", rule.selector)));
    }
    for declaration in &rule.declarations {
        if !SAFE_PROPERTIES.contains(&declaration.property.as_str()) {
            return Err(StyleError(format!("CSS property '{}' is not supported", declaration.property)));
        }
        if !valid_token_value(&declaration.value) {
            return Err(StyleError(format!("unsafe value for CSS property '{}'", declaration.property)));
        }
    }
    Ok(())
}

fn render_rule(rule: &StyleRule, output: &mut String) {
    output.push_str(&rule.selector);
    output.push_str(" {");
    for declaration in &rule.declarations {
        output.push_str("\n  ");
        output.push_str(&declaration.property);
        output.push_str(": ");
        output.push_str(&declaration.value);
        output.push(';');
    }
    output.push_str("\n}");
}

pub fn render_stylesheet(tokens: &DesignTokens, rules: &[StyleRule]) -> Result<String, StyleError> {
    validate_tokens(tokens)?;
    for rule in rules { validate_rule(rule)?; }

    let mut output = String::from(":root {");
    for (name, value) in [
        ("--qvx-color-brand", tokens.color_brand.as_str()),
        ("--qvx-color-surface", tokens.color_surface.as_str()),
        ("--qvx-color-text", tokens.color_text.as_str()),
        ("--qvx-color-muted", tokens.color_muted.as_str()),
        ("--qvx-color-border", tokens.color_border.as_str()),
        ("--qvx-font-family", tokens.font_family.as_str()),
    ] {
        output.push_str("\n  ");
        output.push_str(name);
        output.push_str(": ");
        output.push_str(value);
        output.push(';');
    }
    for (name, value) in [
        ("--qvx-radius-sm", tokens.radius_small),
        ("--qvx-radius-md", tokens.radius_medium),
        ("--qvx-radius-lg", tokens.radius_large),
        ("--qvx-space-unit", tokens.spacing_unit),
    ] {
        output.push_str(&format!("\n  {name}: {value}px;"));
    }
    output.push_str("\n}\n");

    for breakpoint in [Breakpoint::Base, Breakpoint::Small, Breakpoint::Medium, Breakpoint::Large, Breakpoint::ExtraLarge] {
        let matching: Vec<&StyleRule> = rules.iter().filter(|rule| rule.breakpoint == breakpoint).collect();
        if matching.is_empty() { continue; }
        if let Some(width) = breakpoint.min_width_px() {
            output.push_str(&format!("@media (min-width: {width}px) {{\n"));
        }
        for rule in matching {
            render_rule(rule, &mut output);
            output.push('\n');
        }
        if breakpoint.min_width_px().is_some() { output.push_str("}\n"); }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_tokens_and_mobile_first_breakpoints() {
        let rules = vec![
            StyleRule {
                selector: ".page".into(),
                breakpoint: Breakpoint::Base,
                declarations: vec![Declaration::new("padding", "16px")],
            },
            StyleRule {
                selector: ".page".into(),
                breakpoint: Breakpoint::Large,
                declarations: vec![Declaration::new("max-width", "1200px")],
            },
        ];
        let css = render_stylesheet(&DesignTokens::default(), &rules).unwrap();
        assert!(css.contains("--qvx-color-brand: #635bff"));
        assert!(css.find(".page").unwrap() < css.find("@media (min-width: 1024px)").unwrap());
        assert!(css.contains("padding: 16px;"));
        assert!(css.contains("max-width: 1200px;"));
    }

    #[test]
    fn rejects_unsafe_css_and_unknown_properties() {
        let injection = StyleRule {
            selector: ".card".into(),
            breakpoint: Breakpoint::Base,
            declarations: vec![Declaration::new("color", "red; } body { display:none")],
        };
        assert!(render_stylesheet(&DesignTokens::default(), &[injection]).unwrap_err().0.contains("unsafe"));
        let unknown = StyleRule {
            selector: ".card".into(),
            breakpoint: Breakpoint::Base,
            declarations: vec![Declaration::new("behavior", "url(xss.htc)")],
        };
        assert!(render_stylesheet(&DesignTokens::default(), &[unknown]).unwrap_err().0.contains("not supported"));
    }

    #[test]
    fn rejects_invalid_selectors_and_token_bounds() {
        let bad_selector = StyleRule {
            selector: "body } script".into(),
            breakpoint: Breakpoint::Base,
            declarations: vec![Declaration::new("display", "block")],
        };
        assert!(render_stylesheet(&DesignTokens::default(), &[bad_selector]).is_err());
        let mut tokens = DesignTokens::default();
        tokens.spacing_unit = 0;
        assert!(render_stylesheet(&tokens, &[]).is_err());
    }
}
