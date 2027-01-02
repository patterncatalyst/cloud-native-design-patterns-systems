//! Order persistence on sqlx. Every statement is parameterised.

use sqlx::{FromRow, PgPool};

/// The `orders` table row. It stays separate from the REST and GraphQL types,
/// so a schema change never leaks into either contract.
#[derive(Debug, FromRow)]
pub struct OrderRow {
    pub id: String,
    pub sku: String,
    pub quantity: i32,
    pub status: String,
}

pub async fn insert(pool: &PgPool, order: &OrderRow) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO orders (id, sku, quantity, status) VALUES ($1, $2, $3, $4)")
        .bind(&order.id)
        .bind(&order.sku)
        .bind(order.quantity)
        .bind(&order.status)
        .execute(pool)
        .await?;
    Ok(())
}

/// Orders with `id > after` (all when `after` is `None`), ordered by id, at most `limit`.
pub async fn list(
    pool: &PgPool,
    limit: i64,
    after: Option<&str>,
) -> Result<Vec<OrderRow>, sqlx::Error> {
    match after {
        None => {
            sqlx::query_as::<_, OrderRow>(
                "SELECT id, sku, quantity, status FROM orders ORDER BY id LIMIT $1",
            )
            .bind(limit)
            .fetch_all(pool)
            .await
        }
        Some(after) => {
            sqlx::query_as::<_, OrderRow>(
                "SELECT id, sku, quantity, status FROM orders \
                 WHERE id > $1 ORDER BY id LIMIT $2",
            )
            .bind(after)
            .bind(limit)
            .fetch_all(pool)
            .await
        }
    }
}

pub async fn find(pool: &PgPool, id: &str) -> Result<Option<OrderRow>, sqlx::Error> {
    sqlx::query_as::<_, OrderRow>("SELECT id, sku, quantity, status FROM orders WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
}
