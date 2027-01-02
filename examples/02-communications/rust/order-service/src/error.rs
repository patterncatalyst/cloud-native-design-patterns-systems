//! One error type for every handler, mapped to an HTTP response in one place.
//!
//! The C++ service answers 400 and 500 with an empty body and 422 with a JSON
//! message; this mapping does the same.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// The body is not a JSON object of the expected shape.
    #[error("malformed request body")]
    BadRequest,
    /// The body parsed but a field is out of range.
    #[error("{0}")]
    Invalid(&'static str),
    /// The database failed or could not be reached.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        match self {
            Self::BadRequest => StatusCode::BAD_REQUEST.into_response(),
            Self::Invalid(message) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(ErrorBody { error: message }),
            )
                .into_response(),
            Self::Database(source) => {
                // The cause goes to the log; the caller gets no detail.
                tracing::error!(error = %source, "database error");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}
