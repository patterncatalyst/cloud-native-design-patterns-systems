//! Order service: the Rust twin of the C++ service in `../cpp`.

mod config;
mod error;
mod routes;
mod telemetry;

use std::sync::Arc;

use anyhow::Context as _;
use sqlx::postgres::PgPoolOptions;
use tokio::net::TcpListener;
use tokio::signal;

use crate::config::Config;
use crate::routes::{AppState, router};

const LISTEN_ADDR: &str = "0.0.0.0:8080";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env().context("read configuration")?;
    let telemetry = telemetry::init()?;
    tracing::info!(
        "order-service {} starting, pool={}",
        config.version,
        config.pool_size
    );

    // A lazy pool lets the service start before Postgres does; /readyz
    // reports the database state and the pool reconnects on its own.
    let pool = PgPoolOptions::new()
        .max_connections(config.pool_size)
        .acquire_timeout(config.acquire_timeout)
        .connect_lazy(&config.pg_conninfo)
        .context("parse PG_CONNINFO")?;

    let state = AppState {
        pool: pool.clone(),
        version: Arc::from(config.version.as_str()),
    };
    let listener = TcpListener::bind(LISTEN_ADDR)
        .await
        .with_context(|| format!("bind {LISTEN_ADDR}"))?;
    tracing::info!("listening on {LISTEN_ADDR}");

    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("serve")?;

    tracing::info!("shutting down");
    pool.close().await;
    // The exporter's HTTP client blocks, so flush it off the async workers.
    tokio::task::spawn_blocking(move || telemetry.shutdown())
        .await
        .context("flush telemetry")?;
    Ok(())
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
// CI timing probe: one-line change.
