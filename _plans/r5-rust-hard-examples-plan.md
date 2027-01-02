# R5: Rust ports of examples 02, 03, 04 and 06

Status: IN PROGRESS (r5.2). Plan approved by the owner on 2027-01-02 with all
four recommendations: four code PRs plus a docs PR; no OpenTelemetry in these
four (match C++); one pin set across workspaces (bump 01 and 05 in r5.1); the
Rust copy of `inventory.proto` lives in `rust/proto/` with a `cmp` check.

CI cache budget (owner, 2027-01-02): accept the projected peak of about 5.9 GB
(10 GB soft cap, LRU eviction). Keep per-workspace `type=gha` `mode=max`,
scope `rust-<dir>`. Record `gh api .../actions/cache/usage` after each R5 main
run; if total passes 8 GB, switch the least-used Rust scopes to `mode=min` or
shorter retention and record it. Usage at plan time: 2.93 GB, 347 entries.

## Findings that correct `rust-plan.md` (R5 row reworded in r5.1)

1. 03 is one GraphQL gateway in front of order-api (REST, 8081) and inventory
   (gRPC). `Order.stock` resolves through a per-request DataLoader: one
   `GetStockBatch` call and the log line
   `DataLoader batched N skus in one gRPC call`, which verify.sh greps. No
   federation. Rust uses async-graphql's `dataloader` feature.
2. 04 has no CDC consumer. order-service writes `orders` and `outbox` in one
   transaction; Debezium (infra) routes outbox rows to `order.placed`. Rust is
   one axum + sqlx service with no Kafka client.
3. 06 keeps window state in memory. The stream-processor is Kafka only:
   `order.placed` to `stream-processor-by-merchant` (repartition) to
   `revenue.by-merchant`; admin-API topic creation; batch, flush, commitSync;
   state cleared on rebalance; money is 128-bit fixed point, HALF_UP.
4. None of the C++ services in 02, 03, 04 or 06 link OpenTelemetry. The Rust
   ports use `tracing` + `tracing-subscriber` (fmt, `EnvFilter`) only.

## verify.sh contract

| Ex | N | C++ services to Rust binaries | Fixed names the Rust compose keeps |
|---|---|---|---|
| 02 | 10 | order-service (8080: REST, GraphQL, gRPC client, Kafka producer, Postgres); inventory-service (50051, `INITIAL_STOCK=100`) | `cndp-order-service`, `cndp-inventory`; service name `inventory` (DNS `inventory:50051`); `cndp-kafka`, `cndp-postgres` |
| 03 | 8 | gateway (8080); order-api (8081, host-published); inventory-service (50051, stock widget-a 42, widget-b 17, gadget-x 100, gadget-y 0) | `cndp-gateway` (logs grepped), `cndp-order-api`, `cndp-inventory` |
| 04 | 8 | order-service (8080: `POST /orders`, `GET /orders`, `GET /outbox`) | `cndp-order-service`, `cndp-kafka`, `cndp-kafka-connect` (8083, `_infra/compose-debezium.yaml`), `compose-postgres-logical.yaml` |
| 06 | 11 | order-service (8080); stream-processor (`WINDOW_SECONDS=10`, `restart: on-failure`) | `cndp-order-service`, `cndp-stream-processor` (paused/unpaused by verify); group `stream-processor`; the three topics |

06 counts 9 calls plus 2 inline PASS increments. Do not count with
`grep -c '^check'`.

## Approach

One virtual Cargo workspace per example under `examples/NN/rust/`, on the
01/05 template: resolver 3, edition 2024, `[workspace.lints]` (`unsafe_code`
forbid, clippy `all` warn, `unwrap_used`/`expect_used` deny), release profile
`lto="thin"`, `strip=true`; committed `Cargo.lock`; `rust-toolchain.toml`
1.101.0; `clippy.toml` allowing unwrap/expect in tests; `.dockerignore`;
`Containerfile` (`deps` stage with placeholder sources, `builder` `FROM deps`
with `--offline`, one runtime stage per binary named after the binary,
ubi-minimal 10.3, uid 1001 gid 0); `compose.yaml` (project `cndp-NN-rust`,
same ports, container names, healthchecks and env names as `cpp/compose.yaml`;
URL form of `PG_CONNINFO`, since sqlx does not parse the keyword form);
`README.md` with "Differences from the C++ implementation".

