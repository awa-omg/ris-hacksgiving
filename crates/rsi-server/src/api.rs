use std::convert::Infallible;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{ConnectInfo, FromRequestParts, Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rsi_agent::{Area, ModelMode};
use rsi_data::{
    Dataset, RawExample, Split, TASK_FILE, TaskField, TaskInput, build_task_dataset, from_input,
};
use rsi_evolve::{DeterministicProposer, EvolveSettings, LlmProposer, Proposer, RunPlan, execute};
use rsi_store::{
    CandidateRecord, Decision, FinalResult, RoundRecord, RunRecord, RunStatus, RunTest,
    VersionRecord, now_rfc3339,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::limits::Endpoint;
use crate::state::{AppState, mark_failed};

const MAX_MESSAGE_CHARS: usize = 2_000;
const DEFAULT_AUDIT_LIMIT: usize = 50;
const MAX_AUDIT_LIMIT: usize = 500;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/dataset", get(dataset))
        .route("/versions", get(list_versions))
        .route("/versions/undo", post(undo))
        .route("/versions/{id}", get(get_version))
        .route("/runs", get(list_runs).post(create_run))
        .route("/runs/{id}", get(get_run))
        .route("/audit", get(audit))
        .route("/audit/verify", get(verify_audit))
        .route("/chat", post(chat))
        .route(
            "/chat/stream",
            post(crate::chat::stream).layer(axum::extract::DefaultBodyLimit::max(12 * 1024 * 1024)),
        )
        .route("/chat/sessions", get(crate::chat::sessions))
        .route(
            "/chat/sessions/{id}",
            get(crate::chat::session)
                .delete(crate::chat::delete_session)
                .patch(crate::chat::rename_session),
        )
        .route("/memory", get(memory).post(save_memory))
        .route("/overview", get(overview))
        .route("/settings", get(settings))
        .route("/tools", get(tools))
        .route("/files", get(files))
        .route(
            "/task",
            get(current_task)
                .post(intake_task)
                .layer(axum::extract::DefaultBodyLimit::max(12 * 1024 * 1024)),
        )
        .route("/task/reset", post(reset_task))
        .fallback(api_not_found)
        .method_not_allowed_fallback(api_method_not_allowed)
        .with_state(state)
}

async fn api_not_found() -> ApiError {
    ApiError::not_found("no such API route")
}

async fn api_method_not_allowed() -> ApiError {
    ApiError::new(
        StatusCode::METHOD_NOT_ALLOWED,
        "invalid_request",
        "method not allowed for this route",
    )
}

async fn health(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "model": {"name": state.model_name(), "mode": state.mode().as_str()}
    }))
}

async fn dataset(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let dataset = Dataset::open(state.data_dir())?;
    let sealed_test_opened = state.store().seal(dataset.manifest_sha256())?.is_some();
    let inbox_files = state.agent().workspace().list(Area::Inbox)?.len();
    let task = dataset.task()?;
    Ok(Json(json!({
        "name": dataset.name(),
        "task": task,
        "splits": {
            "train": dataset.split_count(Split::Train),
            "validation": dataset.split_count(Split::Validation),
            "sealed_test": dataset.split_count(Split::SealedTest),
        },
        "inbox_files": inbox_files,
        "sealed_test_opened": sealed_test_opened,
    })))
}

async fn list_versions(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let active = state.store().active_version_id()?;
    let items: Vec<Value> = state
        .store()
        .versions()?
        .iter()
        .map(|record| version_json(record, active))
        .collect();
    Ok(Json(json!({"active": active, "items": items})))
}

async fn get_version(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let not_found = || ApiError::not_found("version not found");
    let id = id.parse::<u64>().map_err(|_| not_found())?;
    let record = state.store().version(id)?.ok_or_else(not_found)?;
    let active = state.store().active_version_id()?;
    let mut value = version_json(&record, active);
    if let Some(object) = value.as_object_mut() {
        object.insert("spec".to_owned(), serde_json::to_value(&record.spec)?);
    }
    Ok(Json(value))
}

