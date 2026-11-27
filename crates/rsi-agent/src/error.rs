use rsi_data::DataError;
use rsi_store::StoreError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("ruta rechazada: {0}")]
    PathRejected(&'static str),
    #[error("file not found")]
    NotFound,
    #[error("the file exceeds the 64 KiB limit")]
    TooLarge,
    #[error("the file is neither UTF-8 text nor PDF")]
    UnsupportedContent,
    #[error("no se pudo extraer el texto del PDF")]
    PdfUnreadable,
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Configuration(String),
    #[error("the model is unavailable: {0}")]
    ModelUnavailable(String),
    #[error("error interno de almacenamiento")]
    Storage,
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Data(#[from] DataError),
}
