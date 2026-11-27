use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use rsi_agent::{
    AgentError, BoxFuture, ChatModel, Message, ModelMode, ModelReply, ToolDefinition, Usage,
};
use rsi_core::{Example, Field, Rule, Truth};
use rsi_data::{Artifact, Dataset, Kind, Task, TaskField, write_task_dataset};
use rsi_evolve::{
    DeterministicProposer, EvolveSettings, LlmProposer, Operator, Prices, Proposal,
    ProposalContext, Proposer, RunPlan, baseline_spec, ensure_baseline, error_report, execute,
};
use rsi_store::{Decision, RunRecord, RunStatus, Store, VersionRecord, now_rfc3339, write_atomic};
use serde_json::json;

type TestResult = Result<(), Box<dyn Error>>;

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Result<Self, Box<dyn Error>> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path =
            std::env::temp_dir().join(format!("rsi-evolve-{label}-{}-{nanos}", std::process::id()));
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

fn money(cents: i64) -> String {
    format!("{},{:02}", cents / 100, cents % 100)
}

fn example(index: usize) -> Example {
    let vendors = [
        ("AMZN Mktp US*2K3", "Amazon"),
        ("Mercadona", "Mercadona"),
        ("ZARA ESPANA SA", "Zara"),
    ];
    let clients = [("ACME S.L.", "Acme"), ("Globex", "Globex")];
    let (vendor_raw, vendor) = vendors[index % vendors.len()];
    let (client_raw, client) = clients[index % clients.len()];
    let day = 1 + index % 27;
    let total = 1_000 + i64::try_from(index * 357).unwrap_or(0);
    let tip = total / 11;
    let subtotal = total - tip;
    Example {
        id: format!("ex-{index:03}"),
        text: format!(
            "Comercio: {vendor_raw}\nCliente: {client_raw}\nFecha: {day:02}/03/2026\nSUBTOTAL: {}\nPROPINA: {}\nTOTAL A PAGAR: {}\n",
            money(subtotal),
            money(tip),
            money(total)
        ),
        truth: Truth::new(BTreeMap::from([
            ("date".to_owned(), format!("2026-03-{day:02}")),
            ("vendor".to_owned(), vendor.to_owned()),
            ("client".to_owned(), client.to_owned()),
            ("total".to_owned(), total.to_string()),
        ])),
    }
}

fn write_fixture(root: &Path, train: usize, validation: usize, sealed: usize) -> TestResult {
    let train_set: Vec<Example> = (0..train).map(example).collect();
    let validation_set: Vec<Example> = (0..validation).map(|index| example(index + 100)).collect();
    let sealed_set: Vec<Example> = (0..sealed).map(|index| example(index + 1_000)).collect();
    let artifacts = vec![
        Artifact {
            path: "eval/train.json".to_owned(),
            bytes: serde_json::to_vec_pretty(&train_set)?,
        },
        Artifact {
            path: "eval/validation.json".to_owned(),
            bytes: serde_json::to_vec_pretty(&validation_set)?,
        },
        Artifact {
            path: "sealed/test.json".to_owned(),
            bytes: serde_json::to_vec_pretty(&sealed_set)?,
        },
    ];
    let task = Task {
        id: "receipts".to_owned(),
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
    write_task_dataset(
        root,
        &task,
        &train_set,
        &validation_set,
        &sealed_set,
        artifacts,
    )?;
    Ok(())
}

fn standard_fixture(root: &Path) -> TestResult {
    write_fixture(root, 30, 20, 15)
}

fn queued(store: &Store) -> Result<RunRecord, Box<dyn Error>> {
    let record = RunRecord {
        id: store.next_run_id()?,
        status: RunStatus::Queued,
        started_at: now_rfc3339(),
        finished_at: None,
        error: None,
        baseline_version: None,
        rounds: Vec::new(),
        final_result: None,
    };
    store.save_run(&record)?;
    Ok(record)
}

fn settings(rounds: u32, candidates: u32, budget: f64) -> Result<EvolveSettings, Box<dyn Error>> {
    Ok(EvolveSettings::new(rounds, candidates, budget)?)
}

fn plan<'a>(
    store: &'a Store,
    root: &'a Path,
    proposer: &'a dyn Proposer,
    settings: EvolveSettings,
) -> Result<RunPlan<'a>, Box<dyn Error>> {
    Ok(RunPlan {
        store,
        data_dir: root,
        settings,
        prices: Prices::new(0.15, 0.5)?,
        proposer,
    })
}

