//! Notification consumer: records an email notification for every `order.placed` event.

use events::consumer::{ConsumerSpec, serve};

const SPEC: ConsumerSpec = ConsumerSpec {
    service: "notification-consumer",
    group_id: "notification-group",
    insert_sql: "INSERT INTO notifications (order_id, channel) VALUES ($1, 'email') \
                 ON CONFLICT (order_id) DO NOTHING",
    done_message: "Notification created/skipped for order",
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    serve(SPEC).await?;
    Ok(())
}
