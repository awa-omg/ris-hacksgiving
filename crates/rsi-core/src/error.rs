use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid regular expression `{pattern}`: {source}")]
    Pattern {
        pattern: String,
        #[source]
        source: regex::Error,
    },
    #[error("invalid spec: {0}")]
    InvalidSpec(String),
    #[error("expected {examples} predictions for {examples} examples, got {predictions}")]
    LengthMismatch { examples: usize, predictions: usize },
    #[error(transparent)]
    Native(#[from] rsi_native::NativeError),
}
