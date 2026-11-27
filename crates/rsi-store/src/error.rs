use std::io;
use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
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
    #[error("corrupt store file {path}: {reason}")]
    Corrupt { path: PathBuf, reason: String },
    #[error("invalid identifier `{0}`")]
    InvalidIdentifier(String),
    #[error("version {0} does not exist")]
    VersionNotFound(u64),
    #[error("the sealed test has already been opened for this dataset")]
    SealExists,
    #[error("store lock is poisoned")]
    Poisoned,
}
