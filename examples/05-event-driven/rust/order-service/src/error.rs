//! Errors the HTTP layer can produce, and their mapping to responses.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use tracing::error;

use crate::publisher::PublishError;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// The body is not a JSON object with a string `sku` and an integer `quantity`.
    #[error("sku and quantity required")]
    InvalidRequest,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("event not published: {0}")]
    EventNotPublished(#[from] PublishError),
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: &'static str,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match &self {
            AppError::InvalidRequest => (StatusCode::BAD_REQUEST, "sku and quantity required"),
            AppError::Database(err) => {
                error!(%err, "database error");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal error")
            }
            AppError::EventNotPublished(err) => {
                // The order row exists but its event was not delivered: do not report the
                // order as placed.
                error!(%err, "Kafka send failed");
                (StatusCode::SERVICE_UNAVAILABLE, "event not published")
            }
        };
        (status, Json(ErrorBody { error: message })).into_response()
    }
}