### Codegen (02, 03)

`protoc-bin-vendored` 3.3.0 plus `tonic-prost-build` 0.14.11, no cargo-chef.
The proto crate's `build.rs`:

```rust
let mut cfg = prost_build::Config::new();
cfg.protoc_executable(protoc_bin_vendored::protoc_bin_path()?);
tonic_prost_build::configure()
    .compile_with_config(cfg, &["../proto/inventory.proto"], &["../proto"])?;
```

No `std::env::set_var("PROTOC")` (unsafe in edition 2024; `unsafe_code` is
forbidden). `build.rs` returns `Result<(), Box<dyn Error>>`. In `deps` the
proto crate gets a placeholder `build.rs` (`fn main() {}`) and empty
`src/lib.rs`, so build-dependencies compile into the layer and a `.proto` edit
does not invalidate it. Runtime deps: `tonic` (defaults, no TLS),
`tonic-prost`, `prost`. Build deps: `tonic-prost-build`, `prost-build` (only
for `Config`; drop if re-exported), `protoc-bin-vendored`. Rejected: apt
`protobuf-compiler` (old 3.21, second install on the runner), buf (network
plugins), protox (reimplementation), committed generated code (drift), the
`grpc` crate 0.9.0 (preview; hold).

Proto location: `rust/proto/inventory.proto`, byte-identical to
`cpp/proto/inventory.proto`, enforced by `cmp`.

### Per example

- **02**: members `inventory-proto` (lib), `inventory-service`, `order-service`.
  inventory: tonic server on 0.0.0.0:50051, `serve_with_shutdown`, stock in a
  `std::sync::Mutex<HashMap>` never held across await. order-service: `POST
  /orders` 400 on bad JSON (`Result<Json<_>, JsonRejection>`), 422 for empty sku
  or quantity <= 0 with the C++ message; tonic client `connect_lazy` with 2 s
  timeout, RPC error gives status `rejected`; insert then fire-and-forget
  publish (`FutureProducer`, `acks=all`, idempotence; delivery failures logged
  from a spawned task; flush in `spawn_blocking` on shutdown); 201 with `{id,
  sku, quantity, status}`. `GET /orders?limit&after`: limit outside 1..=100
  becomes 50, keyset pagination, `next_cursor` only on a full page.
  `/graphql` via async-graphql-axum: `orders(limit: Int = 10)`,
  `order(id: String!)`; GraphQL DTO separate from the row. apt `cmake g++ make`.
- **03**: members `inventory-proto`, `inventory-service`, `order-api`,
  `gateway`. order-api: bare array on `GET /orders`, bound limit, 404 on
  unknown id. gateway: async-graphql with `dataloader`, tonic client, reqwest
  0.13.6 (`default-features=false`, `json`); `Order` `SimpleObject` +
  `#[graphql(complex)]`, `stock: Option<i32>` via request-scoped
  `DataLoader<StockLoader>`; one `GetStockBatch` per request with the log
  line; failed lookup gives null. No worker pool, so the C++ 503 "gateway busy"
  path goes away (README says so). No apt packages.
- **04**: one member `order-service`. sqlx `runtime-tokio, postgres, derive,
  json`. `POST` in `pool.begin()`: insert `orders`, insert `outbox` with
  `sqlx::types::Json`, commit; missing field gives 400
  `{"error":"missing sku or quantity"}`. GETs select `created_at::text`. No apt.
