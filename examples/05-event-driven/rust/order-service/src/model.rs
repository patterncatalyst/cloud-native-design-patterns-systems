//! Request and response DTOs, kept apart from the database row.

use events::OrderPlaced;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// Body of `POST /orders`.
#[derive(Debug, Deserialize)]
pub struct NewOrder {
    pub sku: String,
    pub quantity: i32,
}

/// A row of the `orders` table.
#[derive(Debug, FromRow)]
pub struct OrderRow {
    pub id: String,
    pub sku: String,
    pub quantity: i32,
    pub status: String,
}

/// An order as the API returns it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct OrderResponse {
    pub id: String,
    pub sku: String,
    pub quantity: i32,
    pub status: String,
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

impl From<&OrderRow> for OrderPlaced {
    fn from(row: &OrderRow) -> Self {
        Self {
            id: row.id.clone(),
            sku: row.sku.clone(),
            quantity: row.quantity,
            status: row.status.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row() -> OrderRow {
        OrderRow {
            id: "o-1".into(),
            sku: "widget-a".into(),
            quantity: 5,
            status: "pending".into(),
        }
    }

    #[test]
    fn response_has_the_documented_shape() {
        let value = serde_json::to_value(OrderResponse::from(row())).expect("serialise");
        assert_eq!(
            value,
            json!({"id": "o-1", "sku": "widget-a", "quantity": 5, "status": "pending"})
        );
    }

    #[test]
    fn event_is_built_from_the_row() {
        let event = OrderPlaced::from(&row());
        assert_eq!(event.id, "o-1");
        assert_eq!(event.quantity, 5);
    }

    #[test]
    fn new_order_needs_both_fields() {
        assert!(serde_json::from_value::<NewOrder>(json!({"sku": "a"})).is_err());
        assert!(serde_json::from_value::<NewOrder>(json!({"quantity": 1})).is_err());
        assert!(serde_json::from_value::<NewOrder>(json!({"sku": "a", "quantity": 1})).is_ok());
    }
}