async fn undo(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
) -> Result<Json<Value>, ApiError> {
    limit(&state, Endpoint::Undo, client)?;
    if state.run_in_progress() {
        return Err(ApiError::conflict(
            "run_in_progress",
            "a run is in progress; undo is not available now",
        ));
    }
    let nothing = || ApiError::conflict("nothing_to_undo", "the baseline version has no parent");
    let active = state.store().active_version_id()?.ok_or_else(nothing)?;
    let parent = state
        .store()
        .version(active)?
        .and_then(|record| record.parent)
        .ok_or_else(nothing)?;
    state.store().set_active_version(parent)?;
    state
        .store()
        .append_audit("version.undo", json!({"from": active, "to": parent}))?;
    Ok(Json(json!({"active": parent})))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunRequest {
    rounds: u32,
    candidates_per_round: u32,
}

async fn create_run(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    limit(&state, Endpoint::Runs, client)?;
    let request: RunRequest = parse_body(body)?;
    let record = start_run(&state, request.rounds, request.candidates_per_round)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({"id": record.id, "status": "queued"})),
    )
        .into_response())
}

pub(crate) fn start_run(
    state: &AppState,
    rounds: u32,
    candidates: u32,
) -> Result<RunRecord, ApiError> {
    let settings = EvolveSettings::new(rounds, candidates, state.budget_usd())?;
    Dataset::open(state.data_dir())?;
    let slot = state.acquire_run()?;
    let record = RunRecord {
        id: state.store().next_run_id()?,
        status: RunStatus::Queued,
        started_at: rsi_store::now_rfc3339(),
        finished_at: None,
        error: None,
        baseline_version: None,
        rounds: Vec::new(),
        final_result: None,
    };
    state.store().save_run(&record)?;
    let id = record.id.clone();
    let response_record = record.clone();
    let model = state.model();
    let mode = state.mode();
    let prices = state.prices();
    let store = state.shared_store();
    let data_dir = state.data_dir().to_path_buf();
    tokio::spawn(async move {
        let _slot = slot;
        let proposer: Box<dyn Proposer> = match mode {
            ModelMode::Offline => Box::new(DeterministicProposer),
            ModelMode::Gateway | ModelMode::Direct => Box::new(LlmProposer::new(model, prices)),
        };
        let plan = RunPlan {
            store: &store,
            data_dir: &data_dir,
            settings,
            prices,
            proposer: proposer.as_ref(),
        };
        if execute(&plan, record).await.is_err() {
            if let Ok(Some(mut stored)) = store.run(&id) {
                mark_failed(&mut stored, "internal", "the run stopped unexpectedly");
                let _ = store.save_run(&stored);
            }
        }
    });
    Ok(response_record)
}

async fn list_runs(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let mut runs = state.store().runs()?;
    runs.reverse();
    let items: Vec<Value> = runs.iter().map(run_summary).collect();
    Ok(Json(json!({"items": items})))
}

async fn get_run(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let run = state
        .store()
        .run(&id)?
        .ok_or_else(|| ApiError::not_found("run not found"))?;
    Ok(Json(run_json(&run)))
}

#[derive(Debug, Deserialize)]
struct AuditQuery {
    limit: Option<String>,
}

async fn audit(
    State(state): State<AppState>,
    Query(query): Query<AuditQuery>,
) -> Result<Json<Value>, ApiError> {
    let limit = match query.limit {
        Some(text) => text
            .parse::<usize>()
            .ok()
            .filter(|value| (1..=MAX_AUDIT_LIMIT).contains(value))
            .ok_or_else(|| ApiError::invalid("limit must be between 1 and 500"))?,
        None => DEFAULT_AUDIT_LIMIT,
    };
    let entries = state.store().audit_entries()?;
    let head = entries.last().map(|entry| entry.hash.clone());
    let skip = entries.len().saturating_sub(limit);
    let items = entries
        .iter()
        .skip(skip)
        .map(serde_json::to_value)
        .collect::<Result<Vec<Value>, _>>()?;
    Ok(Json(json!({"head": head, "items": items})))
}