fn dataset_sha(root: &Path) -> Result<String, Box<dyn Error>> {
    Ok(Dataset::open(root)?.manifest_sha256().to_owned())
}

#[derive(Debug)]
struct Scripted {
    reply: String,
}

impl ChatModel for Scripted {
    fn mode(&self) -> ModelMode {
        ModelMode::Offline
    }

    fn complete<'a>(
        &'a self,
        _messages: &'a [Message],
        _tools: &'a [ToolDefinition],
    ) -> BoxFuture<'a, Result<ModelReply, AgentError>> {
        let reply = ModelReply {
            content: Some(self.reply.clone()),
            tool_calls: Vec::new(),
            usage: Some(Usage {
                prompt_tokens: 1_000_000,
                completion_tokens: 0,
            }),
        };
        Box::pin(async move { Ok(reply) })
    }
}

#[derive(Debug)]
struct Costly;

impl Proposer for Costly {
    fn propose<'a>(
        &'a self,
        _context: ProposalContext<'a>,
    ) -> BoxFuture<'a, Result<Proposal, rsi_evolve::EvolveError>> {
        Box::pin(async move {
            Ok(Proposal {
                operators: vec![Operator::AddPattern {
                    field: "total".into(),
                    label: "TOTAL A PAGAR".to_owned(),
                }],
                llm_calls: 1,
                cost_usd: 5.0,
                note: None,
            })
        })
    }
}

#[derive(Debug)]
struct Noop;

impl Proposer for Noop {
    fn propose<'a>(
        &'a self,
        _context: ProposalContext<'a>,
    ) -> BoxFuture<'a, Result<Proposal, rsi_evolve::EvolveError>> {
        Box::pin(async move {
            Ok(Proposal {
                operators: vec![Operator::AddValidator {
                    field: Field::new("total"),
                    rule: Rule::MoneyPositive,
                }],
                ..Proposal::default()
            })
        })
    }
}

#[derive(Debug)]
struct Tamper {
    target: PathBuf,
}

impl Proposer for Tamper {
    fn propose<'a>(
        &'a self,
        _context: ProposalContext<'a>,
    ) -> BoxFuture<'a, Result<Proposal, rsi_evolve::EvolveError>> {
        Box::pin(async move {
            let mut bytes = fs::read(&self.target)
                .map_err(|source| rsi_evolve::EvolveError::Proposal(source.to_string()))?;
            bytes.extend_from_slice(b"\n");
            write_atomic(&self.target, &bytes)?;
            Ok(Proposal::default())
        })
    }
}

#[tokio::test]
async fn sealed_test_is_opened_once_per_dataset() -> TestResult {
    let scratch = Scratch::new("seal")?;
    standard_fixture(scratch.path())?;
    let store = Store::open(scratch.path())?;
    let proposer = DeterministicProposer;

    let first = execute(
        &plan(&store, scratch.path(), &proposer, settings(2, 4, 1.0)?)?,
        queued(&store)?,
    )
    .await?;
    assert_eq!(first.status, RunStatus::Finished);
    let test = first
        .final_result
        .as_ref()
        .and_then(|result| result.test.clone())
        .ok_or("the first finished run must open the sealed test")?;
    assert_eq!(test.examples, 15);
    let seal = store
        .seal(&dataset_sha(scratch.path())?)?
        .ok_or("the seal must be recorded")?;
    assert_eq!(seal.run_id, first.id);

    let second = execute(
        &plan(&store, scratch.path(), &proposer, settings(2, 4, 1.0)?)?,
        queued(&store)?,
    )
    .await?;
    assert_eq!(second.status, RunStatus::Finished);
    assert!(
        second
            .final_result
            .as_ref()
            .and_then(|result| result.test.as_ref())
            .is_none()
    );
    assert!(!second.rounds.is_empty());
    let kept = store
        .seal(&dataset_sha(scratch.path())?)?
        .ok_or("the original seal must remain")?;
    assert_eq!(kept.run_id, first.id);
    let baseline_id = first.baseline_version.ok_or("baseline id recorded")?;
    let baseline = store
        .version(baseline_id)?
        .ok_or("baseline version stored")?;
    assert!(baseline.metrics.test.is_some());
    Ok(())
}

