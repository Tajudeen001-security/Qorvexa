//! Qorvexa Framework: first-party application architecture and runtime contracts.
//!
//! This module defines Qorvexa-owned app structure, routing, lifecycle, and
//! capability composition. It is intentionally independent of web/native UI APIs;
//! platform hosts will implement the framework contracts behind compiler backends.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::config::{ConfigError, ConfigInput, ConfigProfile, ConfigSchema, ConfigType, ConfigValue, ResolvedConfig};
use crate::interpreter::{Interpreter, Value};
use crate::lexer::Lexer;
use crate::parser::{Parser, Stmt};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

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

    pub fn parse(value: &str) -> Result<Self, FrameworkError> {
        match value {
            "GET" => Ok(Self::Get),
            "POST" => Ok(Self::Post),
            "PUT" => Ok(Self::Put),
            "PATCH" => Ok(Self::Patch),
            "DELETE" => Ok(Self::Delete),
            _ => Err(FrameworkError(format!("unsupported HTTP method '{value}'"))),
        }
    }
}

/// A transport-neutral HTTP request passed from a host adapter into Qorvexa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpRequest {
    pub fn new(method: HttpMethod, path: impl Into<String>) -> Self {
        Self { method, path: path.into(), headers: Vec::new(), body: String::new() }
    }

    pub fn validate(&self) -> Result<(), FrameworkError> {
        validate_http_path(&self.path)?;
        for (name, value) in &self.headers {
            validate_header(name, value)?;
        }
        Ok(())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

/// A named application service registered with the Qorvexa runtime.
/// The type tag is checked at lookup boundaries; the value remains a native
/// Qorvexa runtime value rather than an untyped external container object.
#[derive(Debug, Clone, PartialEq)]
struct ServiceEntry {
    type_name: String,
    value: Value,
}

/// Application-lifetime registry for explicitly registered runtime services.
/// Registration is deterministic: duplicate names are rejected and never
/// replace an existing service.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ServiceRegistry {
    entries: HashMap<String, ServiceEntry>,
}

impl ServiceRegistry {
    pub fn new() -> Self { Self::default() }

    pub fn register(
        &mut self,
        name: impl Into<String>,
        type_name: impl Into<String>,
        value: Value,
    ) -> Result<(), FrameworkError> {
        let name = name.into();
        let type_name = type_name.into();
        if !valid_identifier(&name) {
            return Err(FrameworkError(format!("service name '{name}' must be an identifier")));
        }
        if !valid_identifier(&type_name) {
            return Err(FrameworkError(format!("service type '{type_name}' must be an identifier")));
        }
        if self.entries.contains_key(&name) {
            return Err(FrameworkError(format!("service '{name}' is already registered")));
        }
        self.entries.insert(name, ServiceEntry { type_name, value });
        Ok(())
    }

    pub fn get(&self, name: &str, expected_type: &str) -> Result<&Value, FrameworkError> {
        let entry = self.entries.get(name)
            .ok_or_else(|| FrameworkError(format!("service '{name}' is not registered")))?;
        if entry.type_name != expected_type {
            return Err(FrameworkError(format!(
                "service '{name}' has type '{}', not expected type '{expected_type}'",
                entry.type_name
            )));
        }
        Ok(&entry.value)
    }

    pub fn contains(&self, name: &str) -> bool { self.entries.contains_key(name) }
    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }

    fn unregister(&mut self, name: &str) -> Option<Value> {
        self.entries.remove(name).map(|entry| entry.value)
    }
}

/// Read-only inventory of service types that a host can construct.
/// Implementations should only report capability; they must not open resources.
pub trait ServiceCapabilityCatalog {
    fn supports(&self, service_type: &str) -> bool;
}

/// Host-owned callbacks for constructing and releasing application services.
/// Implementations may open real resources; Qorvexa itself does not guess how
/// to construct database pools, sockets, model sessions, or cloud clients.
pub trait ServiceLifecycle {
    fn start(&mut self, service: &ServiceDefinition) -> Result<Value, FrameworkError>;
    fn stop(&mut self, service: &ServiceDefinition, value: Value) -> Result<(), FrameworkError>;
}

/// A lifecycle adapter that receives validated application configuration
/// during service construction. Shutdown remains explicit and reverse-ordered.
pub trait ConfiguredServiceLifecycle {
    fn start_with_config(&mut self, service: &ServiceDefinition, config: &ResolvedConfig) -> Result<Value, FrameworkError>;
    fn stop(&mut self, service: &ServiceDefinition, value: Value) -> Result<(), FrameworkError>;
}

struct ConfiguredLifecycleAdapter<'a> {
    lifecycle: &'a mut dyn ConfiguredServiceLifecycle,
    config: &'a ResolvedConfig,
}

impl ServiceLifecycle for ConfiguredLifecycleAdapter<'_> {
    fn start(&mut self, service: &ServiceDefinition) -> Result<Value, FrameworkError> {
        self.lifecycle.start_with_config(service, self.config)
    }
    fn stop(&mut self, service: &ServiceDefinition, value: Value) -> Result<(), FrameworkError> {
        self.lifecycle.stop(service, value)
    }
}
/// Observable lifecycle state for a Qorvexa application runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeState {
    Created,
    Starting,
    Running,
    Stopping,
    Stopped,
    Failed,
}

/// A started application service scope. Services are started in dependency
/// order and released in reverse order. Shutdown is explicit and idempotent.
#[derive(Debug)]
pub struct ApplicationRuntime {
    application: String,
    services: ServiceRegistry,
    started: Vec<ServiceDefinition>,
    configured_snapshot: Option<ResolvedConfig>,
    state: RuntimeState,
    terminal_errors: Vec<String>,
}

impl ApplicationRuntime {
    pub fn start(
        app: &ApplicationDefinition,
        lifecycle: &mut dyn ServiceLifecycle,
    ) -> Result<Self, FrameworkError> {
        Self::start_internal(app, lifecycle)
    }

    /// Start services with an already-resolved, typed configuration snapshot.
    pub fn start_with_config(
        app: &ApplicationDefinition,
        lifecycle: &mut dyn ConfiguredServiceLifecycle,
        config: &ResolvedConfig,
    ) -> Result<Self, FrameworkError> {
        let mut adapter = ConfiguredLifecycleAdapter { lifecycle, config };
        let mut runtime = Self::start_internal(app, &mut adapter)?;
        runtime.configured_snapshot = Some(config.clone());
        Ok(runtime)
    }

    /// Resolve the application's declared schema and start its services for a profile.
    pub fn start_for_profile(
        app: &ApplicationDefinition,
        lifecycle: &mut dyn ConfiguredServiceLifecycle,
        profile: ConfigProfile,
        shared: &ConfigInput,
        profile_values: &ConfigInput,
    ) -> Result<Self, FrameworkError> {
        let preflight = app.validate_environment(profile, shared, profile_values)?;
        Self::start_with_config(app, lifecycle, &preflight.config)
    }

    /// Preflight host capabilities and configuration before constructing services.
    pub fn start_for_profile_with_capabilities(
        app: &ApplicationDefinition,
        lifecycle: &mut dyn ConfiguredServiceLifecycle,
        profile: ConfigProfile,
        shared: &ConfigInput,
        profile_values: &ConfigInput,
        capabilities: &dyn ServiceCapabilityCatalog,
    ) -> Result<Self, FrameworkError> {
        let report = app.validate_environment_with_capabilities(
            profile, shared, profile_values, capabilities
        )?;
        Self::start_with_config(app, lifecycle, &report.config)
    }

    fn start_internal(
        app: &ApplicationDefinition,
        lifecycle: &mut dyn ServiceLifecycle,
    ) -> Result<Self, FrameworkError> {
        app.validate()?;
        let mut runtime = Self {
            application: app.name.clone(),
            services: ServiceRegistry::new(),
            started: Vec::new(),
            configured_snapshot: None,
            state: RuntimeState::Starting,
            terminal_errors: Vec::new(),
        };

        let startup_order = app.service_start_order()?;
        for definition in startup_order {
            let value = match lifecycle.start(definition) {
                Ok(value) => value,
                Err(error) => {
                    let rollback_errors = runtime.release_started(lifecycle);
                    runtime.state = RuntimeState::Failed;
                    runtime.terminal_errors = rollback_errors.clone();
                    if rollback_errors.is_empty() {
                        return Err(FrameworkError(format!(
                            "application '{}' failed to start service '{}': {}",
                            app.name, definition.name, error
                        )));
                    }
                    return Err(FrameworkError(format!(
                        "application '{}' failed to start service '{}': {}; rollback errors: {}",
                        app.name, definition.name, error, rollback_errors.join("; ")
                    )));
                }
            };

            if let Err(error) = runtime.services.register(
                definition.name.clone(),
                definition.type_name.clone(),
                value.clone(),
            ) {
                let stop_error = lifecycle.stop(definition, value).err().map(|e| e.to_string());
                let rollback_errors = runtime.release_started(lifecycle);
                runtime.state = RuntimeState::Failed;
                runtime.terminal_errors = rollback_errors.clone();
                let mut details = Vec::new();
                if let Some(error) = stop_error { details.push(error); }
                details.extend(rollback_errors);
                return Err(FrameworkError(if details.is_empty() {
                    format!("application '{}' could not register service '{}': {}", app.name, definition.name, error)
                } else {
                    format!("application '{}' could not register service '{}': {}; cleanup errors: {}",
                        app.name, definition.name, error, details.join("; "))
                }));
            }
            runtime.started.push(definition.clone());
        }

        runtime.state = RuntimeState::Running;
        Ok(runtime)
    }

    pub fn application(&self) -> &str { &self.application }
    pub fn services(&self) -> &ServiceRegistry { &self.services }
    pub fn state(&self) -> RuntimeState { self.state }

