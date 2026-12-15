//! A small client for the Anthropic Messages API (streaming), written over plain HTTP because
//! there is no official Rust SDK.

pub mod sse;
pub mod usage;

use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde_json::{json, Value};

use crate::cancel::{CancelToken, CANCELLED};
use sse::{Note, SseDecoder, StreamError, Turn, TurnBuilder};
pub use usage::{describe, Model, Usage};

pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
const API_VERSION: &str = "2026-10-21";
/// Lets the API re-run a request on another model if a safety filter declines it.
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// What the deck-building agent asks for: long answers, deep reasoning.
pub const AGENT_MAX_TOKENS: u32 = 64_000;
pub const AGENT_EFFORT: &str = "high";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// The API sends a ping every few seconds; this long without any byte means the link is dead.
const IDLE_LIMIT: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Cancelled,
    /// The key was refused.
    Auth,
    /// The key works, but not for this model.
    NoAccess,
    RateLimited,
    /// The service is busy or failed: worth trying again.
    Overloaded,
    /// The connection broke.
    Network,
    /// The request itself is wrong (including an empty account balance).
    BadRequest,
    Other,
}

#[derive(Debug, Clone)]
pub struct ApiError {
    pub kind: ErrorKind,
    /// A sentence the user can read.
    pub message: String,
    pub retry_after: Option<Duration>,
}

impl ApiError {
    fn new(kind: ErrorKind, message: impl Into<String>) -> ApiError {
        ApiError { kind, message: message.into(), retry_after: None }
    }

    pub fn is_retryable(&self) -> bool {
        matches!(self.kind, ErrorKind::RateLimited | ErrorKind::Overloaded | ErrorKind::Network)
    }

    fn cancelled() -> ApiError {
        ApiError::new(ErrorKind::Cancelled, CANCELLED)
    }

    /// The API refused the `fallbacks` option, which is only a safety net.
    pub fn rejects_fallbacks(&self) -> bool {
        self.kind == ErrorKind::BadRequest && self.message.to_lowercase().contains("fallback")
    }
}

/// Everything that changes from one request of the conversation to the next.
pub struct TurnRequest<'a> {
    pub model: Model,
    pub system: &'a str,
    pub tools: &'a Value,
    pub messages: &'a [Value],
    pub fallbacks: bool,
    pub max_tokens: u32,
    /// `"low"`, `"medium"` or `"high"`: how much the model thinks before answering.
    pub effort: &'a str,
}

pub fn request_body(req: &TurnRequest<'_>) -> Value {
    let mut body = json!({
        "model": req.model.id(),
        "max_tokens": req.max_tokens,
        "stream": true,
        "thinking": {"type": "adaptive"},
        "output_config": {"effort": req.effort},
        // The conversation grows by appending, so everything before the newest turn is cached.
        "cache_control": {"type": "ephemeral"},
        "system": req.system,
        "tools": req.tools,
        "messages": req.messages,
    });
    if req.fallbacks {
        body["fallbacks"] = json!("default");
    }
    body
}

pub struct Claude {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl Claude {
    pub fn new(base_url: &str, api_key: &str) -> Result<Claude, String> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("PPT-Master/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(CONNECT_TIMEOUT)
            // The key travels in a header: never follow a redirect to another address with it.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| format!("Connexion HTTP impossible à configurer : {e}"))?;
        Ok(Claude { http, base_url: base_url.trim_end_matches('/').to_string(), api_key: api_key.to_string() })
    }

    fn headers(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        request.header("x-api-key", &self.api_key).header("anthropic-version", API_VERSION)
    }

    /// Asks the API for the model's description: free, and fails with 401 on a wrong key.
    pub async fn check_key(&self, model: Model) -> Result<(), ApiError> {
        let url = format!("{}/v1/models/{}", self.base_url, model.id());
        let response = self.headers(self.http.get(url)).send().await.map_err(network_error)?;
        if response.status().is_success() {
            return Ok(());
        }
        Err(error_from_response(response).await)
    }

