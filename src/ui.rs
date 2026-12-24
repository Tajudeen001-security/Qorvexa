//! Safe, semantic UI tree for Qorvexa's future frontend compiler.
//!
//! This module is an internal foundation, not yet a user-facing Qorvexa UI
//! syntax or a production browser/mobile renderer.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTag {
    Main, Header, Footer, Nav, Section, Article, Aside,
    Div, Span, Heading1, Heading2, Heading3, Paragraph,
    Button, Anchor, Image, Input, Label, Form,
    UnorderedList, ListItem,
}

impl UiTag {
    fn html_name(self) -> &'static str {
        match self {
            Self::Main => "main", Self::Header => "header", Self::Footer => "footer",
            Self::Nav => "nav", Self::Section => "section", Self::Article => "article",
            Self::Aside => "aside", Self::Div => "div", Self::Span => "span",
            Self::Heading1 => "h1", Self::Heading2 => "h2", Self::Heading3 => "h3",
            Self::Paragraph => "p", Self::Button => "button", Self::Anchor => "a",
            Self::Image => "img", Self::Input => "input", Self::Label => "label",
            Self::Form => "form", Self::UnorderedList => "ul", Self::ListItem => "li",
        }
    }

    fn is_void(self) -> bool { matches!(self, Self::Image | Self::Input) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiNode {
    Text(String),
    Element(UiElement),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiElement {
    pub tag: UiTag,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<UiNode>,
}

impl UiElement {
    pub fn new(tag: UiTag) -> Self {
        Self { tag, attributes: Vec::new(), children: Vec::new() }
    }

    pub fn attr(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.attributes.push((name.into(), value.into()));
        self
    }

    pub fn child(mut self, child: UiNode) -> Self {
        self.children.push(child);
        self
    }

    pub fn text(mut self, value: impl Into<String>) -> Self {
        self.children.push(UiNode::Text(value.into()));
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiError {
    pub path: String,
    pub message: String,
}

impl fmt::Display for UiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

impl std::error::Error for UiError {}

const ALLOWED_ATTRIBUTES: &[&str] = &[
    "id", "class", "title", "role", "aria-label", "aria-labelledby",
    "aria-describedby", "aria-hidden", "aria-valuemin", "aria-valuemax", "aria-valuenow", "type", "name", "value",
    "placeholder", "required", "disabled", "checked", "for",
    "href", "src", "alt", "width", "height", "loading",
    "target", "rel", "autocomplete", "data-qvx-component",
];

fn valid_url(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) || trimmed.starts_with("//") {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some((scheme, _)) = lower.split_once(':') {
        return matches!(scheme, "https" | "http" | "mailto" | "tel");
    }
    true
}

fn contains_visible_text(node: &UiNode) -> bool {
    match node {
        UiNode::Text(text) => !text.trim().is_empty(),
        UiNode::Element(element) => element.children.iter().any(contains_visible_text),
    }
}

fn validate_node(node: &UiNode, path: &str) -> Result<(), UiError> {
    let UiNode::Element(element) = node else { return Ok(()); };
    let mut names: Vec<&str> = Vec::new();
    for (name, value) in &element.attributes {
        if !ALLOWED_ATTRIBUTES.contains(&name.as_str()) {
            return Err(UiError { path: path.into(), message: format!("attribute '{name}' is not allowed") });
        }
        if names.iter().any(|prior| *prior == name.as_str()) {
            return Err(UiError { path: path.into(), message: format!("duplicate attribute '{name}'") });
        }
        names.push(name.as_str());
        if name.starts_with("on") {
            return Err(UiError { path: path.into(), message: "inline event-handler attributes are forbidden".into() });
        }
        if matches!(name.as_str(), "href" | "src") && !valid_url(value) {
            return Err(UiError { path: path.into(), message: format!("unsafe or empty URL in '{name}'") });
        }
    }
    let has_attr = |name: &str| element.attributes.iter().any(|(key, value)| key == name && !value.trim().is_empty());
    let text_content = element.children.iter().any(contains_visible_text);
    if element.tag.is_void() && !element.children.is_empty() {
        return Err(UiError { path: path.into(), message: "void elements cannot contain children".into() });
    }
    if element.tag == UiTag::Image && !has_attr("alt") {
        return Err(UiError { path: path.into(), message: "images require an alt attribute (use an empty alt only for decorative images)".into() });
    }
    if element.tag == UiTag::Button && !has_attr("aria-label") && !text_content {
        return Err(UiError { path: path.into(), message: "buttons require an accessible name: visible text or aria-label".into() });
    }
    if element.tag == UiTag::Anchor && (!has_attr("href") || (!has_attr("aria-label") && !text_content)) {
        return Err(UiError { path: path.into(), message: "links require a safe href and an accessible name".into() });
    }
    for (index, child) in element.children.iter().enumerate() {
        validate_node(child, &format!("{path}/{}/{index}", element.tag.html_name()))?;
    }
    Ok(())
}

fn escape_html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn render_node(node: &UiNode, output: &mut String) {
    match node {
        UiNode::Text(value) => output.push_str(&escape_html(value)),
        UiNode::Element(element) => {
            let tag = element.tag.html_name();
            output.push('<');
            output.push_str(tag);
            for (name, value) in &element.attributes {
                output.push(' ');
                output.push_str(name);
                output.push_str("=\"");
                output.push_str(&escape_html(value));
                output.push('"');
            }
            output.push('>');
            if !element.tag.is_void() {
                for child in &element.children { render_node(child, output); }
                output.push_str("</");
                output.push_str(tag);
                output.push('>');
            }
        }
    }
}

/// Validate accessibility/security invariants, then render semantic HTML.
pub fn render_html(root: &UiNode) -> Result<String, UiError> {
    validate_node(root, "root")?;
    let mut output = String::new();
    render_node(root, &mut output);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_semantic_markup_and_escapes_text_and_attributes() {
        let tree = UiNode::Element(
            UiElement::new(UiTag::Main)
                .attr("class", "page")
                .child(UiNode::Element(UiElement::new(UiTag::Heading1).text("JagX <Connect>")))
                .child(UiNode::Element(UiElement::new(UiTag::Anchor).attr("href", "/docs?a=1&b=2").text("Read docs"))),
        );
        let html = render_html(&tree).unwrap();
        assert_eq!(html, "<main class=\"page\"><h1>JagX &lt;Connect&gt;</h1><a href=\"/docs?a=1&amp;b=2\">Read docs</a></main>");
    }

    #[test]
    fn rejects_scriptable_urls() {
        let tree = UiNode::Element(UiElement::new(UiTag::Anchor).attr("href", "javascript:alert(1)").text("Open"));
        assert!(render_html(&tree).unwrap_err().message.contains("unsafe"));
    }

    #[test]
    fn requires_accessible_names_for_controls() {
        let button = UiNode::Element(UiElement::new(UiTag::Button));
        assert!(render_html(&button).unwrap_err().message.contains("accessible name"));
        let nested_text_button = UiNode::Element(
            UiElement::new(UiTag::Button)
                .child(UiNode::Element(UiElement::new(UiTag::Span).text("Continue"))),
        );
        assert!(render_html(&nested_text_button).is_ok());
        let image = UiNode::Element(UiElement::new(UiTag::Image).attr("src", "/logo.png"));
        assert!(render_html(&image).unwrap_err().message.contains("alt"));
    }

    #[test]
    fn rejects_event_attributes_duplicate_attributes_and_void_children() {
        let event = UiNode::Element(UiElement::new(UiTag::Div).attr("onclick", "run()"));
        assert!(render_html(&event).unwrap_err().message.contains("not allowed"));
        let duplicate = UiNode::Element(UiElement::new(UiTag::Div).attr("id", "a").attr("id", "b"));
        assert!(render_html(&duplicate).unwrap_err().message.contains("duplicate"));
        let invalid_image = UiNode::Element(UiElement::new(UiTag::Image).attr("alt", "").child(UiNode::Text("child".into())));
        assert!(render_html(&invalid_image).unwrap_err().message.contains("void elements"));
    }
}
