#![allow(clippy::missing_errors_doc, clippy::must_use_candidate)]

pub mod baseline;
pub mod engine;
pub mod error;
pub mod integrity;
pub mod llm;
pub mod measure;
pub mod operator;
pub mod proposer;
pub mod settings;

pub use baseline::{BASELINE_NAME, baseline_spec, ensure_baseline};
pub use engine::{RunPlan, execute};
pub use error::EvolveError;
pub use integrity::{evaluator_digest, evaluator_intact};
pub use llm::LlmProposer;
pub use measure::{ErrorReport, Measure, error_report, measure};
pub use operator::{AliasPair, Operator, apply, describe, validate};
pub use proposer::{
    DeterministicProposer, Proposal, ProposalContext, Proposer, deterministic_operators,
};
pub use settings::{EvolveSettings, MAX_CANDIDATES, MAX_ROUNDS, MIN_GAIN, Prices};