    /// Inspect every started service without mutating runtime state.
    /// Probes are ordered by actual startup order; all probes run even if one fails.
    pub fn health_report(&self, checks: &mut dyn RuntimeHealthCheck) -> HealthReport {
        let mut results = Vec::with_capacity(self.started.len());
        for service in &self.started {
            let result = match self.services.get(&service.name, &service.type_name) {
                Ok(value) => checks.check(service, value),
                Err(error) => Err(error),
            };
            results.push(match result {
                Ok(()) => HealthCheckResult {
                    name: service.name.clone(),
                    status: HealthStatus::Healthy,
                    detail: None,
                },
                Err(error) => HealthCheckResult {
                    name: service.name.clone(),
                    status: HealthStatus::Unhealthy,
                    detail: Some(error.to_string()),
                },
            });
        }
        let status = if results.iter().all(|result| result.status == HealthStatus::Healthy) {
            HealthStatus::Healthy
        } else {
            HealthStatus::Unhealthy
        };
        HealthReport { application: self.application.clone(), status, checks: results }
    }

    /// Shut down a runtime started with configuration-aware lifecycle callbacks.
    pub fn shutdown_configured(&mut self, lifecycle: &mut dyn ConfiguredServiceLifecycle) -> Result<(), FrameworkError> {
        let config = self.configured_snapshot.clone()
            .ok_or_else(|| FrameworkError("application runtime was not started with configuration".into()))?;
        let mut adapter = ConfiguredLifecycleAdapter { lifecycle, config: &config };
        self.shutdown(&mut adapter)
    }

    /// Stop all started services in reverse order. Repeated calls are safe:
    /// stopped runtimes return success, while failed shutdowns return the
    /// original collected errors without attempting to stop resources twice.
    pub fn shutdown(&mut self, lifecycle: &mut dyn ServiceLifecycle) -> Result<(), FrameworkError> {
        match self.state {
            RuntimeState::Stopped => return Ok(()),
            RuntimeState::Failed => {
                return Err(FrameworkError(format!(
                    "application '{}' runtime failed: {}",
                    self.application, self.terminal_errors.join("; ")
                )));
            }
            RuntimeState::Running => {}
            state => return Err(FrameworkError(format!(
                "application '{}' cannot shut down from state {:?}",
                self.application, state
            ))),
        }

        self.state = RuntimeState::Stopping;
        let errors = self.release_started(lifecycle);
        self.terminal_errors = errors.clone();
        if errors.is_empty() {
            self.state = RuntimeState::Stopped;
            Ok(())
        } else {
            self.state = RuntimeState::Failed;
            Err(FrameworkError(format!(
                "application '{}' shutdown had errors: {}",
                self.application, errors.join("; ")
            )))
        }
    }

    fn release_started(&mut self, lifecycle: &mut dyn ServiceLifecycle) -> Vec<String> {
        let mut errors = Vec::new();
        while let Some(definition) = self.started.pop() {
            if let Some(value) = self.services.unregister(&definition.name) {
                if let Err(error) = lifecycle.stop(&definition, value) {
                    errors.push(format!("service '{}': {}", definition.name, error));
                }
            }
        }
        errors
    }
}

/// Successful, side-effect-free preflight result for an application environment.
/// The resolved configuration uses redacted Debug output; secrets remain available
/// only through the explicit ResolvedConfig::get_secret accessor.
#[derive(Debug, Clone, PartialEq)]
pub struct EnvironmentValidationReport {
    pub application: String,
    pub profile: ConfigProfile,
    pub service_start_order: Vec<String>,
    pub config: ResolvedConfig,
}

impl EnvironmentValidationReport {
    pub fn service_count(&self) -> usize { self.service_start_order.len() }
    pub fn config_value_count(&self) -> usize { self.config.len() }
}

/// Result of an application-level readiness inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthStatus {
    Healthy,
    Unhealthy,
}

/// One named health check and its optional failure detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthCheckResult {
    pub name: String,
    pub status: HealthStatus,
    pub detail: Option<String>,
}

/// Aggregate health report. A report is healthy only when every registered
/// check succeeds; an empty check set is healthy by definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthReport {
    pub application: String,
    pub status: HealthStatus,
    pub checks: Vec<HealthCheckResult>,
}

impl HealthReport {
    pub fn is_healthy(&self) -> bool {
        self.status == HealthStatus::Healthy
    }
}

/// Host-provided probes for services that need live readiness checks.
/// The framework invokes checks in service startup order and records failures
/// without stopping subsequent probes.
pub trait RuntimeHealthCheck {
    fn check(&mut self, service: &ServiceDefinition, value: &Value) -> Result<(), FrameworkError>;
}

/// Request-scoped metadata created by the Qorvexa application runtime.
/// The identifier is unique within this process; hosts may supply their own
/// globally unique identifiers when a distributed tracing adapter is added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestContext {
    pub application: String,
    pub request_id: String,
}

static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

impl RequestContext {
    pub fn new(application: impl Into<String>) -> Self {
        let sequence = NEXT_REQUEST_ID.fetch_add(1, Ordering::Relaxed);
        Self {
            application: application.into(),
            request_id: format!("qx-{sequence:016x}"),
        }
    }
}

/// A transport-neutral response returned by a Qorvexa handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpResponse {
    pub fn new(status: u16, body: impl Into<String>) -> Result<Self, FrameworkError> {
        if !(100..=599).contains(&status) {
            return Err(FrameworkError(format!("HTTP response status {status} is outside 100..599")));
        }
        Ok(Self { status, headers: Vec::new(), body: body.into() })
    }

    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Result<Self, FrameworkError> {
        let name = name.into();
        let value = value.into();
        validate_header(&name, &value)?;
        self.headers.push((name, value));
        Ok(self)
    }

    pub fn validate(&self) -> Result<(), FrameworkError> {
        if !(100..=599).contains(&self.status) {
            return Err(FrameworkError(format!("HTTP response status {} is outside 100..599", self.status)));
        }
        for (name, value) in &self.headers {
            validate_header(name, value)?;
        }
        Ok(())
    }
}

/// Execute the selected route using the Qorvexa interpreter.
///
/// Handler contract:
/// - exactly one argument: a QxRequest structure with method, path, headers, body
/// - return either a string (HTTP 200 text/plain) or QxResponse { status, body, headers? }
/// - headers, when present, are a list of QxHeader { name, value } structures
///
/// This is an in-process bridge; it does not open a socket or parse wire-level HTTP.
pub fn execute_application_request(
    app: &ApplicationDefinition,
    handler_source: &str,
    request: &HttpRequest,
) -> Result<HttpResponse, FrameworkError> {
    execute_application_request_with_services(app, handler_source, request, &ServiceRegistry::new())
}

/// Execute an application request with its explicitly registered application services.
/// Declared services are validated before route code is invoked and are exposed to
/// handlers at request.context.services.<service_name>.
pub fn execute_application_request_with_services(
    app: &ApplicationDefinition,
    handler_source: &str,
    request: &HttpRequest,
    services: &ServiceRegistry,
) -> Result<HttpResponse, FrameworkError> {
    app.validate_services(services)?;
    request.validate()?;
    let route_match = app.resolve_route_with_params(request.method, &request.path)
        .map_err(|error| FrameworkError(error.to_string()))?;
    let route = route_match.route;
    let params_value = Value::Struct {
        name: "QxRouteParams".into(),
        fields: Arc::new(route_match.params.into_iter()
            .map(|(name, value)| (name, Value::String(value)))
            .collect()),
    };

    let mut interpreter = Interpreter::new();
    interpreter.load_function_module(handler_source)
        .map_err(|error| FrameworkError(format!("handler module: {}", error.message)))?;

    let header_values = request.headers.iter().map(|(name, value)| Value::Struct {
        name: "QxHeader".into(),
        fields: Arc::new(vec![
            ("name".into(), Value::String(name.clone())),
            ("value".into(), Value::String(value.clone())),
        ]),
    }).collect::<Vec<_>>();
    let request_context = RequestContext::new(app.name.clone());
    let service_values = app.services.iter().map(|service| {
        let value = services.get(&service.name, &service.type_name)?.clone();
        Ok((service.name.clone(), value))
    }).collect::<Result<Vec<_>, FrameworkError>>()?;
    let services_value = Value::Struct {
        name: "QxServices".into(),
        fields: Arc::new(service_values),
    };
    let context_value = Value::Struct {
        name: "QxContext".into(),
        fields: Arc::new(vec![
            ("application".into(), Value::String(request_context.application)),
            ("request_id".into(), Value::String(request_context.request_id)),
            ("services".into(), services_value),
        ]),
    };
    let request_value = Value::Struct {
        name: "QxRequest".into(),
        fields: Arc::new(vec![
            ("method".into(), Value::String(request.method.as_str().into())),
            ("path".into(), Value::String(request.path.clone())),
            ("headers".into(), Value::List(Arc::new(header_values))),
            ("body".into(), Value::String(request.body.clone())),
            ("params".into(), params_value),
            ("context".into(), context_value),
        ]),
    };

    for middleware in &app.middleware {
        let result = interpreter.call_function(middleware, vec![request_value.clone()])
            .map_err(|error| FrameworkError(format!("middleware '{middleware}': {}", error.message)))?;
        if !matches!(&result, Value::Null) {
            return response_from_handler_value(result)
                .map_err(|error| FrameworkError(format!("middleware '{middleware}' returned an invalid response: {error}")));
        }
    }

    let result = interpreter.call_function(&route.handler, vec![request_value])
        .map_err(|error| FrameworkError(format!("handler '{}': {}", route.handler, error.message)))?;
    response_from_handler_value(result)

}


