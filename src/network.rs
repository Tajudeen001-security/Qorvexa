//! Qorvexa first-party asynchronous networking contracts.
//!
//! The language owns request/response semantics and policy checks. A platform
//! host supplies the actual socket/TLS/HTTP implementation through HttpTransport.

use std::future::Future;
use std::pin::Pin;

use crate::framework::{FrameworkError, HttpRequest, HttpResponse};

/// A boxed, sendable future used at host integration boundaries.
pub type QxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Host adapter for a real HTTP implementation. Implementations are responsible
/// for DNS, TLS certificate verification, connection pooling, redirects,
/// cancellation and enforcing a wall-clock timeout.
pub trait HttpTransport: Send + Sync {
    fn execute<'a>(&'a self, request: HttpRequest) -> QxFuture<'a, Result<HttpResponse, FrameworkError>>;
}

/// Policy applied consistently before and after every transport operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpClientPolicy {
    pub max_response_bytes: usize,
}

impl Default for HttpClientPolicy {
    fn default() -> Self {
        Self { max_response_bytes: 2 * 1024 * 1024 }
    }
}

/// Qorvexa-owned asynchronous HTTP client facade.
pub struct QxHttpClient<T> {
    transport: T,
    policy: HttpClientPolicy,
}

impl<T: HttpTransport> QxHttpClient<T> {
    pub fn new(transport: T, policy: HttpClientPolicy) -> Result<Self, FrameworkError> {
        if policy.max_response_bytes == 0 {
            return Err(FrameworkError("HTTP response byte limit must be greater than zero".into()));
        }
        Ok(Self { transport, policy })
    }

    pub fn policy(&self) -> HttpClientPolicy { self.policy }

    /// Decode a successful HTTP response body into Qorvexa's native Value model.
    /// Non-2xx responses are returned as errors instead of being mistaken for data.
    pub fn decode_json(&self, response: &HttpResponse) -> Result<crate::interpreter::Value, FrameworkError> {
        if !(200..=299).contains(&response.status) {
            return Err(FrameworkError(format!("HTTP request returned status {}", response.status)));
        }
        crate::json::parse(&response.body).map_err(|error| FrameworkError(error.to_string()))
    }

    /// Decode JSON and validate its object fields against a declared Qorvexa schema.
    pub fn decode_typed_json(
        &self,
        response: &HttpResponse,
        schema: &crate::json::JsonObjectSchema,
    ) -> Result<crate::interpreter::Value, FrameworkError> {
        let value = self.decode_json(response)?;
        schema.validate(&value).map_err(|error| FrameworkError(error.to_string()))?;
        Ok(value)
    }

    /// Decode a successful JSON response directly into a declared Qorvexa model.
    pub fn decode_model_json(
        &self,
        response: &HttpResponse,
        model: &crate::data_model::QxModelDefinition,
    ) -> Result<crate::interpreter::Value, FrameworkError> {
        let value = self.decode_json(response)?;
        model.materialize(&value).map_err(|error| FrameworkError(error.to_string()))
    }

