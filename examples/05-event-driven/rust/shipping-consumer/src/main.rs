//! Shipping consumer: schedules a shipment for every `order.placed` event.

use events::consumer::{ConsumerSpec, serve};

const SPEC: ConsumerSpec = ConsumerSpec {
    service: "shipping-consumer",
    group_id: "shipping-group",
    insert_sql: "INSERT INTO shipments (order_id, status) VALUES ($1, 'scheduled') \
                 ON CONFLICT (order_id) DO NOTHING",
    done_message: "Shipment created/skipped for order",
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    serve(SPEC).await?;
    Ok(())
}
