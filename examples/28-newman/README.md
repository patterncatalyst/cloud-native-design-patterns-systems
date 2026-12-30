# Example 28 — API Testing with Newman

Demonstrates **Newman** (the Postman CLI runner) as an automated API test
gate: a Postman collection with assertions runs headlessly against the
C++ order-service (Drogon and libpq), producing human-readable CLI output and machine-readable
JUnit XML for CI.

## Prerequisites

- [Docker Engine](https://docs.docker.com/engine/install/) with the Compose plugin, on
  Fedora or RHEL (see [Prerequisites](../PREREQUISITES.md))
- [Newman](https://www.npmjs.com/package/newman): `npm install -g --prefix ~/.local newman@6.2.3 newman-reporter-htmlextra@1.23.1`
- `curl` and `jq` for driving the API
- ~1 GB free memory (Postgres + 1 app service); the first image build compiles the Conan
  dependencies and takes several minutes, later builds reuse the cache

See the [shared infrastructure README](../_infra/README.md) for ports,
credentials, and the container naming convention.

## What it shows

| Concept | Where | What |
|---------|-------|------|
| CRUD assertions | `orders.postman_collection.json` | Status codes, response shape, chained variables |
| Validation tests | Collection > Validation | 422 for bad input, 404 for missing |
| Flow chaining | Create → Get → Cancel → Verify | Variables chain requests into a full flow |
| CI reporter | `--reporters junit` | JUnit XML for CI pipeline integration |
| Black-box testing | Any backend | Same collection tests any implementation |

## Architecture

![Architecture](architecture.svg)

## Run it

```bash
# Start the service
cd cpp
docker compose up -d --build --wait

# Run the collection (from the example root)
cd ..
newman run collections/orders.postman_collection.json

# With JUnit XML for CI
newman run collections/orders.postman_collection.json \
  --reporters cli,junit \
  --reporter-junit-export newman.xml
```

## Verify

```bash
./verify.sh
```

Run it from the example root with the service from `cpp/` up. Tear down with
`docker compose -f cpp/compose.yaml down -v`.

## The service

`cpp/order-service` is a Drogon service on C++23 that keeps orders in PostgreSQL through libpq.
The collection exercises this contract:

| Request | Result |
|---------|--------|
| `POST /orders` with `sku` (non-empty string) and `quantity` (integer above 0) | `201` with `id`, `sku`, `quantity`, `status` |
| `POST /orders` with missing or invalid fields | `422` with `{"error": "validation_error", "details": ...}` |
| `GET /orders/{id}` | `200` with the order, `404` if absent, `422` if `id` is not an integer |
| `GET /orders` | `200` with an array of orders |
| `DELETE /orders/{id}` | `204` and the status becomes `cancelled`; `404` if absent or already cancelled |
| `GET /healthz` | `200` with `{"status": "ok"}` |

The image builds with Conan, CMake and GCC 15 on UBI 10 and runs on `ubi10/ubi-minimal` as UID 1001.

## Ports

| Service | Port |
|---------|------|
| order-service | 8080 |
| Postgres | 5432 |
