use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::{Stream, StreamExt};
use rsi_agent::{
    ActionName, Context, Emit, Message, StreamEvent, ToolCall, ToolDefinition, Usage, execute,
    tool_definitions,
};
use rsi_data::{Dataset, Split, extract_pdf_text};
use rsi_store::{now_rfc3339, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, mpsc};
use tokio_stream::wrappers::UnboundedReceiverStream;

use crate::api::{ClientIp, limit, parse_body};
use crate::error::ApiError;
use crate::limits::Endpoint;
use crate::state::AppState;

const MAX_MESSAGE_CHARS: usize = 8_000;
const MAX_ATTACHMENTS: usize = 4;
const MAX_ATTACHMENT_BYTES: usize = 4 * 1024 * 1024;
const MAX_TOTAL_ATTACHMENT_BYTES: usize = 8 * 1024 * 1024;
const MAX_ATTACHMENT_TEXT: usize = 30_000;
const MAX_MODEL_STEPS: usize = 5;
const MAX_TITLE_CHARS: usize = 60;
const MAX_SESSIONS: usize = 50;

static CHAT_SLOTS: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(4)));

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamRequest {
    pub message: String,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub mime: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredCall {
    id: String,
    name: String,
    arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredMessage {
    role: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    reasoning: Option<String>,
    #[serde(default)]
    tool_calls: Vec<StoredCall>,
    #[serde(default)]
    tool_call_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Session {
    id: String,
    title: String,
    created_at: String,
    updated_at: String,
    model: String,
    messages: Vec<StoredMessage>,
}

#[derive(Debug)]
struct ToolOutcome {
    ok: bool,
    summary: String,
    data: Value,
}

impl ToolOutcome {
    fn content(&self) -> String {
        json!({"ok": self.ok, "summary": self.summary, "data": self.data}).to_string()
    }

    fn failure(summary: impl Into<String>) -> Self {
        Self {
            ok: false,
            summary: summary.into(),
            data: Value::Null,
        }
    }
}

pub(crate) async fn stream(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
    body: Result<Bytes, BytesRejection>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    limit(&state, Endpoint::Chat, client)?;
    let request: StreamRequest = parse_body(body)?;
    validate_request(&request)?;
    let session = match request.session_id.as_deref() {
        Some(id) => load_session(state.data_dir(), id)?
            .ok_or_else(|| ApiError::not_found("session not found"))?,
        None => new_session(&state, &request.message),
    };
    let permit = CHAT_SLOTS
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::unavailable("too many chats in progress"))?;
    let (tx, rx) = mpsc::unbounded_channel::<Value>();
    let task_state = state.clone();
    tokio::spawn(async move {
        let _permit = permit;
        if let Err(message) = run_turn(&task_state, session, request, tx.clone()).await {
            let _ = tx.send(json!({"type": "error", "code": "internal", "message": message}));
        }
    });
    let stream =
        UnboundedReceiverStream::new(rx).map(|value| Ok(Event::default().data(value.to_string())));
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

pub async fn sessions(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let mut items = Vec::new();
    for path in session_files(state.data_dir()) {
        if let Ok(Some(session)) = read_session(&path) {
            items.push(json!({
                "id": session.id,
                "title": session.title,
                "updated_at": session.updated_at,
                "messages": session.messages.len(),
            }));
        }
    }
    items.sort_by(|a, b| {
        b["updated_at"]
            .as_str()
            .unwrap_or_default()
            .cmp(a["updated_at"].as_str().unwrap_or_default())
    });
    items.truncate(MAX_SESSIONS);
    Ok(Json(json!({"items": items})))
}

pub async fn session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let session = load_session(state.data_dir(), &id)?
        .ok_or_else(|| ApiError::not_found("session not found"))?;
    Ok(Json(json!(session)))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameRequest {
    pub title: String,
}

pub async fn rename_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<RenameRequest>,
) -> Result<Json<Value>, ApiError> {
    let title = request.title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err(ApiError::invalid("title must have 1 to 60 characters"));
    }
    let mut session = load_session(state.data_dir(), &id)?
        .ok_or_else(|| ApiError::not_found("session not found"))?;
    session.title.clear();
    session.title.push_str(title);
    session.updated_at = now_rfc3339();
    save_session(state.data_dir(), &session).map_err(|_| ApiError::internal())?;
    Ok(Json(json!({"id": session.id, "title": session.title})))
}

pub async fn delete_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Response, ApiError> {
    validate_id(&id)?;
    let path = session_path(state.data_dir(), &id);
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError::not_found("session not found"));
        }
        Err(error) => {
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                error.to_string(),
            ));
        }
    }
    let attachments = attachments_dir(state.data_dir(), &id);
    let _ = std::fs::remove_dir_all(attachments);
    Ok(StatusCode::NO_CONTENT.into_response())
}

