# Example 05 — Event-Driven Architecture

Demonstrates **event-driven fan-out** with Kafka: the order-service publishes
`order.placed` events, and two independent consumer groups (shipping, notification)
each react to the same stream — with **idempotent deduplication** via database
UNIQUE constraints.

## Prerequisites

- [Docker Engine](https://docs.docker.com/engine/install/) with the Compose plugin, on
  Fedora or RHEL (see [Prerequisites](../PREREQUISITES.md))
- `curl` and `jq` for driving the API
- ~3 GB free memory (LGTM + Postgres + Kafka + 3 app services)

See the [shared infrastructure README](../_infra/README.md) for ports,
credentials, and the container naming convention.

## What it shows

| Pattern | Where | What |
|---------|-------|------|
| Event production | `POST /orders` | Order written to DB, `order.placed` published to Kafka |
| Fan-out (two consumer groups) | shipping + notification | Both consume the same topic independently |
| Commit-after-side-effect | consumers | DB insert happens first; Kafka offset committed only after success |
| Idempotent consumers | UNIQUE constraint | Duplicate events are silently skipped (no double shipment/notification) |

## Architecture

![Architecture](architecture.svg)

## Run it

The example ships two implementations that publish the same event and share one `verify.sh`:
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

Wait for all services:

```bash
docker compose ps
```

## Drive it

```bash
# Place an order
curl -s -X POST -H 'Content-Type: application/json' \
  -d '{"sku":"widget-a","quantity":5}' \
  localhost:8080/orders | jq .

# List orders
curl -s localhost:8080/orders | jq .

# Check that both consumers processed
docker exec cndp-postgres psql -U appuser -d appdb \
  -c "SELECT * FROM shipments;"
docker exec cndp-postgres psql -U appuser -d appdb \
  -c "SELECT * FROM notifications;"

# Verify consumer groups
docker exec cndp-kafka /opt/kafka/bin/kafka-consumer-groups.sh \
  --bootstrap-server localhost:9092 --list
```

## Run on minikube

The same services and the same `verify.sh` run on a single-node minikube cluster (Docker
driver, Kubernetes v1.36.5) with Kafka managed by the Strimzi operator. See
[`k8s/README.md`](k8s/README.md) for the commands and Appendix R in the site for the design.

```bash
k8s/setup-profile.sh && k8s/build-images.sh cpp && k8s/deploy.sh cpp
RUNTIME=kubernetes BASE=http://127.0.0.1:30080 ./verify.sh
```

## Verify

From the example root (not `cpp/` or `rust/`):

```bash
cd ..  # if you're in cpp/ or rust/
./verify.sh
```

## Observe

Open Grafana at http://localhost:3000:

- **Tempo** — traces from order-service, shipping-consumer, notification-consumer (the trace context travels in the Kafka record headers, so one trace spans the producer and both consumers)
- **Loki** — search for `order.placed` to see the event flow across services

## Ports

| Service | Port |
|---------|------|
| order-service | 8080 |
| Grafana | 3000 |
| Postgres | 5432 |
| Kafka (host) | 9092 |
| OTLP HTTP | 4318 |
