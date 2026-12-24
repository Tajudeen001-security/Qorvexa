//! Qorvexa realtime event contracts for feeds, chat, collaboration and presence.
//!
//! The project supplies a transport adapter (for example WebSocket, SSE or a
//! broker). This module validates topics, cursors and payload budgets; it does
//! not silently create a network connection or a hosted realtime service.

use crate::network::QxFuture;

#[derive(Debug, Clone, PartialEq)]
pub struct QxRealtimeEvent {
    pub id: String,
    pub topic: String,
    pub name: String,
    pub payload: serde_json::Value,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxRealtimeError(pub String);

impl std::fmt::Display for QxRealtimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}

impl std::error::Error for QxRealtimeError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxRealtimePolicy {
    /// At least one prefix must be configured; no topic is allowed by default.
    pub allowed_topic_prefixes: Vec<String>,
    pub max_topic_bytes: usize,
    pub max_event_name_bytes: usize,
    pub max_payload_bytes: usize,
    pub max_batch: usize,
}

impl Default for QxRealtimePolicy {
    fn default() -> Self {
        Self {
            allowed_topic_prefixes: Vec::new(),
            max_topic_bytes: 128,
            max_event_name_bytes: 64,
            max_payload_bytes: 256 * 1024,
            max_batch: 100,
        }
    }
}

/// Host transport boundary. Adapters own authentication, TLS, reconnects,
/// heartbeat, ordering guarantees and backpressure.
pub trait QxRealtimeTransport: Send + Sync {
    fn publish<'a>(&'a self, event: QxRealtimeEvent) -> QxFuture<'a, Result<(), QxRealtimeError>>;
    fn receive<'a>(
        &'a self,
        topic: &'a str,
        after_id: Option<&'a str>,
        limit: usize,
    ) -> QxFuture<'a, Result<Vec<QxRealtimeEvent>, QxRealtimeError>>;
}

pub struct QxRealtimeClient<T> {
    transport: T,
    policy: QxRealtimePolicy,
}

impl<T: QxRealtimeTransport> QxRealtimeClient<T> {
    pub fn new(transport: T, policy: QxRealtimePolicy) -> Result<Self, QxRealtimeError> {
        if policy.allowed_topic_prefixes.is_empty() {
            return Err(QxRealtimeError("realtime topic allowlist cannot be empty".into()));
        }
        if policy.max_topic_bytes == 0 || policy.max_event_name_bytes == 0
            || policy.max_payload_bytes == 0 || policy.max_batch == 0
        {
            return Err(QxRealtimeError("realtime limits must all be greater than zero".into()));
        }
        if policy.allowed_topic_prefixes.iter().any(|prefix| !valid_topic(prefix, policy.max_topic_bytes)) {
            return Err(QxRealtimeError("realtime topic prefixes must be valid topic paths".into()));
        }
        Ok(Self { transport, policy })
    }

    pub fn policy(&self) -> &QxRealtimePolicy { &self.policy }

    pub fn validate_topic(&self, topic: &str) -> Result<(), QxRealtimeError> {
        if !valid_topic(topic, self.policy.max_topic_bytes) {
            return Err(QxRealtimeError("realtime topic is malformed or too long".into()));
        }
        if !self.policy.allowed_topic_prefixes.iter().any(|prefix| topic.starts_with(prefix)) {
            return Err(QxRealtimeError("realtime topic is outside the configured allowlist".into()));
        }
        Ok(())
    }

    pub fn validate_event(&self, event: &QxRealtimeEvent) -> Result<(), QxRealtimeError> {
        self.validate_topic(&event.topic)?;
        if event.id.trim().is_empty() {
            return Err(QxRealtimeError("realtime event ID cannot be empty".into()));
        }
        if event.name.is_empty() || event.name.len() > self.policy.max_event_name_bytes
            || !event.name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            return Err(QxRealtimeError("realtime event name is invalid".into()));
        }
        let bytes = serde_json::to_vec(&event.payload)
            .map_err(|error| QxRealtimeError(format!("realtime payload could not be serialized: {error}")))?;
        if bytes.len() > self.policy.max_payload_bytes {
            return Err(QxRealtimeError("realtime payload exceeds the configured byte limit".into()));
        }
        Ok(())
    }

    pub async fn publish(&self, event: QxRealtimeEvent) -> Result<(), QxRealtimeError> {
        self.validate_event(&event)?;
        self.transport.publish(event).await
    }

    pub async fn receive(
        &self,
        topic: &str,
        after_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<QxRealtimeEvent>, QxRealtimeError> {
        self.validate_topic(topic)?;
        if limit == 0 || limit > self.policy.max_batch {
            return Err(QxRealtimeError("realtime receive batch is outside the configured limit".into()));
        }
        if after_id.is_some_and(|cursor| cursor.is_empty() || cursor.len() > 256) {
            return Err(QxRealtimeError("realtime cursor is invalid".into()));
        }
        let events = self.transport.receive(topic, after_id, limit).await?;
        if events.len() > limit {
            return Err(QxRealtimeError("realtime transport exceeded the requested batch size".into()));
        }
        for event in &events {
            self.validate_event(event)?;
            if event.topic != topic {
                return Err(QxRealtimeError("realtime transport returned an event from another topic".into()));
            }
        }
        Ok(events)
    }
}

fn valid_topic(value: &str, max_bytes: usize) -> bool {
    !value.is_empty() && value.len() <= max_bytes && !value.starts_with('/')
        && !value.contains("..")
        && value.bytes().all(|byte|
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'/')
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopTransport;

    impl QxRealtimeTransport for NoopTransport {
        fn publish<'a>(&'a self, _event: QxRealtimeEvent) -> QxFuture<'a, Result<(), QxRealtimeError>> {
            Box::pin(async { Ok(()) })
        }

        fn receive<'a>(
            &'a self, _topic: &'a str, _after_id: Option<&'a str>, _limit: usize,
        ) -> QxFuture<'a, Result<Vec<QxRealtimeEvent>, QxRealtimeError>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    fn client() -> QxRealtimeClient<NoopTransport> {
        QxRealtimeClient::new(NoopTransport, QxRealtimePolicy {
            allowed_topic_prefixes: vec!["app.public.".into(), "user.self.".into()],
            ..QxRealtimePolicy::default()
        }).unwrap()
    }

    #[test]
    fn topics_are_allowlisted_and_path_normalized() {
        let client = client();
        assert!(client.validate_topic("app.public.feed").is_ok());
        assert!(client.validate_topic("user.self.notifications").is_ok());
        assert!(client.validate_topic("admin.users").is_err());
        assert!(client.validate_topic("app.public...admin").is_err());
    }

    #[test]
    fn event_payloads_and_names_are_bounded() {
        let client = client();
        let event = QxRealtimeEvent {
            id: "evt-1".into(), topic: "app.public.feed".into(), name: "post_created".into(),
            payload: serde_json::json!({"post_id":"p1"}), created_at_ms: 100,
        };
        assert!(client.validate_event(&event).is_ok());
        let mut invalid = event;
        invalid.name = "delete everything".into();
        assert!(client.validate_event(&invalid).is_err());
    }
}