async fn verify_audit(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let report = state.store().verify_audit()?;
    Ok(Json(serde_json::to_value(report)?))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatRequest {
    message: String,
}

async fn chat(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
    body: Result<Bytes, BytesRejection>,
) -> Result<Json<Value>, ApiError> {
    limit(&state, Endpoint::Chat, client)?;
    let request: ChatRequest = parse_body(body)?;
    let message = request.message.trim();
    if message.is_empty() || message.chars().count() > MAX_MESSAGE_CHARS {
        return Err(ApiError::invalid(
            "message must have between 1 and 2000 characters",
        ));
    }
    let outcome = state.agent().turn(message).await?;
    Ok(Json(json!({
        "reply": outcome.reply,
        "mode": outcome.mode.as_str(),
        "actions": outcome.actions,
    })))
}

async fn overview(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let store = state.store();
    let dataset = Dataset::open(state.data_dir())?;
    let active = store
        .active_version_id()?
        .and_then(|id| store.version(id).ok().flatten());
    let latest = store.runs()?.last().cloned();
    let verification = store.verify_audit()?;
    let inbox = state
        .agent()
        .workspace()
        .list(Area::Inbox)
        .map_or(0, |files| files.len());
    let tools = crate::chat::tool_catalog(&state);
    let configured = tools
        .iter()
        .filter(|tool| tool["configured"].as_bool().unwrap_or(false))
        .count();
    let task = dataset.task()?;
    Ok(Json(json!({
        "health": {"status": "ok", "model": {"name": state.model_name(), "mode": state.mode().as_str()}},
        "task": task,
        "dataset": {
            "train": dataset.split_count(Split::Train),
            "validation": dataset.split_count(Split::Validation),
            "sealed_test": dataset.split_count(Split::SealedTest),
            "sealed_test_opened": store.seal(dataset.manifest_sha256())?.is_some(),
            "inbox": inbox,
        },
        "active": active.map(|record| json!({
            "id": record.id,
            "name": record.name,
            "macro_accuracy": record.metrics.macro_accuracy,
            "test": record.metrics.test.is_some(),
            "created_at": record.created_at,
        })),
        "versions": store.versions()?.len(),
        "latest_run": latest.map(|record| json!({
            "id": record.id,
            "status": format!("{:?}", record.status).to_lowercase(),
            "started_at": record.started_at,
            "finished_at": record.finished_at,
            "rounds": record.rounds.len(),
        })),
        "audit": verification,
        "tools": {"total": tools.len(), "configured": configured},
    })))
}

async fn settings(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let prices = state.prices();
    Ok(Json(json!({
        "model": {"name": state.model_name(), "mode": state.mode().as_str()},
        "budget_usd": state.budget_usd(),
        "prices": {
            "input_per_million": prices.input_per_million,
            "output_per_million": prices.output_per_million,
        },
        "tools": {
            "web_search": state.exa_api_key().is_some(),
            "decide": state.liquid().is_some(),
        },
    })))
}

async fn tools(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!({"items": crate::chat::tool_catalog(&state)})))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemoryRequest {
    title: String,
    text: String,
}

async fn save_memory(
    State(state): State<AppState>,
    Json(request): Json<MemoryRequest>,
) -> Result<Json<Value>, ApiError> {
    let title = request.title.trim();
    let text = request.text.trim();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(ApiError::invalid("title must have 1 to 120 characters"));
    }
    if text.is_empty() || text.chars().count() > 4_000 {
        return Err(ApiError::invalid("text must have 1 to 4000 characters"));
    }
    let item = state.store().save_memory(title, text)?;
    state
        .store()
        .append_audit("memory.saved", json!({"id": item.id}))?;
    Ok(Json(serde_json::to_value(item)?))
}

async fn memory(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let mut items = state.store().memories()?;
    items.reverse();
    let listed = items
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<Value>, _>>()?;
    Ok(Json(json!({"items": listed})))
}

async fn files(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let workspace = state.agent().workspace();
    let listing = |area: Area| -> Result<Vec<Value>, ApiError> {
        Ok(workspace
            .list(area)?
            .iter()
            .map(|file| json!({"name": file.name, "bytes": file.bytes}))
            .collect())
    };
    Ok(Json(json!({
        "inbox": listing(Area::Inbox)?,
        "outbox": listing(Area::Outbox)?,
    })))
}

const MAX_INTAKE_EXAMPLES: usize = 500;
const DEFAULT_INTAKE_ROUNDS: u32 = 6;
const DEFAULT_INTAKE_CANDIDATES: u32 = 8;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IntakeRequest {
    title: String,
    instruction: String,
    fields: Vec<TaskField>,
    examples: Vec<RawExample>,
    #[serde(default)]
    rounds: Option<u32>,
    #[serde(default)]
    candidates_per_round: Option<u32>,
}