fn response_from_handler_value(result: Value) -> Result<HttpResponse, FrameworkError> {
    match result {
        Value::String(body) => HttpResponse::new(200, body)?
            .with_header("Content-Type", "text/plain; charset=utf-8"),
        Value::Struct { name, fields } if name == "QxResponse" => {
            let status = fields.iter().find(|(key, _)| key == "status").map(|(_, value)| value);
            let body = fields.iter().find(|(key, _)| key == "body").map(|(_, value)| value);
            let status = match status {
                Some(Value::Integer(value)) if (100..=599).contains(value) => *value as u16,
                Some(Value::Integer(value)) => return Err(FrameworkError(format!("QxResponse status {value} is outside 100..599"))),
                _ => return Err(FrameworkError("QxResponse requires an integer 'status' field".into())),
            };
            let body = match body {
                Some(Value::String(value)) => value.clone(),
                _ => return Err(FrameworkError("QxResponse requires a string 'body' field".into())),
            };
            let mut response = HttpResponse::new(status, body)?;
            if let Some((_, Value::List(headers))) = fields.iter().find(|(key, _)| key == "headers") {
                for header in headers.iter() {
                    let Value::Struct { name: header_type, fields } = header else {
                        return Err(FrameworkError("QxResponse headers must contain QxHeader values".into()));
                    };
                    if header_type != "QxHeader" {
                        return Err(FrameworkError("QxResponse headers must contain QxHeader values".into()));
                    }
                    let header_name = fields.iter().find(|(key, _)| key == "name").map(|(_, value)| value);
                    let header_value = fields.iter().find(|(key, _)| key == "value").map(|(_, value)| value);
                    let (Some(Value::String(header_name)), Some(Value::String(header_value))) = (header_name, header_value) else {
                        return Err(FrameworkError("QxHeader requires string 'name' and 'value' fields".into()));
                    };
                    response = response.with_header(header_name.clone(), header_value.clone())?;
                }
            } else if fields.iter().any(|(key, _)| key == "headers") {
                return Err(FrameworkError("QxResponse 'headers' must be a list".into()));
            }
            response.validate()?;
            Ok(response)
        }
        _ => Err(FrameworkError("route handler must return a string or QxResponse structure".into())),
    }
}

fn validate_http_path(path: &str) -> Result<(), FrameworkError> {
    if !path.starts_with('/') || path.starts_with("//") || path.contains('?') || path.contains('#')
        || path.bytes().any(|byte| byte <= 0x20 || byte == 0x7f || byte == b'\\') {
        return Err(FrameworkError(format!("HTTP path '{path}' must be an absolute clean path without query or fragment")));
    }
    Ok(())
}

