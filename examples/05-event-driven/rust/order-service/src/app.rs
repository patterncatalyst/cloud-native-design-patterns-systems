//! Router, handlers and shared state.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use events::OrderPlaced;
use events::telemetry::current_trace_id;
use opentelemetry::global;
use opentelemetry::trace::Status;
use opentelemetry_http::HeaderExtractor;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower_http::trace::TraceLayer;
use tracing::field::Empty;
use tracing::{Span, debug, info, info_span};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use uuid::Uuid;

use crate::error::AppError;
use crate::model::{NewOrder, OrderResponse, OrderRow};
use crate::publisher::EventPublisher;

/// Status a new order starts in.
const INITIAL_STATUS: &str = "pending";

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub publisher: Arc<EventPublisher>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/orders", get(list_orders).post(create_order))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(request_span)
                .on_response(record_response),
        )
        .with_state(state)
}

/// Server span for one request, parented on the caller's `traceparent` when there is one.
fn request_span(request: &Request) -> Span {
    let method = request.method();
    let path = request.uri().path();
    let span = info_span!(
        "request",
        otel.name = %format!("{method} {path}"),
        otel.kind = "server",
        http.request.method = %method,
        url.path = %path,
        http.response.status_code = Empty,
        order.id = Empty,
    );
    let parent = global::get_text_map_propagator(|propagator| {
        propagator.extract(&HeaderExtractor(request.headers()))
    });
    if let Err(err) = span.set_parent(parent) {
        debug!(%err, "could not attach the remote trace parent");
    }
    span
}

/// Records the response status on the request span and flags server errors.
fn record_response(response: &Response, _latency: Duration, span: &Span) {
    let status = response.status();
    span.record("http.response.status_code", status.as_u16());
    if status.is_server_error() {
        span.set_status(Status::error(status.to_string()));
    }
}

async fn healthz() -> Json<Value> {
    Json(json!({"status": "ok"}))
}

async fn create_order(
    State(state): State<AppState>,
    body: Result<Json<NewOrder>, JsonRejection>,
) -> Result<(StatusCode, Json<OrderResponse>), AppError> {
    let Json(new_order) = body.map_err(|rejection| {
        debug!(%rejection, "rejected request body");
        AppError::InvalidRequest
    })?;

    let row = OrderRow {
        id: Uuid::new_v4().to_string(),
        sku: new_order.sku,
        quantity: new_order.quantity,
        status: INITIAL_STATUS.to_owned(),
    };
    sqlx::query("INSERT INTO orders (id, sku, quantity, status) VALUES ($1, $2, $3, $4)")
        .bind(&row.id)
        .bind(&row.sku)
        .bind(row.quantity)
        .bind(&row.status)
        .execute(&state.pool)
        .await?;

    state.publisher.publish(&OrderPlaced::from(&row)).await?;

    Span::current().record("order.id", row.id.as_str());
    info!(
        order_id = %row.id,
        sku = %row.sku,
        trace_id = %current_trace_id(),
        "order placed"
    );
    Ok((StatusCode::CREATED, Json(row.into())))
}

async fn list_orders(State(state): State<AppState>) -> Result<Json<Vec<OrderResponse>>, AppError> {
    let rows: Vec<OrderRow> =
        sqlx::query_as("SELECT id, sku, quantity, status FROM orders ORDER BY created_at")
            .fetch_all(&state.pool)
            .await?;
    Ok(Json(rows.into_iter().map(OrderResponse::from).collect()))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::body::Body;
    use axum::http::{Method, Request, header};
    use http_body_util::BodyExt;
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt;

    use super::*;

    /// State whose Postgres and Kafka are unreachable. Both clients connect lazily, so the
    /// routes that fail before touching them can be tested without any infrastructure.
    fn offline_state() -> AppState {
        let pool = PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(300))
            .connect_lazy("postgresql://nobody:nothing@127.0.0.1:1/none")
            .expect("lazy pool");
        let publisher = EventPublisher::new("127.0.0.1:1").expect("producer");
        AppState {
            pool,
            publisher: Arc::new(publisher),
        }
    }

    async fn send(request: Request<Body>) -> (StatusCode, Value) {
        let response = router(offline_state())
            .oneshot(request)
            .await
            .expect("router is infallible");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, body)
    }

    fn post_orders(content_type: Option<&str>, body: &str) -> Request<Body> {
        let mut builder = Request::builder().method(Method::POST).uri("/orders");
        if let Some(value) = content_type {
            builder = builder.header(header::CONTENT_TYPE, value);
        }
        builder.body(Body::from(body.to_owned())).expect("request")
    }

    fn expect_invalid(status: StatusCode, body: &Value) {
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body, &json!({"error": "sku and quantity required"}));
    }

    #[tokio::test]
    async fn healthz_reports_ok() {
        let request = Request::get("/healthz")
            .body(Body::empty())
            .expect("request");
        let (status, body) = send(request).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"status": "ok"}));
    }

    #[tokio::test]
    async fn missing_quantity_is_a_400() {
        let (status, body) = send(post_orders(
            Some("application/json"),
            r#"{"sku":"widget-a"}"#,
        ))
        .await;
        expect_invalid(status, &body);
    }

    #[tokio::test]
    async fn missing_sku_is_a_400() {
        let (status, body) = send(post_orders(Some("application/json"), r#"{"quantity":2}"#)).await;
        expect_invalid(status, &body);
    }

    #[tokio::test]
    async fn malformed_json_is_a_400() {
        let (status, body) = send(post_orders(Some("application/json"), "{nope")).await;
        expect_invalid(status, &body);
    }

    #[tokio::test]
    async fn a_body_without_a_json_content_type_is_a_400() {
        let (status, body) = send(post_orders(None, r#"{"sku":"a","quantity":1}"#)).await;
        expect_invalid(status, &body);
    }

    #[tokio::test]
    async fn a_valid_order_with_the_database_down_is_a_500() {
        let (status, body) = send(post_orders(
            Some("application/json"),
            r#"{"sku":"widget-a","quantity":5}"#,
        ))
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, json!({"error": "internal error"}));
    }

    #[tokio::test]
    async fn listing_with_the_database_down_is_a_500() {
        let request = Request::get("/orders")
            .body(Body::empty())
            .expect("request");
        let (status, _) = send(request).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }
}