- **06**: members `order-service`, `stream-processor`. order-service awaits
  delivery before 201, else 503 `{"error":"event not published"}`; `total` as
  f64 into NUMERIC, read back `::float8`. stream-processor:
  `#[tokio::main(flavor = "current_thread")]` for admin topic prep (30 retries,
  3 partitions) and signals into `Arc<AtomicBool>`; the loop in `processor.rs`
  runs in `spawn_blocking` with `BaseConsumer` (<= 500 records or 1 s per
  batch) and `BaseProducer` with a delivery-counting context; after each batch
  `flush(30s)`, exit non-zero without commit on failure, else
  `commit_consumer_state(CommitMode::Sync)`; a `ConsumerContext` rebalance flag
  clears window state. `aggregation.rs` ports `aggregation.hpp`: `i128` with
  checked ops and the same 10^37 limits; serde_json `RawValue` keeps raw number
  text; revenue always two decimals. All `aggregation_test.cpp` cases ported.
  apt `cmake g++ make`.

### Tests

Router tests with `tower::ServiceExt::oneshot` and a `connect_lazy` pool;
tonic impls called directly; GraphQL SDL parity test against
`cpp/.../schema.graphql`; 03 DataLoader tests (one batch for N orders, no call
without `stock`, null on failure); 06 aggregation port plus commit-path
Outcome. verify.sh is the integration test; no Testcontainers.

Rejected overall: federation in 03, CDC consumer in 04, Postgres window state
in 06, tonic-health/tonic-reflection (nothing probes them), tokio
`StreamConsumer` with Sync commit in 06, OTel in these four.

## Sub-iterations

