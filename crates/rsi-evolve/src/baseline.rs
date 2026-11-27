use rsi_core::{Example, Spec};
use rsi_store::{Store, VersionRecord, now_rfc3339};
use serde_json::json;

use crate::error::EvolveError;
use crate::measure::{measure, metrics_for};

pub const BASELINE_NAME: &str = "baseline";

const BASELINE_JSON: &str = r#"{"name":"baseline","steps":[
    {"op":"extract","field":"date","patterns":["(?m)^Date:[ \\t]*(\\S+)"],"normalize":"date"},
    {"op":"extract","field":"vendor","patterns":["(?m)^Vendor:[ \\t]*(.+)$"],"normalize":"text"},
    {"op":"extract","field":"client","patterns":["(?m)^Client:[ \\t]*(.+)$"],"normalize":"text"},
    {"op":"extract","field":"total","patterns":["TOTAL[ \\t:]*([0-9.,]+)"],"normalize":"money"}
]}"#;

pub fn baseline_spec() -> Result<Spec, EvolveError> {
    Ok(Spec::from_json(BASELINE_JSON)?)
}

pub fn ensure_baseline(
    store: &Store,
    validation: &[Example],
) -> Result<VersionRecord, EvolveError> {
    let existing = store
        .versions()?
        .into_iter()
        .find(|record| record.parent.is_none());
    let root = existing.map_or_else(|| create_baseline(store, validation), Ok)?;
    if store.active_version_id()?.is_none() {
        store.set_active_version(root.id)?;
    }
    Ok(root)
}

fn create_baseline(store: &Store, validation: &[Example]) -> Result<VersionRecord, EvolveError> {
    let spec = baseline_spec()?;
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
