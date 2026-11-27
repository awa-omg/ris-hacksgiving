use std::io;
use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DataError {
    #[error("I/O error on {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid JSON in {path}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("dataset manifest not found at {path}")]
    Missing { path: PathBuf },
    #[error("{path} does not match the dataset manifest")]
    Integrity { path: String },
    #[error("invalid dataset: {0}")]
    Invalid(String),
    #[error("PDF error: {0}")]
    Pdf(String),
    #[error("text extracted for {0} does not match the generated receipt")]
    Extraction(String),
    #[error(transparent)]
    Store(#[from] rsi_store::StoreError),
}
