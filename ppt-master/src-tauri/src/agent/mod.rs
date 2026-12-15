//! The loop that lets Claude build a deck: it asks the model, runs the tools the model calls,
//! sends the results back, and repeats until the model is done, the budget is spent, or the
//! user cancels.

pub mod prompt;
pub mod sandbox;
pub mod tools;

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cancel::{CancelToken, CANCELLED};
use crate::claude::sse::{Note, Turn};
use crate::claude::{describe, Claude, ErrorKind, Model, TurnRequest, Usage};
use crate::events::Emitter;
use crate::runner::run_blocking;
use tools::ToolEnv;

/// The stage name used for the AI's progress lines.
pub const STAGE_DESIGN: &str = "design";
const RETRY_LIMIT: u32 = 3;
/// A server may ask to wait longer than anyone would sit in front of a frozen window.
const MAX_RETRY_PAUSE: Duration = Duration::from_secs(60);
const NARRATION_CHARS: usize = 200;

pub struct AgentConfig {
    pub model: Model,
    pub system: String,
    /// The run stops when the estimated cost reaches this many dollars.
    pub max_cost_usd: f64,
    pub max_turns: usize,
    /// Pause before the first retry of a failed request; it doubles each time.
    pub retry_base: Duration,
    /// The run stops when it has lasted this long.
    pub max_duration: Duration,
    pub max_tokens: u32,
    pub effort: &'static str,
    /// The run stops when one request carries this many tokens: the model's memory is nearly full.
    pub max_context_tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    /// The model said it was done.
    Finished,
    BudgetReached,
    TurnLimit,
    TimeLimit,
    /// The conversation no longer fits in the model's memory.
    ContextFull,
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub ending: Ending,
    /// The model's last message.
    pub text: String,
    pub usage: Usage,
}

pub async fn run(
    claude: &Claude,
    config: &AgentConfig,
    env: &ToolEnv,
    first_message: &str,
    cancel: &CancelToken,
    emit: &Emitter,
) -> Result<Outcome, String> {
    let tool_defs = tools::definitions();
    let mut messages = vec![json!({"role": "user", "content": first_message})];
    let mut usage = Usage::default();
    let mut fallbacks = true;
    let mut last_text = String::new();
    let mut context_tokens = 0;
    let started = Instant::now();

    for _ in 0..config.max_turns {
        cancel.check()?;
        let early = if usage.cost(config.model) >= config.max_cost_usd {
            Some(Ending::BudgetReached)
        } else if started.elapsed() >= config.max_duration {
            Some(Ending::TimeLimit)
        } else if context_tokens >= config.max_context_tokens {
            Some(Ending::ContextFull)
        } else {
            None
        };
        if let Some(ending) = early {
            return Ok(Outcome { ending, text: last_text, usage });
        }
        let turn = ask(claude, config, &tool_defs, &messages, &mut fallbacks, cancel, emit).await?;
        context_tokens = turn.usage.total_tokens();
        usage = usage.plus(&turn.usage);
        emit.usage(&describe(&usage, config.model));

        let text = turn.text();
        if !text.trim().is_empty() {
            emit.log(STAGE_DESIGN, &one_line(&text));
            last_text = text;
        }
        let content = replayable_content(&turn);
        let has_content = !content.is_empty();
        if has_content {
            messages.push(json!({"role": "assistant", "content": content}));
        }

        match turn.stop_reason.as_deref() {
            Some("refusal") => return Err(refusal_message(&turn)),
            Some("model_context_window_exceeded") => {
                return Ok(Outcome { ending: Ending::ContextFull, text: last_text, usage });
            }
            Some("pause_turn") => continue,
            Some("tool_use" | "max_tokens") => {}
            _ => return Ok(Outcome { ending: Ending::Finished, text: last_text, usage }),
        }
        let results = answer_tool_calls(&turn, env, emit).await?;
        if !results.is_empty() {
            messages.push(json!({"role": "user", "content": results}));
        } else if has_content {
            // Cut off while writing text: let the model go on.
            messages.push(json!({"role": "user", "content": "Continue."}));
        }
        // With nothing usable in the answer, the same request is simply sent again.
    }
    Ok(Outcome { ending: Ending::TurnLimit, text: last_text, usage })
}

