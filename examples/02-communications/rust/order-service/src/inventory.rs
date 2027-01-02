//! gRPC client for the inventory service.

use std::time::Duration;

use inventory_proto::inventory::ReserveRequest;
use inventory_proto::inventory::inventory_client::InventoryClient as Generated;
use tonic::transport::{Channel, Endpoint};

/// Bounds both connecting and each call, so a down inventory service costs an
/// order two seconds at most.
const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct InventoryClient {
    inner: Generated<Channel>,
}

impl InventoryClient {
    /// Builds a client that connects on first use, so the order service starts
    /// before inventory does. `addr` is `host:port` or a full URL.
    pub fn connect_lazy(addr: &str) -> Result<Self, tonic::transport::Error> {
        let url = if addr.contains("://") {
            addr.to_owned()
        } else {
            format!("http://{addr}")
        };
        let channel = Endpoint::from_shared(url)?
            .connect_timeout(TIMEOUT)
            .timeout(TIMEOUT)
            .connect_lazy();
        Ok(Self {
            inner: Generated::new(channel),
        })
    }

    /// Asks inventory to reserve `quantity` of `sku`; `Ok(true)` means reserved.
    pub async fn reserve(&self, sku: &str, quantity: i32) -> Result<bool, tonic::Status> {
        let reply = self
            .inner
            .clone()
            .reserve_stock(ReserveRequest {
                sku: sku.to_owned(),
                quantity,
            })
            .await?
            .into_inner();
        Ok(reply.reserved)
    }
}
