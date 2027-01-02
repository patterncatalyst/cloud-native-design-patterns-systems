//! HTTP routes and their request and response types.
//!
//! `OrderRow` (database), `OrderResponse` (REST) and `OrderNode` (GraphQL) are
//! three separate types, so none of the three contracts leaks into another.

use async_graphql_axum::rejection::GraphQLRejection;
use async_graphql_axum::{GraphQLRequest, GraphQLResponse};
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::graphql::OrdersSchema;
use crate::inventory::InventoryClient;
use crate::publisher::Publisher;
use crate::repo::{self, OrderRow};

const INVALID_ORDER: &str = "sku must be non-empty and quantity must be positive";
const DEFAULT_LIMIT: i64 = 50;
const MAX_LIMIT: i64 = 100;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub inventory: InventoryClient,
    pub publisher: Publisher,
    pub schema: OrdersSchema,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/orders", get(list_orders).post(create_order))
        .route("/graphql", post(graphql))
        .with_state(state)
}

#[derive(Serialize)]
struct Liveness {
    status: &'static str,
}

async fn healthz() -> Json<Liveness> {
    Json(Liveness { status: "ok" })
}

/// The request body. A missing field takes its zero value, so it fails the
/// same validation as an empty one and answers 422.
#[derive(Deserialize)]
struct NewOrder {
    #[serde(default)]
    sku: String,
    #[serde(default)]
    quantity: i32,
}

/// The order as returned to the caller and as carried in the Kafka event.
#[derive(Serialize)]
struct OrderResponse {
    id: String,
    sku: String,
    quantity: i32,
    status: String,
}

impl From<OrderRow> for OrderResponse {
    fn from(row: OrderRow) -> Self {
        Self {
            id: row.id,
            sku: row.sku,
            quantity: row.quantity,
            status: row.status,
        }
    }
}

/// An order is confirmed only when inventory answers and reserves the stock;
/// a refusal and an RPC failure both give `rejected`.
fn order_status(reservation: &Result<bool, tonic::Status>) -> &'static str {
    match reservation {
        Ok(true) => "confirmed",
        Ok(false) | Err(_) => "rejected",
    }
}

async fn create_order(
    State(state): State<AppState>,
    body: Result<Json<NewOrder>, JsonRejection>,
) -> Result<(StatusCode, Json<OrderResponse>), AppError> {
    let Json(NewOrder { sku, quantity }) = body.map_err(|_| AppError::BadRequest)?;
    if sku.is_empty() || quantity <= 0 {
        return Err(AppError::Invalid(INVALID_ORDER));
    }

    let reservation = state.inventory.reserve(&sku, quantity).await;
    if let Err(status) = &reservation {
        tracing::warn!(error = %status, "inventory call failed");
    }
    let order = OrderRow {
        id: Uuid::new_v4().to_string(),
        sku,
        quantity,
        status: order_status(&reservation).to_owned(),
    };
    repo::insert(&state.pool, &order).await?;

    let order = OrderResponse::from(order);
    // Fire and forget: a Kafka failure is logged, never shown to the caller.
    match serde_json::to_vec(&order) {
        Ok(payload) => state.publisher.publish(&payload),
        Err(err) => tracing::error!(error = %err, "could not encode order.placed"),
    }

    tracing::info!(order_id = %order.id, status = %order.status, "order created");
    Ok((StatusCode::CREATED, Json(order)))
}

/// Query parameters as text, so an unparsable `limit` falls back to the default
/// instead of failing the request.
#[derive(Default, Deserialize)]
struct ListParams {
    limit: Option<String>,
    after: Option<String>,
}

