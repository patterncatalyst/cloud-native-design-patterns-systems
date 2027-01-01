//! Publishes `order.placed` events to Kafka and waits for the broker's acknowledgement.

use std::time::Duration;

use events::telemetry::{current_trace_id, inject_headers};
use events::{ORDER_PLACED_TOPIC, OrderPlaced};
use rdkafka::ClientConfig;
use rdkafka::error::KafkaError;
use rdkafka::producer::{FutureProducer, FutureRecord};
use tracing::{Instrument, Span, info, info_span};
use tracing_opentelemetry::OpenTelemetrySpanExt;

/// How long one send may wait for the broker before it counts as failed.
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("could not encode the event: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("delivery failed: {0}")]
    Delivery(#[from] KafkaError),
}

/// Thin wrapper over a `FutureProducer` that knows the topic and the event type.
pub struct EventPublisher {
    producer: FutureProducer,
}

impl EventPublisher {
    pub fn new(bootstrap: &str) -> Result<Self, KafkaError> {
        let producer = ClientConfig::new()
            .set("bootstrap.servers", bootstrap)
            .set("client.id", "order-service")
            .set("acks", "all")
            .set(
                "message.timeout.ms",
                DELIVERY_TIMEOUT.as_millis().to_string(),
            )
            .create()?;
        Ok(Self { producer })
    }

    /// Sends the event and returns once the broker has acknowledged it, so a failure reaches
    /// the caller instead of only the log. The producer span's context travels with the record
    /// as a `traceparent` header.
    pub async fn publish(&self, event: &OrderPlaced) -> Result<(), PublishError> {
        let span = info_span!(
            "order.placed publish",
            otel.kind = "producer",
            messaging.system = "kafka",
            messaging.destination.name = ORDER_PLACED_TOPIC,
        );
        async {
            let payload = serde_json::to_vec(event)?;
            let headers = inject_headers(&Span::current().context());
            let record = FutureRecord::<(), _>::to(ORDER_PLACED_TOPIC)
                .payload(&payload)
                .headers(headers);
            let delivery = self
                .producer
                .send(record, DELIVERY_TIMEOUT)
                .await
                .map_err(|(err, _message)| err)?;
            info!(
                partition = delivery.partition,
                offset = delivery.offset,
                trace_id = %current_trace_id(),
                "Event published"
            );
            Ok(())
        }
        .instrument(span)
        .await
    }
}
