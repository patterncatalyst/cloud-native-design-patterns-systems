//! Inventory service: the Rust twin of the C++ service in `../cpp`.
//!
//! A tonic gRPC server on port 50051 that answers `ReserveStock` from
//! in-memory stock.

mod config;
mod service;

use std::io::IsTerminal as _;
use std::net::SocketAddr;

use anyhow::Context as _;
use inventory_proto::inventory::inventory_server::InventoryServer;
use tokio::signal;
use tonic::transport::Server;
use tracing_subscriber::EnvFilter;

use crate::config::Config;
use crate::service::InventoryService;

const LISTEN_ADDR: &str = "0.0.0.0:50051";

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
    let addr: SocketAddr = LISTEN_ADDR.parse().context("parse listen address")?;
    tracing::info!("inventory gRPC server listening on {addr}");

    Server::builder()
        .add_service(InventoryServer::new(InventoryService::new(
            config.initial_stock,
        )))
        .serve_with_shutdown(addr, shutdown_signal())
        .await
        .context("serve")?;

    tracing::info!("shutting down");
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