#[derive(Serialize)]
struct OrderPage {
    items: Vec<OrderResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

/// A limit outside 1..=100, or one that is not a number, becomes 50.
fn parse_limit(raw: Option<&str>) -> i64 {
    raw.and_then(|text| text.trim().parse::<i64>().ok())
        .filter(|n| (1..=MAX_LIMIT).contains(n))
        .unwrap_or(DEFAULT_LIMIT)
}

async fn list_orders(
    State(state): State<AppState>,
    params: Result<Query<ListParams>, QueryRejection>,
) -> Result<Json<OrderPage>, AppError> {
    // A query string that cannot be decoded is ignored, as the C++ service does.
    let Query(params) = params.unwrap_or_default();
    let limit = parse_limit(params.limit.as_deref());
    let after = params.after.as_deref().filter(|id| !id.is_empty());
    let rows = repo::list(&state.pool, limit, after).await?;

    // A cursor is offered only when the page is full: a short page is the end.
    let full = usize::try_from(limit).is_ok_and(|limit| rows.len() == limit);
    let next_cursor = rows.last().filter(|_| full).map(|row| row.id.clone());
    Ok(Json(OrderPage {
        items: rows.into_iter().map(OrderResponse::from).collect(),
        next_cursor,
    }))
}

/// GraphQL over POST. Like the C++ service, a body without a `query` field is
/// answered with 200 and an `errors` array, not a 4xx.
async fn graphql(
    State(state): State<AppState>,
    request: Result<GraphQLRequest, GraphQLRejection>,
) -> Response {
    match request {
        Ok(request) if !request.0.query.is_empty() => {
            GraphQLResponse::from(state.schema.execute(request.into_inner()).await).into_response()
        }
        // Not JSON, or JSON without a `query` (the field defaults to empty).
        Ok(_) | Err(_) => Json(serde_json::json!({
            "errors": [{"message": "missing query field"}]
        }))
        .into_response(),
    }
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
    use crate::graphql::build_schema;

    /// A state that reaches nothing: the pool, the inventory client and the
    /// Kafka producer all point at port 1, which refuses at once.
    fn state() -> AppState {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_millis(500))
            .connect_lazy("postgresql://appuser:apppass@127.0.0.1:1/appdb")
            .expect("lazy pool");
        AppState {
            schema: build_schema(pool.clone()),
            pool,
            inventory: InventoryClient::connect_lazy("127.0.0.1:1").expect("lazy client"),
            publisher: Publisher::new("127.0.0.1:1").expect("producer"),
        }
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
    async fn a_body_that_is_not_an_order_is_400_and_empty() {
        for body in ["not json", "", "[1,2]", r#"{"sku":"a","quantity":"many"}"#] {
            let (status, text) = call(Method::POST, "/orders", Some(body)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body:?}");
            assert!(text.is_empty(), "{body:?}");
        }
    }

    #[tokio::test]
    async fn an_invalid_order_is_422_with_the_cpp_message() {
        for body in [
            r#"{"sku":"","quantity":1}"#,
            r#"{"sku":"x","quantity":0}"#,
            r#"{"sku":"x","quantity":-4}"#,
            r#"{"quantity":2}"#,
            r#"{"sku":"x"}"#,
            "{}",
        ] {
            let (status, text) = call(Method::POST, "/orders", Some(body)).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(
                text,
                r#"{"error":"sku must be non-empty and quantity must be positive"}"#
            );
        }
    }

    #[tokio::test]
    async fn an_unreachable_inventory_does_not_stop_the_order_reaching_the_database() {
        // Inventory fails, so the order is `rejected`; the insert is then the
        // first step that needs Postgres, and it fails with an empty 500.
        let (status, text) = call(
            Method::POST,
            "/orders",
            Some(r#"{"sku":"widget-a","quantity":3}"#),
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(text.is_empty());
    }

    #[tokio::test]
    async fn listing_is_500_when_the_database_is_unreachable() {
        let (status, text) = call(Method::GET, "/orders?limit=2", None).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(text.is_empty());
    }

    #[tokio::test]
    async fn an_undecodable_query_string_is_ignored() {
        // Invalid UTF-8 in the query string is not a 400: the request reaches the database.
        let (status, _) = call(Method::GET, "/orders?limit=%ff&after=%fe", None).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn a_graphql_body_without_a_query_is_200_with_an_error() {
        for body in ["{}", "not json", r#"{"variables":{}}"#] {
            let (status, text) = call(Method::POST, "/graphql", Some(body)).await;
            assert_eq!(status, StatusCode::OK, "{body:?}");
            assert_eq!(text, r#"{"errors":[{"message":"missing query field"}]}"#);
        }
    }

    #[tokio::test]
    async fn a_graphql_resolver_failure_is_an_errors_array_not_a_5xx() {
        let (status, text) = call(
            Method::POST,
            "/graphql",
            Some(r#"{"query":"{ orders(limit: 5) { id sku status } }"}"#),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(text.contains(r#""message":"internal error""#), "{text}");
    }

    #[tokio::test]
    async fn an_invalid_graphql_query_is_an_errors_array() {
        let (status, text) = call(
            Method::POST,
            "/graphql",
            Some(r#"{"query":"{ orders { nope } }"}"#),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(text.contains(r#""errors""#), "{text}");
    }

    #[tokio::test]
    async fn unknown_paths_and_methods_are_rejected() {
        let (status, _) = call(Method::GET, "/nope", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = call(Method::DELETE, "/orders", None).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        let (status, _) = call(Method::GET, "/graphql", None).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    }

    #[test]
    fn a_limit_outside_1_to_100_becomes_50() {
        assert_eq!(parse_limit(None), 50);
        assert_eq!(parse_limit(Some("1")), 1);
        assert_eq!(parse_limit(Some("100")), 100);
        for bad in ["0", "-5", "101", "abc", ""] {
            assert_eq!(parse_limit(Some(bad)), 50, "{bad:?}");
        }
    }

    #[test]
    fn a_reservation_result_maps_to_an_order_status() {
        assert_eq!(order_status(&Ok(true)), "confirmed");
        assert_eq!(order_status(&Ok(false)), "rejected");
        let failed = Err(tonic::Status::unavailable("down"));
        assert_eq!(order_status(&failed), "rejected");
    }

    #[test]
    fn the_event_payload_has_the_order_fields() {
        let order = OrderResponse::from(OrderRow {
            id: "abc".to_owned(),
            sku: "widget-a".to_owned(),
            quantity: 3,
            status: "confirmed".to_owned(),
        });
        let value = serde_json::to_value(&order).expect("json");
        assert_eq!(
            value,
            serde_json::json!({"id":"abc","sku":"widget-a","quantity":3,"status":"confirmed"})
        );
    }

    #[test]
    fn a_page_offers_a_cursor_only_when_present() {
        let page = OrderPage {
            items: Vec::new(),
            next_cursor: None,
        };
        assert_eq!(serde_json::to_string(&page).unwrap(), r#"{"items":[]}"#);
    }
}