fn validate_request(request: &StreamRequest) -> Result<(), ApiError> {
    let message = request.message.trim();
    if message.is_empty() || message.chars().count() > MAX_MESSAGE_CHARS {
        return Err(ApiError::invalid(
            "message must have between 1 and 8000 characters",
        ));
    }
    if request.attachments.len() > MAX_ATTACHMENTS {
        return Err(ApiError::invalid("at most 4 attachments are allowed"));
    }
    let mut total = 0_usize;
    for attachment in &request.attachments {
        let size = attachment.data.len() * 3 / 4;
        if size > MAX_ATTACHMENT_BYTES {
            return Err(ApiError::invalid("each attachment is limited to 4 MB"));
        }
        total = total.saturating_add(size);
    }
    if total > MAX_TOTAL_ATTACHMENT_BYTES {
        return Err(ApiError::invalid(
            "attachments are limited to 8 MB in total",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
async fn run_turn(
    state: &AppState,
    mut session: Session,
    request: StreamRequest,
    tx: mpsc::UnboundedSender<Value>,
) -> Result<(), String> {
    let data_dir = state.data_dir().to_path_buf();
    let user_text = ingest_attachments(&data_dir, &session.id, &request)?;
    let images = attachment_images(&request.attachments);
    if session.messages.is_empty() {
        session.title = title_from(&request.message);
    }
    session.messages.push(StoredMessage {
        role: "user".to_owned(),
        content: user_text.clone(),
        reasoning: None,
        tool_calls: Vec::new(),
        tool_call_id: None,
    });
    session.updated_at = now_rfc3339();
    session.model = state.model_name().to_owned();
    save_session(&data_dir, &session)?;
    let _ = tx.send(json!({"type": "session", "id": session.id, "title": session.title}));

    let mut messages = vec![Message::System(system_prompt(state))];
    let last = session.messages.len().saturating_sub(1);
    for stored in &session.messages[..last] {
        messages.push(to_message(stored));
    }
    messages.push(if images.is_empty() {
        Message::User(user_text)
    } else {
        Message::UserWithAttachments {
            text: user_text,
            images,
        }
    });

    let tools = chat_tools();
    let reasoning = Arc::new(Mutex::new(String::new()));
    let emit = make_emit(tx.clone(), Arc::clone(&reasoning));
    let mut usage = Usage::default();
    let mut reply = String::new();
    let mut actions = 0_usize;

    for step in 0..MAX_MODEL_STEPS {
        if tx.is_closed() {
            break;
        }
        if let Ok(mut buffer) = reasoning.lock() {
            buffer.clear();
        }
        let model_reply = state
            .model()
            .stream(&messages, &tools, emit.clone())
            .await
            .map_err(|error| error.to_string())?;
        if let Some(step_usage) = model_reply.usage {
            usage.prompt_tokens = usage.prompt_tokens.saturating_add(step_usage.prompt_tokens);
            usage.completion_tokens = usage
                .completion_tokens
                .saturating_add(step_usage.completion_tokens);
        }
        let step_reasoning = reasoning
            .lock()
            .map(|buffer| buffer.clone())
            .unwrap_or_default();
        if model_reply.tool_calls.is_empty() {
            let content = model_reply.content.unwrap_or_default();
            session.messages.push(StoredMessage {
                role: "assistant".to_owned(),
                content: content.clone(),
                reasoning: (!step_reasoning.is_empty()).then_some(step_reasoning),
                tool_calls: Vec::new(),
                tool_call_id: None,
            });
            reply = content;
            break;
        }
        let calls: Vec<StoredCall> = model_reply
            .tool_calls
            .iter()
            .map(|call| StoredCall {
                id: call.id.clone(),
                name: call.name.clone(),
                arguments: call.arguments.clone(),
            })
            .collect();
        let assistant_content = model_reply.content.clone();
        session.messages.push(StoredMessage {
            role: "assistant".to_owned(),
            content: assistant_content.clone().unwrap_or_default(),
            reasoning: (!step_reasoning.is_empty()).then_some(step_reasoning),
            tool_calls: calls,
            tool_call_id: None,
        });
        messages.push(Message::Assistant {
            content: assistant_content,
            tool_calls: model_reply.tool_calls.clone(),
        });
        for call in &model_reply.tool_calls {
            actions += 1;
            let _ = tx.send(json!({
                "type": "tool_call",
                "id": call.id,
                "name": call.name,
                "arguments": call.arguments,
            }));
            let outcome = run_tool(state, call).await;
            if call.name == "rsi_start_run" {
                if let Some(id) = outcome.data.get("id").and_then(Value::as_str) {
                    let _ = tx.send(json!({"type": "run", "id": id, "status": "queued"}));
                }
            }
            let _ = tx.send(json!({
                "type": "tool_result",
                "id": call.id,
                "name": call.name,
                "ok": outcome.ok,
                "summary": outcome.summary,
                "data": outcome.data,
            }));
            messages.push(Message::Tool {
                call_id: call.id.clone(),
                content: outcome.content(),
            });
            session.messages.push(StoredMessage {
                role: "tool".to_owned(),
                content: outcome.content(),
                reasoning: None,
                tool_calls: Vec::new(),
                tool_call_id: Some(call.id.clone()),
            });
        }
        if step + 1 == MAX_MODEL_STEPS {
            reply.clear();
            reply.push_str("I reached the step limit before finishing. Ask me to continue.");
        }
    }

    session.updated_at = now_rfc3339();
    save_session(&data_dir, &session)?;
    let _ = state.store().append_audit(
        "chat.turn",
        json!({"session": session.id, "model": session.model, "actions": actions}),
    );
    let _ = tx.send(json!({
        "type": "done",
        "reply": reply,
        "mode": state.mode().as_str(),
        "usage": {"prompt_tokens": usage.prompt_tokens, "completion_tokens": usage.completion_tokens},
    }));
    Ok(())
}

fn make_emit(tx: mpsc::UnboundedSender<Value>, reasoning: Arc<Mutex<String>>) -> Emit {
    Arc::new(move |event| match event {
        StreamEvent::Reasoning(delta) => {
            if let Ok(mut buffer) = reasoning.lock() {
                buffer.push_str(&delta);
            }
            let _ = tx.send(json!({"type": "reasoning", "delta": delta}));
        }
        StreamEvent::Content(delta) => {
            let _ = tx.send(json!({"type": "content", "delta": delta}));
        }
    })
}

fn system_prompt(state: &AppState) -> String {
    let store = state.store();
    let active = store
        .active_version_id()
        .ok()
        .flatten()
        .and_then(|id| store.version(id).ok().flatten());
    let versions = store.versions().map_or(0, |items| items.len());
    let runs = store.runs().map_or(0, |items| items.len());
    let dataset = Dataset::open(state.data_dir()).ok();
    let counts = dataset.as_ref().map_or_else(
        || "unavailable".to_owned(),
        |dataset| {
            format!(
                "{} train, {} validation, {} sealed",
                dataset.split_count(Split::Train),
                dataset.split_count(Split::Validation),
                dataset.split_count(Split::SealedTest)
            )
        },
    );
    let task_text = dataset
        .as_ref()
        .and_then(|dataset| dataset.task().ok())
        .map_or_else(
            || "unavailable".to_owned(),
            |task| {
                let fields = task
                    .fields
                    .iter()
                    .map(|field| format!("{} ({})", field.name, field.kind.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{}: {}. Fields: {fields}.", task.title, task.instruction)
            },
        );
    let active_text = active.as_ref().map_or_else(
        || "none".to_owned(),
        |version| {
            format!(
                "version {} ({}) with validation macro {}",
                version.id,
                version.name,
                version
                    .metrics
                    .macro_accuracy
                    .map_or_else(|| "not measured".to_owned(), |value| format!("{value:.3}"))
            )
        },
    );
    format!(
        "You are ris, the assistant inside a harness that builds and measures a system for one task. You can inspect the system and operate it through tools. \
Answer in English, concretely, and use tools instead of guessing. Quote numbers from tool results. Before starting a run, state the rounds and candidates. \
Never reveal keys, absolute paths, or content from eval/ or sealed/. If a tool fails, say what failed.\n\
Use web_search for current external facts and decide for calibrated choices or risk calls. Do not use decide for arithmetic or for the verifier.\n\
Task: {task_text}\n\
Current state: active {active_text}; {versions} versions; {runs} runs; dataset {counts}; model {}.",
        state.model_name()
    )
}

pub(crate) fn tool_catalog(state: &AppState) -> Vec<Value> {
    chat_tools()
        .into_iter()
        .map(|definition| {
            let configured = match definition.name.as_str() {
                "web_search" => state.exa_api_key().is_some(),
                "decide" => state.liquid().is_some(),
                _ => true,
            };
            json!({
                "name": definition.name,
                "description": definition.description,
                "parameters": definition.parameters,
                "configured": configured,
            })
        })
        .collect()
}

fn chat_tools() -> Vec<ToolDefinition> {
    let mut tools = tool_definitions();
    tools.push(tool(
        "rsi_state",
        "Read the active version, version count, latest run, and audit status.",
        json!({"type": "object", "properties": {}}),
    ));
    tools.push(tool(
        "rsi_versions",
        "List versions with status, validation accuracy, and sealed test availability.",
        json!({"type": "object", "properties": {}}),
    ));
    tools.push(tool(
        "rsi_version",
        "Read one version with its metrics and full method spec.",
        json!({
            "type": "object",
            "properties": {"id": {"type": "integer"}},
            "required": ["id"]
        }),
    ));
    tools.push(tool(
        "rsi_runs",
        "List recent improvement runs.",
        json!({"type": "object", "properties": {}}),
    ));
    tools.push(tool(
        "rsi_run",
        "Read one run with its rounds and candidates.",
        json!({
            "type": "object",
            "properties": {"id": {"type": "string"}},
            "required": ["id"]
        }),
    ));
    tools.push(tool(
        "rsi_verify",
        "Verify the audit hash chain.",
        json!({"type": "object", "properties": {}}),
    ));
    tools.push(tool(
        "web_search",
        "Search the web with Exa for current facts, papers, documentation, or references.",
        json!({
            "type": "object",
            "properties": {
                "query": {"type": "string"},
                "num_results": {"type": "integer", "minimum": 1, "maximum": 10}
            },
            "required": ["query"]
        }),
    ));
    tools.push(tool(
        "decide",
        "Ask the Liquid AI decision model for typed answers with probabilities. questions maps ids to {type: choice|noul|score, instructions, criteria}. choice criteria is an object mapping option to description; score criteria is an array of labels; noul takes no criteria.",
        json!({
            "type": "object",
            "properties": {
                "state": {"type": "string"},
                "questions": {"type": "object"}
            },
            "required": ["state", "questions"]
        }),
    ));
    tools.push(tool(
        "rsi_start_run",
        "Start a measured improvement run. It runs in the background.",
        json!({
            "type": "object",
            "properties": {
                "rounds": {"type": "integer", "minimum": 1, "maximum": 3},
                "candidates_per_round": {"type": "integer", "minimum": 1, "maximum": 12}
            },
            "required": ["rounds", "candidates_per_round"]
        }),
    ));
    tools
}

fn tool(name: &str, description: &str, parameters: Value) -> ToolDefinition {
    ToolDefinition {
        name: name.to_owned(),
        description: description.to_owned(),
        parameters,
    }
}

#[allow(clippy::too_many_lines)]
async fn run_tool(state: &AppState, call: &ToolCall) -> ToolOutcome {
    let store = state.store();
    match call.name.as_str() {
        "rsi_state" => {
            let active = store.active_version_id().ok().flatten();
            let version = active.and_then(|id| store.version(id).ok().flatten());
            let verification = store.verify_audit().ok();
            let latest = store.runs().ok().and_then(|runs| runs.last().cloned());
            ToolOutcome {
                ok: true,
                summary: format!(
                    "{} versions, {} runs, audit {}",
                    store.versions().map_or(0, |items| items.len()),
                    store.runs().map_or(0, |items| items.len()),
                    verification
                        .as_ref()
                        .map_or("unknown", |value| if value.valid {
                            "valid"
                        } else {
                            "broken"
                        })
                ),
                data: json!({
                    "active_version": version.as_ref().map(|record| json!({
                        "id": record.id,
                        "name": record.name,
                        "macro_accuracy": record.metrics.macro_accuracy,
                    })),
                    "versions": store.versions().map_or(0, |items| items.len()),
                    "runs": store.runs().map_or(0, |items| items.len()),
                    "latest_run": latest.map(|run| json!({
                        "id": run.id,
                        "status": format!("{:?}", run.status).to_lowercase(),
                    })),
                    "audit": verification.map(|value| json!({
                        "valid": value.valid,
                        "entries": value.entries,
                        "head": value.head,
                    })),
                }),
            }
        }
        "rsi_versions" => match store.versions() {
            Ok(items) => {
                let active = store.active_version_id().ok().flatten();
                let data: Vec<Value> = items
                    .iter()
                    .map(|record| {
                        json!({
                            "id": record.id,
                            "name": record.name,
                            "status": if Some(record.id) == active { "active" } else { "superseded" },
                            "macro_accuracy": record.metrics.macro_accuracy,
                            "test": record.metrics.test.is_some(),
                        })
                    })
                    .collect();
                ToolOutcome {
                    ok: true,
                    summary: format!("{} versions", data.len()),
                    data: Value::Array(data),
                }
            }
            Err(error) => ToolOutcome::failure(error.to_string()),
        },
        "rsi_version" => {
            let id = call
                .arguments
                .get("id")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            match store.version(id) {
                Ok(Some(record)) => ToolOutcome {
                    ok: true,
                    summary: format!("version {id}: {}", record.name),
                    data: serde_json::to_value(&record).unwrap_or(Value::Null),
                },
                Ok(None) => ToolOutcome::failure(format!("version {id} does not exist")),
                Err(error) => ToolOutcome::failure(error.to_string()),
            }
        }
        "rsi_runs" => match store.runs() {
            Ok(mut runs) => {
                runs.reverse();
                let data: Vec<Value> = runs
                    .iter()
                    .take(10)
                    .map(|run| {
                        json!({
                            "id": run.id,
                            "status": format!("{:?}", run.status).to_lowercase(),
                            "started_at": run.started_at,
                            "finished_at": run.finished_at,
                            "rounds": run.rounds.len(),
                        })
                    })
                    .collect();
                ToolOutcome {
                    ok: true,
                    summary: format!("{} runs", data.len()),
                    data: Value::Array(data),
                }
            }
            Err(error) => ToolOutcome::failure(error.to_string()),
        },
        "rsi_run" => {
            let id = call
                .arguments
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            match store.run(id) {
                Ok(Some(record)) => ToolOutcome {
                    ok: true,
                    summary: format!(
                        "run {id}: {}",
                        format!("{:?}", record.status).to_lowercase()
                    ),
                    data: serde_json::to_value(&record).unwrap_or(Value::Null),
                },
                Ok(None) => ToolOutcome::failure(format!("run {id} does not exist")),
                Err(error) => ToolOutcome::failure(error.to_string()),
            }
        }
        "rsi_verify" => match store.verify_audit() {
            Ok(verification) => ToolOutcome {
                ok: verification.valid,
                summary: if verification.valid {
                    format!("valid chain with {} entries", verification.entries)
                } else {
                    format!("broken chain at entry {:?}", verification.broken_at)
                },
                data: serde_json::to_value(&verification).unwrap_or(Value::Null),
            },
            Err(error) => ToolOutcome::failure(error.to_string()),
        },
        "web_search" => web_search(state, &call.arguments).await,
        "decide" => decide(state, &call.arguments).await,
        "rsi_start_run" => {
            let rounds = call
                .arguments
                .get("rounds")
                .and_then(Value::as_u64)
                .unwrap_or(2);
            let candidates = call
                .arguments
                .get("candidates_per_round")
                .and_then(Value::as_u64)
                .unwrap_or(4);
            let rounds = u32::try_from(rounds).unwrap_or(2);
            let candidates = u32::try_from(candidates).unwrap_or(4);
            match crate::api::start_run(state, rounds, candidates) {
                Ok(record) => ToolOutcome {
                    ok: true,
                    summary: format!(
                        "run {} queued: {rounds} rounds, {candidates} candidates per round",
                        record.id
                    ),
                    data: json!({"id": record.id, "status": "queued"}),
                },
                Err(error) => {
                    ToolOutcome::failure(format!("could not start the run: {}", error.code()))
                }
            }
        }
        other => match ActionName::from_api(other).or_else(|| ActionName::from_tool(other)) {
            Some(action) => {
                let outcome = execute(
                    Context {
                        store,
                        workspace: state.agent().workspace(),
                    },
                    action,
                    &call.arguments,
                );
                ToolOutcome {
                    ok: outcome.ok,
                    summary: outcome.summary,
                    data: outcome.data,
                }
            }
            None => ToolOutcome::failure(format!("unknown tool {other}")),
        },
    }
}

async fn web_search(state: &AppState, arguments: &Value) -> ToolOutcome {
    let Some(key) = state.exa_api_key() else {
        return ToolOutcome::failure("web search is not configured");
    };
    let query = arguments
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if query.is_empty() {
        return ToolOutcome::failure("query is required");
    }
    let count = arguments
        .get("num_results")
        .and_then(Value::as_u64)
        .unwrap_or(5)
        .clamp(1, 10);
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .build()
    else {
        return ToolOutcome::failure("could not create the search client");
    };
    let body = json!({
        "query": query,
        "numResults": count,
        "contents": {"text": {"maxCharacters": 800}}
    });
    let response = client
        .post("https://api.exa.ai/search")
        .header("x-api-key", key.expose())
        .json(&body)
        .send()
        .await;
    match response {
        Ok(response) if response.status().is_success() => match response.json::<Value>().await {
            Ok(value) => {
                let results: Vec<Value> = value
                    .get("results")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .map(|item| {
                                json!({
                                    "title": item.get("title"),
                                    "url": item.get("url"),
                                    "published": item.get("publishedDate"),
                                    "text": item
                                        .get("text")
                                        .and_then(Value::as_str)
                                        .map(|text| text.chars().take(700).collect::<String>()),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                ToolOutcome {
                    ok: true,
                    summary: format!("{} web results for {query}", results.len()),
                    data: Value::Array(results),
                }
            }
            Err(_) => ToolOutcome::failure("the search provider returned invalid JSON"),
        },
        Ok(response) => ToolOutcome::failure(format!(
            "the search provider responded HTTP {}",
            response.status().as_u16()
        )),
        Err(_) => ToolOutcome::failure("the search request failed"),
    }
}

fn normalize_questions(value: &Value) -> Result<Value, ()> {
    let Some(questions) = value.as_object() else {
        return Err(());
    };
    if questions.is_empty() || questions.len() > 8 {
        return Err(());
    }
    let mut out = serde_json::Map::new();
    for (id, question) in questions {
        let Some(question) = question.as_object() else {
            return Err(());
        };
        let mut question = question.clone();
        let kind = question
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_lowercase();
        match kind.as_str() {
            "choice" => match question.get("criteria") {
                Some(Value::Array(items)) => {
                    let mut criteria = serde_json::Map::new();
                    for item in items {
                        if let Some(label) = item.as_str() {
                            criteria.insert(label.to_owned(), Value::String(label.to_owned()));
                        }
                    }
                    if criteria.is_empty() {
                        return Err(());
                    }
                    question.insert("criteria".to_owned(), Value::Object(criteria));
                }
                Some(Value::Object(_)) => {}
                _ => return Err(()),
            },
            "score" => match question.get("criteria") {
                Some(Value::Object(map)) => {
                    let items: Vec<Value> = map.values().cloned().collect();
                    question.insert("criteria".to_owned(), Value::Array(items));
                }
                Some(Value::Array(_)) => {}
                _ => return Err(()),
            },
            "noul" => {
                question.remove("criteria");
            }
            _ => return Err(()),
        }
        out.insert(id.clone(), Value::Object(question));
    }
    Ok(Value::Object(out))
}

async fn decide(state: &AppState, arguments: &Value) -> ToolOutcome {
    let Some((key, url, model)) = state.liquid() else {
        return ToolOutcome::failure("the decision model is not configured");
    };
    let situation = arguments
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    let Some(questions) = arguments.get("questions").filter(|value| value.is_object()) else {
        return ToolOutcome::failure("questions must be an object");
    };
    let Ok(questions) = normalize_questions(questions) else {
        return ToolOutcome::failure(
            "invalid questions: choice criteria must be an object, score criteria an array",
        );
    };
    if situation.is_empty() {
        return ToolOutcome::failure("state is required");
    }
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
    else {
        return ToolOutcome::failure("could not create the decision client");
    };
    let body = json!({"model": model, "state": situation, "questions": questions});
    let response = client
        .post(url)
        .bearer_auth(key.expose())
        .json(&body)
        .send()
        .await;
    match response {
        Ok(response) if response.status().is_success() => match response.json::<Value>().await {
            Ok(value) => {
                let answered = value
                    .get("answers")
                    .and_then(Value::as_object)
                    .map_or(0, serde_json::Map::len);
                ToolOutcome {
                    ok: true,
                    summary: format!("decision model answered {answered} questions"),
                    data: value,
                }
            }
            Err(_) => ToolOutcome::failure("the decision model returned invalid JSON"),
        },
        Ok(response) => {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            ToolOutcome::failure(format!(
                "the decision model responded HTTP {}: {}",
                status.as_u16(),
                body.chars().take(300).collect::<String>()
            ))
        }
        Err(_) => ToolOutcome::failure("the decision request failed"),
    }
}

fn to_message(stored: &StoredMessage) -> Message {
    match stored.role.as_str() {
        "assistant" => Message::Assistant {
            content: (!stored.content.is_empty()).then(|| stored.content.clone()),
            tool_calls: stored
                .tool_calls
                .iter()
                .map(|call| ToolCall {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    arguments: call.arguments.clone(),
                })
                .collect(),
        },
        "tool" => Message::Tool {
            call_id: stored.tool_call_id.clone().unwrap_or_default(),
            content: stored.content.clone(),
        },
        _ => Message::User(stored.content.clone()),
    }
}

#[allow(clippy::format_push_string)]
fn ingest_attachments(
    data_dir: &Path,
    session_id: &str,
    request: &StreamRequest,
) -> Result<String, String> {
    let mut text = request.message.trim().to_owned();
    if request.attachments.is_empty() {
        return Ok(text);
    }
    let directory = attachments_dir(data_dir, session_id);
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    for (index, attachment) in request.attachments.iter().enumerate() {
        let bytes = STANDARD
            .decode(attachment.data.as_bytes())
            .map_err(|_| format!("attachment {} is not valid base64", attachment.name))?;
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(format!("attachment {} is too large", attachment.name));
        }
        let name = safe_name(&attachment.name, index);
        write_atomic(&directory.join(&name), &bytes).map_err(|error| error.to_string())?;
        if text.chars().count() > MAX_ATTACHMENT_TEXT {
            text = text.chars().take(MAX_ATTACHMENT_TEXT).collect();
            break;
        }
        if attachment.mime.starts_with("image/") {
            text.push_str(&format!("\n\n[attached image: {}]", attachment.name));
        } else if attachment.mime == "application/pdf" {
            match extract_pdf_text(&bytes) {
                Ok(extracted) => {
                    text.push_str(&format!(
                        "\n\n[attachment: {}]\n{}",
                        attachment.name,
                        extracted.chars().take(12_000).collect::<String>()
                    ));
                }
                Err(_) => text.push_str(&format!(
                    "\n\n[attachment: {} could not be read as PDF]",
                    attachment.name
                )),
            }
        } else if attachment.mime.starts_with("text/") || attachment.mime == "application/json" {
            match String::from_utf8(bytes) {
                Ok(content) => text.push_str(&format!(
                    "\n\n[attachment: {}]\n{}",
                    attachment.name,
                    content.chars().take(12_000).collect::<String>()
                )),
                Err(_) => text.push_str(&format!(
                    "\n\n[attachment: {} is not UTF-8 text]",
                    attachment.name
                )),
            }
        } else {
            text.push_str(&format!(
                "\n\n[attachment: {} of type {}]",
                attachment.name, attachment.mime
            ));
        }
    }
    Ok(text)
}

fn attachment_images(attachments: &[Attachment]) -> Vec<String> {
    attachments
        .iter()
        .filter(|attachment| attachment.mime.starts_with("image/"))
        .map(|attachment| format!("data:{};base64,{}", attachment.mime, attachment.data))
        .collect()
}

fn safe_name(name: &str, index: usize) -> String {
    let cleaned: String = name
        .chars()
        .filter(|character| character.is_alphanumeric() || matches!(character, '.' | '-' | '_'))
        .take(60)
        .collect();
    if cleaned.is_empty() {
        format!("file-{index}")
    } else {
        format!("{index}-{cleaned}")
    }
}

fn title_from(message: &str) -> String {
    let title: String = message.trim().chars().take(MAX_TITLE_CHARS).collect();
    if title.is_empty() {
        "New chat".to_owned()
    } else {
        title
    }
}

fn new_session(state: &AppState, message: &str) -> Session {
    let now = now_rfc3339();
    Session {
        id: new_id(),
        title: title_from(message),
        created_at: now.clone(),
        updated_at: now,
        model: state.model_name().to_owned(),
        messages: Vec::new(),
    }
}

fn new_id() -> String {
    let (seconds, nanos) = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or((0, 0), |elapsed| {
            (elapsed.as_secs(), elapsed.subsec_nanos())
        });
    format!("s-{seconds:x}-{nanos:x}")
}

fn validate_id(id: &str) -> Result<(), ApiError> {
    let valid = id.len() <= 64
        && id.starts_with("s-")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if valid {
        Ok(())
    } else {
        Err(ApiError::invalid("invalid session id"))
    }
}

fn session_files(data_dir: &Path) -> Vec<PathBuf> {
    let directory = data_dir.join("chat").join("sessions");
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect()
}

fn read_session(path: &Path) -> Result<Option<Session>, ApiError> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| ApiError::internal()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(ApiError::internal()),
    }
}

fn load_session(data_dir: &Path, id: &str) -> Result<Option<Session>, ApiError> {
    validate_id(id)?;
    read_session(&session_path(data_dir, id))
}

fn save_session(data_dir: &Path, session: &Session) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(session).map_err(|error| error.to_string())?;
    write_atomic(&session_path(data_dir, &session.id), &bytes).map_err(|error| error.to_string())
}

fn session_path(data_dir: &Path, id: &str) -> PathBuf {
    data_dir
        .join("chat")
        .join("sessions")
        .join(format!("{id}.json"))
}

fn attachments_dir(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("chat").join("attachments").join(id)
}
