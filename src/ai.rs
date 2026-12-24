//! Provider-neutral AI application contracts for Qorvexa.
//!
//! This module deliberately does not ship API keys or assume a hosted provider.
//! A host implements QxAiProvider using its approved model endpoint, secret
//! store, timeout, TLS stack and observability pipeline.

use std::collections::BTreeSet;

use crate::network::QxFuture;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxAiError(pub String);

impl std::fmt::Display for QxAiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}

impl std::error::Error for QxAiError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QxAiRole { System, User, Assistant }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxAiMessage {
    pub role: QxAiRole,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QxAiToolDefinition {
    pub name: String,
    pub description: String,
    /// JSON Schema or a provider-compatible subset, interpreted by the adapter.
    pub input_schema: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QxAiToolCall {
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QxAiRequest {
    pub model: String,
    pub messages: Vec<QxAiMessage>,
    pub temperature: f32,
    pub max_output_tokens: usize,
    pub tools: Vec<QxAiToolDefinition>,
    pub response_schema: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QxAiUsage {
    pub input_tokens: usize,
    pub output_tokens: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QxAiResponse {
    pub request_id: String,
    pub model: String,
    pub output_text: String,
    pub tool_calls: Vec<QxAiToolCall>,
    pub usage: QxAiUsage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxAiStreamChunk {
    pub request_id: String,
    pub text_delta: String,
    /// Token usage delta for this chunk, not a cumulative counter.
    pub output_tokens: usize,
    pub finished: bool,
}

/// Incremental provider output. Adapters must honor cancellation and deadlines
/// while awaiting the next chunk.
pub trait QxAiTokenStream: Send {
    fn next<'a>(&'a mut self) -> QxFuture<'a, Result<Option<QxAiStreamChunk>, QxAiError>>;
}

pub struct QxAiStreamSession<'a> {
    pub request_id: String,
    pub model: String,
    pub chunks: Box<dyn QxAiTokenStream + 'a>,
}

/// Client-side stream guard. It checks request identity and cumulative resource
/// budgets before a chunk is exposed to application code.
pub struct QxAiStreamGuard<'a> {
    request_id: String,
    chunks: Box<dyn QxAiTokenStream + 'a>,
    max_output_bytes: usize,
    max_output_tokens: usize,
    output_bytes: usize,
    output_tokens: usize,
    finished: bool,
}

impl QxAiStreamGuard<'_> {
    pub async fn next(&mut self) -> Result<Option<QxAiStreamChunk>, QxAiError> {
        if self.finished { return Ok(None); }
        let Some(chunk) = self.chunks.next().await? else {
            self.finished = true;
            return Ok(None);
        };
        if chunk.request_id != self.request_id {
            self.finished = true;
            return Err(QxAiError("AI stream chunk belongs to a different request".into()));
        }
        self.output_bytes = self.output_bytes.checked_add(chunk.text_delta.len())
            .ok_or_else(|| QxAiError("AI stream byte count overflow".into()))?;
        self.output_tokens = self.output_tokens.checked_add(chunk.output_tokens)
            .ok_or_else(|| QxAiError("AI stream token count overflow".into()))?;
        if self.output_bytes > self.max_output_bytes {
            self.finished = true;
            return Err(QxAiError("AI stream exceeds the configured output byte limit".into()));
        }
        if self.output_tokens > self.max_output_tokens {
            self.finished = true;
            return Err(QxAiError("AI stream exceeds the configured output token limit".into()));
        }
        if chunk.finished { self.finished = true; }
        Ok(Some(chunk))
    }

    pub fn output_bytes(&self) -> usize { self.output_bytes }
    pub fn output_tokens(&self) -> usize { self.output_tokens }
}


/// Explicit resource and capability limits around a provider integration.
/// Empty model/tool allowlists deny all models/tools until configured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxAiPolicy {
    pub allowed_models: BTreeSet<String>,
    pub allowed_tools: BTreeSet<String>,
    pub max_messages: usize,
    pub max_prompt_bytes: usize,
    pub max_output_bytes: usize,
    pub max_output_tokens: usize,
    pub max_tool_schema_bytes: usize,
}

impl Default for QxAiPolicy {
    fn default() -> Self {
        Self {
            allowed_models: BTreeSet::new(),
            allowed_tools: BTreeSet::new(),
            max_messages: 32,
            max_prompt_bytes: 64 * 1024,
            max_output_bytes: 128 * 1024,
            max_output_tokens: 4096,
            max_tool_schema_bytes: 16 * 1024,
        }
    }
}

/// Adapter boundary for hosted or local model runtimes.
pub trait QxAiProvider: Send + Sync {
    fn complete<'a>(&'a self, request: QxAiRequest) -> QxFuture<'a, Result<QxAiResponse, QxAiError>>;

