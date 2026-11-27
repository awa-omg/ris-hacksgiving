use rsi_core::Spec;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub lower: f64,
    pub upper: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct FieldMetrics {
    pub date: Option<f64>,
    pub vendor: Option<f64>,
    pub client: Option<f64>,
    pub total: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionTest {
    pub examples: u64,
    pub macro_accuracy: f64,
    pub exact_rate: f64,
    pub interval_95: Bounds,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionMetrics {
    pub macro_accuracy: Option<f64>,
    pub exact_rate: Option<f64>,
    pub fields: FieldMetrics,
    pub steps: u64,
    pub llm_calls: u64,
    pub cost_usd: f64,
    pub validation_examples: u64,
    pub test: Option<VersionTest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionRecord {
    pub id: u64,
    pub parent: Option<u64>,
    pub name: String,
    pub created_at: String,
    pub spec: Spec,
    pub metrics: VersionMetrics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivePointer {
    pub active: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryItem {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Queued,
    Running,
    Finished,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Accepted,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CandidateRecord {
    pub id: String,
    pub label: String,
    pub macro_accuracy: Option<f64>,
    pub delta: Option<f64>,
    pub llm_calls: u64,
    pub cost_usd: f64,
    pub decision: Decision,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoundRecord {
    pub index: u32,
    pub candidates: Vec<CandidateRecord>,
    pub accepted_version: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ValidationSummary {
    pub baseline: f64,
    pub active: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunTest {
    pub baseline_macro_accuracy: f64,
    pub active_macro_accuracy: f64,
    pub active_exact_rate: f64,
    pub interval_95: Bounds,
    pub examples: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FinalResult {
    pub active_version: u64,
    pub validation: ValidationSummary,
    pub test: Option<RunTest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    pub id: String,
    pub status: RunStatus,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub error: Option<RunError>,
    pub baseline_version: Option<u64>,
    pub rounds: Vec<RoundRecord>,
    #[serde(rename = "final")]
    pub final_result: Option<FinalResult>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SealRecord {
    pub dataset_sha256: String,
    pub run_id: String,
    pub opened_at: String,
    pub baseline_version: u64,
    pub final_version: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub seq: u64,
    pub at: String,
    pub kind: String,
    pub detail: Value,
    pub prev_hash: Option<String>,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditVerification {
    pub valid: bool,
    pub entries: u64,
    pub head: Option<String>,
    pub broken_at: Option<u64>,
}