#[tokio::test]
async fn a_run_improves_validation_and_records_every_decision() -> TestResult {
    let scratch = Scratch::new("improve")?;
    standard_fixture(scratch.path())?;
    let store = Store::open(scratch.path())?;
    let proposer = DeterministicProposer;
    let finished = execute(
        &plan(&store, scratch.path(), &proposer, settings(2, 12, 1.0)?)?,
        queued(&store)?,
    )
    .await?;
    assert_eq!(finished.status, RunStatus::Finished);
    let result = finished
        .final_result
        .as_ref()
        .ok_or("finished runs carry a result")?;
    assert!(result.validation.active > result.validation.baseline);
    let accepted: Vec<u64> = finished
        .rounds
        .iter()
        .filter_map(|round| round.accepted_version)
        .collect();
    assert!(!accepted.is_empty());
    for round in &finished.rounds {
        for candidate in &round.candidates {
            match candidate.decision {
                Decision::Accepted => assert!(candidate.reason.contains("meets the minimum")),
                Decision::Rejected => assert!(!candidate.reason.contains("meets the minimum")),
            }
        }
    }
    let audit = store.audit_entries()?;
    let kinds: Vec<&str> = audit.iter().map(|entry| entry.kind.as_str()).collect();
    assert!(kinds.contains(&"candidate.evaluated"));
    assert!(kinds.contains(&"candidate.decided"));
    assert!(kinds.contains(&"version.accepted"));
    assert!(store.verify_audit()?.valid);
    Ok(())
}

