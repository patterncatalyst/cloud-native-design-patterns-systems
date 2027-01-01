# Example 01: Cloud-Native Principles (Rust)

Rust implementation of the cloud-native principles chapter using **axum** (HTTP), **sqlx** (PostgreSQL) and **OpenTelemetry** (OTLP traces). It serves the same API as the C++ implementation, so the shared `verify.sh` runs against either one.

## What it demonstrates

- **Factor III (Config)**: service version, pool size and the database connection string come from environment variables
- **Health probes**: `/healthz` (liveness, never checks dependencies) and `/readyz` (readiness, checks the database)
- **Stateless design**: no local state; all data lives in PostgreSQL
- **CRUD operations**: REST API for creating and listing orders

## Stack

- **Rust 1.101.0**: pinned in `rust-toolchain.toml` (with `clippy` and `rustfmt`), edition 2024
- **axum 0.8.9** on **tokio 1.55.1**: HTTP routing and the async runtime; `tower-http 0.7.1` supplies the request trace layer
- **sqlx 0.9.1**: PostgreSQL driver with a built-in connection pool
- **OpenTelemetry 0.33.1** (`opentelemetry`, `opentelemetry_sdk`, `opentelemetry-otlp`, `opentelemetry-http`) with **tracing-opentelemetry 0.34.0**: one server span per request, continuing an incoming `traceparent`, exported over OTLP/HTTP to `OTEL_EXPORTER_OTLP_ENDPOINT` (`http://lgtm:4318`); resource attributes from `OTEL_SERVICE_NAME` / `OTEL_RESOURCE_ATTRIBUTES`
- **tracing 0.1.45** and **tracing-subscriber 0.3.24**: logging; error log lines carry `trace_id` so a log line joins its trace
- **serde 1.0.230**, **serde_json 1.0.158**, **thiserror 2.0.30**, **anyhow 1.0.105**
- **Build**: `docker.io/library/rust:1.101.0-slim-bookworm` (pinned by digest) with `cargo build --release --locked`, in a `deps` stage that compiles only the dependencies and a `builder` stage that compiles the service; the image installs no extra packages because no crate here needs a C++ toolchain; release profile uses thin LTO and stripped binaries
- **Runtime**: `registry.access.redhat.com/ubi10/ubi-minimal:10.3-1797938795`, non-root (UID 1001), glibc only. The builder runs on Debian bookworm (glibc 2.36), which is older than the glibc in the runtime image, so the binary starts there.

## Design notes

| Concern | Choice |
|---------|--------|
| HTTP handling | axum handlers with typed extractors (`State`, `Query`) |
| Database access | sqlx `PgPool`, parameterized queries, no ORM |
| Health | `/healthz` returns a constant; `/readyz` runs `SELECT 1` |
| Configuration | `Config::from_env()` with defaults; a bad `PG_POOL_SIZE` stops startup |
| Errors | one `AppError` enum mapped to an HTTP response in one place |

### Lazy pool and readiness

`main.rs` builds the pool with `connect_lazy`, so the service starts and answers `/healthz` before PostgreSQL is reachable. `/readyz` runs `SELECT 1` under a 2-second timeout and returns `{"status":"ready","checks":{"database":"ok"}}` on success. On a timeout or a database error it returns 503 with `{"status":"down","checks":{"database":"unreachable"}}`. When the database returns, the pool opens new connections on the next request and readiness recovers without a restart.

### Error mapping

`AppError` has two variants. `BadRequest` becomes a 400 with a short reason (`customer and total required`, `total must be a number`, `customer and total must each appear once` for a repeated query key). `Database` becomes a 500 with the body `{"error":"internal error"}`; the cause goes to the log together with the trace id, and the caller sees no detail.

### Row and response types

`OrderRow` maps a database row and `OrderResponse` is the JSON the API returns. They are separate types, so a schema change does not alter the contract. The queries cast `NUMERIC` to `float8` so `total` is a JSON number.

### Graceful shutdown

`axum::serve` runs with `with_graceful_shutdown`, which resolves on SIGTERM or Ctrl-C. After in-flight requests finish, `main` closes the pool and flushes the OpenTelemetry exporter on a blocking thread (the exporter's HTTP client blocks).

## API contract

```bash
# Service info from environment
GET /
# {"service":"order-service","version":"1.0.0","config_source":"environment"}

# Liveness probe (always ok)
GET /healthz
# {"status":"ok"}

# Readiness probe (checks DB)
GET /readyz
# {"status":"ready","checks":{"database":"ok"}}
# 503 {"status":"down","checks":{"database":"unreachable"}}  when the DB is down

# Create order
POST /orders?customer=alice&total=42.50
# {"id":1,"customer":"alice","total":42.5}

# List orders
GET /orders
# [{"id":1,"customer":"alice","total":42.5}]
```

## Build and run

```bash
# From examples/01-cloud-native-principles/rust/
docker compose up -d --build --wait

# In the parent directory, run the verification script
cd ..
./verify.sh
```

The Containerfile has a `deps` stage that compiles the dependencies against placeholder sources, so they live in their own layer. That layer is reused until `Cargo.toml` or `Cargo.lock` changes. A source edit recompiles only the workspace crates and takes about 10 seconds on a fast host. Changing a manifest or the lock recompiles every dependency and takes about 36 seconds.

Ports: order-service 8080, Grafana 3000, Postgres 5432, OTLP HTTP 4318.

## Environment variables

- `SERVICE_VERSION`: service version string (default `1.0.0`)
- `PG_CONNINFO`: PostgreSQL connection string (default `postgresql://appuser:apppass@postgres:5432/appdb`)
- `PG_POOL_SIZE`: maximum pooled connections (default `4`, must be a positive integer)
- `OTEL_SERVICE_NAME`, `OTEL_EXPORTER_OTLP_ENDPOINT`, `OTEL_RESOURCE_ATTRIBUTES`: OpenTelemetry configuration
- The Rust build has no TLS support in sqlx, so `sslmode=require` in `PG_CONNINFO` fails; the compose stack uses a plain local connection.

## Differences from the C++ implementation

- Error responses carry a JSON body `{"error": ...}`. The C++ service sends an empty body on 400 and 500.
- A non-numeric or out-of-range `total` gets 400. The C++ service parses it with `std::stod` or hands it to the database, and answers 500 when either fails.
- A `PG_POOL_SIZE` that is not a positive integer stops startup. The C++ service reads it with `atoi` and does not reject a bad value.
- Readiness runs one `SELECT 1` under a 2 second timeout on a lazy pool. The C++ service opens its pool at startup and retries the probe up to five times.

## Contributor commands

Install the toolchain from `rust-toolchain.toml` with `rustup`, then run from this directory:

```bash
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

The unit tests run on the host or CI runner, not in the image: the `Containerfile` builds the release binary only and does not run `cargo test`.

## Cross-check it yourself

Run `./verify.sh` from the parent directory. It runs 13 checks against the running service, covering the root endpoint, the liveness and readiness probes, order creation and listing, readiness flipping to 503 while Postgres is stopped, liveness staying ok during the outage, and readiness recovering after Postgres restarts.