/// One request, with a few retries when the service is busy.
pub(crate) async fn ask(
    claude: &Claude,
    config: &AgentConfig,
    tool_defs: &Value,
    messages: &[Value],
    fallbacks: &mut bool,
    cancel: &CancelToken,
    emit: &Emitter,
) -> Result<Turn, String> {
    let mut attempt = 0;
    loop {
        let request = TurnRequest {
            model: config.model,
            system: &config.system,
            tools: tool_defs,
            messages,
            fallbacks: *fallbacks,
            max_tokens: config.max_tokens,
            effort: config.effort,
        };
        let result = claude
            .stream_turn(&request, cancel, |note| {
                if note == Note::ToolStart("write_file".to_string()) {
                    emit.log(STAGE_DESIGN, "Rédaction d'un fichier…");
                }
            })
            .await;
        let error = match result {
            Ok(turn) => return Ok(turn),
            Err(e) => e,
        };
        if error.kind == ErrorKind::Cancelled {
            return Err(CANCELLED.to_string());
        }
        if *fallbacks && error.rejects_fallbacks() {
            // The safety net is optional: carry on without it.
            *fallbacks = false;
            continue;
        }
        if !error.is_retryable() || attempt >= RETRY_LIMIT {
            return Err(error.message);
        }
        let pause = retry_pause(error.retry_after, config.retry_base, attempt);
        attempt += 1;
        emit.log(STAGE_DESIGN, &format!("{} Nouvelle tentative dans {} s…", error.message, pause.as_secs().max(1)));
        wait(pause, cancel).await?;
    }
}

fn retry_pause(asked: Option<Duration>, base: Duration, attempt: u32) -> Duration {
    asked.unwrap_or(base * 2u32.pow(attempt)).min(MAX_RETRY_PAUSE)
}

/// The answer as it is sent back to the model: unchanged, except that an answer cut off by the
/// length limit loses what was left unfinished at its end (a reasoning block without its
/// signature, an empty text), which the API would refuse.
pub(crate) fn replayable_content(turn: &Turn) -> Vec<Value> {
    let mut content = turn.content.clone();
    if turn.stop_reason.as_deref() != Some("max_tokens") {
        return content;
    }
    while let Some(last) = content.last() {
        let is_empty = |key: &str| last[key].as_str().unwrap_or_default().trim().is_empty();
        let unfinished = match last["type"].as_str() {
            Some("thinking") => is_empty("signature"),
            Some("text") => is_empty("text"),
            _ => false,
        };
        if !unfinished {
            break;
        }
        content.pop();
    }
    content
}

async fn wait(pause: Duration, cancel: &CancelToken) -> Result<(), String> {
    let slice = Duration::from_millis(100);
    let mut left = pause;
    while !left.is_zero() {
        cancel.check()?;
        let step = left.min(slice);
        tokio::time::sleep(step).await;
        left -= step;
    }
    cancel.check()
}

/// Runs every tool call of a turn and builds the `tool_result` blocks to send back.
async fn answer_tool_calls(turn: &Turn, env: &ToolEnv, emit: &Emitter) -> Result<Vec<Value>, String> {
    let cut_off = turn.stop_reason.as_deref() == Some("max_tokens");
    let mut results = Vec::new();
    for call in turn.tool_uses() {
        let id = call["id"].as_str().unwrap_or_default().to_string();
        let name = call["name"].as_str().unwrap_or_default().to_string();
        let outcome = if let Some(raw) = turn.invalid_inputs.get(&id) {
            Err(json!({"INVALID_JSON": raw}).to_string())
        } else if cut_off {
            Err("Your answer was cut off before this call was complete. Retry with smaller files.".to_string())
        } else {
            emit.log(STAGE_DESIGN, &describe_call(&name, &call["input"]));
            let (tool_env, input, tool_name) = (env.clone(), call["input"].clone(), name.clone());
            match run_blocking(move || Ok(tools::execute(&tool_env, &tool_name, &input))).await? {
                Err(e) if e == CANCELLED => return Err(e),
                outcome => outcome,
            }
        };
        results.push(match outcome {
            Ok(content) => json!({"type": "tool_result", "tool_use_id": id, "content": content}),
            Err(content) => json!({"type": "tool_result", "tool_use_id": id, "content": content, "is_error": true}),
        });
    }
    Ok(results)
}