    /// Checks that the key works with at least one of the models the app offers.
    pub async fn check_key_any_model(&self) -> Result<(), ApiError> {
        match self.check_key(Model::Opus).await {
            Err(e) if e.kind == ErrorKind::NoAccess => self.check_key(Model::Sonnet).await,
            other => other,
        }
    }

    /// Sends one request and returns the complete answer, reporting its progress as it arrives.
    pub async fn stream_turn(
        &self,
        req: &TurnRequest<'_>,
        cancel: &CancelToken,
        mut note: impl FnMut(Note),
    ) -> Result<Turn, ApiError> {
        cancel.check().map_err(|_| ApiError::cancelled())?;
        let mut request = self
            .headers(self.http.post(format!("{}/v1/messages", self.base_url)))
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .body(request_body(req).to_string());
        if req.fallbacks {
            request = request.header("anthropic-beta", FALLBACK_BETA);
        }
        let response = until_cancelled(request.send(), cancel).await?.map_err(network_error)?;
        if !response.status().is_success() {
            return Err(error_from_response(response).await);
        }

        let mut stream = response.bytes_stream();
        let (mut decoder, mut builder) = (SseDecoder::default(), TurnBuilder::default());
        let mut last_data = Instant::now();
        while !builder.is_finished() {
            if cancel.is_cancelled() {
                return Err(ApiError::cancelled());
            }
            let chunk = match tokio::time::timeout(POLL, stream.next()).await {
                Err(_) if last_data.elapsed() > IDLE_LIMIT => {
                    return Err(ApiError::new(ErrorKind::Network, "La connexion avec Anthropic ne répond plus."))
                }
                Err(_) => continue,
                Ok(None) => return Err(ApiError::new(ErrorKind::Network, "La connexion avec Anthropic s'est interrompue.")),
                Ok(Some(chunk)) => chunk.map_err(network_error)?,
            };
            last_data = Instant::now();
            for payload in decoder.push(&chunk) {
                builder.apply(&payload, &mut note).map_err(stream_error)?;
            }
        }
        Ok(builder.finish())
    }
}

/// Waits for `future`, but gives up as soon as the user cancels.
async fn until_cancelled<T>(future: impl std::future::Future<Output = T>, cancel: &CancelToken) -> Result<T, ApiError> {
    tokio::pin!(future);
    loop {
        tokio::select! {
            result = &mut future => return Ok(result),
            _ = tokio::time::sleep(POLL) => {
                if cancel.is_cancelled() {
                    return Err(ApiError::cancelled());
                }
            }
        }
    }
}

fn network_error(e: reqwest::Error) -> ApiError {
    let message = if e.is_connect() || e.is_timeout() {
        "Impossible de joindre Anthropic. Vérifiez la connexion Internet.".to_string()
    } else {
        format!("Erreur réseau : {e}")
    };
    ApiError::new(ErrorKind::Network, message)
}

fn stream_error(e: StreamError) -> ApiError {
    match e {
        StreamError::Api(error) => map_error(None, &error),
        StreamError::Garbled(detail) => ApiError::new(ErrorKind::Network, format!("Réponse illisible : {detail}")),
    }
}

async fn error_from_response(response: reqwest::Response) -> ApiError {
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    let text = response.text().await.unwrap_or_default();
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let mut error = map_error(Some(status), &body["error"]);
    error.retry_after = retry_after;
    error
}

/// Turns an API error (HTTP status and/or the `error` object) into a sentence for the user.
fn map_error(status: Option<u16>, error: &Value) -> ApiError {
    let kind = error["type"].as_str().unwrap_or_default();
    let detail = error["message"].as_str().unwrap_or_default();
    let credit = detail.to_lowercase().contains("credit balance");
    match (status, kind) {
        (Some(401), _) | (_, "authentication_error") => {
            ApiError::new(ErrorKind::Auth, "Anthropic a refusé la clé API. Vérifiez-la dans les réglages.")
        }
        (Some(403), _) | (_, "permission_error") => {
            ApiError::new(ErrorKind::NoAccess, "Cette clé API n'a pas accès à ce modèle.")
        }
        (_, _) if credit => ApiError::new(
            ErrorKind::BadRequest,
            "Le crédit du compte Anthropic est épuisé. Ajoutez du crédit sur console.anthropic.com.",
        ),
        (Some(429), _) | (_, "rate_limit_error") => ApiError::new(
            ErrorKind::RateLimited,
            "Anthropic limite temporairement le nombre de requêtes de ce compte.",
        ),
        (Some(500 | 502 | 503 | 504 | 529), _) | (_, "overloaded_error" | "api_error") => {
            ApiError::new(ErrorKind::Overloaded, "Le service d'Anthropic est surchargé.")
        }
        (Some(404), _) | (_, "not_found_error") => {
            ApiError::new(ErrorKind::NoAccess, "Ce modèle n'est pas disponible avec cette clé.")
        }
        (Some(400 | 413), _) | (_, "invalid_request_error" | "request_too_large") => {
            ApiError::new(ErrorKind::BadRequest, format!("Requête refusée par Anthropic : {detail}"))
        }
        _ => ApiError::new(ErrorKind::Other, format!("Erreur d'Anthropic : {detail}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakeapi::{text_events, tool_events, FakeApi, Reply};

    fn request<'a>(messages: &'a [Value], tools: &'a Value, fallbacks: bool) -> TurnRequest<'a> {
        TurnRequest { model: Model::Opus, system: "sys", tools, messages, fallbacks, max_tokens: AGENT_MAX_TOKENS, effort: AGENT_EFFORT }
    }

    #[test]
    fn the_body_asks_for_a_cached_streamed_adaptive_answer() {
        let tools = json!([]);
        let messages = [json!({"role": "user", "content": "hi"})];

        let body = request_body(&request(&messages, &tools, false));

        assert_eq!(body["model"], "claude-opus-5-5");
        assert_eq!(body["stream"], true);
        assert_eq!(body["thinking"], json!({"type": "adaptive"}));
        assert_eq!(body["cache_control"], json!({"type": "ephemeral"}));
        assert!(body.get("fallbacks").is_none());
        assert!(body.get("temperature").is_none(), "sampling parameters are rejected by this model");
    }

    #[test]
    fn fallbacks_are_added_only_when_asked() {
        let (tools, messages) = (json!([]), [json!({"role": "user", "content": "hi"})]);

        let body = request_body(&request(&messages, &tools, true));

        assert_eq!(body["fallbacks"], "default");
    }

    #[test]
    fn maps_each_kind_of_api_error_to_a_clear_message() {
        let cases = [
            (401, json!({"type": "authentication_error", "message": "x"}), ErrorKind::Auth),
            (403, json!({"type": "permission_error", "message": "x"}), ErrorKind::NoAccess),
            (404, json!({"type": "not_found_error", "message": "x"}), ErrorKind::NoAccess),
            (429, json!({"type": "rate_limit_error", "message": "x"}), ErrorKind::RateLimited),
            (529, json!({"type": "overloaded_error", "message": "x"}), ErrorKind::Overloaded),
            (500, json!({"type": "api_error", "message": "x"}), ErrorKind::Overloaded),
            (400, json!({"type": "invalid_request_error", "message": "bad"}), ErrorKind::BadRequest),
            (
                400,
                json!({"type": "invalid_request_error", "message": "Your credit balance is too low"}),
                ErrorKind::BadRequest,
            ),
        ];

        for (status, error, kind) in cases {
            assert_eq!(map_error(Some(status), &error).kind, kind, "{status} {error}");
        }
        assert!(map_error(Some(400), &json!({"message": "Your credit balance is too low"})).message.contains("crédit"));
    }

    #[test]
    fn only_temporary_failures_are_retryable() {
        assert!(map_error(Some(529), &json!({})).is_retryable());
        assert!(map_error(Some(429), &json!({})).is_retryable());
        assert!(!map_error(Some(401), &json!({})).is_retryable());
        assert!(!map_error(Some(400), &json!({"message": "bad"})).is_retryable());
    }

    #[test]
    fn recognises_a_rejected_fallbacks_option() {
        let error = map_error(Some(400), &json!({"type": "invalid_request_error", "message": "fallbacks: not supported"}));

        assert!(error.rejects_fallbacks());
        assert!(!map_error(Some(400), &json!({"message": "other"})).rejects_fallbacks());
    }

    #[tokio::test]
    async fn streams_a_text_answer_and_sends_the_key_and_headers() {
        let api = FakeApi::start(vec![Reply::sse(text_events("Bonjour", 100, 7))]).await;
        let claude = Claude::new(&api.base_url, "sk-ant-test").unwrap();
        let (tools, messages) = (json!([]), [json!({"role": "user", "content": "hi"})]);
        let mut texts = Vec::new();

        let turn = claude
            .stream_turn(&request(&messages, &tools, true), &CancelToken::default(), |n| {
                if let Note::Text(t) = n {
                    texts.push(t)
                }
            })
            .await
            .unwrap();

        assert_eq!(turn.text(), "Bonjour");
        assert_eq!(turn.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!((turn.usage.input, turn.usage.output), (100, 7));
        assert_eq!(texts.concat(), "Bonjour");
        let seen = api.requests();
        assert_eq!(seen[0].path, "/v1/messages");
        assert_eq!(seen[0].header("x-api-key"), Some("sk-ant-test"));
        assert_eq!(seen[0].header("anthropic-version"), Some("2026-10-21"));
        assert_eq!(seen[0].header("anthropic-beta"), Some("server-side-fallback-2026-07-01"));
    }

    #[tokio::test]
    async fn streams_a_tool_call() {
        let calls = [("toolu_1", "write_file", json!({"path": "a.svg", "content": "<svg/>"}))];
        let api = FakeApi::start(vec![Reply::sse(tool_events(&calls, 50, 20))]).await;
        let claude = Claude::new(&api.base_url, "sk-ant-test").unwrap();
        let (tools, messages) = (json!([]), [json!({"role": "user", "content": "hi"})]);
        let mut started = Vec::new();

        let turn = claude
            .stream_turn(&request(&messages, &tools, false), &CancelToken::default(), |n| {
                if let Note::ToolStart(name) = n {
                    started.push(name)
                }
            })
            .await
            .unwrap();

        assert_eq!(turn.stop_reason.as_deref(), Some("tool_use"));
        assert_eq!(turn.tool_uses().next().unwrap()["input"]["path"], "a.svg");
        assert_eq!(started, vec!["write_file"]);
        assert!(api.requests()[0].header("anthropic-beta").is_none());
    }

    #[tokio::test]
    async fn a_refused_key_is_reported_as_an_auth_error() {
        let api = FakeApi::start(vec![Reply::json(
            401,
            r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
        )])
        .await;
        let claude = Claude::new(&api.base_url, "sk-ant-bad").unwrap();
        let (tools, messages) = (json!([]), [json!({"role": "user", "content": "hi"})]);

        let err = claude.stream_turn(&request(&messages, &tools, false), &CancelToken::default(), |_| {}).await.unwrap_err();

        assert_eq!(err.kind, ErrorKind::Auth);
    }

    #[tokio::test]
    async fn reads_retry_after_from_a_rate_limit() {
        let api = FakeApi::start(vec![Reply::json(429, r#"{"error":{"type":"rate_limit_error","message":"slow"}}"#)
            .with_header("retry-after", "7")])
        .await;
        let claude = Claude::new(&api.base_url, "sk-ant-x").unwrap();
        let (tools, messages) = (json!([]), [json!({"role": "user", "content": "hi"})]);

        let err = claude.stream_turn(&request(&messages, &tools, false), &CancelToken::default(), |_| {}).await.unwrap_err();

        assert_eq!(err.kind, ErrorKind::RateLimited);
        assert_eq!(err.retry_after, Some(Duration::from_secs(7)));
    }

    #[tokio::test]
    async fn an_error_event_inside_the_stream_is_an_error() {
        let events = vec![
            r#"{"type":"message_start","message":{"usage":{"input_tokens":1}}}"#.to_string(),
            r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#.to_string(),
        ];
        let api = FakeApi::start(vec![Reply::sse(events)]).await;
        let claude = Claude::new(&api.base_url, "sk-ant-x").unwrap();
        let (tools, messages) = (json!([]), [json!({"role": "user", "content": "hi"})]);

        let err = claude.stream_turn(&request(&messages, &tools, false), &CancelToken::default(), |_| {}).await.unwrap_err();

        assert_eq!(err.kind, ErrorKind::Overloaded);
    }

    #[tokio::test]
    async fn a_stream_cut_short_is_a_network_error() {
        let events = vec![r#"{"type":"message_start","message":{"usage":{"input_tokens":1}}}"#.to_string()];
        let api = FakeApi::start(vec![Reply::sse(events)]).await;
        let claude = Claude::new(&api.base_url, "sk-ant-x").unwrap();
        let (tools, messages) = (json!([]), [json!({"role": "user", "content": "hi"})]);

        let err = claude.stream_turn(&request(&messages, &tools, false), &CancelToken::default(), |_| {}).await.unwrap_err();

        assert_eq!(err.kind, ErrorKind::Network);
    }

    #[tokio::test]
    async fn cancel_stops_a_request_the_server_never_answers() {
        let api = FakeApi::start(vec![Reply::silent()]).await;
        let claude = Claude::new(&api.base_url, "sk-ant-x").unwrap();
        let (tools, messages) = (json!([]), [json!({"role": "user", "content": "hi"})]);
        let cancel = CancelToken::default();
        let stopper = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            stopper.cancel();
        });
        let started = Instant::now();

        let err = claude.stream_turn(&request(&messages, &tools, false), &cancel, |_| {}).await.unwrap_err();

        assert_eq!(err.kind, ErrorKind::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn check_key_accepts_a_good_key_and_refuses_a_bad_one() {
        let api = FakeApi::start(vec![
            Reply::json(200, r#"{"id":"claude-opus-5-5"}"#),
            Reply::json(401, r#"{"error":{"type":"authentication_error","message":"no"}}"#),
        ])
        .await;
        let claude = Claude::new(&api.base_url, "sk-ant-x").unwrap();

        assert!(claude.check_key(Model::Opus).await.is_ok());
        assert_eq!(claude.check_key(Model::Opus).await.unwrap_err().kind, ErrorKind::Auth);
        assert_eq!(api.requests()[0].path, "/v1/models/claude-opus-5-5");
    }
    #[tokio::test]
    async fn a_key_without_the_first_model_is_accepted_if_the_other_works() {
        let api = FakeApi::start(vec![
            Reply::json(403, r#"{"error":{"type":"permission_error","message":"no opus"}}"#),
            Reply::json(200, r#"{"id":"claude-sonnet-5-5"}"#),
        ])
        .await;
        let claude = Claude::new(&api.base_url, "sk-ant-test").unwrap();

        claude.check_key_any_model().await.unwrap();

        let paths: Vec<String> = api.requests().iter().map(|r| r.path.clone()).collect();
        assert_eq!(paths, ["/v1/models/claude-opus-5-5", "/v1/models/claude-sonnet-5-5"]);
    }

    #[tokio::test]
    async fn a_refused_key_is_refused_without_trying_another_model() {
        let api = FakeApi::start(vec![Reply::json(401, r#"{"error":{"type":"authentication_error","message":"no"}}"#)]).await;
        let claude = Claude::new(&api.base_url, "sk-ant-test").unwrap();

        assert_eq!(claude.check_key_any_model().await.unwrap_err().kind, ErrorKind::Auth);
        assert_eq!(api.requests().len(), 1);
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed_with_the_key() {
        let api = FakeApi::start(vec![
            Reply::json(302, "").with_header("location", "/elsewhere"),
            Reply::json(200, "{}"),
        ])
        .await;
        let claude = Claude::new(&api.base_url, "sk-ant-test").unwrap();

        assert!(claude.check_key(Model::Opus).await.is_err());
        assert_eq!(api.requests().len(), 1);
    }
}
