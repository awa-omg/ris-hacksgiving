use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use rsi_agent::AgentError;
use rsi_data::DataError;
use rsi_evolve::EvolveError;
use rsi_store::StoreError;
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, code, message)
    }

    pub fn rate_limited() -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "too many requests from this address; try again later",
        )
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", message)
    }

    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "internal error",
        )
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = json!({"error": {"code": self.code, "message": self.message}});
        (self.status, Json(body)).into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(_error: StoreError) -> Self {
        Self::internal()
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(_error: serde_json::Error) -> Self {
        Self::internal()
    }
}

impl From<DataError> for ApiError {
    fn from(error: DataError) -> Self {
        match error {
            DataError::Missing { .. } => Self::unavailable(
                "the dataset manifest is missing; run rsi-gen to create the dataset",
            ),
            DataError::Invalid(message) => Self::invalid(message),
            DataError::Integrity { .. } => Self::new(
                StatusCode::CONFLICT,
                "integrity_violation",
                "a dataset file does not match the manifest",
            ),
            _ => Self::internal(),
        }
    }
}

impl From<EvolveError> for ApiError {
    fn from(error: EvolveError) -> Self {
        match error.code() {
            "invalid_request" => Self::invalid(error.public_message()),
            "test_already_opened" => Self::conflict("test_already_opened", error.public_message()),
            "unavailable" => Self::unavailable(error.public_message()),
            _ => Self::internal(),
        }
    }
}

impl From<AgentError> for ApiError {
    fn from(error: AgentError) -> Self {
        match error {
            AgentError::ModelUnavailable(_) => {
                Self::unavailable("the model is not available right now")
            }
            AgentError::InvalidInput(message) => Self::invalid(message),
            _ => Self::internal(),
        }
    }
}
