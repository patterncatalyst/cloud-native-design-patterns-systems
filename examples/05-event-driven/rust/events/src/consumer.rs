//! The consumer loop shared by the shipping and notification services.
//!
//! Each service reads `order.placed` in its own consumer group and writes one idempotent row per
//! order. Offsets are committed only after that row exists (at-least-once delivery); because the
//! INSERT is `ON CONFLICT DO NOTHING`, a redelivered record changes nothing.

use std::time::Duration;

use rdkafka::ClientConfig;
use rdkafka::Message;
use rdkafka::consumer::{CommitMode, Consumer, StreamConsumer};
use rdkafka::error::KafkaError;
use rdkafka::message::BorrowedMessage;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::watch;
use tracing::{Instrument, error, info, info_span, warn};

use crate::telemetry::{self, current_trace_id};
use crate::{ORDER_PLACED_TOPIC, env_or, shutdown_watch};

const RETRY_DELAY: Duration = Duration::from_secs(1);

/// What makes one consumer service different from the other.
#[derive(Debug, Clone, Copy)]
pub struct ConsumerSpec {
    /// Default `service.name`; `OTEL_SERVICE_NAME` overrides it.
    pub service: &'static str,
    /// Kafka consumer group, so each service sees every record.
    pub group_id: &'static str,
    /// Idempotent INSERT taking the order id as `$1`.
    pub insert_sql: &'static str,
    /// Log line written once the row exists (or was already there).
    pub done_message: &'static str,
}