async fn current_task(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let dataset = Dataset::open(state.data_dir())?;
    let task = dataset.task()?;
    let active = state
        .store()
        .active_version_id()?
        .and_then(|id| state.store().version(id).ok().flatten());
    Ok(Json(json!({
        "task": task,
        "dataset": {
            "name": dataset.name(),
            "train": dataset.split_count(Split::Train),
            "validation": dataset.split_count(Split::Validation),
            "sealed_test": dataset.split_count(Split::SealedTest),
            "sealed_test_opened": state.store().seal(dataset.manifest_sha256())?.is_some(),
        },
        "active": active.map(|record| json!({
            "id": record.id,
            "name": record.name,
            "macro_accuracy": record.metrics.macro_accuracy,
            "test": record.metrics.test.is_some(),
        })),
        "can_reset": state.data_dir().join("seed").join("manifest.json").is_file(),
    })))
}

async fn intake_task(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    limit(&state, Endpoint::Intake, client)?;
    if state.run_in_progress() {
        return Err(ApiError::conflict(
            "run_in_progress",
            "a run is in progress; wait for it to finish before adding a task",
        ));
    }
    let request: IntakeRequest = parse_body(body)?;
    if request.examples.len() > MAX_INTAKE_EXAMPLES {
        return Err(ApiError::invalid(format!(
            "a submitted task is limited to {MAX_INTAKE_EXAMPLES} examples"
        )));
    }
    let input = TaskInput {
        title: request.title,
        instruction: request.instruction,
        fields: request.fields,
        examples: request.examples,
    };
    let (task, examples) = from_input(input.clone(), "intake")?;
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(7, |elapsed| elapsed.as_secs());
    let archive = archive_workspace(state.data_dir())?;
    let manifest = match build_task_dataset(state.data_dir(), input, seed) {
        Ok(manifest) => manifest,
        Err(error) => {
            let _ = restore_workspace(&archive, state.data_dir());
            return Err(error.into());
        }
    };
    let record = start_run(
        &state,
        request.rounds.unwrap_or(DEFAULT_INTAKE_ROUNDS),
        request
            .candidates_per_round
            .unwrap_or(DEFAULT_INTAKE_CANDIDATES),
    )?;
    state.store().append_audit(
        "task.intake",
        json!({
            "task": task.id,
            "title": task.title,
            "examples": examples.len(),
            "archive": archive.display().to_string(),
        }),
    )?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "task": task,
            "dataset": {
                "train": manifest.splits.get("train"),
                "validation": manifest.splits.get("validation"),
                "sealed_test": manifest.splits.get("sealed_test"),
            },
            "run": {"id": record.id, "status": "queued"},
            "archive": archive.display().to_string(),
        })),
    )
        .into_response())
}

async fn reset_task(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
) -> Result<Json<Value>, ApiError> {
    limit(&state, Endpoint::Intake, client)?;
    if state.run_in_progress() {
        return Err(ApiError::conflict(
            "run_in_progress",
            "a run is in progress; wait for it to finish before resetting",
        ));
    }
    let seed = state.data_dir().join("seed");
    if !seed.join("manifest.json").is_file() {
        return Err(ApiError::conflict(
            "no_seed",
            "this deployment does not ship a seed task",
        ));
    }
    let archive = archive_workspace(state.data_dir())?;
    copy_dir(&seed, state.data_dir())?;
    Ok(Json(json!({
        "ok": true,
        "archive": archive.display().to_string(),
    })))
}

fn archive_workspace(data_dir: &Path) -> Result<PathBuf, ApiError> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    let stamp = format!("{}-{nanos:09}", now_rfc3339().replace(':', "-"));
    let archive = data_dir.join("archive").join(stamp);
    fs::create_dir_all(&archive).map_err(|_| ApiError::internal())?;
    for name in [
        "manifest.json",
        TASK_FILE,
        "eval",
        "sealed",
        "inbox",
        "outbox",
        "state",
        "sessions",
        "attachments",
    ] {
        let from = data_dir.join(name);
        if from.exists() {
            fs::rename(&from, archive.join(name)).map_err(|_| ApiError::internal())?;
        }
    }
    for name in ["inbox", "outbox"] {
        fs::create_dir_all(data_dir.join(name)).map_err(|_| ApiError::internal())?;
    }
    Ok(archive)
}

fn restore_workspace(archive: &Path, data_dir: &Path) -> Result<(), ApiError> {
    copy_dir(archive, data_dir)?;
    for name in ["inbox", "outbox"] {
        fs::create_dir_all(data_dir.join(name)).map_err(|_| ApiError::internal())?;
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), ApiError> {
    fs::create_dir_all(to).map_err(|_| ApiError::internal())?;
    for entry in fs::read_dir(from).map_err(|_| ApiError::internal())? {
        let entry = entry.map_err(|_| ApiError::internal())?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type().map_err(|_| ApiError::internal())?;
        if kind.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target).map_err(|_| ApiError::internal())?;
        }
    }
    Ok(())
}

