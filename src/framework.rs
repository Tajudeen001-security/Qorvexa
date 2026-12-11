//! Qorvexa Framework: first-party application architecture and runtime contracts.
//!
//! This module defines Qorvexa-owned app structure, routing, lifecycle, and
//! capability composition. It is intentionally independent of web/native UI APIs;
//! platform hosts will implement the framework contracts behind compiler backends.

use std::collections::HashSet;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameworkDomain {
    Frontend, Backend, Data, Networking, Identity, Realtime, Ai, Cloud, Testing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameworkModule {
    pub name: &'static str,
    pub domain: FrameworkDomain,
    pub purpose: &'static str,
}

/// Qorvexa's first-party framework modules; these are contracts, not claims
/// that every underlying service or platform backend is already implemented.
pub const CORE_MODULES: &[FrameworkModule] = &[
    FrameworkModule { name: "qx.ui", domain: FrameworkDomain::Frontend, purpose: "components, layout, styling, accessibility and interaction" },
    FrameworkModule { name: "qx.navigation", domain: FrameworkDomain::Frontend, purpose: "screens, routes, transitions and deep links" },
    FrameworkModule { name: "qx.state", domain: FrameworkDomain::Frontend, purpose: "typed state, events and reactive updates" },
    FrameworkModule { name: "qx.server", domain: FrameworkDomain::Backend, purpose: "application servers, services and request handling" },
    FrameworkModule { name: "qx.api", domain: FrameworkDomain::Backend, purpose: "typed endpoints, validation and middleware contracts" },
    FrameworkModule { name: "qx.data", domain: FrameworkDomain::Data, purpose: "data models, queries and transaction contracts" },
    FrameworkModule { name: "qx.net", domain: FrameworkDomain::Networking, purpose: "network clients, protocols and transport abstractions" },
    FrameworkModule { name: "qx.identity", domain: FrameworkDomain::Identity, purpose: "authentication, authorization and session contracts" },
    FrameworkModule { name: "qx.realtime", domain: FrameworkDomain::Realtime, purpose: "events, subscriptions and live communication" },
    FrameworkModule { name: "qx.ai", domain: FrameworkDomain::Ai, purpose: "model interfaces, inference and tool orchestration" },
    FrameworkModule { name: "qx.cloud", domain: FrameworkDomain::Cloud, purpose: "configuration, deployment and distributed services" },
    FrameworkModule { name: "qx.test", domain: FrameworkDomain::Testing, purpose: "unit, integration and application test support" },
];

pub fn find_module(name: &str) -> Option<&'static FrameworkModule> {
    CORE_MODULES.iter().find(|module| module.name == name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HttpMethod { Get, Post, Put, Patch, Delete }

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self { Self::Get => "GET", Self::Post => "POST", Self::Put => "PUT", Self::Patch => "PATCH", Self::Delete => "DELETE" }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDefinition {
    pub method: HttpMethod,
    pub path: String,
    pub handler: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationDefinition {
    pub name: String,
    pub modules: Vec<String>,
    pub routes: Vec<RouteDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameworkError(pub String);

impl fmt::Display for FrameworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
}
impl std::error::Error for FrameworkError {}

impl ApplicationDefinition {
    /// Validate the application boundary before a backend builds or launches it.
    pub fn validate(&self) -> Result<(), FrameworkError> {
        if !valid_identifier(&self.name) {
            return Err(FrameworkError("application name must be a non-empty identifier".into()));
        }
        let mut modules = HashSet::new();
        for name in &self.modules {
            if !modules.insert(name) { return Err(FrameworkError(format!("module '{name}' is included more than once"))); }
            if find_module(name).is_none() { return Err(FrameworkError(format!("unknown Qorvexa framework module '{name}'"))); }
        }
        let mut routes = HashSet::new();
        for route in &self.routes {
            if !route.path.starts_with('/') || route.path.starts_with("//") || route.path.contains('?') || route.path.contains('#') || route.path.chars().any(char::is_control) {
                return Err(FrameworkError(format!("route path '{}' must be an absolute clean path", route.path)));
            }
            if route.handler.trim().is_empty() { return Err(FrameworkError("route handler cannot be empty".into())); }
            if !routes.insert((route.method, route.path.as_str())) {
                return Err(FrameworkError(format!("duplicate route {} {}", route.method.as_str(), route.path)));
            }
        }
        Ok(())
    }
}

fn valid_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(ch) if ch == '_' || ch.is_ascii_alphabetic())
        && chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ApplicationDefinition {
        ApplicationDefinition {
            name: "JagXService".into(),
            modules: vec!["qx.server".into(), "qx.api".into(), "qx.identity".into()],
            routes: vec![RouteDefinition { method: HttpMethod::Get, path: "/users".into(), handler: "list_users".into() }],
        }
    }

    #[test]
    fn framework_exposes_full_stack_first_party_domains() {
        for name in ["qx.ui", "qx.server", "qx.data", "qx.net", "qx.identity", "qx.ai", "qx.cloud"] {
            assert!(find_module(name).is_some(), "missing framework module {name}");
        }
    }

    #[test]
    fn validates_application_and_route_contracts() {
        assert!(sample().validate().is_ok());
        let mut invalid = sample();
        invalid.routes.push(invalid.routes[0].clone());
        assert!(invalid.validate().unwrap_err().0.contains("duplicate route"));
    }

    #[test]
    fn rejects_unknown_modules_and_unsafe_route_shapes() {
        let mut unknown = sample();
        unknown.modules.push("qx.magic".into());
        assert!(unknown.validate().unwrap_err().0.contains("unknown Qorvexa framework module"));
        let mut bad_path = sample();
        bad_path.routes[0].path = "//users?admin=true".into();
        assert!(bad_path.validate().is_err());
    }

    #[test]
    fn rejects_duplicate_modules_and_invalid_application_names() {
        let mut duplicate = sample();
        duplicate.modules.push("qx.api".into());
        assert!(duplicate.validate().unwrap_err().0.contains("more than once"));
        let mut invalid_name = sample();
        invalid_name.name = "JagX Service".into();
        assert!(invalid_name.validate().is_err());
    }
}

/// Parse the first Qorvexa Framework application declaration format.
///
/// Syntax:
/// application Name {
///     use qx.server
///     route GET "/path" => handler_name
/// }
pub fn parse_application_source(source: &str) -> Result<ApplicationDefinition, FrameworkError> {
    let mut lines = source.lines().enumerate().filter_map(|(index, raw)| {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() { None } else { Some((index + 1, line)) }
    });
    let Some((line_no, header)) = lines.next() else {
        return Err(FrameworkError("expected application declaration".into()));
    };
    let header = header.strip_prefix("application ")
        .ok_or_else(|| FrameworkError(format!("line {line_no}: expected 'application Name {{'")))?;
    let name = header.strip_suffix('{')
        .ok_or_else(|| FrameworkError(format!("line {line_no}: application declaration must open with '{{'")))?
        .trim().to_string();
    let mut app = ApplicationDefinition { name, modules: Vec::new(), routes: Vec::new() };
    let mut closed = false;
    while let Some((line_no, line)) = lines.next() {
        if line == "}" { closed = true; break; }
        if let Some(module) = line.strip_prefix("use ") {
            let module = module.trim();
            if module.is_empty() { return Err(FrameworkError(format!("line {line_no}: expected framework module name"))); }
            app.modules.push(module.to_string());
            continue;
        }
        if let Some(route) = line.strip_prefix("route ") {
            let (signature, handler) = route.split_once("=>")
                .ok_or_else(|| FrameworkError(format!("line {line_no}: route requires '=> handler'")))?;
            let mut parts = signature.trim().splitn(2, char::is_whitespace);
            let method = match parts.next().unwrap_or("") {
                "GET" => HttpMethod::Get, "POST" => HttpMethod::Post, "PUT" => HttpMethod::Put,
                "PATCH" => HttpMethod::Patch, "DELETE" => HttpMethod::Delete,
                other => return Err(FrameworkError(format!("line {line_no}: unsupported HTTP method '{other}'"))),
            };
            let path = parts.next().unwrap_or("").trim();
            if path.len() < 2 || !path.starts_with('"') || !path.ends_with('"') {
                return Err(FrameworkError(format!("line {line_no}: route path must be a quoted string")));
            }
            app.routes.push(RouteDefinition { method, path: path[1..path.len()-1].to_string(), handler: handler.trim().to_string() });
            continue;
        }
        return Err(FrameworkError(format!("line {line_no}: unknown application declaration '{line}'")));
    }
    if !closed { return Err(FrameworkError("application declaration is missing closing '}'".into())); }
    if lines.next().is_some() { return Err(FrameworkError("unexpected content after application declaration".into())); }
    app.validate()?;
    Ok(app)
}

/// Produce a stable, human-readable summary of a validated application.
pub fn describe_application(app: &ApplicationDefinition) -> String {
    let mut output = format!("Application {}\\n", app.name);
    output.push_str("Framework modules:\\n");
    for module in &app.modules { output.push_str(&format!("  - {module}\\n")); }
    output.push_str("Routes:\\n");
    for route in &app.routes { output.push_str(&format!("  - {} {} => {}\\n", route.method.as_str(), route.path, route.handler)); }
    output
}

#[cfg(test)]
mod parser_tests {
    use super::*;

    #[test]
    fn parses_qorvexa_application_modules_and_routes() {
        let source = "application JagXService {\n    use qx.server\n    use qx.api\n    route GET \"/users\" => list_users\n    route POST \"/users\" => create_user\n}";
        let app = parse_application_source(source).unwrap();
        assert_eq!(app.name, "JagXService");
        assert_eq!(app.modules, vec!["qx.server", "qx.api"]);
        assert_eq!(app.routes.len(), 2);
        assert_eq!(app.routes[0].method, HttpMethod::Get);
        assert!(describe_application(&app).contains("GET /users => list_users"));
    }

    #[test]
    fn rejects_invalid_application_syntax_and_duplicate_routes() {
        assert!(parse_application_source("application Broken {\n use qx.server").unwrap_err().0.contains("closing"));
        assert!(parse_application_source("application Bad {\n use qx.server\n route TRACE \"/x\" => handler\n}").unwrap_err().0.contains("unsupported HTTP method"));
        let duplicate = "application Dup {\n use qx.server\n route GET \"/x\" => one\n route GET \"/x\" => two\n}";
        assert!(parse_application_source(duplicate).unwrap_err().0.contains("duplicate route"));
    }
}