#[tokio::test]
async fn rounds_without_gain_leave_the_active_version_alone() -> TestResult {
    let scratch = Scratch::new("nogain")?;
    standard_fixture(scratch.path())?;
    let store = Store::open(scratch.path())?;
    let finished = execute(
        &plan(&store, scratch.path(), &Noop, settings(1, 3, 1.0)?)?,
        queued(&store)?,
    )
    .await?;
    assert_eq!(finished.status, RunStatus::Finished);
    let round = finished.rounds.first().ok_or("one round recorded")?;
    assert_eq!(round.accepted_version, None);
    let decision = round
        .candidates
        .first()
        .ok_or("the candidate is recorded")?;
    assert!(decision.reason.contains("below the minimum"));
    assert_eq!(store.versions()?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn candidates_over_the_run_budget_are_never_accepted() -> TestResult {
    let scratch = Scratch::new("budget")?;
    standard_fixture(scratch.path())?;
    let store = Store::open(scratch.path())?;
    let finished = execute(
        &plan(&store, scratch.path(), &Costly, settings(1, 2, 1.0)?)?,
        queued(&store)?,
    )
    .await?;
    let round = finished.rounds.first().ok_or("one round recorded")?;
    assert_eq!(round.accepted_version, None);
    assert!(
        round
            .candidates
            .iter()
            .all(|candidate| candidate.reason == "run budget exceeded")
    );
    assert_eq!(store.versions()?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_tampered_evaluator_fails_the_run_and_restores_the_active_version() -> TestResult {
    let scratch = Scratch::new("tamper")?;
    standard_fixture(scratch.path())?;
    let store = Store::open(scratch.path())?;
    let validation = scratch.path().join("eval").join("validation.json");
    let tamper = Tamper { target: validation };
    let failed = execute(
        &plan(&store, scratch.path(), &tamper, settings(1, 2, 1.0)?)?,
        queued(&store)?,
    )
    .await?;
    assert_eq!(failed.status, RunStatus::Failed);
    assert_eq!(
        failed.error.as_ref().map(|error| error.code.as_str()),
        Some("integrity_violation")
    );
    assert!(failed.final_result.is_none());
    assert!(store.seal(&dataset_sha(scratch.path())?)?.is_none());
    let baseline_id = failed.baseline_version.ok_or("baseline id recorded")?;
    assert_eq!(store.active_version_id()?, Some(baseline_id));
    Ok(())
}

#[test]
fn invalid_settings_never_reach_the_engine() {
    assert!(EvolveSettings::new(9, 12, 1.0).is_err());
    assert!(EvolveSettings::new(3, 13, 1.0).is_err());
    assert!(EvolveSettings::new(8, 12, 1.0).is_ok());
}

fn task_fixture() -> Task {
    Task {
        id: "receipts".to_owned(),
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
    }
}

#[tokio::test]
async fn llm_proposals_are_checked_against_the_schema_and_priced() -> TestResult {
    let task = task_fixture();
    let spec = baseline_spec(&task)?;
    let train: Vec<Example> = (0..6).map(example).collect();
    let report = error_report(&spec, &train)?;
    let reply = json!({
        "operators": [
            {"op": "add_pattern", "field": "total", "label": "TOTAL A PAGAR"},
            {"op": "add_pattern", "field": "total", "label": "TOTAL (.*)"},
            {"op": "drop_everything"},
            {"op": "add_validator", "field": "total", "rule": "money_positive", "extra": true}
        ]
    })
    .to_string();
    let proposer = LlmProposer::new(Arc::new(Scripted { reply }), Prices::new(0.15, 0.5)?);
    let proposal = proposer
        .propose(ProposalContext {
            spec: &spec,
            train: &train,
            report: &report,
            instruction: "Extract fields.",
            max_operators: 12,
            budget_remaining_usd: 1.0,
        })
        .await?;
    assert!(proposal.operators.len() > 1);
    assert!(proposal.operators.iter().any(|operator| matches!(
        operator,
        Operator::AddPattern { label, .. } if label == "TOTAL A PAGAR"
    )));
    assert!(proposal.operators.iter().all(|operator| !matches!(
        operator,
        Operator::AddPattern { label, .. } if label.contains("(.*)")
    )));
    assert_eq!(proposal.llm_calls, 1);
    assert!((proposal.cost_usd - 0.15).abs() < 1e-9);
    Ok(())
}

#[tokio::test]
async fn llm_proposals_are_skipped_when_the_budget_cannot_cover_them() -> TestResult {
    let task = task_fixture();
    let spec = baseline_spec(&task)?;
    let train: Vec<Example> = (0..2).map(example).collect();
    let report = error_report(&spec, &train)?;
    let proposer = LlmProposer::new(
        Arc::new(Scripted {
            reply: "{\"operators\": []}".to_owned(),
        }),
        Prices::new(0.15, 0.5)?,
    );
    let proposal = proposer
        .propose(ProposalContext {
            spec: &spec,
            train: &train,
            report: &report,
            instruction: "Extract fields.",
            max_operators: 12,
            budget_remaining_usd: 0.0,
        })
        .await?;
    assert_eq!(proposal.llm_calls, 0);
    assert!(proposal.operators.is_empty());
    assert!(proposal.note.is_some());
    Ok(())
}

#[test]
fn baseline_is_stored_once_and_marked_active() -> TestResult {
    let scratch = Scratch::new("baseline")?;
    standard_fixture(scratch.path())?;
    let store = Store::open(scratch.path())?;
    let validation: Vec<Example> = (0..20).map(|index| example(index + 100)).collect();
    let task = task_fixture();
    let spec = baseline_spec(&task)?;
    let first: VersionRecord = ensure_baseline(&store, &validation, &spec)?;
    let second = ensure_baseline(&store, &validation, &spec)?;
    assert_eq!(first.id, second.id);
    assert_eq!(first.name, "baseline");
    assert_eq!(store.versions()?.len(), 1);
    assert_eq!(store.active_version_id()?, Some(first.id));
    assert_eq!(baseline_spec(&task)?.steps.len(), 4);
    let dataset = Dataset::open(scratch.path())?;
    assert_eq!(dataset.split_count(rsi_data::Split::Train), 30);
    Ok(())
}
