use rsi_core::{Example, Spec};
use rsi_data::Task;
use rsi_store::{Store, VersionRecord, now_rfc3339};
use serde_json::json;

use crate::error::EvolveError;
use crate::measure::{measure, metrics_for};

pub const BASELINE_NAME: &str = "baseline";

pub fn baseline_spec(task: &Task) -> Result<Spec, EvolveError> {
    let spec = task.baseline_spec();
    if spec.steps.is_empty() {
        return Err(EvolveError::Proposal(
            "the task has no fields to extract".to_owned(),
        ));
    }
    Ok(spec)
}

pub fn ensure_baseline(
    store: &Store,
    validation: &[Example],
    spec: &Spec,
) -> Result<VersionRecord, EvolveError> {
    let existing = store
        .versions()?
        .into_iter()
        .find(|record| record.parent.is_none());
    let root = existing.map_or_else(|| create_baseline(store, validation, spec), Ok)?;
    if store.active_version_id()?.is_none() {
        store.set_active_version(root.id)?;
    }
    Ok(root)
}

fn create_baseline(
    store: &Store,
    validation: &[Example],
    spec: &Spec,
) -> Result<VersionRecord, EvolveError> {
    let mut spec = spec.clone();
    BASELINE_NAME.clone_into(&mut spec.name);
    let measured = measure(&spec, validation)?;
    let record = VersionRecord {
        id: store.next_version_id()?,
        parent: None,
        name: BASELINE_NAME.to_owned(),
        created_at: now_rfc3339(),
        metrics: metrics_for(&measured, &spec, 0, 0.0),
        spec,
    };
    store.save_version(&record)?;
    store.append_audit(
        "baseline.created",
        json!({"version": record.id, "macro_accuracy": measured.macro_accuracy}),
    )?;
    Ok(record)
}
