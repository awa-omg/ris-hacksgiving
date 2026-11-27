use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rsi_core::Spec;
use rsi_store::{
    FieldMetrics, RunRecord, RunStatus, SealRecord, Store, StoreError, VersionMetrics,
    VersionRecord,
};
use serde_json::json;

type TestResult = Result<(), Box<dyn Error>>;

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Result<Self, Box<dyn Error>> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path =
            std::env::temp_dir().join(format!("rsi-store-{label}-{}-{nanos}", std::process::id()));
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

fn metrics() -> VersionMetrics {
    VersionMetrics {
        macro_accuracy: Some(0.5),
        exact_rate: Some(0.25),
        fields: FieldMetrics(BTreeMap::from([
            ("date".to_owned(), 0.5),
            ("vendor".to_owned(), 0.5),
            ("client".to_owned(), 0.5),
            ("total".to_owned(), 0.5),
        ])),
        steps: 0,
        llm_calls: 0,
        cost_usd: 0.0,
        validation_examples: 4,
        test: None,
    }
}

fn version(id: u64, parent: Option<u64>) -> Result<VersionRecord, Box<dyn Error>> {
    Ok(VersionRecord {
        id,
        parent,
        name: format!("v{id}"),
        created_at: "2026-11-26T18:00:00Z".to_owned(),
        spec: Spec::from_json(r#"{"name":"v","steps":[]}"#)?,
        metrics: metrics(),
    })
}

#[test]
fn audit_chain_verifies_and_reports_the_first_broken_sequence() -> TestResult {
    let scratch = Scratch::new("audit")?;
    let store = Store::open(scratch.path())?;
    store.append_audit("run.started", json!({"run": "run-0001"}))?;
    store.append_audit("candidate.evaluated", json!({"macro": 0.5}))?;
    let third = store.append_audit("run.finished", json!({"ok": true}))?;

    let report = store.verify_audit()?;
    assert!(report.valid);
    assert_eq!(report.entries, 3);
    assert_eq!(report.head.as_deref(), Some(third.hash.as_str()));
    assert_eq!(report.broken_at, None);

    let path = scratch.path().join("state").join("audit.jsonl");
    let text = fs::read_to_string(&path)?;
    let tampered = text.replacen("candidate.evaluated", "candidate.forged", 1);
    fs::write(&path, tampered)?;

    let report = store.verify_audit()?;
    assert!(!report.valid);
    assert_eq!(report.broken_at, Some(2));
    assert_eq!(report.entries, 2);
    Ok(())
}

#[test]
fn audit_links_each_entry_to_the_previous_hash() -> TestResult {
    let scratch = Scratch::new("links")?;
    let store = Store::open(scratch.path())?;
    let first = store.append_audit("a", json!({}))?;
    let second = store.append_audit("b", json!({}))?;
    assert_eq!(first.seq, 1);
    assert_eq!(first.prev_hash, None);
    assert_eq!(second.seq, 2);
    assert_eq!(second.prev_hash.as_deref(), Some(first.hash.as_str()));
    let entries = store.audit_entries()?;
    assert_eq!(entries.len(), 2);
    Ok(())
}

#[test]
fn versions_track_the_active_pointer_and_reject_unknown_targets() -> TestResult {
    let scratch = Scratch::new("versions")?;
    let store = Store::open(scratch.path())?;
    assert_eq!(store.active_version_id()?, None);
    assert_eq!(store.next_version_id()?, 1);
    store.save_version(&version(1, None)?)?;
    store.save_version(&version(2, Some(1))?)?;
    store.set_active_version(2)?;
    assert_eq!(store.active_version_id()?, Some(2));
    assert_eq!(store.next_version_id()?, 3);
    assert!(matches!(
        store.set_active_version(9),
        Err(StoreError::VersionNotFound(9))
    ));
    let listed = store.versions()?;
    assert_eq!(listed.len(), 2);
    assert_eq!(store.version(2)?.and_then(|record| record.parent), Some(1));
    Ok(())
}

#[test]
fn memory_search_is_case_insensitive_and_newest_first() -> TestResult {
    let scratch = Scratch::new("memory")?;
    let store = Store::open(scratch.path())?;
    store.save_memory("Invoice", "Pay at FreshMart")?;
    store.save_memory("Note", "review the total")?;
    store.save_memory("Other", "FRESHMART again")?;
    let found = store.search_memories("freshmart", 10)?;
    let titles: Vec<&str> = found.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, vec!["Other", "Invoice"]);
    assert_eq!(store.search_memories("freshmart", 1)?.len(), 1);
    Ok(())
}

#[test]
fn a_seal_can_be_recorded_only_once() -> TestResult {
    let scratch = Scratch::new("seal")?;
    let store = Store::open(scratch.path())?;
    let seal = SealRecord {
        dataset_sha256: "a".repeat(64),
        run_id: "run-0001".to_owned(),
        opened_at: "2026-11-26T18:00:00Z".to_owned(),
        baseline_version: 1,
        final_version: 2,
    };
    store.record_seal(&seal)?;
    assert!(matches!(
        store.record_seal(&seal),
        Err(StoreError::SealExists)
    ));
    assert_eq!(store.seal(&seal.dataset_sha256)?, Some(seal.clone()));
    let other = "f".repeat(64);
    assert_eq!(store.seal(&other)?, None);
    let other_seal = SealRecord {
        dataset_sha256: other,
        ..seal
    };
    store.record_seal(&other_seal)?;
    assert!(store.seal("not-a-digest").is_err());
    Ok(())
}

#[test]
fn runs_get_sequential_identifiers_and_reject_malformed_ids() -> TestResult {
    let scratch = Scratch::new("runs")?;
    let store = Store::open(scratch.path())?;
    let id = store.next_run_id()?;
    assert_eq!(id, "run-0001");
    store.save_run(&RunRecord {
        id: id.clone(),
        status: RunStatus::Queued,
        started_at: "2026-11-26T18:00:00Z".to_owned(),
        finished_at: None,
        error: None,
        baseline_version: None,
        rounds: Vec::new(),
        final_result: None,
    })?;
    assert_eq!(store.next_run_id()?, "run-0002");
    assert!(store.run(&id)?.is_some());
    assert!(store.run("../secrets").ok().flatten().is_none());
    assert!(
        store
            .save_run(&RunRecord {
                id: "../escape".to_owned(),
                status: RunStatus::Failed,
                started_at: String::new(),
                finished_at: None,
                error: None,
                baseline_version: None,
                rounds: Vec::new(),
                final_result: None,
            })
            .is_err()
    );
    Ok(())
}
