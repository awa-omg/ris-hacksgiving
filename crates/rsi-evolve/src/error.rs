use rsi_agent::AgentError;
use rsi_core::CoreError;
use rsi_data::DataError;
use rsi_store::StoreError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EvolveError {
    #[error("invalid settings: {0}")]
    Settings(String),
    #[error("invalid operator: {0}")]
    Operator(String),
    #[error("the evaluator configuration changed during the run")]
    IntegrityViolation,
    #[error("the sealed test has already been opened for this dataset")]
    TestAlreadyOpened,
    #[error("proposal failed: {0}")]
    Proposal(String),
    #[error("serialization failed")]
    Serialization(#[from] serde_json::Error),
    #[error(transparent)]
    Data(#[from] DataError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error(transparent)]
    Agent(#[from] AgentError),
}

impl EvolveError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Settings(_) | Self::Operator(_) => "invalid_request",
            Self::IntegrityViolation | Self::Data(DataError::Integrity { .. }) => {
                "integrity_violation"
            }
            Self::TestAlreadyOpened | Self::Store(StoreError::SealExists) => "test_already_opened",
            Self::Data(DataError::Missing { .. }) => "unavailable",
            _ => "internal",
        }
    }

    pub fn public_message(&self) -> String {
        match self {
            Self::Settings(message) | Self::Operator(message) | Self::Proposal(message) => {
                message.clone()
            }
            Self::IntegrityViolation | Self::TestAlreadyOpened => self.to_string(),
            Self::Data(DataError::Missing { .. }) => {
                "the dataset manifest is missing; run rsi-gen first".to_owned()
            }
            Self::Data(DataError::Integrity { path }) => {
                format!("dataset file {path} does not match the manifest")
            }
            _ => "internal error".to_owned(),
        }
    }
}
