# Example 02: Communications (Rust)

Rust implementation of the four interaction styles using **axum** (REST), **async-graphql** (GraphQL), **tonic** (gRPC) and **rdkafka** (Kafka), with **sqlx** for PostgreSQL. It serves the same API as the C++ implementation, so the shared `verify.sh` runs against either one.

## What it demonstrates

- **REST** at the edge: validated input, 201 on create, 400 and 422 for bad bodies, cursor pagination
- **gRPC** between services: the order service calls `ReserveStock` on the inventory service; the order is `confirmed` only when stock is reserved, and `rejected` on a refusal or a failed call
- **GraphQL** for composed reads: `orders(limit: Int = 10)` and `order(id: String!)`, one round-trip, the client picks the fields
- **Async events**: every stored order is published to the `order.placed` Kafka topic without the request waiting for the broker

## Stack

- **Rust 1.101.0**: pinned in `rust-toolchain.toml` (with `clippy` and `rustfmt`), edition 2024
- **axum 0.8.9** on **tokio 1.55.1**: HTTP routing and the async runtime
- **tonic 0.14.11**, **tonic-prost 0.14.11** and **prost 0.14.6**: gRPC server and client, without TLS
- **tonic-prost-build 0.14.11** and **protoc-bin-vendored 3.3.0**: the proto crate's `build.rs` generates the gRPC code with a bundled `protoc`, so the build installs no protobuf package
- **async-graphql 7.2.1** and **async-graphql-axum 7.2.1**: GraphQL schema and the axum endpoint
- **sqlx 0.9.1** (`runtime-tokio`, `postgres`, `derive`): PostgreSQL driver with a built-in pool; no TLS, no compile-time query macros
- **rdkafka 0.40.0** (`cmake-build`, `libz-static`): Kafka producer; the build compiles the bundled librdkafka 2.16.0
- **tracing 0.1.45** and **tracing-subscriber 0.3.24**: logging, filtered by `RUST_LOG` (default `info`)
- **serde 1.0.230**, **serde_json 1.0.158**, **uuid 1.30.1**, **thiserror 2.0.31**, **anyhow 1.0.106**
- **Build**: `docker.io/library/rust:1.101.0-slim-bookworm` (pinned by digest) with `cargo build --release --locked`, in a `deps` stage that compiles only the dependencies and a `builder` stage that compiles the services; the image installs `cmake`, `g++` and `make` for librdkafka
- **Runtime**: `registry.access.redhat.com/ubi10/ubi-minimal:10.3-1797938795`, non-root (UID 1001, group 0), glibc only

## Layout

```
rust/
  Cargo.toml, Cargo.lock       virtual workspace, committed lock file
  rust-toolchain.toml          toolchain pin
  clippy.toml                  allows unwrap and expect in tests only
  Containerfile                deps, builder and one runtime stage per service
  compose.yaml                 same services, ports and names as cpp/compose.yaml
  proto/inventory.proto        byte-for-byte copy of cpp/proto/inventory.proto
  inventory-proto/             library crate; build.rs generates the tonic code
  inventory-service/src/
    main.rs                    startup, tonic server, graceful shutdown
    config.rs                  INITIAL_STOCK from the environment
    service.rs                 the Inventory service: stock per SKU, in memory
  order-service/src/
    main.rs                    startup, lazy pool, producer, graceful shutdown
    config.rs                  PG_CONNINFO, PG_POOL_SIZE, KAFKA_BOOTSTRAP, INVENTORY_ADDR
    routes.rs                  REST and GraphQL handlers, DTOs, router tests
    graphql.rs                 schema, resolvers, the schema parity test
    repo.rs                    sqlx statements and the row type
    inventory.rs               tonic client with a 2 second timeout
    publisher.rs               Kafka producer, fire-and-forget publish, flush
    error.rs                   one error type mapped to an HTTP response
```

## Design notes

| Concern | Choice |
|---------|--------|
| Code generation | `inventory-proto/build.rs` calls `tonic-prost-build` with the `protoc` path from `protoc-bin-vendored`; no environment variable is set, and the generated module is included with `tonic::include_proto!` |
| Inventory | `reserve_stock` on a tonic service; stock lives in a `std::sync::Mutex<HashMap>` that is never held across an await; as in the C++ service, a SKU starts again from the initial stock once it reaches zero |
| Inventory client | `connect_lazy`, so the order service starts before inventory does; a 2 second connect and request timeout bounds a slow call; any RPC error gives status `rejected` |
| Row and response types | `OrderRow` maps the table; `OrderResponse` is the REST JSON and the event payload; `OrderNode` is the GraphQL `Order` type |
| Kafka | `FutureProducer` with `acks=all` and `enable.idempotence=true`; `POST /orders` queues the event before it returns, so shutdown flushes it, and a spawned task only awaits the delivery report and logs a failure |
| Errors | one `AppError` enum: 400 and 500 with an empty body, 422 with a JSON message; the database cause goes to the log |
| Pool | lazy, so the service starts before Postgres and reconnects when it returns; `PG_POOL_SIZE` sets its size |

### Graceful shutdown

Both services stop on SIGTERM or Ctrl-C. The order service finishes in-flight requests (`with_graceful_shutdown`), flushes the Kafka producer on the blocking thread pool so queued events are not lost, and closes the pool. The inventory service uses tonic's `serve_with_shutdown`.