fn validate_header(name: &str, value: &str) -> Result<(), FrameworkError> {
    let valid_name = !name.is_empty() && name.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
    });
    if !valid_name {
        return Err(FrameworkError(format!("invalid HTTP header name '{name}'")));
    }
    if value.chars().any(|ch| ch == '\r' || ch == '\n' || (ch.is_control() && ch != '\t')) {
        return Err(FrameworkError(format!("HTTP header '{name}' contains a forbidden control character")));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteError {
    NotFound,
    MethodNotAllowed,
}

impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("no route matches this path"),
            Self::MethodNotAllowed => f.write_str("path exists but does not accept this HTTP method"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDefinition {
    pub method: HttpMethod,
    pub path: String,
    pub handler: String,
}

/// A matched application route and its captured path-segment parameters.
/// Parameter values remain percent-encoded exactly as received from the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteMatch<'a> {
    pub route: &'a RouteDefinition,
    pub params: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceDefinition {
    pub name: String,
    pub type_name: String,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ApplicationDefinition {
    pub name: String,
    pub modules: Vec<String>,
    pub services: Vec<ServiceDefinition>,
    pub middleware: Vec<String>,
    pub routes: Vec<RouteDefinition>,
    pub config_schema: ConfigSchema,
    pub profile_defaults: HashMap<ConfigProfile, ConfigInput>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameworkError(pub String);

impl fmt::Display for FrameworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
}
impl std::error::Error for FrameworkError {}

impl ApplicationDefinition {
    /// Resolve declared application settings using shared values and profile overrides.
    pub fn resolve_config(&self, profile: ConfigProfile, shared: &ConfigInput, profile_values: &ConfigInput) -> Result<ResolvedConfig, FrameworkError> {
        self.config_schema.resolve_with_profile_defaults(
            profile, shared, profile_values,
            self.profile_defaults.get(&profile).unwrap_or(&ConfigInput::new())
        ).map_err(config_framework_error)
    }

    /// Validate the application and fully resolve its deployment configuration
    /// before any host lifecycle callback is allowed to construct resources.
    pub fn validate_environment(
        &self,
        profile: ConfigProfile,
        shared: &ConfigInput,
        profile_values: &ConfigInput,
    ) -> Result<EnvironmentValidationReport, FrameworkError> {
        self.validate()?;
        let service_start_order = self.service_start_order()?.into_iter()
            .map(|service| service.name.clone()).collect();
        let config = self.resolve_config(profile, shared, profile_values)?;
        Ok(EnvironmentValidationReport {
            application: self.name.clone(),
            profile,
            service_start_order,
            config,
        })
    }

    /// Validate the application, configuration, and host service capabilities
    /// without constructing any resources.
    pub fn validate_environment_with_capabilities(
        &self,
        profile: ConfigProfile,
        shared: &ConfigInput,
        profile_values: &ConfigInput,
        capabilities: &dyn ServiceCapabilityCatalog,
    ) -> Result<EnvironmentValidationReport, FrameworkError> {
        let report = self.validate_environment(profile, shared, profile_values)?;
        let unavailable = self.services.iter()
            .filter(|service| !capabilities.supports(&service.type_name))
            .map(|service| format!("{} ({})", service.name, service.type_name))
            .collect::<Vec<_>>();
        if !unavailable.is_empty() {
            return Err(FrameworkError(format!(
                "host does not provide required service capabilities: {}",
                unavailable.join(", ")
            )));
        }
        Ok(report)
    }

    /// Resolve an exact or parameterized route without performing network I/O.
    /// Exact static paths win over parameterized paths; more-specific parameterized
    /// paths win over less-specific ones.
    pub fn resolve_route(&self, method: HttpMethod, path: &str) -> Result<&RouteDefinition, RouteError> {
        self.resolve_route_with_params(method, path).map(|matched| matched.route)
    }

    /// Resolve a route and return captured named path-segment parameters.
    pub fn resolve_route_with_params(&self, method: HttpMethod, path: &str) -> Result<RouteMatch<'_>, RouteError> {
        if let Some(route) = self.routes.iter().find(|route| route.path == path && route.method == method) {
            return Ok(RouteMatch { route, params: Vec::new() });
        }

        let mut best: Option<RouteMatch<'_>> = None;
        let mut best_specificity = 0usize;
        let mut path_exists = false;
        for route in &self.routes {
            let Some(params) = capture_route_params(&route.path, path) else { continue; };
            path_exists = true;
            if route.method != method { continue; }
            let specificity = route.path.split('/').filter(|segment| !segment.is_empty() && !segment.starts_with(':')).count();
            if best.is_none() || specificity > best_specificity {
                best_specificity = specificity;
                best = Some(RouteMatch { route, params });
            }
        }

        if let Some(matched) = best { return Ok(matched); }
        if path_exists { Err(RouteError::MethodNotAllowed) } else { Err(RouteError::NotFound) }
    }

    /// Return services in stable dependency-first startup order.
    /// Independent services retain their declaration order.
    pub fn service_start_order(&self) -> Result<Vec<&ServiceDefinition>, FrameworkError> {
        let mut ordered = Vec::with_capacity(self.services.len());
        let mut completed = HashSet::new();
        while ordered.len() < self.services.len() {
            let next = self.services.iter().find(|service| {
                !completed.contains(service.name.as_str())
                    && service.dependencies.iter().all(|dependency| completed.contains(dependency.as_str()))
            });
            match next {
                Some(service) => {
                    completed.insert(service.name.as_str());
                    ordered.push(service);
                }
                None => {
                    let blocked = self.services.iter()
                        .filter(|service| !completed.contains(service.name.as_str()))
                        .map(|service| service.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    return Err(FrameworkError(format!("service dependency cycle detected among: {blocked}")));
                }
            }
        }
        Ok(ordered)
    }

    /// Ensure every declared dependency is registered with its declared type.
    pub fn validate_services(&self, registry: &ServiceRegistry) -> Result<(), FrameworkError> {
        self.validate()?;
        for service in &self.services {
            registry.get(&service.name, &service.type_name)?;
        }
        Ok(())
    }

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
        let mut services = HashSet::new();
        for service in &self.services {
            if !valid_identifier(&service.name) { return Err(FrameworkError(format!("service name '{}' must be an identifier", service.name))); }
            if !valid_identifier(&service.type_name) { return Err(FrameworkError(format!("service type '{}' must be an identifier", service.type_name))); }
            if !services.insert(service.name.as_str()) { return Err(FrameworkError(format!("service '{}' is declared more than once", service.name))); }
        }
        for service in &self.services {
            let mut dependencies = HashSet::new();
            for dependency in &service.dependencies {
                if !valid_identifier(dependency) {
                    return Err(FrameworkError(format!("dependency '{}' of service '{}' must be an identifier", dependency, service.name)));
                }
                if dependency == &service.name {
                    return Err(FrameworkError(format!("service '{}' cannot depend on itself", service.name)));
                }
                if !dependencies.insert(dependency.as_str()) {
                    return Err(FrameworkError(format!("service '{}' declares dependency '{}' more than once", service.name, dependency)));
                }
                if !services.contains(dependency.as_str()) {
                    return Err(FrameworkError(format!("service '{}' depends on undeclared service '{}'", service.name, dependency)));
                }
            }
        }
        self.service_start_order()?;
        let mut middleware = HashSet::new();
        for name in &self.middleware {
            if !valid_identifier(name) {
                return Err(FrameworkError(format!("middleware name '{name}' must be a function identifier")));
            }
            if !middleware.insert(name) {
                return Err(FrameworkError(format!("middleware '{name}' is included more than once")));
            }
        }
        let mut routes = HashSet::new();
        for route in &self.routes {
            validate_http_path(&route.path)
                .map_err(|_| FrameworkError(format!("route path '{}' must be an absolute clean path", route.path)))?;
            validate_route_parameters(&route.path)?;
            if !valid_identifier(&route.handler) { return Err(FrameworkError(format!("route handler '{}' must be a function identifier", route.handler))); }
            if !routes.insert((route.method, route.path.as_str())) {
                return Err(FrameworkError(format!("duplicate route {} {}", route.method.as_str(), route.path)));
            }
        }
        for (index, left) in self.routes.iter().enumerate() {
            for right in self.routes.iter().skip(index + 1) {
                if left.method == right.method
                    && route_has_parameters(&left.path)
                    && route_has_parameters(&right.path)
                    && route_patterns_overlap(&left.path, &right.path)
                {
                    return Err(FrameworkError(format!(
                        "ambiguous parameterized routes {} {} and {} {}",
                        left.method.as_str(), left.path, right.method.as_str(), right.path
                    )));
                }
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

fn route_has_parameters(path: &str) -> bool {
    path.split('/').any(|segment| segment.starts_with(':'))
}

fn validate_route_parameters(path: &str) -> Result<(), FrameworkError> {
    let mut names = HashSet::new();
    for segment in path.split('/').skip(1) {
        if let Some(name) = segment.strip_prefix(':') {
            if !valid_identifier(name) {
                return Err(FrameworkError(format!(
                    "route path parameter '{segment}' must use a valid identifier after ':'"
                )));
            }
            if !names.insert(name) {
                return Err(FrameworkError(format!(
                    "route path parameter '{name}' is declared more than once in '{path}'"
                )));
            }
        }
    }
    Ok(())
}

fn route_patterns_overlap(left: &str, right: &str) -> bool {
    let left_segments = left.split('/').collect::<Vec<_>>();
    let right_segments = right.split('/').collect::<Vec<_>>();
    left_segments.len() == right_segments.len()
        && left_segments.iter().zip(right_segments.iter()).all(|(a, b)| {
            a == b || a.starts_with(':') || b.starts_with(':')
        })
}

fn capture_route_params(pattern: &str, path: &str) -> Option<Vec<(String, String)>> {
    if pattern == path { return Some(Vec::new()); }
    let pattern_segments = pattern.strip_prefix('/')?.split('/').collect::<Vec<_>>();
    let path_segments = path.strip_prefix('/')?.split('/').collect::<Vec<_>>();
    if pattern_segments.len() != path_segments.len() { return None; }

    let mut params = Vec::new();
    for (pattern_segment, path_segment) in pattern_segments.iter().zip(path_segments.iter()) {
        if let Some(name) = pattern_segment.strip_prefix(':') {
            if path_segment.is_empty() { return None; }
            params.push((name.to_string(), (*path_segment).to_string()));
        } else if pattern_segment != path_segment {
            return None;
        }
    }
    Some(params)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ApplicationDefinition {
        ApplicationDefinition {
            name: "JagXService".into(),
            modules: vec!["qx.server".into(), "qx.api".into(), "qx.identity".into()],
            services: Vec::new(),
            middleware: Vec::new(),
            routes: vec![RouteDefinition { method: HttpMethod::Get, path: "/users".into(), handler: "list_users".into() }],
            config_schema: ConfigSchema::new(), profile_defaults: HashMap::new(),
        }
    }

    #[test]
    fn application_services_are_injected_into_request_context() {
        let mut app = sample();
        app.services.push(ServiceDefinition { name: "database".into(), type_name: "DatabasePool".into(), dependencies: Vec::new() });
        let mut services = ServiceRegistry::new();
        services.register("database", "DatabasePool", Value::String("db-ready".into())).unwrap();
        let handlers = r#"
fn list_users(request) {
    return request.context.services.database
}
"#;
        let response = execute_application_request_with_services(
            &app, handlers, &HttpRequest::new(HttpMethod::Get, "/users"), &services
        ).unwrap();
        assert_eq!(response.body, "db-ready");
        assert!(execute_application_request(
            &app, handlers, &HttpRequest::new(HttpMethod::Get, "/users")
        ).unwrap_err().0.contains("not registered"));
    }

    #[test]
    fn service_registry_registers_and_type_checks_services() {
        let mut services = ServiceRegistry::new();
        services.register("database", "DatabasePool", Value::String("pool-handle".into())).unwrap();
        assert_eq!(services.len(), 1);
        assert_eq!(services.get("database", "DatabasePool").unwrap(), &Value::String("pool-handle".into()));
        assert!(services.get("database", "CacheClient").unwrap_err().0.contains("not expected type"));
        assert!(services.get("missing", "DatabasePool").unwrap_err().0.contains("not registered"));
    }

    #[test]
    fn service_registry_rejects_duplicate_and_invalid_names_without_replacing() {
        let mut services = ServiceRegistry::new();
        services.register("cache", "CacheClient", Value::Integer(1)).unwrap();
        assert!(services.register("cache", "CacheClient", Value::Integer(2)).unwrap_err().0.contains("already registered"));
        assert_eq!(services.get("cache", "CacheClient").unwrap(), &Value::Integer(1));
        assert!(services.register("bad-name", "CacheClient", Value::Null).is_err());
        assert!(services.register("database", "Bad-Type", Value::Null).is_err());
        assert_eq!(services.len(), 1);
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

fn parse_application_profile(
    source: &str,
    line_no: usize,
    schema: &ConfigSchema,
    profiles: &mut HashMap<ConfigProfile, ConfigInput>,
) -> Result<(), FrameworkError> {
    let (profile_name, assignment) = source.split_once(char::is_whitespace)
        .ok_or_else(|| FrameworkError(format!("line {line_no}: profile requires '<environment> key = value'")))?;
    let profile = match profile_name {
        "development" => ConfigProfile::Development,
        "testing" => ConfigProfile::Testing,
        "production" => ConfigProfile::Production,
        _ => return Err(FrameworkError(format!("line {line_no}: unsupported deployment profile '{profile_name}'"))),
    };
    let (name, raw) = assignment.trim().split_once('=')
        .ok_or_else(|| FrameworkError(format!("line {line_no}: profile setting requires 'key = value'")))?;
    let name = name.trim();
    let raw = raw.trim();
    let field = schema.field(name)
        .ok_or_else(|| FrameworkError(format!("line {line_no}: profile setting '{name}' must follow its config declaration")))?;
    let value = match field.value_type {
        ConfigType::String => {
            if raw.len() < 2 || !raw.starts_with('"') || !raw.ends_with('"') {
                return Err(FrameworkError(format!("line {line_no}: profile string values must be quoted")));
            }
            ConfigValue::String(raw[1..raw.len()-1].to_string())
        }
        ConfigType::Integer => ConfigValue::Integer(raw.parse::<i64>()
            .map_err(|_| FrameworkError(format!("line {line_no}: invalid profile integer '{raw}'")))?),
        ConfigType::Decimal => {
            let number = raw.parse::<f64>().map_err(|_| FrameworkError(format!("line {line_no}: invalid profile decimal '{raw}'")))?;
            if !number.is_finite() { return Err(FrameworkError(format!("line {line_no}: profile decimal must be finite"))); }
            ConfigValue::Decimal(number)
        }
        ConfigType::Boolean => match raw {
            "true" => ConfigValue::Boolean(true),
            "false" => ConfigValue::Boolean(false),
            _ => return Err(FrameworkError(format!("line {line_no}: profile boolean must be true or false"))),
        },
        ConfigType::Secret => return Err(FrameworkError(format!("line {line_no}: secrets must be supplied by the host, never declared in profile source"))),
    };
    let values = profiles.entry(profile).or_insert_with(ConfigInput::new);
    if values.contains(name) {
        return Err(FrameworkError(format!("line {line_no}: profile '{profile_name}' defines '{name}' more than once")));
    }
    values.set(name, value).map_err(config_framework_error)
}

fn config_framework_error(error: ConfigError) -> FrameworkError { FrameworkError(error.to_string()) }

fn parse_application_config(source: &str, line_no: usize, schema: &mut ConfigSchema) -> Result<(), FrameworkError> {
    let (name, declaration) = source.split_once(':')
        .ok_or_else(|| FrameworkError(format!("line {line_no}: config requires 'key: type [= default]'")))?;
    let name = name.trim();
    let declaration = declaration.trim();
    let (type_name, default_source) = match declaration.split_once('=') {
        Some((kind, value)) => (kind.trim(), Some(value.trim())),
        None => (declaration, None),
    };
    let (value_type, required) = match type_name.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["string"] => (ConfigType::String, false),
        ["integer"] => (ConfigType::Integer, false),
        ["decimal"] => (ConfigType::Decimal, false),
        ["boolean"] => (ConfigType::Boolean, false),
        ["secret", "required"] => (ConfigType::Secret, true),
        ["secret"] => (ConfigType::Secret, false),
        ["string", "required"] => (ConfigType::String, true),
        ["integer", "required"] => (ConfigType::Integer, true),
        ["decimal", "required"] => (ConfigType::Decimal, true),
        ["boolean", "required"] => (ConfigType::Boolean, true),
        _ => return Err(FrameworkError(format!("line {line_no}: unsupported config type or modifier '{type_name}'"))),
    };
    if value_type == ConfigType::Secret && default_source.is_some() {
        return Err(FrameworkError(format!("line {line_no}: secret configuration cannot have a source-code default")));
    }
    let default = if let Some(raw) = default_source {
        let value = match value_type {
            ConfigType::String => {
                if raw.len() < 2 || !raw.starts_with('"') || !raw.ends_with('"') {
                    return Err(FrameworkError(format!("line {line_no}: string defaults must be quoted")));
                }
                ConfigValue::String(raw[1..raw.len()-1].to_string())
            }
            ConfigType::Integer => ConfigValue::Integer(raw.parse::<i64>()
                .map_err(|_| FrameworkError(format!("line {line_no}: invalid integer default '{raw}'")))?),
            ConfigType::Decimal => {
                let value = raw.parse::<f64>().map_err(|_| FrameworkError(format!("line {line_no}: invalid decimal default '{raw}'")))?;
                if !value.is_finite() { return Err(FrameworkError(format!("line {line_no}: decimal default must be finite"))); }
                ConfigValue::Decimal(value)
            }
            ConfigType::Boolean => match raw {
                "true" => ConfigValue::Boolean(true),
                "false" => ConfigValue::Boolean(false),
                _ => return Err(FrameworkError(format!("line {line_no}: boolean default must be true or false"))),
            },
            ConfigType::Secret => return Err(FrameworkError(format!("line {line_no}: secret configuration cannot have a source-code default"))),
        };
        Some(value)
    } else { None };
    schema.define(name, value_type, required, default).map_err(config_framework_error)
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
    let mut app = ApplicationDefinition { name, modules: Vec::new(), services: Vec::new(), middleware: Vec::new(), routes: Vec::new(), config_schema: ConfigSchema::new(), profile_defaults: HashMap::new() };
    let mut closed = false;
    while let Some((line_no, line)) = lines.next() {
        if line == "}" { closed = true; break; }
        if let Some(module) = line.strip_prefix("use ") {
            let module = module.trim();
            if module.is_empty() { return Err(FrameworkError(format!("line {line_no}: expected framework module name"))); }
            app.modules.push(module.to_string());
            continue;
        }
        if let Some(profile) = line.strip_prefix("profile ") {
            parse_application_profile(profile, line_no, &app.config_schema, &mut app.profile_defaults)?;
            continue;
        }
        if let Some(config) = line.strip_prefix("config ") {
            parse_application_config(config, line_no, &mut app.config_schema)?;
            continue;
        }
        if let Some(service) = line.strip_prefix("service ") {
            let (name, declaration) = service.split_once(':')
                .ok_or_else(|| FrameworkError(format!("line {line_no}: service requires 'name: Type'")))?;
            let mut parts = declaration.splitn(2, " depends ");
            let type_name = parts.next().unwrap_or("").trim();
            let dependencies = parts.next().map(|list| {
                list.split(',').map(|name| name.trim().to_string()).collect::<Vec<_>>()
            }).unwrap_or_default();
            let definition = ServiceDefinition {
                name: name.trim().to_string(),
                type_name: type_name.to_string(),
                dependencies,
            };
            if !valid_identifier(&definition.name) || !valid_identifier(&definition.type_name)
                || definition.dependencies.iter().any(|dependency| !valid_identifier(dependency)) {
                return Err(FrameworkError(format!("line {line_no}: service name, type, and dependencies must be identifiers")));
            }
            app.services.push(definition);
            continue;
        }
        if let Some(middleware) = line.strip_prefix("middleware ") {
            let middleware = middleware.trim();
            if !valid_identifier(middleware) {
                return Err(FrameworkError(format!("line {line_no}: middleware must name a function identifier")));
            }
            app.middleware.push(middleware.to_string());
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
    let mut output = format!("Application {}\n", app.name);
    output.push_str("Framework modules:\n");
    for module in &app.modules { output.push_str(&format!("  - {module}\n")); }
    output.push_str("Configuration (values supplied by host):\n");
    for field in app.config_schema.fields() {
        let requirement = if field.required { " required" } else { " optional" };
        let default = field.default.as_ref().map(|value| format!(" default={value:?}")).unwrap_or_default();
        output.push_str(&format!("  - {}: {:?}{}{}\n", field.name, field.value_type, requirement, default));
    }
    output.push_str("Deployment profile defaults (host values override these):\n");
    for profile in [ConfigProfile::Development, ConfigProfile::Testing, ConfigProfile::Production] {
        if let Some(values) = app.profile_defaults.get(&profile) {
            output.push_str(&format!("  {}: {} setting(s)\n", profile.as_str(), values.len()));
        }
    }
    output.push_str("Services (explicit registrations required):\n");
    for service in &app.services {
        let dependencies = if service.dependencies.is_empty() {
            String::new()
        } else {
            format!(" depends {}", service.dependencies.join(", "))
        };
        output.push_str(&format!("  - {}: {}{}\n", service.name, service.type_name, dependencies));
    }
    output.push_str("Middleware (execution order):\n");
    for middleware in &app.middleware { output.push_str(&format!("  - {middleware}\n")); }
    output.push_str("Routes:\n");
    for route in &app.routes { output.push_str(&format!("  - {} {} => {}\n", route.method.as_str(), route.path, route.handler)); }
    output
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;

    #[derive(Default)]
    struct RecordingLifecycle {
        events: Vec<String>,
        fail_start: Option<String>,
        fail_stop: Option<String>,
    }

    impl ServiceLifecycle for RecordingLifecycle {
        fn start(&mut self, service: &ServiceDefinition) -> Result<Value, FrameworkError> {
            self.events.push(format!("start:{}", service.name));
            if self.fail_start.as_deref() == Some(service.name.as_str()) {
                return Err(FrameworkError("simulated startup failure".into()));
            }
            Ok(Value::String(format!("{}-ready", service.name)))
        }

        fn stop(&mut self, service: &ServiceDefinition, _value: Value) -> Result<(), FrameworkError> {
            self.events.push(format!("stop:{}", service.name));
            if self.fail_stop.as_deref() == Some(service.name.as_str()) {
                return Err(FrameworkError("simulated shutdown failure".into()));
            }
            Ok(())
        }
    }

    fn app_with_services() -> ApplicationDefinition {
        let mut app = ApplicationDefinition {
            name: "LifecycleApp".into(),
            modules: vec!["qx.server".into()],
            services: Vec::new(),
            middleware: Vec::new(),
            routes: vec![RouteDefinition {
                method: HttpMethod::Get,
                path: "/health".into(),
                handler: "health".into(),
            }],
            config_schema: ConfigSchema::new(),
            profile_defaults: HashMap::new(),
        };
        app.services.push(ServiceDefinition { name: "cache".into(), type_name: "CacheClient".into(), dependencies: vec!["database".into()] });
        app.services.push(ServiceDefinition { name: "database".into(), type_name: "DatabasePool".into(), dependencies: Vec::new() });
        app
    }

    #[derive(Default)]
    struct ConfigRecordingLifecycle { events: Vec<String>, observed_port: Option<i64>, observed_secret: Option<String> }

    impl ConfiguredServiceLifecycle for ConfigRecordingLifecycle {
        fn start_with_config(&mut self, service: &ServiceDefinition, config: &ResolvedConfig) -> Result<Value, FrameworkError> {
            self.events.push(format!("start:{}", service.name));
            self.observed_port = Some(config.get_integer("server.port").map_err(|error| FrameworkError(error.to_string()))?);
            self.observed_secret = Some(config.get_secret("database.url").map_err(|error| FrameworkError(error.to_string()))?.to_string());
            Ok(Value::String(format!("{}-configured", service.name)))
        }
        fn stop(&mut self, service: &ServiceDefinition, _value: Value) -> Result<(), FrameworkError> {
            self.events.push(format!("stop:{}", service.name));
            Ok(())
        }
    }

    struct TestCapabilities { supported: HashSet<String> }

    impl ServiceCapabilityCatalog for TestCapabilities {
        fn supports(&self, service_type: &str) -> bool {
            self.supported.contains(service_type)
        }
    }

    #[test]
    fn capability_preflight_rejects_missing_host_service_types() {
        let app = app_with_services();
        let capabilities = TestCapabilities {
            supported: ["DatabasePool".to_string()].into_iter().collect(),
        };
        let error = app.validate_environment_with_capabilities(
            ConfigProfile::Development, &ConfigInput::new(), &ConfigInput::new(), &capabilities
        ).unwrap_err();
        assert!(error.0.contains("cache (CacheClient)"));
    }

    #[test]
    fn capability_preflight_allows_supported_service_types() {
        let app = app_with_services();
        let capabilities = TestCapabilities {
            supported: ["DatabasePool".to_string(), "CacheClient".to_string()].into_iter().collect(),
        };
        let report = app.validate_environment_with_capabilities(
            ConfigProfile::Testing, &ConfigInput::new(), &ConfigInput::new(), &capabilities
        ).unwrap();
        assert_eq!(report.service_start_order, vec!["database", "cache"]);
    }

    #[test]
    fn environment_preflight_reports_profile_order_and_resolved_config() {
        let mut app = app_with_services();
        app.config_schema.define("database.url", ConfigType::Secret, true, None).unwrap();
        let mut shared = ConfigInput::new();
        shared.set("database.url", ConfigValue::Secret("postgres://do-not-print".into())).unwrap();
        let report = app.validate_environment(
            ConfigProfile::Production, &shared, &ConfigInput::new()
        ).unwrap();
        assert_eq!(report.application, "LifecycleApp");
        assert_eq!(report.profile, ConfigProfile::Production);
        assert_eq!(report.service_start_order, vec!["database", "cache"]);
        assert_eq!(report.service_count(), 2);
        assert_eq!(report.config_value_count(), 1);
        assert_eq!(report.config.get_secret("database.url").unwrap(), "postgres://do-not-print");
        assert!(!format!("{report:?}").contains("postgres://do-not-print"));
    }

    #[test]
    fn failed_environment_preflight_never_starts_services() {
        let mut app = app_with_services();
        app.config_schema.define("database.url", ConfigType::Secret, true, None).unwrap();
        let mut lifecycle = ConfigRecordingLifecycle::default();
        let result = ApplicationRuntime::start_for_profile(
            &app, &mut lifecycle, ConfigProfile::Production,
            &ConfigInput::new(), &ConfigInput::new()
        );
        assert!(result.unwrap_err().0.contains("required"));
        assert!(lifecycle.events.is_empty());
    }

    #[test]
    fn configured_startup_injects_typed_settings_into_every_service() {
        use crate::config::{ConfigInput, ConfigProfile, ConfigSchema, ConfigType, ConfigValue};
        let mut app = app_with_services();
        app.config_schema.define("server.port", ConfigType::Integer, false, Some(ConfigValue::Integer(8080))).unwrap();
        app.config_schema.define("database.url", ConfigType::Secret, true, None).unwrap();
        let mut shared = ConfigInput::new();
        shared.set("database.url", ConfigValue::Secret("postgres://private".into())).unwrap();
        let mut lifecycle = ConfigRecordingLifecycle::default();
        let mut runtime = ApplicationRuntime::start_for_profile(
            &app, &mut lifecycle, ConfigProfile::Production, &shared, &ConfigInput::new()
        ).unwrap();
        assert_eq!(lifecycle.observed_port, Some(8080));
        assert_eq!(lifecycle.observed_secret.as_deref(), Some("postgres://private"));
        assert_eq!(lifecycle.events, vec!["start:database", "start:cache"]);
        assert_eq!(runtime.services().get("cache", "CacheClient").unwrap(), &Value::String("cache-configured".into()));
        runtime.shutdown_configured(&mut lifecycle).unwrap();
        assert_eq!(lifecycle.events, vec!["start:database", "start:cache", "stop:cache", "stop:database"]);
    }
    #[test]
    fn application_services_start_in_dependency_order_and_stop_in_reverse() {
        let app = app_with_services();
        let mut lifecycle = RecordingLifecycle::default();
        let mut runtime = ApplicationRuntime::start(&app, &mut lifecycle).unwrap();
        assert_eq!(runtime.application(), "LifecycleApp");
        assert_eq!(runtime.state(), RuntimeState::Running);
        assert_eq!(runtime.services().get("database", "DatabasePool").unwrap(),
            &Value::String("database-ready".into()));
        assert_eq!(runtime.services().get("cache", "CacheClient").unwrap(),
            &Value::String("cache-ready".into()));
        assert_eq!(lifecycle.events, vec!["start:database", "start:cache"]);

        runtime.shutdown(&mut lifecycle).unwrap();
        assert_eq!(runtime.state(), RuntimeState::Stopped);
        runtime.shutdown(&mut lifecycle).unwrap();
        assert_eq!(lifecycle.events, vec![
            "start:database", "start:cache", "stop:cache", "stop:database"
        ]);
    }

    #[test]
    fn startup_failure_rolls_back_previously_started_services_in_reverse() {
        let app = app_with_services();
        let mut lifecycle = RecordingLifecycle {
            fail_start: Some("cache".into()),
            ..RecordingLifecycle::default()
        };
        let error = ApplicationRuntime::start(&app, &mut lifecycle).unwrap_err();
        assert!(error.0.contains("failed to start service 'cache'"));
        assert_eq!(lifecycle.events, vec![
            "start:database", "start:cache", "stop:database"
        ]);
    }

    #[test]
    fn shutdown_attempts_remaining_services_after_a_stop_failure() {
        let app = app_with_services();
        let mut lifecycle = RecordingLifecycle {
            fail_stop: Some("cache".into()),
            ..RecordingLifecycle::default()
        };
        let mut runtime = ApplicationRuntime::start(&app, &mut lifecycle).unwrap();
        let error = runtime.shutdown(&mut lifecycle).unwrap_err();
        assert!(error.0.contains("service 'cache'"));
        assert_eq!(runtime.state(), RuntimeState::Failed);
        let repeated = runtime.shutdown(&mut lifecycle).unwrap_err();
        assert!(repeated.0.contains("runtime failed"));
        assert_eq!(lifecycle.events, vec![
            "start:database", "start:cache", "stop:cache", "stop:database"
        ]);
    }
}

#[cfg(test)]
mod parser_tests {
    use super::*;

    fn sample() -> ApplicationDefinition {
        ApplicationDefinition {
            name: "ParserTestApp".into(),
            modules: vec!["qx.server".into()],
            services: Vec::new(),
            middleware: Vec::new(),
            routes: vec![RouteDefinition {
                method: HttpMethod::Get,
                path: "/health".into(),
                handler: "health".into(),
            }],
            config_schema: ConfigSchema::new(),
            profile_defaults: HashMap::new(),
        }
    }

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
    fn parses_typed_application_config_and_resolves_profile_overrides() {
        let source = r#"application JagXService {
    use qx.server
    config server.port: integer = 8080
    config server.debug: boolean = false
    config app.name: string = "JagX"
    config database.url: secret required
    route GET "/health" => health
}"#;
        let app = parse_application_source(source).unwrap();
        assert_eq!(app.config_schema.fields().len(), 4);
        let mut shared = ConfigInput::new();
        shared.set("database.url", ConfigValue::Secret("postgres://host/db".into())).unwrap();
        let mut production = ConfigInput::new();
        production.set("server.port", ConfigValue::Integer(9443)).unwrap();
        let resolved = app.resolve_config(ConfigProfile::Production, &shared, &production).unwrap();
        assert_eq!(resolved.get_integer("server.port").unwrap(), 9443);
        assert_eq!(resolved.get_boolean("server.debug").unwrap(), false);
        assert_eq!(resolved.get_string("app.name").unwrap(), "JagX");
        assert_eq!(resolved.get_secret("database.url").unwrap(), "postgres://host/db");
        let summary = describe_application(&app);
        assert!(summary.contains("database.url: Secret required"));
        assert!(!summary.contains("postgres://host/db"));
    }

    #[test]
    fn rejects_invalid_application_config_declarations() {
        let duplicate = "application Bad {\n config server.port: integer = 8080\n config server.port: integer = 9000\n}";
        assert!(parse_application_source(duplicate).unwrap_err().0.contains("defined more than once"));
        assert!(parse_application_source("application Bad {\n config database.url: secret = \"hidden\"\n}").unwrap_err().0.contains("secret configuration"));
        assert!(parse_application_source("application Bad {\n config server.port: integer = nope\n}").unwrap_err().0.contains("invalid integer"));
        assert!(parse_application_source("application Bad {\n config server.debug: boolean = yes\n}").unwrap_err().0.contains("boolean default"));
        assert!(parse_application_source("application Bad {\n config server.port: mystery = 1\n}").unwrap_err().0.contains("unsupported config type"));
    }

    #[test]
    fn application_profile_resolution_requires_declared_secrets() {
        let app = parse_application_source("application Api {\n config database.url: secret required\n}").unwrap();
        let error = app.resolve_config(ConfigProfile::Production, &ConfigInput::new(), &ConfigInput::new()).unwrap_err();
        assert!(error.0.contains("required configuration key 'database.url'"));
    }

    #[test]
    fn parses_deployment_profile_defaults_and_applies_precedence() {
        let source = r#"application JagXService {
    use qx.server
    config server.port: integer = 8080
    config server.debug: boolean = false
    config database.url: secret required
    profile development server.port = 3000
    profile production server.port = 443
    profile production server.debug = true
}"#;
        let app = parse_application_source(source).unwrap();
        let mut shared = ConfigInput::new();
        shared.set("server.port", ConfigValue::Integer(9090)).unwrap();
        shared.set("database.url", ConfigValue::Secret("external-secret".into())).unwrap();
        let mut test_secrets = ConfigInput::new();
        test_secrets.set("database.url", ConfigValue::Secret("test-secret".into())).unwrap();
        let development_defaults = app.resolve_config(ConfigProfile::Development, &test_secrets, &ConfigInput::new()).unwrap();
        assert_eq!(development_defaults.get_integer("server.port").unwrap(), 3000);
        let production_defaults = app.resolve_config(ConfigProfile::Production, &test_secrets, &ConfigInput::new()).unwrap();
        assert_eq!(production_defaults.get_integer("server.port").unwrap(), 443);
        assert!(production_defaults.get_boolean("server.debug").unwrap());
        let development = app.resolve_config(ConfigProfile::Development, &shared, &ConfigInput::new()).unwrap();
        assert_eq!(development.get_integer("server.port").unwrap(), 9090);
        let mut explicit_profile = ConfigInput::new();
        explicit_profile.set("server.port", ConfigValue::Integer(9443)).unwrap();
        let overridden = app.resolve_config(ConfigProfile::Production, &shared, &explicit_profile).unwrap();
        assert_eq!(overridden.get_integer("server.port").unwrap(), 9443);
        assert!(describe_application(&app).contains("production: 2 setting(s)"));
    }

    #[test]
    fn rejects_invalid_deployment_profile_declarations() {
        let app_before_schema = "application Bad {\n profile production server.port = 443\n config server.port: integer = 8080\n}";
        assert!(parse_application_source(app_before_schema).unwrap_err().0.contains("must follow its config declaration"));
        let secret = "application Bad {\n config database.url: secret required\n profile production database.url = \"unsafe\"\n}";
        assert!(parse_application_source(secret).unwrap_err().0.contains("secrets must be supplied by the host"));
        let duplicate = "application Bad {\n config server.port: integer = 8080\n profile production server.port = 443\n profile production server.port = 8443\n}";
        assert!(parse_application_source(duplicate).unwrap_err().0.contains("defines 'server.port' more than once"));
        let unknown = "application Bad {\n profile staging server.port = 8080\n}";
        assert!(parse_application_source(unknown).unwrap_err().0.contains("unsupported deployment profile"));
    }

    #[test]
    fn parses_service_declarations_and_validates_registry_bindings() {
        let source = r#"application Api {
    use qx.server
    service database: DatabasePool
    service cache: CacheClient depends database
    route GET "/health" => health
}"#;
        let app = parse_application_source(source).unwrap();
        assert_eq!(app.services, vec![
            ServiceDefinition { name: "database".into(), type_name: "DatabasePool".into(), dependencies: Vec::new() },
            ServiceDefinition { name: "cache".into(), type_name: "CacheClient".into(), dependencies: vec!["database".into()] },
        ]);
        let mut registry = ServiceRegistry::new();
        registry.register("database", "DatabasePool", Value::Null).unwrap();
        registry.register("cache", "CacheClient", Value::Null).unwrap();
        assert!(app.validate_services(&registry).is_ok());
        let empty = ServiceRegistry::new();
        assert!(app.validate_services(&empty).unwrap_err().0.contains("not registered"));
        let mut wrong = ServiceRegistry::new();
        wrong.register("database", "CacheClient", Value::Null).unwrap();
        assert!(app.validate_services(&wrong).unwrap_err().0.contains("not expected type"));
    }

    #[test]
    fn service_dependencies_are_validated_and_sorted_dependency_first() {
        let mut app = sample();
        app.services = vec![
            ServiceDefinition { name: "cache".into(), type_name: "CacheClient".into(), dependencies: vec!["database".into()] },
            ServiceDefinition { name: "database".into(), type_name: "DatabasePool".into(), dependencies: Vec::new() },
            ServiceDefinition { name: "metrics".into(), type_name: "Metrics".into(), dependencies: Vec::new() },
        ];
        let order = app.service_start_order().unwrap();
        assert_eq!(order.iter().map(|service| service.name.as_str()).collect::<Vec<_>>(),
            vec!["database", "cache", "metrics"]);
        assert!(app.validate().is_ok());
    }

    #[test]
    fn rejects_missing_self_duplicate_and_cyclic_service_dependencies() {
        let mut app = sample();
        app.services.push(ServiceDefinition { name: "cache".into(), type_name: "CacheClient".into(), dependencies: vec!["missing".into()] });
        assert!(app.validate().unwrap_err().0.contains("undeclared service"));

        app.services[0].dependencies = vec!["cache".into()];
        assert!(app.validate().unwrap_err().0.contains("cannot depend on itself"));

        app.services[0].dependencies = vec!["database".into(), "database".into()];
        app.services.push(ServiceDefinition { name: "database".into(), type_name: "DatabasePool".into(), dependencies: Vec::new() });
        assert!(app.validate().unwrap_err().0.contains("more than once"));

        app.services[0].dependencies = vec!["database".into()];
        app.services[1].dependencies = vec!["cache".into()];
        assert!(app.validate().unwrap_err().0.contains("cycle"));
    }

    #[test]
    fn rejects_duplicate_and_malformed_service_declarations() {
        let duplicate = "application Api {\n service db: DatabasePool\n service db: CacheClient\n}";
        assert!(parse_application_source(duplicate).unwrap_err().0.contains("more than once"));
        assert!(parse_application_source("application Api {\n service db DatabasePool\n}").unwrap_err().0.contains("requires"));
        assert!(parse_application_source("application Api {\n service bad-name: DatabasePool\n}").unwrap_err().0.contains("identifiers"));
    }

    #[test]
    fn parses_ordered_middleware_declarations() {
        let source = r#"application Api {
    use qx.server
    middleware request_id
    middleware access_guard
    route GET "/health" => health
}"#;
        let app = parse_application_source(source).unwrap();
        assert_eq!(app.middleware, vec!["request_id", "access_guard"]);
    }

    #[test]
    fn rejects_invalid_application_syntax_and_duplicate_routes() {
        assert!(parse_application_source("application Broken {\n use qx.server").unwrap_err().0.contains("closing"));
        assert!(parse_application_source("application Bad {\n use qx.server\n route TRACE \"/x\" => handler\n}").unwrap_err().0.contains("unsupported HTTP method"));
        let duplicate = "application Dup {\n use qx.server\n route GET \"/x\" => one\n route GET \"/x\" => two\n}";
        assert!(parse_application_source(duplicate).unwrap_err().0.contains("duplicate route"));
    }
}


/// Parse a Qorvexa module and ensure every application route names a declared
/// top-level function. This binds route metadata to real language declarations;
/// it does not yet invoke handlers or start a network listener.
pub fn validate_application_handlers(
    app: &ApplicationDefinition,
    handler_source: &str,
) -> Result<(), FrameworkError> {
    app.validate()?;
    let tokens = Lexer::new(handler_source)
        .scan_tokens()
        .map_err(|error| FrameworkError(format!(
            "handler module lexical error at {}:{}: {}",
            error.line, error.column, error.message
        )))?;
    let statements = Parser::new(tokens)
        .parse()
        .map_err(|error| FrameworkError(format!(
            "handler module syntax error at {}:{}: {}",
            error.line, error.column, error.message
        )))?;

    let mut functions = HashSet::new();
    for statement in &statements {
        if let Stmt::Function { name, .. } = statement {
            if !functions.insert(name.as_str()) {
                return Err(FrameworkError(format!(
                    "handler module declares function '{}' more than once",
                    name
                )));
            }
        }
    }

    for middleware in &app.middleware {
        if !functions.contains(middleware.as_str()) {
            return Err(FrameworkError(format!("application references missing middleware function '{middleware}'")));
        }
    }

    for route in &app.routes {
        if !functions.contains(route.handler.as_str()) {
            return Err(FrameworkError(format!(
                "route {} {} references missing function '{}'",
                route.method.as_str(), route.path, route.handler
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod handler_binding_tests {
    use super::*;

    fn app() -> ApplicationDefinition {
        ApplicationDefinition {
            name: "JagXService".into(),
            modules: vec!["qx.server".into()],
            services: Vec::new(),
            middleware: Vec::new(),
            routes: vec![
                RouteDefinition { method: HttpMethod::Get, path: "/users".into(), handler: "list_users".into() },
                RouteDefinition { method: HttpMethod::Post, path: "/users".into(), handler: "create_user".into() },
            ],
            config_schema: ConfigSchema::new(), profile_defaults: HashMap::new(),
        }
    }

    #[test]
    fn binds_routes_to_declared_qorvexa_functions() {
        let module = r#"
            fn list_users() { return null }
            fn create_user() { return null }
        "#;
        assert!(validate_application_handlers(&app(), module).is_ok());
    }

    #[test]
    fn rejects_missing_or_duplicate_route_handler_functions() {
        let missing = "fn list_users() { return null }";
        assert!(validate_application_handlers(&app(), missing).unwrap_err().0.contains("missing function 'create_user'"));

        let duplicate = r#"
            fn list_users() {}
            fn list_users() {}
            fn create_user() {}
        "#;
        assert!(validate_application_handlers(&app(), duplicate).unwrap_err().0.contains("more than once"));
    }

    #[test]
    fn rejects_invalid_handler_names_and_malformed_handler_modules() {
        let mut invalid = app();
        invalid.routes[0].handler = "list-users".into();
        assert!(invalid.validate().unwrap_err().0.contains("function identifier"));

        let malformed = "fn list_users( {";
        assert!(validate_application_handlers(&app(), malformed).unwrap_err().0.contains("handler module"));
    }
}


#[cfg(test)]
mod http_contract_tests {
    use super::*;

    fn app() -> ApplicationDefinition {
        ApplicationDefinition {
            name: "HttpDemo".into(),
            modules: vec!["qx.server".into()],
            services: Vec::new(),
            middleware: Vec::new(),
            routes: vec![
                RouteDefinition { method: HttpMethod::Get, path: "/users".into(), handler: "list_users".into() },
                RouteDefinition { method: HttpMethod::Post, path: "/users".into(), handler: "create_user".into() },
            ],
            config_schema: ConfigSchema::new(), profile_defaults: HashMap::new(),
        }
    }

    #[test]
    fn executes_route_handlers_and_converts_qorvexa_request_response_values() {
        let source = r#"
            struct QxHeader { name: string, value: string }
            struct QxResponse { status: integer, body: string, headers: list<QxHeader> }
            fn list_users(request) {
                return QxResponse {
                    status: 200,
                    body: "users at " + request.path,
                    headers: [QxHeader { name: "Content-Type", value: "text/plain" }]
                }
            }
        "#;
        let mut request = HttpRequest::new(HttpMethod::Get, "/users");
        request.headers.push(("X-Client".into(), "JagX".into()));
        let response = execute_application_request(&app(), source, &request).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, "users at /users");
        assert_eq!(response.headers, vec![("Content-Type".into(), "text/plain".into())]);
    }

    #[test]
    fn route_handler_string_return_uses_plain_text_default() {
        let source = r#"fn list_users(request) { return "ok" }"#;
        let request = HttpRequest::new(HttpMethod::Get, "/users");
        let response = execute_application_request(&app(), source, &request).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, "ok");
        assert_eq!(response.headers[0].0, "Content-Type");
    }

    #[test]
    fn request_context_is_shared_with_middleware_and_route_handler() {
        let mut application = app();
        application.middleware.push("inspect_context".into());
        let source = r#"
            fn inspect_context(request) {
                return null
            }
            fn list_users(request) {
                return request.context.application + ":" + request.context.request_id
            }
        "#;
        let request = HttpRequest::new(HttpMethod::Get, "/users");
        let response = execute_application_request(&application, source, &request).unwrap();
        assert!(response.body.starts_with("HttpDemo:qx-"));
        assert_eq!(response.body.len(), "HttpDemo:qx-".len() + 16);
    }

    #[test]
    fn middleware_runs_before_handler_and_can_continue_with_null() {
        let mut application = app();
        application.middleware.push("audit".into());
        let source = r#"
            fn audit(request) { return null }
            fn list_users(request) { return "passed" }
        "#;
        let request = HttpRequest::new(HttpMethod::Get, "/users");
        let response = execute_application_request(&application, source, &request).unwrap();
        assert_eq!(response.body, "passed");
    }

    #[test]
    fn middleware_can_short_circuit_with_a_response() {
        let mut application = app();
        application.middleware.push("deny".into());
        let source = r#"
            struct QxResponse { status: integer, body: string }
            fn deny(request) {
                return QxResponse { status: 403, body: "denied by policy" }
            }
            fn list_users(request) { return "handler must not run" }
        "#;
        let request = HttpRequest::new(HttpMethod::Get, "/users");
        let response = execute_application_request(&application, source, &request).unwrap();
        assert_eq!(response.status, 403);
        assert_eq!(response.body, "denied by policy");
    }

    #[test]
    fn handler_binding_requires_declared_middleware_functions() {
        let mut application = app();
        application.middleware.push("missing_guard".into());
        let source = "fn list_users() {} fn create_user() {}";
        assert!(validate_application_handlers(&application, source).unwrap_err().0.contains("missing middleware function"));
    }

    #[test]
    fn rejects_invalid_handler_response_values_and_unmatched_routes() {
        let request = HttpRequest::new(HttpMethod::Get, "/users");
        let invalid = r#"fn list_users(request) { return 42 }"#;
        assert!(execute_application_request(&app(), invalid, &request).unwrap_err().0.contains("must return"));
        let missing = HttpRequest::new(HttpMethod::Get, "/missing");
        assert!(execute_application_request(&app(), "fn list_users(request) { return null }", &missing).unwrap_err().0.contains("no route"));
    }

    #[test]
    fn resolves_exact_routes_and_distinguishes_method_errors() {
        assert_eq!(app().resolve_route(HttpMethod::Get, "/users").unwrap().handler, "list_users");
        assert_eq!(app().resolve_route(HttpMethod::Post, "/users").unwrap().handler, "create_user");
        assert_eq!(app().resolve_route(HttpMethod::Delete, "/users"), Err(RouteError::MethodNotAllowed));
        assert_eq!(app().resolve_route(HttpMethod::Get, "/missing"), Err(RouteError::NotFound));
    }

    #[test]
    fn validates_requests_and_reads_headers_case_insensitively() {
        let mut request = HttpRequest::new(HttpMethod::Get, "/users");
        request.headers.push(("Content-Type".into(), "application/json".into()));
        assert!(request.validate().is_ok());
        assert_eq!(request.header("content-type"), Some("application/json"));
        request.path = "//evil.example/users".into();
        assert!(request.validate().is_err());
        request.path = "/users".into();
        request.headers.push(("X-Test".into(), "ok\r\nInjected: yes".into()));
        assert!(request.validate().is_err());
    }

    #[test]
    fn validates_response_status_and_headers() {
        assert!(HttpResponse::new(200, "{\"ok\":true}").is_ok());
        assert!(HttpResponse::new(99, "bad").is_err());
        assert!(HttpResponse::new(600, "bad").is_err());
        let response = HttpResponse::new(201, "created")
            .unwrap()
            .with_header("Content-Type", "application/json")
            .unwrap();
        assert!(response.validate().is_ok());
        assert!(HttpResponse::new(200, "bad")
            .unwrap()
            .with_header("X-Test", "safe\nInjected: true").is_err());
    }
}


#[cfg(test)]
mod runtime_health_tests {
    use super::*;

    struct Probe {
        failing: HashSet<String>,
        visited: Vec<String>,
    }

    impl RuntimeHealthCheck for Probe {
        fn check(&mut self, service: &ServiceDefinition, _value: &Value) -> Result<(), FrameworkError> {
            self.visited.push(service.name.clone());
            if self.failing.contains(&service.name) {
                Err(FrameworkError(format!("{} is unavailable", service.name)))
            } else {
                Ok(())
            }
        }
    }

    struct Lifecycle;

    impl ServiceLifecycle for Lifecycle {
        fn start(&mut self, _service: &ServiceDefinition) -> Result<Value, FrameworkError> {
            Ok(Value::Null)
        }
        fn stop(&mut self, _service: &ServiceDefinition, _value: Value) -> Result<(), FrameworkError> {
            Ok(())
        }
    }

    #[test]
    fn health_report_checks_every_started_service_in_dependency_order() {
        let mut app = ApplicationDefinition {
            name: "HealthDemo".into(),
            modules: vec!["qx.server".into()],
            services: vec![
                ServiceDefinition { name: "cache".into(), type_name: "Cache".into(), dependencies: vec!["database".into()] },
                ServiceDefinition { name: "database".into(), type_name: "Database".into(), dependencies: Vec::new() },
            ],
            middleware: Vec::new(),
            routes: Vec::new(),
            config_schema: ConfigSchema::new(),
            profile_defaults: HashMap::new(),
        };
        app.validate().unwrap();
        let mut lifecycle = Lifecycle;
        let mut runtime = ApplicationRuntime::start(&app, &mut lifecycle).unwrap();
        let mut probe = Probe { failing: HashSet::from(["cache".to_string()]), visited: Vec::new() };
        let report = runtime.health_report(&mut probe);
        assert_eq!(probe.visited, vec!["database", "cache"]);
        assert_eq!(report.status, HealthStatus::Unhealthy);
        assert_eq!(report.checks[0].status, HealthStatus::Healthy);
        assert_eq!(report.checks[1].detail.as_deref(), Some("cache is unavailable"));
        assert!(!report.is_healthy());
        runtime.shutdown(&mut lifecycle).unwrap();
    }

    #[test]
    fn empty_health_report_is_healthy() {
        let mut app = ApplicationDefinition {
            name: "NoServices".into(),
            modules: vec!["qx.server".into()],
            services: Vec::new(),
            middleware: Vec::new(),
            routes: Vec::new(),
            config_schema: ConfigSchema::new(),
            profile_defaults: HashMap::new(),
        };
        app.validate().unwrap();
        let mut lifecycle = Lifecycle;
        let mut runtime = ApplicationRuntime::start(&app, &mut lifecycle).unwrap();
        let mut probe = Probe { failing: HashSet::new(), visited: Vec::new() };
        let report = runtime.health_report(&mut probe);
        assert!(report.is_healthy());
        assert!(report.checks.is_empty());
        runtime.shutdown(&mut lifecycle).unwrap();
    }
}


#[cfg(test)]
mod route_parameter_tests {
    use super::*;

    fn parameterized_app() -> ApplicationDefinition {
        ApplicationDefinition {
            name: "RouteParamsApp".into(),
            modules: vec!["qx.server".into()],
            services: Vec::new(),
            middleware: Vec::new(),
            routes: vec![
                RouteDefinition {
                    method: HttpMethod::Get,
                    path: "/users/:user_id".into(),
                    handler: "get_user".into(),
                },
                RouteDefinition {
                    method: HttpMethod::Get,
                    path: "/users/new".into(),
                    handler: "new_user".into(),
                },
            ],
            config_schema: ConfigSchema::new(),
            profile_defaults: HashMap::new(),
        }
    }

    #[test]
    fn named_path_parameters_are_captured_and_static_routes_win() {
        let app = parameterized_app();
        let matched = app.resolve_route_with_params(HttpMethod::Get, "/users/42").unwrap();
        assert_eq!(matched.route.handler, "get_user");
        assert_eq!(matched.params, vec![("user_id".into(), "42".into())]);

        let static_match = app.resolve_route_with_params(HttpMethod::Get, "/users/new").unwrap();
        assert_eq!(static_match.route.handler, "new_user");
        assert!(static_match.params.is_empty());
    }

    #[test]
    fn path_parameters_are_available_to_qorvexa_handlers() {
        let mut app = parameterized_app();
        app.routes.retain(|route| route.path == "/users/:user_id");
        let handlers = r#"
            fn get_user(request) {
                return request.params.user_id
            }
        "#;
        let response = execute_application_request(
            &app,
            handlers,
            &HttpRequest::new(HttpMethod::Get, "/users/user-123"),
        ).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, "user-123");
    }

    #[test]
    fn parameterized_routes_validate_names_and_reject_ambiguous_patterns() {
        let mut app = parameterized_app();
        app.routes[0].path = "/users/:user-id".into();
        assert!(app.validate().unwrap_err().0.contains("valid identifier"));

        app.routes = vec![
            RouteDefinition {
                method: HttpMethod::Get,
                path: "/users/:user_id/posts/:post_id".into(),
                handler: "first".into(),
            },
            RouteDefinition {
                method: HttpMethod::Get,
                path: "/users/new/posts/:post_id".into(),
                handler: "second".into(),
            },
        ];
        assert!(app.validate().unwrap_err().0.contains("ambiguous parameterized routes"));

        app.routes = vec![RouteDefinition {
            method: HttpMethod::Get,
            path: "/users/:user_id/posts/:user_id".into(),
            handler: "duplicate_param".into(),
        }];
        assert!(app.validate().unwrap_err().0.contains("declared more than once"));
    }

    #[test]
    fn parameterized_path_with_wrong_method_returns_method_not_allowed() {
        let app = parameterized_app();
        assert_eq!(
            app.resolve_route(HttpMethod::Post, "/users/42"),
            Err(RouteError::MethodNotAllowed)
        );
    }
}
