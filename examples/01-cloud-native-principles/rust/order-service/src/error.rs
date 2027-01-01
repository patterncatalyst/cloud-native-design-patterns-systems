//! One error type for every handler, mapped to an HTTP response in one place.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::telemetry;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// The caller sent a missing or malformed parameter.
    #[error("{0}")]
    BadRequest(&'static str),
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
            Self::BadRequest(reason) => {
                (StatusCode::BAD_REQUEST, Json(ErrorBody { error: reason })).into_response()
            }
            Self::Database(source) => {
                // The cause goes to the log with the trace id; the caller gets no detail.
                tracing::error!(
                    trace_id = %telemetry::current_trace_id().unwrap_or_default(),
                    "database error: {source}"
                );
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorBody {
                        error: "internal error",
                    }),
                )
                    .into_response()
            }
        }
    }
}
