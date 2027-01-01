# Example 05: Event-Driven Architecture (Rust)

Rust implementation of the event-driven chapter using **axum** (HTTP), **sqlx** (PostgreSQL), **rdkafka** (Kafka) and **OpenTelemetry** (OTLP traces). It serves the same API and publishes the same event as the C++ implementation, so the shared `verify.sh` runs against either one.

## What it demonstrates

- **Event production**: `POST /orders` writes the order to PostgreSQL and publishes `order.placed` to Kafka
- **Fan-out**: the shipping and notification consumers each read the whole topic in their own consumer group
- **Commit after side effect**: a consumer commits the Kafka offset only after its database insert
- **Idempotent consumers**: inserts use `ON CONFLICT DO NOTHING`, so a redelivered event changes nothing
- **Trace propagation**: the W3C `traceparent` travels in the Kafka record headers, so one trace spans producer and consumers

## Stack

- **Rust 1.101.0**: pinned in `rust-toolchain.toml` (with `clippy` and `rustfmt`), edition 2024
- **axum 0.8.9** on **tokio 1.55.1**: HTTP routing and the async runtime; `tower-http 0.7.1` supplies the request trace layer
- **sqlx 0.9.1**: PostgreSQL driver with a built-in connection pool
- **rdkafka 0.40.0** (`FutureProducer`, `StreamConsumer`): bindings to **librdkafka 2.16.0**, which the crate builds from source with CMake and links statically
- **OpenTelemetry 0.33.1** with **tracing-opentelemetry 0.34.0**: OTLP/HTTP export to `OTEL_EXPORTER_OTLP_ENDPOINT` (`http://lgtm:4318`); service name from `OTEL_SERVICE_NAME`
- **tracing 0.1.45**, **tracing-subscriber 0.3.24**, **serde 1.0.230**, **serde_json 1.0.158**, **uuid 1.30.1**, **thiserror 2.0.30**, **anyhow 1.0.105**
- **Build**: `docker.io/library/rust:1.101.0-slim-bookworm` (pinned by digest) plus `cmake`, `g++` and `make` for librdkafka; `cargo build --release --locked --workspace`, run in a `deps` stage for the dependencies and then in a `builder` stage for the services. One builder compiles all three binaries and each service has its own runtime stage.
- **Runtime**: `registry.access.redhat.com/ubi10/ubi-minimal:10.3-1797938795`, non-root (UID 1001), glibc only. The builder runs on Debian bookworm (glibc 2.36), which is older than the glibc in the runtime image, so the binaries start there.

## Workspace layout

| Crate | Role |
|-------|------|
| `events` | Shared library: the `OrderPlaced` type, telemetry setup, trace-context propagation over Kafka headers, shutdown handling and the consumer loop |
| `order-service` | HTTP API (`/healthz`, `/orders`), PostgreSQL writes, Kafka producer |
| `shipping-consumer` | Consumer group `shipping-group`, inserts into `shipments` |
| `notification-consumer` | Consumer group `notification-group`, inserts into `notifications` |

Each consumer `main.rs` is a `ConsumerSpec` (service name, group id, insert statement, log message) passed to `events::consumer::serve`. The loop itself lives once, in the `events` crate.

## Design notes

### Shared event contract

`OrderPlaced` (`id`, `sku`, `quantity`, `status`) is defined once in `events` and serialized with serde. A unit test pins the JSON shape and key order, so the payload matches what the C++ service writes.

### Awaited delivery

The producer is configured with `acks=all` and a 5-second `message.timeout.ms`. `EventPublisher::publish` awaits the broker acknowledgement before the handler returns. If delivery fails, the handler answers 503 `{"error":"event not published"}` and does not report the order as placed; the order row is already written at that point. Database errors answer 500 with `{"error":"internal error"}`, and a body that is not a JSON object with a string `sku` and an integer `quantity` answers 400. A successful create answers 201.

The C++ producer answers 503 only when the enqueue fails. Otherwise it delivers in the background with the librdkafka default message timeout of 300 seconds and logs the outcome. The Rust producer awaits the broker acknowledgement for up to 5 seconds.