| Sub | Scope | Status |
|---|---|---|
| r5.1 | 04; shared prep: reword the `rust-plan.md` R5 row, the `examples.yml` Cargo budget comment, thiserror 2.0.31 + anyhow 1.0.106 in 01 and 05 (re-verify 13/13 and 10/10) | done (PR #12, `8b05ccd`, tag r5.1) |
| r5.2 | 02 (tonic, codegen, async-graphql) | built and verified locally (10/10), PR pending |
| r5.3 | 03 (DataLoader, reqwest) | todo |
| r5.4 | 06 (decimal and window port) | todo |
| r5.5 | docs: results, CLAUDE.md, `rust-plan.md` R5 done, cache usage, measured comment numbers | todo |

Each code sub-iteration runs lgtm-relay (Sonnet executes, Opus validates),
owner picks the review, then PR, CI, squash-merge, tag.

### Step template (per sub-iteration)

| id | Step | Files | Host-serial |
|---|---|---|---|
| S0 | Branch `release/r05.x`, plan status | this file | no |
| S1 | Re-survey pins (crates.io `max_stable_version`), settle "to verify" items | pin table | no |
| A1 | Workspace code and tests | `examples/NN/rust/**` (02/03 also `proto/`, `inventory-proto/`) | no |
| A2 | Containerfile and compose; `docker compose up -d --build --wait`, `../verify.sh`, `down -v` | `Containerfile`, `compose.yaml` | yes (ports 8080/8081/8083/50051, `cndp-*` names) |
| A3 | Idiom gate | fixes only | no |
| C1 | Selector tests (`rust` set, `rust_targets`, `.proto` under `rust/` selects the workspace) | `scripts/test_ci_changed_projects.py` | no |
| D1 | READMEs | `examples/NN/rust/README.md`, `examples/NN/README.md` "Run it", `examples/README.md` Implementation column | no |
| D2 | House docs | `CLAUDE.md` (pins, `--all` count, layout comment), `_plans/verification-log.md` | no |
| VAL | Opus validation | fixes only | yes (verify re-run) |
| PR | Review, push, PR, CI, merge, tag `r5.x` | | no |
| M | After main run: cache usage + `gh cache list --key index-rust-`; 8 GB guard | this file | no |

Commits: `feat(r5.x): Rust workspace for example NN`, `ci(r5.x): ...`,
`docs(r5.x): ...`.

## Acceptance criteria (per sub-iteration)

1. verify.sh: `Results: 10 passed, 0 failed` (02), 8 (03), 8 (04), 11 (06;
   three back-to-back runs).
2. Cargo gates: `cargo fmt --all --check`, `cargo clippy --locked --workspace
   --all-targets -- -D warnings`, `cargo test --locked --workspace`. Minimum
   tests: 02 >= 8, 03 >= 10 (4 DataLoader), 04 >= 5, 06 >= all
   `aggregation_test.cpp` cases + 4.
3. Idiom gate: lgtm-idiomatic-review `scan.sh examples/NN/rust --tier ban
   --fail` exits 0; watch hits listed in the PR body with reasons (expected:
   `#[tonic::async_trait]` in 02/03; no `CommitMode::Sync` hit in 06).
4. Lock hygiene: no prerelease versions; no `ring`, `aws-lc-rs`,
   `aws-lc-sys`, `openssl-sys`, `native-tls`, `rustls` in `Cargo.lock`; direct
   deps resolve to manifest versions; no `query!` macros.
5. Pin sync: 1.101.0 in `rust-toolchain.toml`, Containerfile, `RUST_VERSION`;
   `--locked` on every cargo call; one version per crate across all
   `examples/*/rust/Cargo.toml`.
6. Images: digest-pinned builder; `uid=1001 gid=0(root)`; max `GLIBC_` <=
   2.39; NEEDED only libc, libm, libgcc_s, ld-linux; `deps` CACHED after a
   one-line `.rs` edit and (02/03) a `.proto` edit; no `panicked` in stop logs.
7. 02/03: `cmp cpp/proto/inventory.proto rust/proto/inventory.proto`; SDL
   parity test passes.
8. Selector: `python3 -I scripts/test_ci_changed_projects.py` OK; `--all`
   gives `rust` 3, 4, 5, 6 after r5.1 to r5.4; `cpp: 32` unchanged.
9. C++ untouched: `git diff --stat main -- 'examples/*/cpp' examples/*/verify.sh
   examples/*/db _docs _parts _example_pages _includes lgtm-presentation` empty.
10. Site: `validate_site.py` 0 errors and `--self-test` OK; voice scan 0
    ban-tier, no em dashes; `deck_text.py --check` OK; host-ids clean; no plan
    codes in reader-facing files.
11. CI: `site`, `content-ok`, `examples-ok` green, both Rust legs for the new
    workspace pass; after merge `warm-cargo` succeeds.
12. Cache guard recorded after each main run.

## Crate pins (crates.io, 2027-01-02)

| crate | version | used in | notes |
|---|---|---|---|
| tokio | 1.55.1 | all | |
| axum | 0.8.9 | all | |
| tower / tower-http | 0.5.3 / 0.7.1 | all | |
| http-body-util | 0.1.5 | tests | |
| serde / serde_json | 1.0.230 / 1.0.158 | all | 06 adds `raw_value` |
| thiserror | 2.0.31 | all | bump 01/05 from 2.0.30 in r5.1; crates.io shows 2.0.32 on 2027-01-02, left at 2.0.31 (patch drift, bump in every workspace together later) |
| anyhow | 1.0.106 | all | bump 01/05 from 1.0.105 in r5.1 |
| tracing / tracing-subscriber | 0.1.45 / 0.3.24 | all | no OTel in R5 workspaces |
| sqlx | 0.9.1 | all | no TLS, no macros; `json` in 04 |
| uuid | 1.30.1 | 02, 04, 06 | |
| rdkafka | 0.40.0 | 02, 06 | `cmake-build`, `libz-static` |
| tonic / tonic-prost | 0.14.11 | 02, 03 | no TLS |
| prost | 0.14.6 | 02, 03 | |
| tonic-prost-build | 0.14.11 | 02, 03 (build) | |
| prost-build | 0.14.6 | none | dropped: `tonic-prost-build` re-exports `Config` (settled in r5.2 S1); the build script uses `tonic_prost_build::Config` |
| protoc-bin-vendored | 3.3.0 | 02, 03 (build) | bundles libprotoc 36.2 (r5.2 S1) |
| async-graphql / -axum | 7.2.1 | 02, 03 | `default-features=false` needs no feature for 02 (r5.2); `dataloader` in 03; Loader trait form to verify in r5.3 S1 |
| reqwest | 0.13.6 | 03 | no default features, `json`; HTTP/1 without defaults to verify in S1 |

Holds: `grpc` 0.9.0 (preview), protox, tonic-build as codegen entry point.
Also verify in S1: rdkafka 0.40 rebalance hooks and `AdminClient::create_topics`
options; tonic 0.14.11 server trait form.

## CI and cache

No structural `examples.yml` change: the rust matrix picks workspaces up by
`Cargo.lock`. `--all` goes from 2 to 6 Rust workspaces (12 jobs). Layer
estimates: 02 ~0.33 GB, 03 ~0.26 GB, 04 ~0.15 GB, 06 ~0.23 GB, about 1.0 GB
added; typical ~3.9 GB after R5, bound ~4.9 GB, accepted peak ~5.9 GB.

## Risks

1. clippy flags generated tonic/prost code: targeted `allow` with `reason`.
2. Placeholder `build.rs` does not build the build-deps in `deps`, or proto
   edits invalidate it: acceptance 6; fallback copy real `build.rs` into deps.
3. DataLoader splits the batch (verify only greps presence): unit test asserts
   one call; count the log line after one query.
4. async-graphql maintenance pace: S1 re-survey.
5. 06 timing (window wait, pause/unpause lag): three consecutive green runs.
6. 06 decimal port diverges: 1:1 port of the C++ tests, cross-check output.
7. Debezium Connect slow start in 04: re-run once before debugging Rust.
8. Shared host resources: serial host steps; never prune cache mounts by type.
9. Removed-stack or voice hits in new comments/READMEs: validate_site per step.
10. Cache grows beyond estimate: per-PR record, 8 GB guard.
11. `kill -0 1` healthcheck needs `/bin/sh`: present in ubi-minimal.
12. Pins drift during R5: S1 of each sub-iteration re-surveys.

## Results

### r5.2 S1 findings (example 02)

- `tonic-prost-build` 0.14.11 re-exports `prost_build::Config`: `prost-build` is not a direct dependency.
- `protoc-bin-vendored` 3.3.0 bundles libprotoc 36.2.
- The tonic 0.14.11 generated server trait is `#[async_trait]`: the impl needs `#[tonic::async_trait]` (the scan reports it as a watch hit, expected).
- `async-graphql` 7.2.1 with `default-features = false` needs no feature for 02 (no GraphiQL, no dynamic schema); `async-graphql-axum` exposes `rejection::GraphQLRejection`, which the handler takes to keep the C++ `missing query field` answer.
- The C++ producer sets no Kafka key; the Rust one sets none either.
- crates.io moved thiserror to 2.0.32 after the pin; every other pin is the current `max_stable_version`.

### r5.1 (example 04), merged 2027-01-02

- verify.sh 04 8/8 (four runs, one with fresh volumes); 01 13/13 and 05 10/10
  after the thiserror 2.0.31 / anyhow 1.0.106 bump (lock-only).
- Cargo gates pass, 10 unit tests; idiom scan 0 ban, 0 watch; image uid 1001
  gid 0, max GLIBC 2.34, `deps` cached after a source edit.
- Validation GO-WITH-NITS (Observe section, README claims, CLAUDE.md,
  `PG_POOL_SIZE` added); Single review APPROVE (ORDER BY on the timestamptz
  column, README pool wording, selector tests for 04).
- PR CI: Rust check legs 57 s to 1m29s, image legs 1m30s (04), 1m40s (01),
  2m57s (05). Main run 53260752296 green.
- Cache after the main run: 2.96 GB, 355 entries (guard 8 GB). Cargo entry
  23.9 MiB for three workspaces (the 20.9 MiB entry ages out).
