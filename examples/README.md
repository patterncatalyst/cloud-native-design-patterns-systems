# Runnable Examples

Each example demonstrates a cloud-native API design pattern from the tutorial
site. Every example ships with a `verify.sh` that asserts expected behavior
and an architecture diagram.

See [PREREQUISITES.md](PREREQUISITES.md) for setup instructions.

## Examples

| # | Pattern | Implementation | Infra | Complexity |
|---|---------|----------------|-------|------------|
| 01 | [Cloud-Native Principles](01-cloud-native-principles/) | C++, Rust | Postgres, LGTM | Simple |
| 02 | [Communications](02-communications/) | C++, Rust | Postgres, Kafka, LGTM | Medium |
| 03 | [Composition](03-composition/) | C++ | Postgres, LGTM | Medium |
| 04 | [Data](04-data/) | C++, Rust | Postgres, LGTM | Simple |
| 05 | [Event-Driven Architecture](05-event-driven/) | C++, Rust | Postgres, Kafka, LGTM | Medium |
| 06 | [Stream Processing](06-stream-processing/) | C++ | Postgres, Kafka, LGTM | Medium |
| 09 | [API Registry](09-api-registry/) | Config only | Apicurio, LGTM | Simple |
| 11 | [Observability](11-observability/) | C++ | Postgres, Kafka, LGTM | Complex |
| 12 | [Security](12-security/) | C++ | LGTM | Simple |
| 16 | [WebSockets](16-websockets/) | C++ | Redis, LGTM | Medium |
| 17 | [Saga State & Compensation](17-sagas/) | C++ | Postgres, LGTM | Medium |
| 18 | [Errors & Problem Details](18-errors/) | C++ | LGTM | Simple |
| 19 | [DDD & Hexagonal Architecture](19-ddd-hexagonal/) | C++ | Postgres | Simple |
| 21 | [Graceful Shutdown](21-graceful-shutdown/) | C++ | Postgres, LGTM | Simple |
| 22 | [L7 Routing](22-l7-routing/) | C++ | Kafka, Envoy, LGTM | Complex |
| 24 | [Monolith to Microservices](24-monolith-to-microservices/) | C++ | Kafka, Redis, LGTM | Complex |
| 25 | [Caching](25-caching/) | C++ | Postgres, Redis, LGTM | Medium |
| 26 | [Failure Modes](26-failure-modes/) | C++ | LGTM | Simple |
| 27 | [Feature Flags](27-feature-flags/) | C++ | flagd, LGTM | Simple |
| 28 | [Newman API Testing](28-newman/) | Postman collection | LGTM | Simple |

## Quick start

```bash
# Pick an example
cd 05-event-driven/cpp
docker compose up -d --build --wait

# Wait for healthy
docker compose ps

# Run the verification suite
cd ..
bash verify.sh

# Observe in Grafana
xdg-open http://localhost:3000

# Tear down
cd cpp && docker compose down -v
```

Examples 01 and 05 also ship a `rust/` implementation with the same API and the same
`verify.sh`. Use `cd 05-event-driven/rust` in place of `cd 05-event-driven/cpp`. The two
implementations share ports and container names, so run one at a time. Tear the Rust stack
down with `cd rust && docker compose down -v`.

## Shared infrastructure

The [`_infra/`](_infra/) directory contains composable infrastructure fragments:

| Fragment | Provides |
|----------|----------|
| `compose-lgtm.yaml` | Grafana, Loki, Tempo, Mimir (observability) |
| `compose-postgres.yaml` | PostgreSQL 18 |
| `compose-postgres-logical.yaml` | PostgreSQL with logical replication |
| `compose-kafka.yaml` | Kafka (KRaft mode, no ZooKeeper) |
| `compose-redis.yaml` | Redis 8 |
| `compose-debezium.yaml` | Debezium CDC connector |
| `compose-flagd.yaml` | flagd feature flag sidecar |

Each example's `cpp/compose.yaml` uses `include:` to pull in only the
infrastructure it needs. All containers use the `cndp-` prefix.

## Conventions

- **One API contract**: Each example exposes REST, gRPC or GraphQL endpoints on fixed ports,
  and its `verify.sh` asserts that contract.
- **Red Hat UBI base images**: Application containers build C++23 with `gcc-toolset-15` on
  `ubi10/ubi` and run on `ubi10/ubi-minimal`; infrastructure services use upstream images.
- **Per-example README**: Each `cpp/` directory has its own README with framework details,
  implementation notes, and local development instructions.
- **C++ stack**: C++23 (GCC 15, CMake 4.4.4, Conan 2.33.0; Drogon, grpc++, librdkafka, libpq,
  cppgraphqlgen, jwt-cpp, sml, sol2) sharing one `verify.sh` per example.
  C++ dependency pins live in each `conan.lock`; versions held below the newest upstream
  (protobuf 6.33.5 under grpc, abseil 20260107.1, taocpp-pegtl 3.2.8, lua 5.4.8, librdkafka 2.14.2 and
  opentelemetry-cpp 1.26.0 on ConanCenter) are listed in `_plans/modernization-plan.md` (S7).
- **Build files**: each service builds from a `Containerfile`; compose references it with `build.dockerfile: Containerfile`.
- **Host ports**: Prometheus-compatible metrics (Mimir) are on host port 19090, because
  Cockpit holds 9090 on Fedora and RHEL. All other ports are unchanged.
