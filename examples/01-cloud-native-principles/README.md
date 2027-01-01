# Example 01 — Cloud-Native Principles

Demonstrates the two twelve-factor concerns you still write per service:
**config from the environment** (factor III) and **liveness vs readiness probes**.

## Prerequisites

- [Docker Engine](https://docs.docker.com/engine/install/) with the Compose plugin, on
  Fedora or RHEL (see [Prerequisites](../PREREQUISITES.md))
- `curl` and `jq` for driving the API
- ~2 GB free memory (LGTM + Postgres + app service)

See the [shared infrastructure README](../_infra/README.md) for ports,
credentials, and the container naming convention.

## What it shows

| Concept | Where | What |
|---------|-------|------|
| Env-based config | environment variables | `PG_CONNINFO`, `PG_POOL_SIZE`, `SERVICE_VERSION` — one image, many environments |
| Liveness probe | `/healthz` | Always returns ok if the process is up — never checks dependencies |
| Readiness probe | `/readyz` | Checks the database — answers 503 with `"status":"down"` when DB is down, 200 when it recovers |
| OTel instrumentation | auto-instrumented | Traces and metrics sent to the LGTM stack |

## Architecture

![Architecture](architecture.svg)

## Run it

The example ships two implementations that serve the same API and share one `verify.sh`:
[`cpp/`](cpp/README.md) (C++23) and [`rust/`](rust/README.md) (Rust 1.101.0). Start either one:

```bash
cd cpp && docker compose up -d --build --wait    # C++
cd rust && docker compose up -d --build --wait   # Rust
```

Both use the same ports and container names, so run one at a time and stop it with
`docker compose down -v` before starting the other.

Wait for all services to report healthy:

```bash
docker compose ps
```

## Drive it

```bash
# Check liveness
curl -s localhost:8080/healthz | jq .

# Check readiness
curl -s localhost:8080/readyz | jq .

# Create an order
curl -s -X POST 'localhost:8080/orders?customer=alice&total=42.50' | jq .

# List orders
curl -s localhost:8080/orders | jq .

# Stop Postgres and watch readiness flip (liveness stays ok)
docker stop cndp-postgres
curl -s -w '%{http_code}\n' localhost:8080/readyz   # → 503, "status": "down"
curl -s localhost:8080/healthz | jq .  # → "status": "ok"

# Restart Postgres and watch readiness recover
docker start cndp-postgres
sleep 3
curl -s localhost:8080/readyz | jq .   # → "status": "ready"
```

## Verify

From the example root (not `cpp/` or `rust/`):

```bash
cd ..  # if you're in cpp/ or rust/
./verify.sh
```

## Observe

Open Grafana at http://localhost:3000 and explore:

- **Tempo** — traces for each HTTP request
- **Loki** — structured logs from the order-service
- **Prometheus** — HTTP request metrics (duration, count)

## Ports

| Service | Port |
|---------|------|
| order-service | 8080 |
| Grafana | 3000 |
| Postgres | 5432 |
| OTLP HTTP | 4318 |