    /// Optional incremental output. Providers that do not implement streaming
    /// fail closed instead of buffering a fake stream.
    fn stream<'a>(&'a self, _request: QxAiRequest) -> QxFuture<'a, Result<QxAiStreamSession<'a>, QxAiError>> {
        Box::pin(async {
            Err(QxAiError("streaming is not supported by this AI provider adapter".into()))
        })
    }
}

/// Validated Qorvexa AI client. Tool calls are returned as data; they are never
/// executed automatically. The application must authorize each tool invocation.
pub struct QxAiClient<P> {
    provider: P,
    policy: QxAiPolicy,
}

impl<P: QxAiProvider> QxAiClient<P> {
    pub fn new(provider: P, policy: QxAiPolicy) -> Result<Self, QxAiError> {
        if policy.max_messages == 0 || policy.max_prompt_bytes == 0 || policy.max_output_bytes == 0
            || policy.max_output_tokens == 0 || policy.max_tool_schema_bytes == 0
        {
            return Err(QxAiError("AI resource limits must all be greater than zero".into()));
        }
        Ok(Self { provider, policy })
    }

    pub fn policy(&self) -> &QxAiPolicy { &self.policy }

    pub fn validate_request(&self, request: &QxAiRequest) -> Result<(), QxAiError> {
        if request.model.trim().is_empty() || !self.policy.allowed_models.contains(&request.model) {
            return Err(QxAiError("requested AI model is not in the configured model allowlist".into()));
        }
        if request.messages.is_empty() || request.messages.len() > self.policy.max_messages {
            return Err(QxAiError("AI message count is outside the configured limit".into()));
        }
        if !request.temperature.is_finite() || !(0.0..=2.0).contains(&request.temperature) {
            return Err(QxAiError("AI temperature must be finite and between 0 and 2".into()));
        }
        if request.max_output_tokens == 0 || request.max_output_tokens > self.policy.max_output_tokens {
            return Err(QxAiError("AI output token request exceeds the configured limit".into()));
        }

        let mut prompt_bytes = 0usize;
        for message in &request.messages {
            prompt_bytes = prompt_bytes.checked_add(message.content.len())
                .ok_or_else(|| QxAiError("AI prompt size overflow".into()))?;
            if prompt_bytes > self.policy.max_prompt_bytes {
                return Err(QxAiError("AI prompt exceeds the configured byte limit".into()));
            }
        }

        let mut tool_names = BTreeSet::new();
        for tool in &request.tools {
            if tool.name.is_empty() || !tool.name.bytes().all(|byte|
                byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
            {
                return Err(QxAiError("AI tool names must use letters, digits, underscore or hyphen".into()));
            }
            if !tool_names.insert(tool.name.as_str()) {
                return Err(QxAiError(format!("AI tool '{}' is declared more than once", tool.name)));
            }
            if !self.policy.allowed_tools.contains(&tool.name) {
                return Err(QxAiError(format!("AI tool '{}' is not in the configured tool allowlist", tool.name)));
            }
            let schema = serde_json::to_vec(&tool.input_schema)
                .map_err(|error| QxAiError(format!("AI tool schema could not be serialized: {error}")))?;
            if schema.len() > self.policy.max_tool_schema_bytes {
                return Err(QxAiError(format!("AI tool '{}' schema exceeds the configured byte limit", tool.name)));
            }
        }

        if let Some(schema) = &request.response_schema {
            let bytes = serde_json::to_vec(schema)
                .map_err(|error| QxAiError(format!("AI response schema could not be serialized: {error}")))?;
            if bytes.len() > self.policy.max_tool_schema_bytes {
                return Err(QxAiError("AI response schema exceeds the configured byte limit".into()));
            }
        }
        Ok(())
    }

    /// Start provider streaming after applying the same request/model/tool policy
    /// used by complete(). Chunks are checked before being returned.
    pub async fn stream<'a>(&'a self, request: QxAiRequest) -> Result<QxAiStreamGuard<'a>, QxAiError> {
        self.validate_request(&request)?;
        let requested_model = request.model.clone();
        let max_output_tokens = request.max_output_tokens;
        let session = self.provider.stream(request).await?;
        if session.request_id.trim().is_empty() {
            return Err(QxAiError("AI streaming provider returned an empty request ID".into()));
        }
        if session.model != requested_model || !self.policy.allowed_models.contains(&session.model) {
            return Err(QxAiError("AI streaming provider returned a model outside the requested allowlist".into()));
        }
        Ok(QxAiStreamGuard {
            request_id: session.request_id,
            chunks: session.chunks,
            max_output_bytes: self.policy.max_output_bytes,
            max_output_tokens,
            output_bytes: 0,
            output_tokens: 0,
            finished: false,
        })
    }

    pub async fn complete(&self, request: QxAiRequest) -> Result<QxAiResponse, QxAiError> {
        self.validate_request(&request)?;
        let allowed_tools = request.tools.iter().map(|tool| tool.name.clone()).collect::<BTreeSet<_>>();
        let requested_model = request.model.clone();
        let requested_output_tokens = request.max_output_tokens;
        let mut response = self.provider.complete(request).await?;
        if response.request_id.trim().is_empty() || response.model.trim().is_empty() {
            return Err(QxAiError("AI provider returned an incomplete response identity".into()));
        }
        if !self.policy.allowed_models.contains(&response.model) {
            return Err(QxAiError("AI provider returned a model outside the configured allowlist".into()));
        }
        if response.model != requested_model {
            return Err(QxAiError("AI provider response model does not match the requested model".into()));
        }
        if response.output_text.len() > self.policy.max_output_bytes {
            return Err(QxAiError("AI output exceeds the configured byte limit".into()));
        }
        if response.usage.output_tokens > requested_output_tokens {
            return Err(QxAiError("AI provider reported output usage above the requested token limit".into()));
        }
        let mut call_ids = BTreeSet::new();
        for call in &response.tool_calls {
            if call.id.trim().is_empty() || call.id.len() > 128 || !call_ids.insert(call.id.as_str()) {
                return Err(QxAiError("AI tool call IDs must be unique and non-empty".into()));
            }
            if !allowed_tools.contains(&call.name) || !self.policy.allowed_tools.contains(&call.name) {
                return Err(QxAiError(format!("AI provider returned unapproved tool '{}'", call.name)));
            }
            let arguments = serde_json::to_vec(&call.arguments)
                .map_err(|error| QxAiError(format!("AI tool arguments could not be serialized: {error}")))?;
            if arguments.len() > self.policy.max_output_bytes {
                return Err(QxAiError("AI tool arguments exceed the configured byte limit".into()));
            }
        }
        // Returning a tool call is not permission to execute it.
        response.tool_calls.shrink_to_fit();
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeProvider {
        response: QxAiResponse,
    }

    impl QxAiProvider for FakeProvider {
        fn complete<'a>(&'a self, _request: QxAiRequest) -> QxFuture<'a, Result<QxAiResponse, QxAiError>> {
            let response = self.response.clone();
            Box::pin(async move { Ok(response) })
        }
    }

    fn policy() -> QxAiPolicy {
        QxAiPolicy {
            allowed_models: ["jagx-test-model".to_string()].into_iter().collect(),
            allowed_tools: ["search_posts".to_string()].into_iter().collect(),
            ..QxAiPolicy::default()
        }
    }

    fn request() -> QxAiRequest {
        QxAiRequest {
            model: "jagx-test-model".into(),
            messages: vec![QxAiMessage { role: QxAiRole::User, content: "Summarize this feed".into() }],
            temperature: 0.2,
            max_output_tokens: 128,
            tools: vec![QxAiToolDefinition {
                name: "search_posts".into(),
                description: "Search public posts".into(),
                input_schema: serde_json::json!({"type":"object","properties":{"query":{"type":"string"}}}),
            }],
            response_schema: None,
        }
    }

    struct FakeStream {
        chunks: std::collections::VecDeque<QxAiStreamChunk>,
    }

    impl QxAiTokenStream for FakeStream {
        fn next<'a>(&'a mut self) -> QxFuture<'a, Result<Option<QxAiStreamChunk>, QxAiError>> {
            let chunk = self.chunks.pop_front();
            Box::pin(async move { Ok(chunk) })
        }
    }

    struct StreamingProvider;

    impl QxAiProvider for StreamingProvider {
        fn complete<'a>(&'a self, _request: QxAiRequest) -> QxFuture<'a, Result<QxAiResponse, QxAiError>> {
            Box::pin(async { Err(QxAiError("not used in this test".into())) })
        }

        fn stream<'a>(&'a self, _request: QxAiRequest) -> QxFuture<'a, Result<QxAiStreamSession<'a>, QxAiError>> {
            let chunks = FakeStream {
                chunks: vec![
                    QxAiStreamChunk { request_id: "stream-1".into(), text_delta: "Hello ".into(), output_tokens: 2, finished: false },
                    QxAiStreamChunk { request_id: "stream-1".into(), text_delta: "Qorvexa".into(), output_tokens: 3, finished: true },
                ].into(),
            };
            Box::pin(async move {
                Ok(QxAiStreamSession {
                    request_id: "stream-1".into(),
                    model: "jagx-test-model".into(),
                    chunks: Box::new(chunks),
                })
            })
        }
    }

    #[tokio::test]
    async fn ai_stream_delivers_incremental_chunks_with_bounded_usage() {
        let client = QxAiClient::new(StreamingProvider, policy()).unwrap();
        let mut stream = client.stream(request()).await.unwrap();
        let first = stream.next().await.unwrap().unwrap();
        assert_eq!(first.text_delta, "Hello ");
        assert_eq!(stream.output_tokens(), 2);
        let second = stream.next().await.unwrap().unwrap();
        assert_eq!(second.text_delta, "Qorvexa");
        assert_eq!(stream.output_tokens(), 5);
        assert!(stream.next().await.unwrap().is_none());
        assert!(stream.next().await.unwrap().is_none());
    }

    #[test]
    fn request_policy_rejects_unapproved_models_tools_and_excessive_limits() {
        let client = QxAiClient::new(FakeProvider { response: QxAiResponse {
            request_id: "r1".into(), model: "jagx-test-model".into(), output_text: "ok".into(),
            tool_calls: Vec::new(), usage: QxAiUsage::default(),
        }}, policy()).unwrap();
        assert!(client.validate_request(&request()).is_ok());
        let mut unknown_model = request();
        unknown_model.model = "unapproved".into();
        assert!(client.validate_request(&unknown_model).is_err());
        let mut excessive = request();
        excessive.max_output_tokens = 9000;
        assert!(client.validate_request(&excessive).is_err());
        let mut unknown_tool = request();
        unknown_tool.tools[0].name = "delete_account".into();
        assert!(client.validate_request(&unknown_tool).is_err());
    }

    #[tokio::test]
    async fn provider_tool_calls_are_returned_but_never_executed_by_the_client() {
        let response = QxAiResponse {
            request_id: "req-1".into(),
            model: "jagx-test-model".into(),
            output_text: "I found three posts.".into(),
            tool_calls: vec![QxAiToolCall {
                id: "call-1".into(),
                name: "search_posts".into(),
                arguments: serde_json::json!({"query":"Qorvexa"}),
            }],
            usage: QxAiUsage { input_tokens: 10, output_tokens: 8 },
        };
        let client = QxAiClient::new(FakeProvider { response }, policy()).unwrap();
        let result = client.complete(request()).await.unwrap();
        assert_eq!(result.tool_calls.len(), 1);
        assert_eq!(result.tool_calls[0].name, "search_posts");
    }

    #[tokio::test]
    async fn provider_output_must_respect_requested_model_and_token_limit() {
        let response = QxAiResponse {
            request_id: "req-3".into(), model: "jagx-test-model".into(), output_text: "ok".into(),
            tool_calls: Vec::new(), usage: QxAiUsage { input_tokens: 10, output_tokens: 129 },
        };
        let client = QxAiClient::new(FakeProvider { response }, policy()).unwrap();
        assert!(client.complete(request()).await.is_err());

        let wrong_model = QxAiResponse {
            request_id: "req-4".into(), model: "unapproved-model".into(), output_text: "ok".into(),
            tool_calls: Vec::new(), usage: QxAiUsage::default(),
        };
        let client = QxAiClient::new(FakeProvider { response: wrong_model }, policy()).unwrap();
        assert!(client.complete(request()).await.is_err());
    }

    #[tokio::test]
    async fn provider_cannot_return_an_unrequested_tool() {
        let response = QxAiResponse {
            request_id: "req-2".into(), model: "jagx-test-model".into(), output_text: String::new(),
            tool_calls: vec![QxAiToolCall { id: "call-2".into(), name: "delete_account".into(), arguments: serde_json::json!({}) }],
            usage: QxAiUsage::default(),
        };
        let client = QxAiClient::new(FakeProvider { response }, policy()).unwrap();
        assert!(client.complete(request()).await.is_err());
    }
}
