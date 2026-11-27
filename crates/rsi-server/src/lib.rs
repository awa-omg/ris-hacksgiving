#![allow(clippy::missing_errors_doc, clippy::must_use_candidate)]

pub mod api;
pub mod app;
pub mod chat;
pub mod config;
pub mod error;
pub mod limits;
pub mod state;

pub use app::{MAX_BODY_BYTES, build_router};
pub use config::{ConfigError, ServerConfig};
pub use error::ApiError;
pub use state::{AppState, StartupError};