### Consumer Outcome handling

The consumer runs with `enable.auto.commit=false` and `auto.offset.reset=earliest`. For each record it classifies the result into an `Outcome`:

| Outcome | Cause | Action |
|---------|-------|--------|
| `Done` | Row inserted or already present | Commit the offset |
| `Skip` | Malformed JSON or missing `id` | Log a warning, commit the offset, move on |
| `Retry` | Database error | Keep the offset uncommitted and try the same record again after one second |

Every database error counts as `Retry`, as in the C++ consumers, so a permanent failure such as a missing table holds the partition until the database is fixed. Routing such records to a dead-letter topic is the usual next step and is left out here to keep the example small.

If shutdown arrives while a record is being retried, the offset stays uncommitted and Kafka redelivers the record to the next instance. Because the insert is idempotent, redelivery is safe.

### Trace context in Kafka headers

The producer injects the current span context into the record as a `traceparent` header. The consumer reads the header and links its `order.placed process` span to that remote parent. A record without a valid header starts a new root trace.

### Startup and shutdown

The order service connects to PostgreSQL at startup and fails fast if it cannot. Consumers subscribe even when the topic does not exist yet; librdkafka keeps retrying and the consumer picks up the partitions once the producer creates the topic. All three services stop on SIGTERM or Ctrl-C: the HTTP server drains in-flight requests, the consumers stop between records, and each service closes its pool and flushes telemetry on a blocking thread.

## API contract

```bash
# Liveness probe
GET /healthz
# {"status":"ok"}

# Place an order
POST /orders  {"sku":"widget-a","quantity":5}
# 201 {"id":"<uuid>","sku":"widget-a","quantity":5,"status":"pending"}

# List orders
GET /orders
```

## Build and run

```bash
# From examples/05-event-driven/rust/
docker compose up -d --build --wait

# In the parent directory, run the verification script
cd ..
./verify.sh
```

The Containerfile has a `deps` stage that compiles librdkafka and the other dependencies against placeholder sources, so they live in their own layer. That layer is reused until `Cargo.toml` or `Cargo.lock` changes. A source edit recompiles only the workspace crates and takes about 26 seconds on a fast host. Changing a manifest or the lock recompiles every dependency and takes about 74 seconds.

Ports: order-service 8080, Grafana 3000, Postgres 5432, Kafka (host) 9092, OTLP HTTP 4318.

## Environment variables

- `PG_CONNINFO`: PostgreSQL connection string (default `postgresql://appuser:apppass@postgres:5432/appdb`)
- `KAFKA_BOOTSTRAP`: Kafka bootstrap servers (default `kafka:9094`)
- `OTEL_SERVICE_NAME`, `OTEL_EXPORTER_OTLP_ENDPOINT`: OpenTelemetry configuration
- The Rust build has no TLS support in sqlx, so `sslmode=require` in `PG_CONNINFO` fails; the compose stack uses a plain local connection.

## Differences from the C++ implementation

- Error responses carry a JSON body `{"error": ...}`. The C++ service sends an empty body on 500.
- A wrong JSON type gets 400: `"quantity":"5"`, `"quantity":1.5` and `"sku":5`. The C++ service truncates 1.5 to 1 and stores the number 5 as the text `5`; `"quantity":"5"` throws in jsoncpp and answers 500.
- A consumer skips and commits an event whose `id` is not a non-empty string. The C++ consumers skip an event with no `id` but convert a numeric `id` to text and insert an empty one.
- `GET /orders` is ordered by `created_at`. The C++ query has no `ORDER BY`.

## Contributor commands

Install the toolchain from `rust-toolchain.toml` with `rustup`, then run from this directory. The librdkafka build needs `cmake` and a C++ compiler on the host.

```bash
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

The unit tests run on the host or CI runner, not in the image: the `Containerfile` builds the release binaries only and does not run `cargo test`.

## Cross-check it yourself

Run `./verify.sh` from the parent directory. It runs 10 checks against the running stack: order creation and listing, the fan-out to the shipments and notifications tables, consumer groups on the topic, and idempotent handling of duplicate events.