/// What the user reads for one tool call.
fn describe_call(name: &str, input: &Value) -> String {
    let file = |key: &str| {
        let path = input[key].as_str().unwrap_or_default();
        Path::new(path).file_name().map_or(path.to_string(), |n| n.to_string_lossy().into_owned())
    };
    match name {
        "read_file" => format!("Lecture : {}", file("path")),
        "write_file" if input["path"].as_str().is_some_and(|p| p.contains("svg_output")) => {
            format!("Page écrite : {}", file("path"))
        }
        "write_file" => format!("Écriture : {}", file("path")),
        "list_dir" => format!("Exploration : {}", file("path")),
        "run_script" => format!("Outil : {}", file("script")),
        other => other.to_string(),
    }
}

/// The first non-empty line of the model's text, shortened for the progress list.
fn one_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    if line.chars().count() <= NARRATION_CHARS {
        return line.to_string();
    }
    let cut: String = line.chars().take(NARRATION_CHARS).collect();
    format!("{cut}…")
}

fn refusal_message(turn: &Turn) -> String {
    let category = turn.stop_details.as_ref().and_then(|d| d["category"].as_str()).unwrap_or("inconnue");
    format!("Claude a refusé de traiter cette demande (catégorie : {category}). Reformulez le sujet ou changez les documents.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::{AGENT_EFFORT, AGENT_MAX_TOKENS};
    use crate::fakeapi::{text_events, tool_events, turn_events, Block, FakeApi, Reply};
    use crate::events::{EventKind, JobEvent};
    use std::sync::{Arc, Mutex};

    struct Fixture {
        _tmp: tempfile::TempDir,
        env: ToolEnv,
        logs: Arc<Mutex<Vec<JobEvent>>>,
        emit: Emitter,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        std::fs::create_dir_all(root.join("skill/scripts")).unwrap();
        let sandbox = sandbox::Sandbox::new(&root.join("work"), &root.join("skill")).unwrap();
        let env = ToolEnv::new(sandbox, "python3", CancelToken::default());
        let logs = Arc::new(Mutex::new(Vec::new()));
        let sink = logs.clone();
        let emit = Emitter::new("deck", Arc::new(move |e| sink.lock().unwrap().push(e)));
        Fixture { _tmp: tmp, env, logs, emit }
    }

    fn config() -> AgentConfig {
        AgentConfig {
            model: Model::Opus,
            system: "system".into(),
            max_cost_usd: 10.0,
            max_turns: 20,
            retry_base: Duration::from_millis(10),
            max_duration: Duration::from_secs(3600),
            max_context_tokens: 900_000,
            max_tokens: AGENT_MAX_TOKENS,
            effort: AGENT_EFFORT,
        }
    }

    async fn go(f: &Fixture, api: &FakeApi, config: &AgentConfig) -> Result<Outcome, String> {
        let claude = Claude::new(&api.base_url, "sk-ant-test").unwrap();
        run(&claude, config, &f.env, "make a deck", &f.env.cancel, &f.emit).await
    }

    #[tokio::test]
    async fn a_plain_answer_finishes_the_run() {
        let f = fixture();
        let api = FakeApi::start(vec![Reply::sse(text_events("Voilà", 100, 10))]).await;

        let outcome = go(&f, &api, &config()).await.unwrap();

        assert_eq!(outcome.ending, Ending::Finished);
        assert_eq!(outcome.text, "Voilà");
        assert_eq!(outcome.usage.output, 10);
    }

    #[tokio::test]
    async fn runs_tools_and_sends_the_results_back_with_the_assistant_turn_unchanged() {
        let f = fixture();
        let first = turn_events(
            &[
                Block::Thinking("SIG".into()),
                Block::Tool { id: "t1".into(), name: "write_file".into(), raw_json: json!({"path": "p/svg_output/01.svg", "content": "<svg/>"}).to_string() },
                Block::Tool { id: "t2".into(), name: "list_dir".into(), raw_json: json!({"path": "p"}).to_string() },
            ],
            "tool_use",
            100,
            30,
        );
        let api = FakeApi::start(vec![Reply::sse(first), Reply::sse(text_events("Terminé", 150, 5))]).await;

        let outcome = go(&f, &api, &config()).await.unwrap();

        assert_eq!(outcome.ending, Ending::Finished);
        assert!(f.env.sandbox.workspace().join("p/svg_output/01.svg").is_file(), "the file was written");
        let second = api.requests()[1].json();
        let messages = second["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"][0], json!({"type": "thinking", "thinking": "", "signature": "SIG"}));
        assert_eq!(messages[1]["content"][1]["input"]["path"], "p/svg_output/01.svg");
        let results = messages[2]["content"].as_array().unwrap();
        assert_eq!(results.len(), 2, "one result per call, in one message");
        assert_eq!(results[0]["tool_use_id"], "t1");
        assert_eq!(results[1]["tool_use_id"], "t2");
        assert!(results[0].get("is_error").is_none());
        let logs: Vec<String> = f.logs.lock().unwrap().iter().filter(|e| e.kind == EventKind::Log).map(|e| e.message.clone()).collect();
        assert!(logs.contains(&"Page écrite : 01.svg".to_string()), "{logs:?}");
    }

    #[tokio::test]
    async fn a_tool_error_is_given_to_the_model_not_raised() {
        let f = fixture();
        let calls = [("t1", "write_file", json!({"path": "../escape.txt", "content": "x"}))];
        let api = FakeApi::start(vec![Reply::sse(tool_events(&calls, 10, 5)), Reply::sse(text_events("ok", 10, 5))]).await;

        let outcome = go(&f, &api, &config()).await.unwrap();

        assert_eq!(outcome.ending, Ending::Finished);
        let result = &api.requests()[1].json()["messages"][2]["content"][0];
        assert_eq!(result["is_error"], true);
        assert!(result["content"].as_str().unwrap().contains("Accès refusé") || result["content"].as_str().unwrap().contains("invalide"));
        assert!(!f.env.sandbox.workspace().parent().unwrap().join("escape.txt").exists());
    }

    #[tokio::test]
    async fn broken_tool_arguments_are_returned_as_invalid_json() {
        let f = fixture();
        let broken = turn_events(
            &[Block::Tool { id: "t1".into(), name: "write_file".into(), raw_json: r#"{"path":"a.svg","content":"<sv"#.into() }],
            "tool_use",
            10,
            5,
        );
        let api = FakeApi::start(vec![Reply::sse(broken), Reply::sse(text_events("ok", 10, 5))]).await;

        go(&f, &api, &config()).await.unwrap();

        let result = &api.requests()[1].json()["messages"][2]["content"][0];
        assert_eq!(result["is_error"], true);
        assert!(result["content"].as_str().unwrap().contains("INVALID_JSON"));
        assert!(!f.env.sandbox.workspace().join("a.svg").exists(), "nothing is written from broken input");
    }

    #[tokio::test]
    async fn calls_cut_off_by_the_token_limit_are_not_run() {
        let f = fixture();
        let cut = turn_events(
            &[Block::Tool { id: "t1".into(), name: "write_file".into(), raw_json: json!({"path": "a.svg", "content": "<svg/>"}).to_string() }],
            "max_tokens",
            10,
            5,
        );
        let api = FakeApi::start(vec![Reply::sse(cut), Reply::sse(text_events("ok", 10, 5))]).await;

        go(&f, &api, &config()).await.unwrap();

        assert!(!f.env.sandbox.workspace().join("a.svg").exists());
        assert_eq!(api.requests()[1].json()["messages"][2]["content"][0]["is_error"], true);
    }

    #[tokio::test]
    async fn stops_when_the_budget_is_reached() {
        let f = fixture();
        let calls = [("t1", "list_dir", json!({"path": "."}))];
        // 1 million output tokens cost $20: far above a $1 budget.
        let api = FakeApi::start(vec![Reply::sse(tool_events(&calls, 10, 1_000_000)), Reply::sse(text_events("never", 1, 1))]).await;
        let config = AgentConfig { max_cost_usd: 1.0, ..config() };

        let outcome = go(&f, &api, &config).await.unwrap();

        assert_eq!(outcome.ending, Ending::BudgetReached);
        assert_eq!(api.requests().len(), 1);
    }

    #[tokio::test]
    async fn stops_after_the_turn_limit() {
        let f = fixture();
        let calls = [("t1", "list_dir", json!({"path": "."}))];
        let replies = (0..5).map(|_| Reply::sse(tool_events(&calls, 1, 1))).collect();
        let api = FakeApi::start(replies).await;
        let config = AgentConfig { max_turns: 3, ..config() };

        let outcome = go(&f, &api, &config).await.unwrap();

        assert_eq!(outcome.ending, Ending::TurnLimit);
        assert_eq!(api.requests().len(), 3);
    }

    #[tokio::test]
    async fn retries_when_the_service_is_overloaded() {
        let f = fixture();
        let api = FakeApi::start(vec![
            Reply::json(529, r#"{"error":{"type":"overloaded_error","message":"busy"}}"#),
            Reply::sse(text_events("ok", 1, 1)),
        ])
        .await;

        let outcome = go(&f, &api, &config()).await.unwrap();

        assert_eq!(outcome.ending, Ending::Finished);
        assert_eq!(api.requests().len(), 2);
    }

    #[tokio::test]
    async fn gives_up_after_the_retry_limit() {
        let f = fixture();
        let replies = (0..6).map(|_| Reply::json(529, r#"{"error":{"type":"overloaded_error","message":"busy"}}"#)).collect();
        let api = FakeApi::start(replies).await;

        let err = go(&f, &api, &config()).await.unwrap_err();

        assert!(err.contains("surchargé"), "{err}");
        assert_eq!(api.requests().len(), 4, "the first try and three retries");
    }

    #[tokio::test]
    async fn a_refused_key_is_not_retried() {
        let f = fixture();
        let api = FakeApi::start(vec![Reply::json(401, r#"{"error":{"type":"authentication_error","message":"no"}}"#)]).await;

        let err = go(&f, &api, &config()).await.unwrap_err();

        assert!(err.contains("clé API"), "{err}");
        assert_eq!(api.requests().len(), 1);
    }

    #[tokio::test]
    async fn drops_the_fallback_option_when_the_api_rejects_it() {
        let f = fixture();
        let api = FakeApi::start(vec![
            Reply::json(400, r#"{"error":{"type":"invalid_request_error","message":"fallbacks: unknown field"}}"#),
            Reply::sse(text_events("ok", 1, 1)),
            Reply::sse(text_events("unused", 1, 1)),
        ])
        .await;

        go(&f, &api, &config()).await.unwrap();

        let seen = api.requests();
        assert_eq!(seen[0].json()["fallbacks"], "default");
        assert!(seen[1].json().get("fallbacks").is_none());
        assert!(seen[1].header("anthropic-beta").is_none());
    }

    #[tokio::test]
    async fn a_refusal_ends_the_run_with_a_clear_message() {
        let f = fixture();
        let refused = vec![
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 1}}}).to_string(),
            json!({"type": "message_delta", "delta": {"stop_reason": "refusal", "stop_details": {"type": "refusal", "category": "cyber"}}, "usage": {"output_tokens": 1}}).to_string(),
            json!({"type": "message_stop"}).to_string(),
        ];
        let api = FakeApi::start(vec![Reply::sse(refused)]).await;

        let err = go(&f, &api, &config()).await.unwrap_err();

        assert!(err.contains("refusé") && err.contains("cyber"), "{err}");
    }

    #[tokio::test]
    async fn cancel_ends_the_run_while_waiting_for_the_model() {
        let f = fixture();
        let api = FakeApi::start(vec![Reply::silent()]).await;
        let stopper = f.env.cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            stopper.cancel();
        });

        let err = go(&f, &api, &config()).await.unwrap_err();

        assert_eq!(err, CANCELLED);
    }

    #[tokio::test]
    async fn reports_the_running_cost() {
        let f = fixture();
        let api = FakeApi::start(vec![Reply::sse(text_events("ok", 1_000_000, 0))]).await;

        go(&f, &api, &config()).await.unwrap();

        let usage: Vec<String> = f.logs.lock().unwrap().iter().filter(|e| e.kind == EventKind::Usage).map(|e| e.message.clone()).collect();
        assert_eq!(usage, vec!["≈ 4,00 $ · 1000 k tokens"]);
    }

    #[tokio::test]
    async fn stops_when_the_time_is_up() {
        let f = fixture();
        let api = FakeApi::start(vec![Reply::sse(text_events("never", 1, 1))]).await;
        let config = AgentConfig { max_duration: Duration::ZERO, ..config() };

        let outcome = go(&f, &api, &config).await.unwrap();

        assert_eq!(outcome.ending, Ending::TimeLimit);
        assert!(api.requests().is_empty());
    }

    #[tokio::test]
    async fn stops_before_the_models_memory_overflows() {
        let f = fixture();
        let calls = [("t1", "list_dir", json!({"path": "."}))];
        let api = FakeApi::start(vec![Reply::sse(tool_events(&calls, 950_000, 10)), Reply::sse(text_events("never", 1, 1))]).await;

        let outcome = go(&f, &api, &config()).await.unwrap();

        assert_eq!(outcome.ending, Ending::ContextFull);
        assert_eq!(api.requests().len(), 1);
    }

    #[tokio::test]
    async fn a_full_memory_reported_by_the_api_is_not_a_normal_finish() {
        let f = fixture();
        let events = turn_events(&[Block::Text("à moitié".into())], "model_context_window_exceeded", 10, 5);
        let api = FakeApi::start(vec![Reply::sse(events)]).await;

        let outcome = go(&f, &api, &config()).await.unwrap();

        assert_eq!(outcome.ending, Ending::ContextFull);
    }

    #[tokio::test]
    async fn an_answer_cut_off_inside_its_reasoning_is_not_sent_back_broken() {
        let f = fixture();
        // A reasoning block with no signature: the length limit hit before it was complete.
        let cut = turn_events(&[Block::Text("Je commence.".into()), Block::Thinking(String::new())], "max_tokens", 10, 5);
        let only_reasoning = turn_events(&[Block::Thinking(String::new())], "max_tokens", 10, 5);
        let api = FakeApi::start(vec![Reply::sse(cut), Reply::sse(only_reasoning), Reply::sse(text_events("ok", 10, 5))]).await;

        let outcome = go(&f, &api, &config()).await.unwrap();

        assert_eq!(outcome.ending, Ending::Finished);
        let seen = api.requests();
        let second = seen[1].json();
        let messages = second["messages"].as_array().unwrap();
        assert_eq!(messages[1]["content"], json!([{"type": "text", "text": "Je commence."}]));
        assert_eq!(messages[2]["content"], "Continue.");
        // Nothing usable in the second answer: the third request is the second one again.
        assert_eq!(seen[2].json()["messages"], second["messages"]);
    }

    #[test]
    fn a_server_cannot_make_the_window_wait_for_an_hour() {
        let base = Duration::from_secs(2);

        assert_eq!(retry_pause(Some(Duration::from_secs(3600)), base, 0), MAX_RETRY_PAUSE);
        assert_eq!(retry_pause(Some(Duration::from_secs(5)), base, 0), Duration::from_secs(5));
        assert_eq!(retry_pause(None, base, 2), Duration::from_secs(8));
    }

    #[test]
    fn narration_is_shortened_to_one_line() {
        assert_eq!(one_line("\n\n  Première ligne  \nSeconde"), "Première ligne");
        let long = "a".repeat(500);
        assert_eq!(one_line(&long).chars().count(), NARRATION_CHARS + 1);
    }

    #[test]
    fn describes_calls_in_french() {
        assert_eq!(describe_call("read_file", &json!({"path": "/x/y/routing.md"})), "Lecture : routing.md");
        assert_eq!(describe_call("write_file", &json!({"path": "p/svg_output/03.svg"})), "Page écrite : 03.svg");
        assert_eq!(describe_call("write_file", &json!({"path": "p/notes/total.md"})), "Écriture : total.md");
        assert_eq!(describe_call("run_script", &json!({"script": "finalize_svg.py"})), "Outil : finalize_svg.py");
    }
}
