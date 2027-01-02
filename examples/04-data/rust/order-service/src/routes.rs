//! HTTP routes and their request and response types.
//!
//! Database rows (`OrderRow`, `OutboxRow`) stay separate from the JSON the
//! API returns, so a schema change never leaks into the contract.

use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::types::Json as SqlJson;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::error::AppError;

const MISSING_FIELDS: &str = "missing sku or quantity";

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/orders", get(list_orders).post(create_order))
        .route("/outbox", get(list_outbox))
        .with_state(state)
}

#[derive(Serialize)]
struct Liveness {
    status: &'static str,
}

async fn healthz() -> Json<Liveness> {
    Json(Liveness { status: "ok" })
}

/// The request body. Both fields are optional here so that a missing one
/// produces the same 400 as a body that is not JSON at all.
#[derive(Deserialize)]
struct NewOrder {
    sku: Option<String>,
    quantity: Option<i32>,
}

/// The order as returned to the caller and as stored in the outbox payload.
#[derive(Serialize)]
struct OrderResponse {
    id: String,
    sku: String,
    quantity: i32,
    status: &'static str,
}

async fn create_order(
    State(state): State<AppState>,
    body: Result<Json<NewOrder>, JsonRejection>,
) -> Result<(StatusCode, Json<OrderResponse>), AppError> {
    let Json(NewOrder { sku, quantity }) =
        body.map_err(|_| AppError::BadRequest(MISSING_FIELDS))?;
    let (Some(sku), Some(quantity)) = (sku, quantity) else {
        return Err(AppError::BadRequest(MISSING_FIELDS));
    };

    let order = OrderResponse {
        id: Uuid::new_v4().to_string(),
        sku,
        quantity,
        status: "confirmed",
    };

    // Transactional outbox: both inserts commit together or not at all. An
    // early return drops the transaction, which rolls it back.
    let mut tx = state.pool.begin().await?;
    sqlx::query("INSERT INTO orders (id, sku, quantity, status) VALUES ($1, $2, $3, $4)")
        .bind(&order.id)
        .bind(&order.sku)
        .bind(order.quantity)
        .bind(order.status)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO outbox (aggregate_id, event_type, payload) VALUES ($1, $2, $3)")
        .bind(&order.id)
        .bind("order.placed")
        .bind(SqlJson(&order))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    tracing::info!(order_id = %order.id, "order and outbox row committed");
    Ok((StatusCode::CREATED, Json(order)))
}

#[derive(FromRow)]
struct OrderRow {
    id: String,
    sku: String,
    quantity: i32,
    status: String,
    created_at: String,
}

#[derive(Serialize)]
struct OrderView {
    id: String,
    sku: String,
    quantity: i32,
    status: String,
    created_at: String,
}

impl From<OrderRow> for OrderView {
    fn from(row: OrderRow) -> Self {
        Self {
            id: row.id,
            sku: row.sku,
            quantity: row.quantity,
            status: row.status,
            created_at: row.created_at,
        }
    }
}

async fn list_orders(State(state): State<AppState>) -> Result<Json<Vec<OrderView>>, AppError> {
    // created_at::text keeps the database's own timestamp rendering.
    let rows = sqlx::query_as::<_, OrderRow>(
        "SELECT id, sku, quantity, status, created_at::text AS created_at \
         FROM orders ORDER BY created_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows.into_iter().map(OrderView::from).collect()))
}

#[derive(FromRow)]
struct OutboxRow {
    id: i64,
    aggregate_id: String,
    event_type: String,
    payload: SqlJson<serde_json::Value>,
    created_at: String,
}

#[derive(Serialize)]
struct OutboxView {
    id: i64,
    aggregate_id: String,
    event_type: String,
    payload: serde_json::Value,
    created_at: String,
}

impl From<OutboxRow> for OutboxView {
    fn from(row: OutboxRow) -> Self {
        Self {
            id: row.id,
            aggregate_id: row.aggregate_id,
            event_type: row.event_type,
            payload: row.payload.0,
            created_at: row.created_at,
        }
    }
}

async fn list_outbox(State(state): State<AppState>) -> Result<Json<Vec<OutboxView>>, AppError> {
    let rows = sqlx::query_as::<_, OutboxRow>(
        "SELECT id, aggregate_id, event_type, payload, created_at::text AS created_at \
         FROM outbox ORDER BY created_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows.into_iter().map(OutboxView::from).collect()))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::body::Body;
    use axum::http::{Method, Request, header};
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
        AppState { pool }
    }

    async fn call(method: Method, uri: &str, body: Option<&str>) -> (StatusCode, String) {
        let mut builder = Request::builder().method(method).uri(uri);
        let body = match body {
            Some(text) => {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
                Body::from(text.to_owned())
            }
            None => Body::empty(),
        };
        let request = builder.body(body).expect("request");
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
    async fn healthz_is_ok_without_a_database() {
        let (status, body) = call(Method::GET, "/healthz", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"status":"ok"}"#);
    }

    #[tokio::test]
    async fn a_missing_field_is_400_with_a_json_body() {
        for body in [r#"{"sku":"widget-a"}"#, r#"{"quantity":3}"#, "{}"] {
            let (status, text) = call(Method::POST, "/orders", Some(body)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
            assert_eq!(text, r#"{"error":"missing sku or quantity"}"#);
        }
    }

    #[tokio::test]
    async fn a_body_that_is_not_json_is_400_with_a_json_body() {
        for body in ["not json", "", "[1,2]", r#"{"sku":"a","quantity":"many"}"#] {
            let (status, text) = call(Method::POST, "/orders", Some(body)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body:?}");
            assert_eq!(text, r#"{"error":"missing sku or quantity"}"#);
        }
    }

    #[tokio::test]
    async fn a_valid_order_is_500_when_the_database_is_unreachable() {
        let (status, text) = call(
            Method::POST,
            "/orders",
            Some(r#"{"sku":"widget-a","quantity":3}"#),
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(text, r#"{"error":"internal error"}"#);
    }

    #[tokio::test]
    async fn the_list_endpoints_are_500_when_the_database_is_unreachable() {
        for uri in ["/orders", "/outbox"] {
            let (status, text) = call(Method::GET, uri, None).await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{uri}");
            assert_eq!(text, r#"{"error":"internal error"}"#);
        }
    }

    #[tokio::test]
    async fn unknown_paths_and_methods_are_rejected() {
        let (status, _) = call(Method::GET, "/nope", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = call(Method::DELETE, "/orders", None).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    }

    #[test]
    fn the_outbox_payload_has_the_order_fields() {
        let order = OrderResponse {
            id: "abc".to_owned(),
            sku: "widget-a".to_owned(),
            quantity: 3,
            status: "confirmed",
        };
        let value = serde_json::to_value(&order).expect("json");
        assert_eq!(
            value,
            serde_json::json!({"id":"abc","sku":"widget-a","quantity":3,"status":"confirmed"})
        );
    }

    #[test]
    fn order_ids_are_version_4_uuids() {
        let id = Uuid::new_v4().to_string();
        assert_eq!(id.len(), 36);
        assert_eq!(id.as_bytes()[14], b'4');
    }
}
