//! Publishes `order.placed` events to Kafka without making the caller wait.

use std::time::Duration;

use rdkafka::ClientConfig;
use rdkafka::error::KafkaError;
use rdkafka::producer::{FutureProducer, FutureRecord, Producer as _};

/// The topic the event-driven examples consume.
pub const ORDER_PLACED_TOPIC: &str = "order.placed";

/// How long a message may wait to be queued or delivered before it counts as failed.
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(30);

/// How long shutdown waits for queued messages to reach the broker.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

fn producer_config(bootstrap: &str) -> ClientConfig {
    let mut config = ClientConfig::new();
    config
        .set("bootstrap.servers", bootstrap)
        .set("acks", "all")
        .set("enable.idempotence", "true")
        .set(
            "message.timeout.ms",
            DELIVERY_TIMEOUT.as_millis().to_string(),
        );
    config
}

#[derive(Clone)]
pub struct Publisher {
    producer: FutureProducer,
}

impl Publisher {
    /// `acks=all` with idempotence on: a retry never duplicates or reorders a message.
    pub fn new(bootstrap: &str) -> Result<Self, KafkaError> {
        Self::from_config(&producer_config(bootstrap))
    }

    fn from_config(config: &ClientConfig) -> Result<Self, KafkaError> {
        Ok(Self {
            producer: config.create()?,
        })
    }

    /// Queues the event and returns at once. The enqueue happens here, before the
    /// caller returns, so a later `flush` sees the message. A spawned task only waits
    /// for the broker's verdict and logs a failure; the order is already stored by
    /// then, so the request never fails on Kafka, as in the C++ service.
    pub fn publish(&self, payload: &[u8]) {
        let record = FutureRecord::<(), _>::to(ORDER_PLACED_TOPIC).payload(payload);
        match self.producer.send_result(record) {
            Ok(delivery) => {
                tokio::spawn(async move {
                    match delivery.await {
                        Ok(Ok(delivered)) => tracing::debug!(
                            partition = delivered.partition,
                            offset = delivered.offset,
                            "order.placed delivered"
                        ),
                        Ok(Err((err, _message))) => {
                            tracing::error!(topic = ORDER_PLACED_TOPIC, error = %err, "kafka delivery failed");
                        }
                        Err(_canceled) => {
                            tracing::error!(topic = ORDER_PLACED_TOPIC, "kafka delivery canceled");
                        }
                    }
                });
            }
            Err((err, _record)) => {
                tracing::error!(topic = ORDER_PLACED_TOPIC, error = %err, "kafka produce failed");
            }
        }
    }

    /// Waits for queued messages so none is lost on SIGTERM. `flush` blocks, so it
    /// runs on the blocking pool.
    pub async fn flush(self) {
        let result = tokio::task::spawn_blocking(move || self.producer.flush(FLUSH_TIMEOUT)).await;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(err)) => tracing::error!(error = %err, "kafka flush failed"),
            Err(err) => tracing::error!(error = %err, "kafka flush task failed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdkafka::types::RDKafkaErrorCode;

    #[tokio::test]
    async fn publish_queues_the_message_before_it_returns() {
        // Nothing listens on this port, and the queue holds one message. If
        // `publish` queued from a spawned task, the current-thread runtime would
        // not have run it yet and the second send would fit.
        let mut config = producer_config("127.0.0.1:1");
        config.set("queue.buffering.max.messages", "1");
        let publisher = Publisher::from_config(&config).unwrap();
        publisher.publish(b"{}");
        let second = publisher
            .producer
            .send_result(FutureRecord::<(), _>::to(ORDER_PLACED_TOPIC).payload(b"x"));
        assert!(matches!(
            second,
            Err((
                KafkaError::MessageProduction(RDKafkaErrorCode::QueueFull),
                _
            ))
        ));
    }
}