pub(crate) fn limit(state: &AppState, endpoint: Endpoint, client: IpAddr) -> Result<(), ApiError> {
    state
        .limiter()
        .check(endpoint, client, Instant::now())
        .map_err(|_| ApiError::rate_limited())
}

pub(crate) struct ClientIp(pub(crate) IpAddr);

impl<S> FromRequestParts<S> for ClientIp
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let address = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |info| info.0.ip());
        Ok(Self(address))
    }
}

pub(crate) fn parse_body<T: DeserializeOwned>(
    body: Result<Bytes, BytesRejection>,
) -> Result<T, ApiError> {
    let bytes = body.map_err(|_| ApiError::invalid("the request body is missing or too large"))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| ApiError::invalid(format!("invalid request body: {error}")))
}

fn version_json(record: &VersionRecord, active: Option<u64>) -> Value {
    let metrics = &record.metrics;
    json!({
        "id": record.id,
        "parent": record.parent,
        "name": record.name,
        "created_at": record.created_at,
        "status": if Some(record.id) == active { "active" } else { "superseded" },
        "macro_accuracy": metrics.macro_accuracy,
        "exact_rate": metrics.exact_rate,
        "fields": metrics.fields.0,
        "steps": metrics.steps,
        "llm_calls": metrics.llm_calls,
        "cost_usd": metrics.cost_usd,
        "validation_examples": metrics.validation_examples,
        "test": metrics.test.as_ref().map(|test| json!({
            "examples": test.examples,
            "macro_accuracy": test.macro_accuracy,
            "exact_rate": test.exact_rate,
            "interval_95": {"lower": test.interval_95.lower, "upper": test.interval_95.upper},
        })),
    })
}

fn run_summary(run: &RunRecord) -> Value {
    let (accepted, rejected) = decision_counts(&run.rounds);
    json!({
        "id": run.id,
        "status": run.status,
        "started_at": run.started_at,
        "finished_at": run.finished_at,
        "accepted": accepted,
        "rejected": rejected,
    })
}

fn decision_counts(rounds: &[RoundRecord]) -> (usize, usize) {
    rounds
        .iter()
        .flat_map(|round| round.candidates.iter())
        .fold((0, 0), |(accepted, rejected), candidate| {
            match candidate.decision {
                Decision::Accepted => (accepted + 1, rejected),
                Decision::Rejected => (accepted, rejected + 1),
            }
        })
}

fn run_json(run: &RunRecord) -> Value {
    json!({
        "id": run.id,
        "status": run.status,
        "started_at": run.started_at,
        "finished_at": run.finished_at,
        "error": run.error.as_ref().map(|error| json!({"code": error.code, "message": error.message})),
        "baseline_version": run.baseline_version,
        "rounds": run.rounds.iter().map(round_json).collect::<Vec<Value>>(),
        "final": run.final_result.as_ref().map(final_json),
    })
}

fn round_json(round: &RoundRecord) -> Value {
    json!({
        "index": round.index,
        "candidates": round.candidates.iter().map(candidate_json).collect::<Vec<Value>>(),
        "accepted_version": round.accepted_version,
    })
}

fn candidate_json(candidate: &CandidateRecord) -> Value {
    json!({
        "id": candidate.id,
        "label": candidate.label,
        "macro_accuracy": candidate.macro_accuracy,
        "delta": candidate.delta,
        "llm_calls": candidate.llm_calls,
        "cost_usd": candidate.cost_usd,
        "decision": candidate.decision,
        "reason": candidate.reason,
    })
}

fn final_json(result: &FinalResult) -> Value {
    json!({
        "active_version": result.active_version,
        "validation": {
            "baseline": result.validation.baseline,
            "active": result.validation.active,
        },
        "test": result.test.as_ref().map(test_json),
    })
}

fn test_json(test: &RunTest) -> Value {
    json!({
        "baseline_macro_accuracy": test.baseline_macro_accuracy,
        "active_macro_accuracy": test.active_macro_accuracy,
        "active_exact_rate": test.active_exact_rate,
        "interval_95": {"lower": test.interval_95.lower, "upper": test.interval_95.upper},
        "examples": test.examples,
    })
}
