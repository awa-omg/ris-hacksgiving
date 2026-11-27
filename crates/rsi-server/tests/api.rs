use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use rsi_data::{Dataset, Kind, Task, TaskField, write_task_dataset};
use rsi_server::{AppState, ServerConfig, build_router};
use rsi_store::{SealRecord, Store};
use serde_json::{Value, json};
use tower::ServiceExt;

type TestResult = Result<(), Box<dyn Error>>;

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Result<Self, Box<dyn Error>> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path =
            std::env::temp_dir().join(format!("rsi-server-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn config(data_dir: &Path) -> Result<ServerConfig, Box<dyn Error>> {
    let data = data_dir.display().to_string();
    let web = data_dir.join("web").display().to_string();
    let pairs = [
        ("RSI_DATA_DIR", data),
        ("RSI_WEB_DIR", web),
        ("RSI_MODEL_MODE", "offline".to_owned()),
    ];
    let map: BTreeMap<&str, String> = pairs.into_iter().collect();
    Ok(ServerConfig::from_lookup(|key| map.get(key).cloned())?)
}

fn router(data_dir: &Path) -> Result<(Router, AppState), Box<dyn Error>> {
    let config = config(data_dir)?;
    let state = AppState::open(&config)?;
    Ok((build_router(state.clone(), &config), state))
}

fn tiny_dataset(root: &Path) -> Result<String, Box<dyn Error>> {
    let example = json!({
        "id": "ex-1",
        "text": "Vendor: FreshMart\nClient: Acme\nDate: 01/03/2026\nSUBTOTAL: 9,09\nTIP: 0,91\nTOTAL DUE: 10,00\n",
        "truth": {"date": "2026-03-01", "vendor": "FreshMart", "client": "Acme", "total": "1000"}
    });
    let examples: Vec<rsi_core::Example> = serde_json::from_value(json!([example]))?;
    let task = Task {
        id: "api-test".to_owned(),
        title: "Receipt extraction".to_owned(),
        instruction: "Extract date, vendor, client and total from receipts.".to_owned(),
        fields: vec![
            TaskField {
                name: "date".to_owned(),
                kind: Kind::Date,
            },
            TaskField {
                name: "vendor".to_owned(),
                kind: Kind::Text,
            },
            TaskField {
                name: "client".to_owned(),
                kind: Kind::Text,
            },
            TaskField {
                name: "total".to_owned(),
                kind: Kind::Money,
            },
        ],
        source: "test".to_owned(),
    };
    write_task_dataset(root, &task, &examples, &examples, &examples, Vec::new())?;
    Ok(Dataset::open(root)?.manifest_sha256().to_owned())
}

async fn call(
    router: &Router,
    method: &str,
    uri: &str,
    body: Option<&str>,
) -> Result<(StatusCode, Value), Box<dyn Error>> {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(match body {
            Some(text) => Body::from(text.to_owned()),
            None => Body::empty(),
        })?;
    let response = router.clone().oneshot(request).await?;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await?;
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)?
    };
    Ok((status, value))
}

#[tokio::test]
async fn health_reports_the_offline_model() -> TestResult {
    let scratch = Scratch::new("health")?;
    let (router, _) = router(scratch.path())?;
    let (status, body) = call(&router, "GET", "/api/health", None).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["model"]["mode"], "offline");
    assert_eq!(body["model"]["name"], "glm-5.3-flash");
    Ok(())
}

#[tokio::test]
async fn unknown_api_routes_answer_with_the_error_shape() -> TestResult {
    let scratch = Scratch::new("unknown")?;
    let (router, _) = router(scratch.path())?;
    let (status, body) = call(&router, "GET", "/api/teletransporte", None).await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "not_found");
    let (status, body) = call(&router, "DELETE", "/api/health", None).await?;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(body["error"]["code"], "invalid_request");
    Ok(())
}

#[tokio::test]
async fn invalid_requests_are_rejected_before_any_work() -> TestResult {
    let scratch = Scratch::new("invalid")?;
    let (router, _) = router(scratch.path())?;
    let (status, body) = call(&router, "POST", "/api/chat", Some(r#"{"message":"   "}"#)).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "invalid_request");
    let (status, _) = call(&router, "POST", "/api/chat", Some("no es json")).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &router,
        "POST",
        "/api/runs",
        Some(r#"{"rounds":9,"candidates_per_round":1}"#),
    )
    .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &router,
        "POST",
        "/api/runs",
        Some(r#"{"rounds":1,"candidates_per_round":13}"#),
    )
    .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(&router, "GET", "/api/audit?limit=0", None).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    Ok(())
}

#[tokio::test]
async fn runs_are_rate_limited_per_address() -> TestResult {
    let scratch = Scratch::new("ratelimit")?;
    let (router, _) = router(scratch.path())?;
    for _ in 0..6 {
        let (status, _) = call(&router, "POST", "/api/runs", Some("{}")).await?;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, body) = call(&router, "POST", "/api/runs", Some("{}")).await?;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["error"]["code"], "rate_limited");
    Ok(())
}

#[tokio::test]
async fn a_missing_dataset_is_reported_as_unavailable() -> TestResult {
    let scratch = Scratch::new("missing")?;
    let (router, _) = router(scratch.path())?;
    let (status, body) = call(&router, "GET", "/api/dataset", None).await?;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "unavailable");
    let (status, body) = call(
        &router,
        "POST",
        "/api/runs",
        Some(r#"{"rounds":1,"candidates_per_round":1}"#),
    )
    .await?;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "unavailable");
    Ok(())
}

