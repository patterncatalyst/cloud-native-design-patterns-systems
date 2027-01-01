//! Order service: accepts orders over HTTP, stores them in Postgres and announces each one on
//! the `order.placed` Kafka topic.

mod app;
mod error;
mod model;
mod publisher;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use events::{env_or, shutdown_signal, telemetry};
use sqlx::postgres::PgPoolOptions;
use tokio::net::TcpListener;
use tracing::info;

use crate::app::{AppState, router};
use crate::publisher::EventPublisher;

const LISTEN_ADDR: &str = "0.0.0.0:8080";
const POOL_SIZE: u32 = 5;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let telemetry = telemetry::init("order-service").context("telemetry setup")?;

    let conninfo = env_or(
        "PG_CONNINFO",
        "postgresql://appuser:apppass@postgres:5432/appdb",
    );
    let pool = PgPoolOptions::new()
        .max_connections(POOL_SIZE)
        .acquire_timeout(Duration::from_secs(2))
        .connect(&conninfo)
        .await
        .context("Postgres connection failed")?;
    info!("Connected to Postgres");

    let publisher =
        EventPublisher::new(&env_or("KAFKA_BOOTSTRAP", "kafka:9094")).context("Kafka producer")?;
    info!("Kafka producer initialized");

    let state = AppState {
        pool: pool.clone(),
        publisher: Arc::new(publisher),
    };
    let listener = TcpListener::bind(LISTEN_ADDR)
        .await
        .with_context(|| format!("bind {LISTEN_ADDR}"))?;
    info!("listening on {LISTEN_ADDR}");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("serve")?;

    pool.close().await;
    // The exporter's batch thread uses a blocking HTTP client: flush it off the async workers.
    tokio::task::spawn_blocking(move || telemetry.shutdown())
        .await
        .context("telemetry shutdown")?;
    Ok(())
}
// CI timing probe: one-line change.