/// Why an event could not be turned into an order id.
#[derive(Debug, thiserror::Error)]
pub enum EventError {
    #[error("malformed JSON: {0}")]
    Malformed(#[from] serde_json::Error),
    #[error("event has no string 'id' field")]
    MissingId,
}

/// Why one record could not be processed.
#[derive(Debug, thiserror::Error)]
pub enum ProcessError {
    #[error(transparent)]
    Event(#[from] EventError),
    #[error("database write failed: {0}")]
    Database(#[from] sqlx::Error),
}

/// Failures that stop the service.
#[derive(Debug, thiserror::Error)]
pub enum ConsumerError {
    #[error("telemetry: {0}")]
    Telemetry(#[from] telemetry::TelemetryError),
    #[error("kafka: {0}")]
    Kafka(#[from] KafkaError),
    #[error("postgres: {0}")]
    Database(#[from] sqlx::Error),
}

/// What to do with a record once processing has finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The row is written or was already there: commit.
    Done,
    /// A poison message that no retry can fix: commit and move on.
    Skip,
    /// The database failed: do not commit, try the same record again.
    Retry,
}

impl Outcome {
    /// Whether the offset may be committed for this outcome.
    #[must_use]
    pub fn commits_offset(self) -> bool {
        !matches!(self, Outcome::Retry)
    }
}

/// Maps a processing result to an [`Outcome`]. A bad payload is final, a database error is
/// transient.
#[must_use]
pub fn classify(result: &Result<(), ProcessError>) -> Outcome {
    match result {
        Ok(()) => Outcome::Done,
        Err(ProcessError::Event(_)) => Outcome::Skip,
        Err(ProcessError::Database(_)) => Outcome::Retry,
    }
}

/// Reads the `id` out of an `order.placed` payload. The consumers need nothing else, so they
/// accept any JSON object that has a string `id`.
pub fn parse_order_id(payload: &[u8]) -> Result<String, EventError> {
    let value: serde_json::Value = serde_json::from_slice(payload)?;
    match value.get("id").and_then(serde_json::Value::as_str) {
        Some(id) if !id.is_empty() => Ok(id.to_owned()),
        _ => Err(EventError::MissingId),
    }
}

async fn process(
    pool: &PgPool,
    insert_sql: &'static str,
    payload: &[u8],
) -> Result<(), ProcessError> {
    let order_id = parse_order_id(payload)?;
    info!(%order_id, trace_id = %current_trace_id(), "Processing order");
    sqlx::query(insert_sql)
        .bind(&order_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Resolves when shutdown was requested, or when the signal task is gone.
async fn stopped(shutdown: &mut watch::Receiver<bool>) {
    let _ = shutdown.wait_for(|stop| *stop).await;
}

/// Connects, subscribes and consumes until SIGTERM or ctrl-c, then flushes telemetry.
pub async fn serve(spec: ConsumerSpec) -> Result<(), ConsumerError> {
    let telemetry = telemetry::init(spec.service)?;
    let shutdown = shutdown_watch();
    let result = connect_and_run(&spec, shutdown).await;
    if let Err(err) = &result {
        error!(%err, "consumer stopped with an error");
    }
    info!("{} shutdown complete", spec.service);
    // The exporter's batch thread uses a blocking HTTP client: flush it off the async workers.
    if tokio::task::spawn_blocking(move || telemetry.shutdown())
        .await
        .is_err()
    {
        warn!("telemetry shutdown task failed");
    }
    result
}

async fn connect_and_run(
    spec: &ConsumerSpec,
    shutdown: watch::Receiver<bool>,
) -> Result<(), ConsumerError> {
    let conninfo = env_or(
        "PG_CONNINFO",
        "postgresql://appuser:apppass@postgres:5432/appdb",
    );
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&conninfo)
        .await?;
    info!("Connected to Postgres");

    let consumer: StreamConsumer = ClientConfig::new()
        .set("bootstrap.servers", env_or("KAFKA_BOOTSTRAP", "kafka:9094"))
        .set("group.id", spec.group_id)
        .set("auto.offset.reset", "earliest")
        .set("enable.auto.commit", "false")
        .create()?;
    // subscribe() does not fail when the topic is missing: the consumer keeps polling and
    // picks the partitions up once the producer has created the topic.
    consumer.subscribe(&[ORDER_PLACED_TOPIC])?;
    info!("Successfully subscribed to {ORDER_PLACED_TOPIC} topic");
    info!(
        "{} started, listening to {ORDER_PLACED_TOPIC}...",
        spec.service
    );

    run(spec, &pool, &consumer, shutdown).await;

    // Closing the consumer blocks in librdkafka, so keep it off the async workers.
    if let Err(err) = tokio::task::spawn_blocking(move || drop(consumer)).await {
        warn!(%err, "consumer close task failed");
    }
    pool.close().await;
    Ok(())
}

/// The poll loop. Returns when shutdown is requested.
pub async fn run(
    spec: &ConsumerSpec,
    pool: &PgPool,
    consumer: &StreamConsumer,
    mut shutdown: watch::Receiver<bool>,
) {
    loop {
        let received = tokio::select! {
            () = stopped(&mut shutdown) => return,
            received = consumer.recv() => received,
        };
        match received {
            Ok(message) => {
                if !handle_record(spec, pool, consumer, &message, &mut shutdown).await {
                    return;
                }
            }
            Err(err) => {
                // E.g. an unknown topic before the producer created it; librdkafka retries itself.
                warn!(%err, "Kafka error");
                tokio::select! {
                    () = stopped(&mut shutdown) => return,
                    () = tokio::time::sleep(RETRY_DELAY) => {}
                }
            }
        }
    }
}

/// Processes one record. Returns `false` when the loop must stop because shutdown arrived
/// while a database write was still being retried.
async fn handle_record(
    spec: &ConsumerSpec,
    pool: &PgPool,
    consumer: &StreamConsumer,
    message: &BorrowedMessage<'_>,
    shutdown: &mut watch::Receiver<bool>,
) -> bool {
    let payload = message.payload().unwrap_or_default();
    info!(event = %String::from_utf8_lossy(payload), "Received event");

    let order_id = parse_order_id(payload).unwrap_or_default();
    let span = info_span!(
        "order.placed process",
        otel.kind = "consumer",
        order.id = %order_id,
        messaging.system = "kafka",
        messaging.destination.name = ORDER_PLACED_TOPIC,
    );
    if let Some(headers) = message.headers() {
        telemetry::link_to_remote_parent(&span, headers);
    }

    let outcome = loop {
        let result = process(pool, spec.insert_sql, payload)
            .instrument(span.clone())
            .await;
        let outcome = classify(&result);
        match &result {
            Ok(()) => info!(%order_id, "{}", spec.done_message),
            Err(err @ ProcessError::Event(_)) => warn!(%err, "Skipping unprocessable event"),
            Err(err @ ProcessError::Database(_)) => {
                error!(%err, %order_id, "Insert failed, retrying")
            }
        }
        if outcome != Outcome::Retry {
            break outcome;
        }
        tokio::select! {
            () = stopped(shutdown) => break outcome,
            () = tokio::time::sleep(RETRY_DELAY) => {}
        }
    };
    drop(span);

    if !outcome.commits_offset() {
        // Shutting down mid-retry: leave the offset uncommitted so the record is redelivered.
        return false;
    }
    // Commit only after the side effect, so a crash redelivers rather than loses. The commit is
    // a synchronous librdkafka call; it is short and this loop has nothing else to run.
    if let Err(err) = consumer.commit_message(message, CommitMode::Sync) {
        error!(%err, "Commit failed");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database_error() -> ProcessError {
        ProcessError::Database(sqlx::Error::PoolTimedOut)
    }

    #[test]
    fn a_written_row_is_done_and_committed() {
        let outcome = classify(&Ok(()));
        assert_eq!(outcome, Outcome::Done);
        assert!(outcome.commits_offset());
    }

    #[test]
    fn bad_json_is_skipped_and_committed() {
        let err = parse_order_id(b"{not json").expect_err("must not parse");
        assert!(matches!(err, EventError::Malformed(_)));
        let outcome = classify(&Err(ProcessError::Event(err)));
        assert_eq!(outcome, Outcome::Skip);
        assert!(outcome.commits_offset());
    }

    #[test]
    fn a_missing_id_is_skipped_and_committed() {
        for payload in [
            &br#"{"sku":"widget-a"}"#[..],
            br#"{"id":42}"#,
            br#"{"id":""}"#,
            br#"[1,2,3]"#,
        ] {
            let err = parse_order_id(payload).expect_err("must not yield an id");
            assert!(matches!(err, EventError::MissingId));
            assert_eq!(classify(&Err(ProcessError::Event(err))), Outcome::Skip);
        }
    }

    #[test]
    fn a_database_error_is_retried_and_not_committed() {
        let outcome = classify(&Err(database_error()));
        assert_eq!(outcome, Outcome::Retry);
        assert!(!outcome.commits_offset());
    }

    #[test]
    fn the_id_is_read_from_a_full_event() {
        let payload = br#"{"id":"o-9","sku":"widget-a","quantity":5,"status":"pending"}"#;
        assert_eq!(parse_order_id(payload).expect("id"), "o-9");
    }
}
