//! Order service: the Rust twin of the C++ service in `../cpp`.
//!
//! REST and GraphQL in on port 8080, a gRPC call out to the inventory service,
//! an `order.placed` event out to Kafka, orders stored in Postgres.

mod config;
mod error;
mod graphql;
mod inventory;
mod publisher;
mod repo;
mod routes;

use std::io::IsTerminal as _;
use std::time::Duration;

use anyhow::Context as _;
use sqlx::postgres::PgPoolOptions;
use tokio::net::TcpListener;
use tokio::signal;
use tracing_subscriber::EnvFilter;

use crate::config::Config;
use crate::graphql::build_schema;
use crate::inventory::InventoryClient;
use crate::publisher::Publisher;
use crate::routes::{AppState, router};

const LISTEN_ADDR: &str = "0.0.0.0:8080";
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(2);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_target(false)
        .with_ansi(std::io::stdout().is_terminal())
        .init();

    let config = Config::from_env()?;
    // A lazy pool lets the service start before Postgres does; the pool
    // connects on the first request and reconnects on its own.
    let pool = PgPoolOptions::new()
        .max_connections(config.pool_size)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .connect_lazy(&config.pg_conninfo)
        .context("parse PG_CONNINFO")?;
    let inventory =
        InventoryClient::connect_lazy(&config.inventory_addr).context("parse INVENTORY_ADDR")?;
    let publisher = Publisher::new(&config.kafka_bootstrap).context("create kafka producer")?;

    let state = AppState {
        schema: build_schema(pool.clone()),
        pool: pool.clone(),
        inventory,
        publisher: publisher.clone(),
    };
    let listener = TcpListener::bind(LISTEN_ADDR)
        .await
        .with_context(|| format!("bind {LISTEN_ADDR}"))?;
    tracing::info!("order service starting on {LISTEN_ADDR}");

    let served = axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("serve");

    tracing::info!("shutting down");
    // The server has stopped, whether cleanly or not, so no new events arrive:
    // flush the queued ones and close the pool before reporting the result.
    publisher.flush().await;
    pool.close().await;
    served
}

/// Resolves on SIGTERM (container stop) or Ctrl-C.
async fn shutdown_signal() {
    let ctrl_c = async {
        if signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match signal::unix::signal(signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
