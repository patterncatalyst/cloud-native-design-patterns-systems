# Example 04: Data (Rust)

Rust implementation of the transactional outbox using **axum** (HTTP) and **sqlx** (PostgreSQL). It serves the same API as the C++ implementation, so the shared `verify.sh` runs against either one. Debezium reads the outbox table and publishes to Kafka; this service has no Kafka client.

## What it demonstrates

- **Transactional outbox**: `POST /orders` inserts the order and its outbox row in one transaction, so both commit or neither does
- **No dual writes**: the service writes only to Postgres; Debezium performs the second hop to Kafka
- **Plain read endpoints**: `GET /orders` and `GET /outbox` show what the transaction wrote

## Stack

- **Rust 1.101.0**: pinned in `rust-toolchain.toml` (with `clippy` and `rustfmt`), edition 2024
- **axum 0.8.9** on **tokio 1.55.1**: HTTP routing and the async runtime
- **sqlx 0.9.1** (`runtime-tokio`, `postgres`, `derive`, `json`): PostgreSQL driver with a built-in connection pool and transactions; no TLS, no compile-time query macros
- **tracing 0.1.45** and **tracing-subscriber 0.3.24**: logging, filtered by `RUST_LOG` (default `info`)
- **serde 1.0.230**, **serde_json 1.0.158**, **uuid 1.30.1**, **thiserror 2.0.31**, **anyhow 1.0.106**
- **Build**: `docker.io/library/rust:1.101.0-slim-bookworm` (pinned by digest) with `cargo build --release --locked`, in a `deps` stage that compiles only the dependencies and a `builder` stage that compiles the service; the image installs no extra packages
- **Runtime**: `registry.access.redhat.com/ubi10/ubi-minimal:10.3-1797938795`, non-root (UID 1001, group 0), glibc only

## Layout

```
rust/
  Cargo.toml, Cargo.lock       virtual workspace, committed lock file
  rust-toolchain.toml          toolchain pin
  clippy.toml                  allows unwrap and expect in tests only
  Containerfile                deps, builder and runtime stages
  compose.yaml                 same services, ports and names as cpp/compose.yaml
  order-service/src/
    main.rs                    startup, lazy pool, graceful shutdown
    config.rs                  PG_CONNINFO and PG_POOL_SIZE from the environment
    routes.rs                  handlers, DTOs, row types, router tests
    error.rs                   one error type mapped to an HTTP response
```

## Design notes

| Concern | Choice |
|---------|--------|
| Transaction | `pool.begin()`, two inserts, `commit()`; an early return drops the transaction, which rolls it back |
| Outbox payload | `sqlx::types::Json` binds the order as `jsonb`; the same value is the 201 response body |
| Row and response types | `OrderRow` and `OutboxRow` map the database; `OrderView` and `OutboxView` are the JSON the API returns |
| Timestamps | queries select `created_at::text`, so the JSON carries the database's own rendering |
| Errors | one `AppError` enum; a database failure becomes 500 `{"error":"internal error"}` and the cause goes to the log |
| Pool | lazy, so the service starts before Postgres and reconnects when it returns; `PG_POOL_SIZE` sets its size |

### Graceful shutdown

`axum::serve` runs with `with_graceful_shutdown`, which resolves on SIGTERM or Ctrl-C. After in-flight requests finish, `main` closes the pool.

## API contract

```bash
# Liveness probe
GET /healthz
# {"status":"ok"}

# Place an order: order row and outbox row in one transaction
POST /orders   {"sku":"widget-a","quantity":3}
# 201 {"id":"<uuid>","sku":"widget-a","quantity":3,"status":"confirmed"}
# 400 {"error":"missing sku or quantity"}

# List orders, newest first
GET /orders
# [{"id":"<uuid>","sku":"widget-a","quantity":3,"status":"confirmed","created_at":"2027-01-02 05:47:55.507059+00"}]

# List outbox rows, newest first
GET /outbox
# [{"id":1,"aggregate_id":"<uuid>","event_type":"order.placed","payload":{...},"created_at":"..."}]
```

## Build and run

```bash
# From examples/04-data/rust/
docker compose up -d --build --wait

# In the parent directory, run the verification script
cd ..
./verify.sh
```

Ports: order-service 8080, Kafka Connect 8083, Grafana 3000, Postgres 5432, Kafka 9092, OTLP HTTP 4318.

## Environment variables

- `PG_CONNINFO`: PostgreSQL connection string in URL form (default `postgresql://appuser:apppass@postgres:5432/appdb`)
- `PG_POOL_SIZE`: maximum pooled connections, a positive integer (default `4`); the service exits at startup on any other value
- `RUST_LOG`: log filter (default `info`)
- The Rust build has no TLS support in sqlx, so `sslmode=require` in `PG_CONNINFO` fails; the compose stack uses a plain local connection.
- The compose file keeps the `OTEL_*` variables from the C++ compose file. Neither implementation reads them.

## Differences from the C++ implementation

- The C++ service opens a new connection per request; this one uses a pool sized by `PG_POOL_SIZE`, a variable the C++ service does not have.
- A body that is not JSON, is not an object, or has a null or non-string `sku` or a non-integer `quantity` gets 400 with the same message. The C++ service stores a null `sku` as an empty string, converts a numeric `sku` to text, cuts a fractional `quantity` down to an integer, and answers 500 for a string `quantity`.
- A database failure gets 500 `{"error":"internal error"}`. The C++ service names the failing step in the message (`order insert failed`, `commit failed`).
- The order id comes from the `uuid` crate (random, version 4). The C++ service builds the same format by hand.
- `GET /outbox` returns `payload` as parsed JSON, as the C++ service does. The C++ service writes object keys in alphabetical order (jsoncpp); this one writes fields in declaration order, except `payload`, which both write alphabetically. JSON clients do not depend on key order.

## Contributor commands

Install the toolchain from `rust-toolchain.toml` with `rustup`, then run from this directory:

```bash
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

The unit tests use a lazy pool that points at a closed port, so they run without Postgres. They run on the host or CI runner, not in the image.

## Cross-check it yourself

Run `./verify.sh` from the parent directory. It runs 8 checks: the health endpoint, Kafka Connect reachability, the Debezium outbox connector running, order creation, the order and outbox rows through the API, and the `order.placed` topic carrying the event payload.
