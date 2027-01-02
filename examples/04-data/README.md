# Example 04: Data (Transactional Outbox + CDC)

Demonstrates the **transactional outbox pattern** with **Debezium CDC**: the
order-service writes an order row and an outbox row in a single database
transaction. Debezium tails the Postgres WAL and publishes outbox events to
Kafka, so there are no dual writes and no lost events.

## Prerequisites

- [Docker Engine](https://docs.docker.com/engine/install/) with the Compose plugin, on
  Fedora or RHEL (see [Prerequisites](../PREREQUISITES.md))
- `curl` and `jq` for driving the API
- ~4 GB free memory (LGTM + Postgres + Kafka + Debezium Connect + app service)

See the [shared infrastructure README](../_infra/README.md) for ports,
credentials, and the container naming convention.

## What it shows

| Pattern | Where | What |
|---------|-------|------|
| Transactional outbox | `POST /orders` | Order + outbox row in one `BEGIN/COMMIT`, atomically consistent |
| CDC (Debezium) | Postgres WAL → Kafka | Debezium tails `wal_level=logical`, routes outbox rows to `order.placed` topic |
| No dual writes | by design | The service never writes to both DB and Kafka; Debezium handles the second hop |

## Architecture

![Architecture](architecture.svg)

## Run it

The example ships two implementations that write the same order and outbox rows and share one
`verify.sh`: [`cpp/`](cpp/) (C++23) and [`rust/`](rust/README.md) (Rust 1.101.0). Start either one:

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

Wait for all services including Kafka Connect:

```bash
docker compose ps
```

Register the Debezium connector:

```bash
../debezium/register-connector.sh
```

## Drive it

```bash
# Place an order (writes order + outbox in one transaction)
curl -s -X POST -H 'Content-Type: application/json' \
  -d '{"sku":"widget-a","quantity":3}' \
  localhost:8080/orders | jq .

# Check the outbox table
curl -s localhost:8080/outbox | jq .

# After ~5s, Debezium publishes to Kafka
docker exec cndp-kafka /opt/kafka/bin/kafka-topics.sh \
  --bootstrap-server localhost:9092 --list

# Read the event
docker exec cndp-kafka /opt/kafka/bin/kafka-console-consumer.sh \
  --bootstrap-server localhost:9092 --topic order.placed \
  --from-beginning --max-messages 1 --timeout-ms 10000
```

## Verify

From the example root (not `cpp/`):

```bash
cd ..  # if you're in cpp/ or rust/
./verify.sh
```

## Observe

Neither implementation exports telemetry; Grafana runs because the shared infrastructure includes it. Read the service log with `docker logs cndp-order-service` (the Rust service logs `order and outbox row committed order_id=...` for each order) and read the event itself with the console consumer shown in Drive it.

## Ports

| Service | Port |
|---------|------|
| order-service | 8080 |
| Kafka Connect (Debezium) | 8083 |
| Grafana | 3000 |
| Postgres | 5432 |
| Kafka (host) | 9092 |
| OTLP HTTP | 4318 |
