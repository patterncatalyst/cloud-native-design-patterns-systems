//! HTTP routes and their request and response types.
//!
//! Database rows (`OrderRow`) stay separate from the JSON the API returns
//! (`OrderResponse`), so a schema change never leaks into the contract.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use tower_http::trace::TraceLayer;

use crate::error::AppError;
use crate::telemetry;

/// How long the readiness probe waits for the database.
const READINESS_TIMEOUT: Duration = Duration::from_secs(2);

/// `orders.total` is `NUMERIC(10, 2)`: eight integer digits at most.
const MAX_TOTAL: f64 = 100_000_000.0;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub version: Arc<str>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(root))
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/orders", get(list_orders).post(create_order))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(telemetry::make_request_span)
                .on_response(telemetry::record_response),
        )
        .with_state(state)
}

#[derive(Serialize)]
struct ServiceInfo {
    service: &'static str,
    version: String,
    config_source: &'static str,
}

async fn root(State(state): State<AppState>) -> Json<ServiceInfo> {
    Json(ServiceInfo {
        service: "order-service",
        version: state.version.to_string(),
        config_source: "environment",
    })
}

#[derive(Serialize)]
struct Liveness {
    status: &'static str,
}

async fn healthz() -> Json<Liveness> {
    Json(Liveness { status: "ok" })
}

/// Field order is the wire order: `status` is declared before `checks`.
#[derive(Serialize)]
struct Readiness {
    status: &'static str,
    checks: Checks,
}

#[derive(Serialize)]
struct Checks {
    database: &'static str,
}

async fn readyz(State(state): State<AppState>) -> Response {
    let probe = tokio::time::timeout(
        READINESS_TIMEOUT,
        sqlx::query("SELECT 1").execute(&state.pool),
    )
    .await;
    if matches!(probe, Ok(Ok(_))) {
        Json(Readiness {
            status: "ready",
            checks: Checks { database: "ok" },
        })
        .into_response()
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(Readiness {
                status: "down",
                checks: Checks {
                    database: "unreachable",
                },
            }),
        )
            .into_response()
    }
}

/// A row of the `orders` table.
#[derive(FromRow)]
struct OrderRow {
    id: i32,
    customer: String,
    total: f64,
}

#[derive(Serialize)]
struct OrderResponse {
    id: i32,
    customer: String,
    total: f64,
}

impl From<OrderRow> for OrderResponse {
    fn from(row: OrderRow) -> Self {
        Self {
            id: row.id,
            customer: row.customer,
            total: row.total,
        }
    }
}

async fn list_orders(State(state): State<AppState>) -> Result<Json<Vec<OrderResponse>>, AppError> {
    // The cast makes `total` a JSON number instead of a decimal string.
    let rows = sqlx::query_as::<_, OrderRow>(
        "SELECT id, customer, total::float8 AS total FROM orders ORDER BY id",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows.into_iter().map(OrderResponse::from).collect()))
}

#[derive(Deserialize)]
struct CreateOrderParams {
    customer: Option<String>,
    total: Option<String>,
}

async fn create_order(
    State(state): State<AppState>,
    params: Result<Query<CreateOrderParams>, QueryRejection>,
) -> Result<(StatusCode, Json<OrderResponse>), AppError> {
    let Query(params) =
        params.map_err(|_| AppError::BadRequest("customer and total must each appear once"))?;
    let customer = params
        .customer
        .filter(|c| !c.is_empty())
        .ok_or(AppError::BadRequest("customer and total required"))?;
    let raw_total = params
        .total
        .filter(|t| !t.is_empty())
        .ok_or(AppError::BadRequest("customer and total required"))?;
    let total = raw_total
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|t| t.is_finite() && t.abs() < MAX_TOTAL)
        .ok_or(AppError::BadRequest("total must be a number"))?;

    let (id,): (i32,) =
        sqlx::query_as("INSERT INTO orders (customer, total) VALUES ($1, $2::float8) RETURNING id")
            .bind(&customer)
            .bind(total)
            .fetch_one(&state.pool)
            .await?;

    tracing::info!(
        trace_id = %telemetry::current_trace_id().unwrap_or_default(),
        order_id = id,
        customer = ?customer,
        "created order"
    );
    Ok((
        StatusCode::CREATED,
        Json(OrderResponse {
            id,
            customer,
            total,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Method, Request};
    use http_body_util::BodyExt as _;
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt as _;

    use super::*;

    /// A pool that never connects: port 1 refuses immediately, so tests that
    /// reach the database fail fast without needing Postgres.
    fn state() -> AppState {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_millis(500))
            .connect_lazy("postgresql://appuser:apppass@127.0.0.1:1/appdb")
            .expect("lazy pool");
        AppState {
            pool,
            version: Arc::from("9.9.9"),
        }
    }

    async fn call(method: Method, uri: &str) -> (StatusCode, String) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .expect("request");
        let response = router(state()).oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test]
    async fn root_reports_service_version_and_config_source() {
        let (status, body) = call(Method::GET, "/").await;
        assert_eq!(status, StatusCode::OK);
        let json: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(json["service"], "order-service");
        assert_eq!(json["version"], "9.9.9");
        assert_eq!(json["config_source"], "environment");
    }

    #[tokio::test]
    async fn healthz_is_ok_without_a_database() {
        let (status, body) = call(Method::GET, "/healthz").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"status":"ok"}"#);
    }

    #[tokio::test]
    async fn readyz_is_503_when_the_database_is_unreachable() {
        let (status, body) = call(Method::GET, "/readyz").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body,
            r#"{"status":"down","checks":{"database":"unreachable"}}"#
        );
    }

    #[tokio::test]
    async fn readiness_json_puts_status_before_checks() {
        let (_, body) = call(Method::GET, "/readyz").await;
        let status_at = body.find("\"status\"");
        let checks_at = body.find("\"checks\"");
        assert!(status_at.is_some() && checks_at.is_some());
        assert!(status_at < checks_at, "status must precede checks: {body}");
    }

    #[tokio::test]
    async fn create_order_without_parameters_is_400() {
        let (status, _) = call(Method::POST, "/orders").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = call(Method::POST, "/orders?customer=alice").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = call(Method::POST, "/orders?total=1.50").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn create_order_with_a_duplicate_key_is_400_with_a_json_body() {
        let (status, body) = call(Method::POST, "/orders?customer=a&total=1&total=2").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body,
            r#"{"error":"customer and total must each appear once"}"#
        );
    }

    #[tokio::test]
    async fn create_order_with_a_bad_total_is_400() {
        for total in ["abc", "NaN", "inf", "1e9"] {
            let (status, _) =
                call(Method::POST, &format!("/orders?customer=a&total={total}")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "total={total}");
        }
    }

    #[tokio::test]
    async fn list_orders_is_500_when_the_database_is_unreachable() {
        let (status, body) = call(Method::GET, "/orders").await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, r#"{"error":"internal error"}"#);
    }
}
