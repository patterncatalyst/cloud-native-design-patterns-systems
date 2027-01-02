//! The GraphQL query layer on async-graphql.
//!
//! The schema matches `cpp/order-service/src/graphql/schema.graphql`; a test
//! compares the two. `OrderNode` is the GraphQL type, separate from the
//! database row and from the REST response.

use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema, SimpleObject};
use sqlx::PgPool;

use crate::repo::{self, OrderRow};

pub type OrdersSchema = Schema<QueryRoot, EmptyMutation, EmptySubscription>;

const DEFAULT_LIMIT: i32 = 10;
const MAX_LIMIT: i32 = 100;

#[derive(SimpleObject)]
#[graphql(name = "Order")]
pub struct OrderNode {
    id: String,
    sku: String,
    quantity: i32,
    status: String,
}

impl From<OrderRow> for OrderNode {
    fn from(row: OrderRow) -> Self {
        Self {
            id: row.id,
            sku: row.sku,
            quantity: row.quantity,
            status: row.status,
        }
    }
}

/// The `orders` page size: absent means 10, anything else is held to 1..=100.
fn clamp_limit(limit: Option<i32>) -> i32 {
    limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
}

pub struct QueryRoot {
    pool: PgPool,
}

#[Object(name = "Query")]
impl QueryRoot {
    async fn orders(
        &self,
        #[graphql(default_with = "Some(DEFAULT_LIMIT)")] limit: Option<i32>,
    ) -> async_graphql::Result<Vec<OrderNode>> {
        let limit = i64::from(clamp_limit(limit));
        let rows = repo::list(&self.pool, limit, None)
            .await
            .map_err(internal)?;
        Ok(rows.into_iter().map(OrderNode::from).collect())
    }

    async fn order(&self, id: String) -> async_graphql::Result<Option<OrderNode>> {
        let row = repo::find(&self.pool, &id).await.map_err(internal)?;
        Ok(row.map(OrderNode::from))
    }
}

/// The cause goes to the log; the client gets a generic message.
fn internal(source: sqlx::Error) -> async_graphql::Error {
    tracing::error!(error = %source, "graphql query failed");
    async_graphql::Error::new("internal error")
}

pub fn build_schema(pool: PgPool) -> OrdersSchema {
    Schema::build(QueryRoot { pool }, EmptyMutation, EmptySubscription).finish()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// Returns each top-level `type Name { ... }` definition by name, as one
    /// whitespace-normalised string. Only the token `type` at the top level
    /// starts a definition, so a field named `type` or `subtype` inside a block
    /// is never mistaken for one. Fields and argument defaults stay in the text.
    fn type_blocks(sdl: &str) -> BTreeMap<String, String> {
        let padded = sdl.replace('{', " { ").replace('}', " } ");
        let tokens: Vec<&str> = padded.split_whitespace().collect();
        let mut blocks = BTreeMap::new();
        let mut i = 0;
        while i < tokens.len() {
            if tokens[i] == "type" && tokens.get(i + 2) == Some(&"{") {
                let end = tokens[i..]
                    .iter()
                    .position(|token| *token == "}")
                    .map_or(tokens.len(), |offset| i + offset + 1);
                blocks.insert(tokens[i + 1].to_owned(), tokens[i..end].join(" "));
                i = end;
            } else {
                i += 1;
            }
        }
        blocks
    }

    #[test]
    fn a_field_named_type_does_not_start_a_block() {
        let blocks = type_blocks("type A { type: String! subtype: Int }\ntype B { x: Int }");
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks["A"], "type A { type: String! subtype: Int }");
    }

    #[test]
    fn the_orders_limit_is_held_to_1_through_100() {
        assert_eq!(clamp_limit(None), 10);
        for (given, want) in [
            (0, 1),
            (1, 1),
            (100, 100),
            (101, 100),
            (-5, 1),
            (i32::MIN, 1),
        ] {
            assert_eq!(clamp_limit(Some(given)), want, "limit {given}");
        }
    }

    #[tokio::test]
    async fn the_schema_matches_the_cpp_schema_file() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgresql://u:p@127.0.0.1:1/x")
            .unwrap();
        let rust = type_blocks(&build_schema(pool).sdl());
        let cpp = type_blocks(include_str!(
            "../../../cpp/order-service/src/graphql/schema.graphql"
        ));
        assert_eq!(cpp.len(), 2, "the C++ schema has Order and Query");
        assert_eq!(rust, cpp);
    }

    #[test]
    fn a_row_maps_onto_the_graphql_type() {
        let node = OrderNode::from(OrderRow {
            id: "a".to_owned(),
            sku: "s".to_owned(),
            quantity: 2,
            status: "confirmed".to_owned(),
        });
        assert_eq!((node.id.as_str(), node.quantity), ("a", 2));
    }
}
