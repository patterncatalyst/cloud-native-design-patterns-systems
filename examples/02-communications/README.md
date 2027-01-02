# Example 02: Communications

Demonstrates the four interaction styles from the communications chapter:
**REST** at the edge, **gRPC** for internal calls, **GraphQL** for composed
reads, and **async events** via Kafka for decoupled facts.

## Prerequisites

- [Docker Engine](https://docs.docker.com/engine/install/) with the Compose plugin, on
  Fedora or RHEL (see [Prerequisites](../PREREQUISITES.md))
- `curl` and `jq` for driving the API
- ~3.5 GB free memory (LGTM + Postgres + Kafka + two app services)

See the [shared infrastructure README](../_infra/README.md) for ports,
credentials, and the container naming convention.

## What it shows

| Style | Where | What |
|-------|-------|------|
| REST | `POST /orders`, `GET /orders` | Validated input, 201 on create, cursor pagination |
| gRPC | order to inventory (`:50051`) | `ReserveStock` RPC from the `.proto` contract; order status depends on stock |
| GraphQL | `POST /graphql` | GraphQL schema querying orders: one round-trip, the client picks the fields |
| Async | order to Kafka `order.placed` | Fire-and-forget fact; consumers catch up from the log independently |

## Architecture

![Architecture](architecture.svg)

## Run it

The example ships two implementations that serve the same API and share one `verify.sh`:
[`cpp/`](cpp/) (C++23) and [`rust/`](rust/README.md) (Rust 1.101.0). Start either one:

C++:

```bash
cd cpp && docker compose up -d --build --wait
```

Rust:

```bash
cd rust && docker compose up -d --build --wait
```

Both use the same ports and container names, so run one at a time and stop it with
`docker compose down -v` before starting the other.

Wait for all services to report healthy:

```bash
docker compose ps
```

## Drive it

```bash
# REST: create an order (201 Created)
curl -s -X POST -H 'Content-Type: application/json' \
  -d '{"sku":"widget-a","quantity":5}' \
  localhost:8080/orders | jq .

# REST: validation rejects bad input (422)
curl -s -X POST -H 'Content-Type: application/json' \
  -d '{"sku":"","quantity":0}' \
  localhost:8080/orders | jq .

# REST: cursor pagination
curl -s 'localhost:8080/orders?limit=2' | jq .

# GraphQL: query orders, pick your fields
curl -s -X POST -H 'Content-Type: application/json' \
  -d '{"query":"{ orders(limit: 5) { id sku status } }"}' \
  localhost:8080/graphql | jq .

# gRPC: an order with enough stock is confirmed, one with too much is rejected
curl -s -X POST -H 'Content-Type: application/json' \
  -d '{"sku":"rare-item","quantity":1}' \
  localhost:8080/orders | jq .status

curl -s -X POST -H 'Content-Type: application/json' \
  -d '{"sku":"rare-item","quantity":200}' \
  localhost:8080/orders | jq .status

# Async: check that Kafka has the topic
docker exec cndp-kafka /opt/kafka/bin/kafka-topics.sh \
  --bootstrap-server localhost:9092 --list
```

## Verify

From the example root (not `cpp/` or `rust/`):

```bash
cd ..  # if you're in cpp/ or rust/
./verify.sh
```

## Observe

Neither implementation exports telemetry; Grafana runs because the shared infrastructure includes it. Read the service logs with `docker logs cndp-order-service` (one `order created` line per order, with its status) and `docker logs cndp-inventory` (one line per reservation, with the remaining stock), and read the events with the console consumer:

```bash
docker exec cndp-kafka /opt/kafka/bin/kafka-console-consumer.sh \
  --bootstrap-server localhost:9092 --topic order.placed \
  --from-beginning --max-messages 3 --timeout-ms 10000
```

## Ports

| Service | Port |
|---------|------|
| order-service (REST + GraphQL) | 8080 |
| inventory (gRPC) | 50051 |
| Grafana | 3000 |
| Postgres | 5432 |
| Kafka (host) | 9092 |
| OTLP HTTP | 4318 |
