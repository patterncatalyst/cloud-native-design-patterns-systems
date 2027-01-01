//! Shared building blocks for the event-driven example: the `OrderPlaced` event, OpenTelemetry
//! setup, W3C trace-context propagation over Kafka headers and the consumer loop that the
//! shipping and notification services share.

pub mod consumer;
pub mod telemetry;

use std::env;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// Topic the order service publishes to and both consumers read from.
pub const ORDER_PLACED_TOPIC: &str = "order.placed";

/// Payload of the `order.placed` topic. The field names and types are the contract with the
/// other language implementations of this example.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderPlaced {
    pub id: String,
    pub sku: String,
    pub quantity: i32,
    pub status: String,
}

/// Value of an environment variable, or `default` when it is unset or not valid UTF-8.
#[must_use]
pub fn env_or(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_owned())
}

/// Resolves on SIGTERM or ctrl-c. If a handler cannot be installed the future stays pending,
/// so the service keeps running rather than shutting down by mistake.
pub async fn shutdown_signal() {
    let ctrl_c = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sigterm) => {
                sigterm.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}

/// A watch channel that flips to `true` once a shutdown signal arrives. Long-running loops
/// select on it so they can stop between units of work.
#[must_use]
pub fn shutdown_watch() -> watch::Receiver<bool> {
    let (tx, rx) = watch::channel(false);
    tokio::spawn(async move {
        shutdown_signal().await;
        // A send error only means every receiver is gone, which is a shutdown already.
        let _ = tx.send(true);
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn order_placed_serialises_to_the_cpp_shape() {
        let event = OrderPlaced {
            id: "7d3e1c52-0a4b-4c7e-9f60-2b1c8d5e7a11".into(),
            sku: "widget-a".into(),
            quantity: 5,
            status: "pending".into(),
        };
        let value = serde_json::to_value(&event).expect("serialise");
        assert_eq!(
            value,
            json!({
                "id": "7d3e1c52-0a4b-4c7e-9f60-2b1c8d5e7a11",
                "sku": "widget-a",
                "quantity": 5,
                "status": "pending"
            })
        );
        // The C++ service writes the keys in this order; the Rust one keeps it.
        let text = serde_json::to_string(&event).expect("serialise");
        assert_eq!(
            text,
            r#"{"id":"7d3e1c52-0a4b-4c7e-9f60-2b1c8d5e7a11","sku":"widget-a","quantity":5,"status":"pending"}"#
        );
    }

    #[test]
    fn order_placed_round_trips() {
        let text = r#"{"id":"o-1","sku":"widget-b","quantity":2,"status":"pending"}"#;
        let event: OrderPlaced = serde_json::from_str(text).expect("parse");
        assert_eq!(event.quantity, 2);
        let back = serde_json::to_string(&event).expect("serialise");
        assert_eq!(back, text);
    }

    #[test]
    fn order_placed_rejects_a_missing_field() {
        let result = serde_json::from_str::<OrderPlaced>(r#"{"id":"o-1"}"#);
        assert!(result.is_err());
    }
}
