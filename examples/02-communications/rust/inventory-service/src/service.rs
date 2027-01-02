//! The `Inventory` gRPC service: stock per SKU, in memory.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use inventory_proto::inventory::inventory_server::Inventory;
use inventory_proto::inventory::{ReserveReply, ReserveRequest};
use tonic::{Request, Response, Status};

pub struct InventoryService {
    initial_stock: i32,
    stock: Mutex<HashMap<String, i32>>,
}

impl InventoryService {
    pub fn new(initial_stock: i32) -> Self {
        Self {
            initial_stock,
            stock: Mutex::new(HashMap::new()),
        }
    }

    /// Reserves `quantity` of `sku` and returns `(reserved, remaining)`.
    ///
    /// A SKU seen for the first time, or one whose stock reached zero, starts
    /// again from the initial stock; the C++ service behaves the same way. The
    /// lock is held only for this synchronous block, never across an await.
    fn reserve(&self, sku: &str, quantity: i32) -> (bool, i32) {
        let mut stock = self.stock.lock().unwrap_or_else(PoisonError::into_inner);
        let available = stock.entry(sku.to_owned()).or_insert(0);
        if *available == 0 {
            *available = self.initial_stock;
        }
        match available.checked_sub(quantity) {
            Some(remaining) if remaining >= 0 => {
                *available = remaining;
                tracing::info!(sku, quantity, remaining, "reserved");
                (true, remaining)
            }
            _ => {
                tracing::info!(
                    sku,
                    requested = quantity,
                    available = *available,
                    "insufficient stock"
                );
                (false, *available)
            }
        }
    }
}

#[tonic::async_trait]
impl Inventory for InventoryService {
    async fn reserve_stock(
        &self,
        request: Request<ReserveRequest>,
    ) -> Result<Response<ReserveReply>, Status> {
        let ReserveRequest { sku, quantity } = request.into_inner();
        let (reserved, remaining) = self.reserve(&sku, quantity);
        Ok(Response::new(ReserveReply {
            reserved,
            remaining,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn reserve(svc: &InventoryService, sku: &str, quantity: i32) -> ReserveReply {
        svc.reserve_stock(Request::new(ReserveRequest {
            sku: sku.to_owned(),
            quantity,
        }))
        .await
        .unwrap()
        .into_inner()
    }

    #[tokio::test]
    async fn a_reservation_within_stock_is_granted() {
        let svc = InventoryService::new(100);
        let reply = reserve(&svc, "widget-a", 30).await;
        assert!(reply.reserved);
        assert_eq!(reply.remaining, 70);
    }

    #[tokio::test]
    async fn stock_is_tracked_across_calls() {
        let svc = InventoryService::new(10);
        assert_eq!(reserve(&svc, "a", 4).await.remaining, 6);
        assert_eq!(reserve(&svc, "a", 4).await.remaining, 2);
        let reply = reserve(&svc, "a", 4).await;
        assert!(!reply.reserved);
        assert_eq!(reply.remaining, 2);
    }

    #[tokio::test]
    async fn a_request_above_stock_is_refused_and_leaves_stock_alone() {
        let svc = InventoryService::new(100);
        let reply = reserve(&svc, "scarce", 200).await;
        assert!(!reply.reserved);
        assert_eq!(reply.remaining, 100);
        assert!(reserve(&svc, "scarce", 100).await.reserved);
    }

    #[tokio::test]
    async fn each_sku_has_its_own_stock() {
        let svc = InventoryService::new(5);
        assert_eq!(reserve(&svc, "a", 5).await.remaining, 0);
        assert_eq!(reserve(&svc, "b", 1).await.remaining, 4);
    }

    #[tokio::test]
    async fn exhausted_stock_starts_over_as_in_the_cpp_service() {
        let svc = InventoryService::new(5);
        assert_eq!(reserve(&svc, "a", 5).await.remaining, 0);
        let reply = reserve(&svc, "a", 1).await;
        assert!(reply.reserved);
        assert_eq!(reply.remaining, 4);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_reservations_never_oversell() {
        // Stock 5, two units per request: exactly two of the twenty succeed and
        // one unit is left. A lost update would grant more. (A request that would
        // leave exactly zero is avoided: exhausted stock restarts, as in C++.)
        let svc = std::sync::Arc::new(InventoryService::new(5));
        let tasks: Vec<_> = (0..20)
            .map(|_| {
                let svc = std::sync::Arc::clone(&svc);
                tokio::spawn(async move { reserve(&svc, "hot", 2).await.reserved })
            })
            .collect();
        let mut granted = 0;
        for task in tasks {
            granted += usize::from(task.await.unwrap());
        }
        assert_eq!(granted, 2);
        assert_eq!(reserve(&svc, "hot", 2).await.remaining, 1);
    }

    #[tokio::test]
    async fn an_overflowing_quantity_is_refused() {
        let svc = InventoryService::new(5);
        let reply = reserve(&svc, "a", i32::MIN).await;
        assert!(!reply.reserved);
    }
}
