#![allow(clippy::missing_errors_doc, clippy::must_use_candidate)]

pub mod audit;
pub mod error;
pub mod fsio;
pub mod records;
pub mod store;
pub mod util;

pub use error::StoreError;
pub use fsio::write_atomic;
pub use records::{
    ActivePointer, AuditEntry, AuditVerification, Bounds, CandidateRecord, Decision, FieldMetrics,
    FinalResult, MemoryItem, RoundRecord, RunError, RunRecord, RunStatus, RunTest, SealRecord,
    ValidationSummary, VersionMetrics, VersionRecord, VersionTest,
};
pub use store::Store;
pub use util::{canonical_json, now_rfc3339, sha256_hex};