#[tokio::test]
async fn a_second_run_keeps_the_sealed_test_closed() -> TestResult {
    let scratch = Scratch::new("sealed")?;
    let sha = tiny_dataset(scratch.path())?;
    let (router, _) = router(scratch.path())?;
    let store = Store::open(scratch.path())?;
    store.record_seal(&SealRecord {
        dataset_sha256: sha,
        run_id: "run-0001".to_owned(),
        opened_at: "2026-11-26T18:00:00Z".to_owned(),
        baseline_version: 1,
        final_version: 1,
    })?;
    let (status, body) = call(
        &router,
        "POST",
        "/api/runs",
        Some(r#"{"rounds":1,"candidates_per_round":1}"#),
    )
    .await?;
    assert_eq!(status, StatusCode::ACCEPTED);
    let run_id = body["id"].as_str().ok_or("run id")?.to_owned();
    let mut finished = false;
    for _ in 0..100 {
        let (status, run) = call(&router, "GET", &format!("/api/runs/{run_id}"), None).await?;
        assert_eq!(status, StatusCode::OK);
        let state = run["status"].as_str().unwrap_or_default();
        if state == "finished" || state == "failed" {
            assert_eq!(state, "finished");
            assert!(run["final"]["test"].is_null());
            finished = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(finished, "the second run must finish");
    let (status, dataset) = call(&router, "GET", "/api/dataset", None).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(dataset["sealed_test_opened"], true);
    assert_eq!(dataset["splits"]["sealed_test"], 1);
    Ok(())
}

#[tokio::test]
async fn undo_at_the_baseline_reports_nothing_to_undo() -> TestResult {
    let scratch = Scratch::new("undo")?;
    tiny_dataset(scratch.path())?;
    let (router, _) = router(scratch.path())?;
    let (status, body) = call(&router, "POST", "/api/versions/undo", None).await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "nothing_to_undo");
    Ok(())
}

#[tokio::test]
async fn the_audit_chain_and_memory_are_served_as_json() -> TestResult {
    let scratch = Scratch::new("audit")?;
    let (router, state) = router(scratch.path())?;
    state
        .store()
        .append_audit("manual.check", json!({"ok": true}))?;
    let (status, body) = call(&router, "GET", "/api/audit?limit=5", None).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().map(Vec::len), Some(1));
    let (status, verify) = call(&router, "GET", "/api/audit/verify", None).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(verify["valid"], true);
    assert_eq!(verify["entries"], 1);
    let (status, _) = call(
        &router,
        "POST",
        "/api/chat",
        Some(r#"{"message":"save a note: hello"}"#),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let (_, memory) = call(&router, "GET", "/api/memory", None).await?;
    assert_eq!(memory["items"].as_array().map(Vec::len), Some(1));
    Ok(())
}

#[tokio::test]
async fn task_intake_replaces_the_workspace_and_queues_a_run() -> TestResult {
    let scratch = Scratch::new("intake")?;
    tiny_dataset(scratch.path())?;
    let (router, _) = router(scratch.path())?;
    let mut examples = Vec::new();
    for index in 0..12 {
        let intent = if index % 2 == 0 {
            "billing"
        } else {
            "shipping"
        };
        examples.push(json!({
            "text": format!("Ticket: T{index}\nIntent: {intent}\nOrder: ORD-{:05}\n", 10000 + index),
            "truth": {"intent": intent, "order": format!("ORD-{:05}", 10000 + index)}
        }));
    }
    let payload = json!({
        "title": "Ticket routing",
        "instruction": "Read each ticket and fill intent and order.",
        "fields": [
            {"name": "intent", "kind": "lower"},
            {"name": "order", "kind": "text"}
        ],
        "examples": examples,
        "rounds": 1,
        "candidates_per_round": 2
    });
    let (status, body) = call(&router, "POST", "/api/task", Some(&payload.to_string())).await?;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body["task"]["title"], "Ticket routing");
    assert!(body["run"]["id"].as_str().is_some());
    let (status, task) = call(&router, "GET", "/api/task", None).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(task["task"]["title"], "Ticket routing");
    assert_eq!(task["dataset"]["train"], 4);
    assert_eq!(task["dataset"]["validation"], 4);
    assert_eq!(task["dataset"]["sealed_test"], 4);
    assert!(scratch.path().join("archive").is_dir());
    Ok(())
}