## API contract

```bash
# Liveness probe
GET /healthz
# {"status":"ok"}

# Place an order: reserve stock over gRPC, store the row, publish order.placed
POST /orders   {"sku":"widget-a","quantity":5}
# 201 {"id":"<uuid>","sku":"widget-a","quantity":5,"status":"confirmed"}   ("rejected" when stock is short)
# 400 (empty body) when the body is not a JSON order
# 422 {"error":"sku must be non-empty and quantity must be positive"}

# List orders by id, with a cursor
GET /orders?limit=2&after=<id>
# {"items":[{"id":"...","sku":"...","quantity":1,"status":"confirmed"}],"next_cursor":"<id>"}
# limit outside 1..100 (or not a number) becomes 50; next_cursor appears only on a full page

# GraphQL
POST /graphql  {"query":"{ orders(limit: 5) { id sku status } }"}
# {"data":{"orders":[...]}}
```

The gRPC contract is `proto/inventory.proto`: `ReserveStock(sku, quantity)` returns `reserved` and `remaining`. The event is the order JSON (`id`, `sku`, `quantity`, `status`) on topic `order.placed`, with no key.

## Build and run

```bash
# From examples/02-communications/rust/
docker compose up -d --build --wait

# In the parent directory, run the verification script
cd ..
./verify.sh
```

Ports: order-service 8080, inventory gRPC 50051 (internal to the compose network, not published on the host), Grafana 3000, Postgres 5432, Kafka 9092, OTLP HTTP 4318.

## Environment variables

Order service:

- `PG_CONNINFO`: PostgreSQL connection string in URL form (default `postgresql://appuser:apppass@postgres:5432/appdb`)
- `PG_POOL_SIZE`: maximum pooled connections, a positive integer (default `4`); the service exits at startup on any other value
- `KAFKA_BOOTSTRAP`: Kafka bootstrap address (default `kafka:9094`)
- `INVENTORY_ADDR`: inventory gRPC address, `host:port` or a full URL (default `inventory:50051`)

Inventory service:

- `INITIAL_STOCK`: starting stock per SKU, a positive integer (default `100`); the service exits at startup on any other value

Both: `RUST_LOG` sets the log filter (default `info`). The Rust build has no TLS support in sqlx, so `sslmode=require` in `PG_CONNINFO` fails; the compose stack uses a plain local connection. The compose file keeps the `OTEL_*` variables from the C++ compose file. Neither implementation reads them.

## Differences from the C++ implementation

- The C++ service keeps one Postgres connection behind a mutex; this one uses a pool sized by `PG_POOL_SIZE`, a variable the C++ service does not have.
- `PG_CONNINFO` is a URL here, because sqlx does not parse the `host=... port=...` keyword form the C++ service uses.
- A body that is not a JSON object, or has a `sku` that is not a string or a `quantity` that is not an integer, gets 400. A missing field takes its zero value and gets 422, as in the C++ service. The C++ service (jsoncpp) coerces a numeric `sku` to text and accepts `quantity: 2.5` as 2; an array body or `"quantity":"3"` makes it answer 500.
- A GraphQL body with no `query` answers 200 with `missing query field`, as the C++ service does; an empty `query` string is treated as missing too.
- A POST to `/graphql` without a JSON `Content-Type` is executed here; the C++ service answers `missing query field`.
- GraphQL responses carry `Content-Type: application/graphql-response+json`, which `async-graphql-axum` always sets; the C++ service sends `application/json`.
- A resolver that fails on the database returns the message `internal error`. The C++ service returns the exception text.
- The inventory call has a 2 second timeout. The C++ client sets no deadline.
- A query string that cannot be decoded is ignored, so the request uses the default limit and no cursor.
- `limit=10abc` falls back to 50 here; the C++ service reads it with `atoi` and uses 10.
- The Kafka producer is asynchronous in both. Here a spawned task waits for the broker and logs a failure after at most 30 seconds (`message.timeout.ms`); the C++ service logs it from the delivery-report callback.
- `INITIAL_STOCK` must be a positive integer; the C++ service turns an unparsable value into 0. Stock arithmetic is checked, so a huge negative quantity is refused rather than wrapping. As in the C++ service, a negative quantity below that limit increases stock; the order service only sends quantities above zero.
- The order id comes from the `uuid` crate (random, version 4). The C++ service builds the same format by hand.
- JSON keys follow the field order of the Rust types; the C++ service writes them alphabetically. JSON clients do not depend on key order.

## Contributor commands

Install the toolchain from `rust-toolchain.toml` with `rustup`, then run from this directory:

```bash
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

The unit tests use a lazy pool, a lazy gRPC client and a producer that all point at a closed port, so they run without any service. A test compares the GraphQL schema with `cpp/order-service/src/graphql/schema.graphql`, and the scripts tests check that `proto/inventory.proto` matches the C++ copy. The tests run on the host or CI runner, not in the image.

## Cross-check it yourself

Run `./verify.sh` from the parent directory. It runs 10 checks: order creation (201 and a `status` field), empty sku and zero quantity (422), the order list and its `next_cursor`, a confirmed and a rejected order driven by the inventory call, a GraphQL orders query, and the `order.placed` topic on Kafka.