    /// Validate a request, execute it through the host transport, then enforce
    /// Qorvexa's response-size policy before returning it to application code.
    pub async fn send(&self, request: HttpRequest) -> Result<HttpResponse, FrameworkError> {
        request.validate()?;
        let response = self.transport.execute(request).await?;
        response.validate()?;
        let response_bytes = response.body.len();
        if response_bytes > self.policy.max_response_bytes {
            return Err(FrameworkError(format!(
                "HTTP response body is {response_bytes} bytes; limit is {} bytes",
                self.policy.max_response_bytes
            )));
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};

    struct ImmediateTransport {
        calls: Arc<AtomicUsize>,
        response: HttpResponse,
    }

    impl HttpTransport for ImmediateTransport {
        fn execute<'a>(&'a self, _request: HttpRequest) -> QxFuture<'a, Result<HttpResponse, FrameworkError>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let response = self.response.clone();
            Box::pin(async move { Ok(response) })
        }
    }

    struct NoopWake;
    impl Wake for NoopWake { fn wake(self: Arc<Self>) {} }

    fn block_on<F: Future>(future: F) -> F::Output {
        let waker = Waker::from(Arc::new(NoopWake));
        let mut context = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("test future unexpectedly required an external executor"),
        }
    }

    #[test]
    fn async_http_client_executes_transport_and_returns_valid_response() {
        let calls = Arc::new(AtomicUsize::new(0));
        let transport = ImmediateTransport {
            calls: calls.clone(),
            response: HttpResponse::new(200, "created").unwrap(),
        };
        let client = QxHttpClient::new(transport, HttpClientPolicy { max_response_bytes: 32 }).unwrap();
        let response = block_on(client.send(HttpRequest::new(crate::framework::HttpMethod::Post, "/accounts"))).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, "created");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn invalid_request_is_rejected_before_transport_execution() {
        let calls = Arc::new(AtomicUsize::new(0));
        let transport = ImmediateTransport {
            calls: calls.clone(),
            response: HttpResponse::new(200, "ok").unwrap(),
        };
        let client = QxHttpClient::new(transport, HttpClientPolicy::default()).unwrap();
        let result = block_on(client.send(HttpRequest::new(crate::framework::HttpMethod::Get, "//evil.test/path")));
        assert!(result.unwrap_err().to_string().contains("absolute clean path"));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn response_size_limit_is_enforced_after_transport() {
        let transport = ImmediateTransport {
            calls: Arc::new(AtomicUsize::new(0)),
            response: HttpResponse::new(200, "this response is too large").unwrap(),
        };
        let client = QxHttpClient::new(transport, HttpClientPolicy { max_response_bytes: 4 }).unwrap();
        let result = block_on(client.send(HttpRequest::new(crate::framework::HttpMethod::Get, "/health")));
        assert!(result.unwrap_err().to_string().contains("limit is 4 bytes"));
    }

    #[test]
    fn decodes_successful_json_and_validates_typed_response_schema() {
        let transport = ImmediateTransport {
            calls: Arc::new(AtomicUsize::new(0)),
            response: HttpResponse::new(200, r#"{"id":42,"email":"person@example.com"}"#).unwrap(),
        };
        let client = QxHttpClient::new(transport, HttpClientPolicy::default()).unwrap();
        let response = HttpResponse::new(200, r#"{"id":42,"email":"person@example.com"}"#).unwrap();
        let schema = crate::json::JsonObjectSchema {
            name: "Account".into(),
            fields: vec![
                crate::json::JsonField { name: "id".into(), kind: crate::json::JsonType::Integer, required: true },
                crate::json::JsonField { name: "email".into(), kind: crate::json::JsonType::String, required: true },
            ],
            allow_unknown_fields: false,
        };
        let value = client.decode_typed_json(&response, &schema).unwrap();
        assert!(matches!(value, crate::interpreter::Value::Struct { .. }));
    }

    #[test]
    fn rejects_http_error_status_and_invalid_typed_json() {
        let transport = ImmediateTransport {
            calls: Arc::new(AtomicUsize::new(0)),
            response: HttpResponse::new(200, "{}").unwrap(),
        };
        let client = QxHttpClient::new(transport, HttpClientPolicy::default()).unwrap();
        let error_response = HttpResponse::new(422, r#"{"error":"invalid"}"#).unwrap();
        assert!(client.decode_json(&error_response).unwrap_err().to_string().contains("status 422"));
        let bad_response = HttpResponse::new(200, r#"{"id":"not-an-integer"}"#).unwrap();
        let schema = crate::json::JsonObjectSchema {
            name: "Record".into(),
            fields: vec![crate::json::JsonField {
                name: "id".into(), kind: crate::json::JsonType::Integer, required: true,
            }],
            allow_unknown_fields: false,
        };
        assert!(client.decode_typed_json(&bad_response, &schema).unwrap_err().to_string().contains("$.id"));
    }

    #[test]
    fn zero_response_limit_is_rejected_at_client_construction() {
        let transport = ImmediateTransport {
            calls: Arc::new(AtomicUsize::new(0)),
            response: HttpResponse::new(200, "ok").unwrap(),
        };
        assert!(QxHttpClient::new(transport, HttpClientPolicy { max_response_bytes: 0 }).is_err());
    }
    #[test]
    fn decodes_http_json_into_declared_model_and_applies_defaults() {
        let transport = ImmediateTransport {
            calls: Arc::new(AtomicUsize::new(0)),
            response: HttpResponse::new(200, r#"{"id":5,"name":"Ada"}"#).unwrap(),
        };
        let client = QxHttpClient::new(transport, HttpClientPolicy::default()).unwrap();
        let model = crate::data_model::QxModelDefinition::new("User", vec![
            crate::data_model::QxFieldDefinition::new("id", crate::json::JsonType::Integer),
            crate::data_model::QxFieldDefinition::new("name", crate::json::JsonType::String),
            crate::data_model::QxFieldDefinition::new("active", crate::json::JsonType::Boolean)
                .default_value(crate::interpreter::Value::Boolean(true)),
        ]).unwrap();
        let response = HttpResponse::new(200, r#"{"id":5,"name":"Ada"}"#).unwrap();
        let value = client.decode_model_json(&response, &model).unwrap();
        assert!(matches!(value, crate::interpreter::Value::Struct { name, .. } if name == "User"));
    }

}
