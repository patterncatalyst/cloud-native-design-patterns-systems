Status: APPROVED 2026-12-31 (owner: all defaults accepted). Step status: S0, S1, V1, A1, A2, B1, B2 done (01 rust 13/13, 05 rust 10/10; 05 count corrected from 11, verify.sh has 10 checks). all steps done; merged as PR #3 (tag r3.0); M2 to M4 recorded. Owner decision 2027-01-01: GO with changes (dependency layer and layer cache before the bulk port).

# R3 plan: Rust pilot for examples 01 and 05 (go/no-go gate)

This is a read-only plan. I edited no files.

**What I read:**
- `_plans/rust-plan.md`. The systems copy is newer than the original repo's copy; the only differences are status lines and the Example 16 prost row.
- `CLAUDE.md`, all four workflows, `scripts/ci_changed_projects.py` and its tests, `scripts/validate_site.py`, `scripts/removed-stack.json` and `scripts/verify-matrix.sh`.
- Every file under `examples/01-cloud-native-principles/` and `examples/05-event-driven/`.
- The GitHub Actions runs and cache list for the repo.

**Baseline today:**
- `validate_site: 38 files, 0 error(s)`.
- The selector tests pass (OK).
- `ci_changed_projects.py --all` selects `cpp 32, compose 20, scripts 27, k8s 1`.

**Findings that change the brief:**
1. **BuildKit `type=gha` caching is already in use.** The brief said it is not. `examples.yml` runs `cache-from: type=gha,scope=…` on every C++ build and `cache-to: type=gha,mode=min` on main, and the "CI cache budget" section of CLAUDE.md says so too. The plan still leaves it off for Rust, for different reasons (see Approach).
2. **Newer versions exist than the plan table.**
   - Rust stable is now **1.101.0** (2026-12-22). The table says 1.100.1, which is also what is installed locally.
   - ubi-minimal has a **10.3** line; the newest tag is `10.3-1797938795`. The C++ images use `10.2-1791444377`.
3. **Neither example's `verify.sh` picks a language.** Each one tests whatever is listening on `localhost:8080`, using the fixed container names `cndp-postgres` and `cndp-kafka`. Language selection is just which directory you run `docker compose` from (`cpp/` or `rust/`). So the Rust port needs `rust/compose.yaml` with the same ports, env var names and container names. The C++ and Rust stacks cannot run at the same time.
4. **One contract detail is easy to miss.** Example 01's final readiness check runs `tr -d ' \n'` and then matches `^{"status":"ready"…` or `…"status":"ready"}$`. The Rust `Readiness` struct must declare `status` **before** `checks`, because serde writes fields in declaration order.
5. **C++ baseline numbers, taken from the Actions runs:**
   - **Cold:** R0 main push, run 52783062308, no caches.
     - 01: 19m08s.
     - 05, three parallel jobs: order-service 22m01s, shipping 20m28s, notification 20m32s. That is about 22m wall clock and 63 runner-minutes.
   - **Warm:** R1b main push, run 53012367513, every layer a `type=gha` cache hit.
     - 01: 34s.
     - 05: 34s, 36s and 38s.
   - **Source-change builds:** no run has them yet for 01 or 05.
   - **Cache:** total usage is 1.98 GB across 126 entries. Conan entries run 14 to 126 MB.
   - **Images:** the 01 and 05 C++ images are not built locally. Other C++ images here are 134 to 167 MB; 28's order-service, which shares 01's lock, is 142 MB.

---

## Approach

**Layout.** Each example gets one virtual Cargo workspace under `examples/NN-<slug>/rust/`:
- `Cargo.toml` with `[workspace] members`, `[workspace.dependencies]`, `[workspace.lints]` (`unsafe_code = "forbid"`) and `[profile.release] lto = "thin", strip = true`.
- A committed `Cargo.lock`.
- `rust-toolchain.toml` with `channel = "1.101.0"`, profile minimal and components clippy and rustfmt.
- `.dockerignore` excluding `target/`.
- One `Containerfile`, and one `compose.yaml`.

01 has a single member, `order-service`. 05 has `order-service`, `shipping-consumer`, `notification-consumer` and a library crate `events`. The library holds the `OrderPlaced` type, the telemetry setup, the Kafka header injector and extractor, and the generic consumer loop; the C++ code instead copies `telemetry.hpp` three times. The two consumer binaries stay thin: each sets its group id, service name and INSERT statement.

**Pinning: committed `Cargo.lock` plus `--locked` everywhere.** Manifests state full three-part versions (`tokio = "1.55.1"`), with no `=`. Reasons:
- The lock pins the whole dependency tree exactly, including transitive crates; `=` only reaches direct dependencies.
- `=` pins cause resolution conflicts during upgrades and add no guarantee on top of the lock.
- Committing the lock is the Cargo guidance for binaries, and it matches the C++ `conanfile` + `conan.lock` pair.

Three checks keep this honest:
- `--locked` appears in the Containerfile and in every CI cargo command.
- A lock grep rejects prerelease versions.
- An acceptance check confirms each direct dependency resolves to the exact version its manifest states.

**Builder and runtime images.**
- Builder: `docker.io/library/rust:1.101.0-slim-bookworm@sha256:caa025454039d15b7ee1b7b546feda744fd691614fb9a9299c92b33459e0d7de`, plus `apt-get install --no-install-recommends cmake g++ make` for the `cmake-build` of librdkafka.
  - Bookworm's glibc (2.36) is older than UBI 10's (2.39), so the binaries run on ubi-minimal.
- Runtime: `registry.access.redhat.com/ubi10/ubi-minimal:10.3-1797938795`, UID 1001 / group 0, `--chown=1001:0 --chmod=g=u`, the same as C++.
  - The newest tag follows the dependency policy. Image sizes are compared as "app bytes" (image minus its base) as well as totals, so the 10.2 vs 10.3 base does not skew the result.
  - Moving C++ to 10.3 is a separate refresh: it would mean 32 cold C++ rebuilds and churn the Conan cache.
- Build cache: the builder `RUN` uses cache mounts `id=cndp-cargo-registry,target=/usr/local/cargo/registry` and `id=cndp-rust-NN-target,target=/src/target`, both `sharing=locked`. It runs `cargo build --release --locked --workspace` and copies the binaries to `/out`.
- One runtime stage per binary, named after the service (`AS order-service`), each with `ENTRYPOINT`. Compose chooses the stage with `build.target`.
- `rust-toolchain.toml` is **not** copied into the image. If it were, rustup inside the image could try to download the clippy and rustfmt components.

**Crate features.** The `[workspace.dependencies]` entries, with `default-features = false` where shown:
- `sqlx` with features `runtime-tokio`, `postgres`, `derive`. No `macros` feature, so `query!` cannot compile, and no TLS: compose talks plaintext, and this avoids building ring or aws-lc.
- `rdkafka` with features `tokio`, `cmake-build`, `libz-static`, so zlib is linked statically.
- `opentelemetry-otlp` with features `trace`, `http-proto`, `reqwest-blocking-client`. The blocking client is the one the SDK's thread-based batch processor expects.
- `tokio` with `rt-multi-thread`, `macros`, `signal`, `net`.

**Code idioms to hold executors to:**
- `thiserror` for the `AppError` → `IntoResponse` mapping; `anyhow` only in `main`.
- `tracing` with the fmt layer, `EnvFilter` and `tracing-opentelemetry`.
- A tower-http `TraceLayer` whose `make_span_with` pulls the incoming `traceparent` out with the W3C propagator (`opentelemetry-http::HeaderExtractor`).
- Log lines carry `trace_id`, as the C++ services do.
- Database rows (`FromRow`) are kept separate from the `Serialize` response DTOs (house rule: responses are DTOs, never entities).
- Graceful shutdown with `axum::serve(...).with_graceful_shutdown(...)` on SIGTERM and ctrl-c. The OTel provider is shut down inside `spawn_blocking`.

**Behaviour, per example:**
- **01**
  - Pool: `PgPoolOptions::new().max_connections(PG_POOL_SIZE).acquire_timeout(2s).connect(..)`.
  - `/readyz`: `tokio::time::timeout(2s, query("SELECT 1"))`, giving 200 `{"status":"ready","checks":{"database":"ok"}}` or 503 `{"status":"down","checks":{"database":"unreachable"}}`.
  - Reads use `total::float8`, so `total` comes back as a JSON number.
  - `POST /orders?customer=&total=` returns 201; a missing or bad parameter returns 400.
- **05 order-service**
  - JSON body. A `JsonRejection` becomes 400 `{"error":"sku and quantity required"}`.
  - Inserts the order, then sends on a `FutureProducer` (`acks=all`, `client.id=order-service`, `traceparent` header, 5 s timeout) to `order.placed`. Payload: `{"id","sku","quantity","status"}`.
  - A failed send returns 503 `{"error":"event not published"}`.
  - This awaits delivery, where the C++ service only waits for the message to be queued: the same on success, stricter on failure. The README says so.
- **05 consumers**
  - A `StreamConsumer` with `group.id` shipping-group or notification-group, `auto.offset.reset=earliest`, `enable.auto.commit=false`.
  - `Outcome::{Done, Skip, Retry}` as in C++. Bad JSON or a missing id is skipped and committed; a database error is retried every 1 s. The `INSERT … ON CONFLICT (order_id) DO NOTHING` is idempotent.
  - `commit_message(.., CommitMode::Sync)` only after the row is written. On shutdown during a retry, the offset is left uncommitted.

**Tests.**
- `cargo test` unit tests run in R3:
  - Router tests with `tower::ServiceExt::oneshot`. A `connect_lazy` pool pointed at an unreachable host lets the 503 readiness path be tested without a database.
  - DTO and event serde round trips, the 400 paths, the `traceparent` inject/extract round trip, and the consumer's outcome classification.
- **Testcontainers waits until R5 or R6.** `verify.sh` against the real compose stack is already the integration test. Starting Kafka and Postgres inside a CI job would add about a minute and distort the timing the gate decides on. R4 (the Rust idiom rules) is the place to decide its shape.

**CI design.**
- `ci_changed_projects.py` gets a `rust` kind; its marker is a directory containing `Cargo.lock`, which only a workspace root has. `LANG_DIRS["rust"]`, plus a `rust-targets <dir>` subcommand that lists the Containerfile's `FROM … AS <name>` stages, excluding `builder`.
- `examples.yml` gets a `rust` job, one per changed workspace. It runs on the runner:
  - `rustup toolchain install $RUST_VERSION --profile minimal -c clippy,rustfmt`.
  - A version-sync assertion across the workflow env, `rust-toolchain.toml` and the Containerfile tag.
  - Restore the registry cache.
  - `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo test --locked --workspace`.
  - A `query!` guard grep.
  - Then `docker build --target <t>` for each stage with the default docker driver, so the builder stage compiles once per job.
  - Image and binary sizes go to `$GITHUB_STEP_SUMMARY`.
  - Env: `CARGO_INCREMENTAL=0`.
- A `warm-cargo` job runs on main pushes only:
  - Uses `actions/cache@v6.1.0` with key `${{ runner.os }}-cargo-registry-${{ hashFiles('examples/*/rust/Cargo.lock') }}` and the same prefix as restore-keys.
  - Runs `cargo fetch --locked --target x86_64-unknown-linux-gnu` for every workspace.
  - Caches the paths `~/.cargo/registry/index`, `~/.cargo/registry/cache` and `~/.cargo/git/db`, not the extracted `registry/src` or git checkouts, which are rebuilt from those.
  - Rust jobs only restore it (`actions/cache/restore`); nothing caches `target/`.
- `examples-ok` needs `[changes, cpp, rust, warm-cargo, compose, scripts, k8s]`. `warm-cargo` is skipped on pull requests, and skipped counts as OK.
- **No `type=gha` for Rust, for two reasons:**
  - A Rust job only runs when its workspace changed, so a layer hit would be rare.
  - `mode=min` cannot export the builder stage anyway.
  - That keeps the Rust share of the 10 GB budget to one registry entry, at most two during a lock change.

**Rejected alternatives:**
- **musl static build:** rejected. It needs an Alpine or cross toolchain and musl-tools for the rdkafka cmake build, musl's allocator is slow under tokio, and glibc on bookworm already runs on UBI 10.
- **`rust:1.101.0` / `-trixie` builder:** rejected. Trixie's glibc 2.41 is newer than UBI 10's 2.39, so the binaries would fail to start with a `GLIBC_2.40 not found` error.
- **UBI 10 + sha256-verified `rustup-init` builder:** kept as the fallback, not the default. The glibc matches exactly, but every cold build downloads about 150 MB of toolchain, and it departs from the "official image pinned by digest" rule.
- **`=x.y.z` pins:** rejected, see Pinning.
- **actix-web:** rejected. axum is the plan's pick: a tokio project with the tower middleware that R6 needs for example 26.
- **tokio-postgres + deadpool:** rejected. sqlx is more widely used, has a built-in pool, and its runtime query API needs no offline metadata.
- **rskafka:** rejected. It is not librdkafka, and the C++ code is.
- **clippy and test inside the Containerfile:** rejected. It would add a third compile inside the image and makes reader builds slower. The C++ precedent (ctest in the builder) is dropped on purpose and documented in the README.
- **Injecting the registry into BuildKit with buildkit-cache-dance:** rejected for the pilot. It saves only crate downloads (about 10 s) at the cost of the inject and extract steps. Instead the pilot records the in-image download time so it can be reconsidered.
- **Testcontainers in R3:** deferred, see Tests.

---

## Version survey (checked 2026-12-31)

Sources:
- Toolchain: `https://static.rust-lang.org/dist/channel-rust-stable.toml`
- Crates: `https://crates.io/api/v1/crates/<name>` (`max_stable_version`)
- Rust image: `https://hub.docker.com/v2/repositories/library/rust/tags?name=1.101`
- UBI: `https://registry.access.redhat.com/v2/ubi10/ubi-minimal/tags/list`

| Crate / tool | Plan table | Latest stable now | Drift |
|---|---|---|---|
| rustc / cargo | 1.100.1 | **1.101.0** (2026-12-22) | **yes** |
| rust builder image | rust:1.100.1 | `rust:1.101.0-slim-bookworm@sha256:caa02545…d7de` | **yes** |
| ubi10/ubi-minimal | 10.2-1791444377 (C++) | **10.3-1797938795** | **yes** |
| tokio | 1.55.1 | 1.55.1 | no |
| axum | 0.8.9 | 0.8.9 | no |
| tower / tower-http | 0.5.3 / 0.7.1 | 0.5.3 / 0.7.1 | no |
| serde | 1.0.230 | 1.0.230 | no |
| serde_json | 1.0.157 | **1.0.158** | **yes** |
| thiserror | 2.0.27 | **2.0.30** | **yes** |
| anyhow | 1.0.105 | 1.0.105 | no |
| tracing / tracing-subscriber | 0.1.45 / 0.3.24 | 0.1.45 / 0.3.24 | no |
| opentelemetry / _sdk / -otlp | 0.33.1 | 0.33.1 / 0.33.1 / 0.33.1 | no |
| tracing-opentelemetry | 0.34.0 | 0.34.0 (needs opentelemetry ^0.33) | no |
| opentelemetry-http (new in the pilot) | n/a | 0.33.1 | added |
| rdkafka | 0.40.0 | 0.40.0 | no |
| rdkafka-sys (transitive) | n/a | 4.11.1+2.16.0, bundles **librdkafka 2.16.0** | note: C++ is held at 2.14.2 by ConanCenter |
| sqlx | 0.9.1 | 0.9.1 | no |
| uuid | 1.30.0 | **1.30.1** | **yes** |
| reqwest (via otlp) | 0.13.6 | 0.13.6 | no |
| rustls | 0.23.49 | 0.23.49 | not used in the pilot |
| tokio-util | 0.7.20 | 0.7.20 | only if `CancellationToken` is used |
| testcontainers | 0.29.2 | 0.29.2 (+ testcontainers-modules 0.16.0) | deferred |

S1 re-runs this survey on the day of execution and records any further drift in `rust-plan.md`.

---

## Steps

"Parallel group" means steps in the same group touch different files and can run together. Docker-host steps (A2, B2, M1) need the machine to themselves: fixed ports, fixed container names, and clean timings.

| id | Title | Files touched | Depends on | Group | Acceptance |
|---|---|---|---|---|---|
| **S0** | Branch, leak gate, plan file | `_plans/r3-rust-pilot-plan.md` (new), `_plans/rust-plan.md` (R3 row status) | none | G0 | Branch `release/r03` from main; `grep -q "lgtm leak gate" .git/hooks/pre-push`; `host_ids.py check --repo .` clean; commit `docs(r3.0): Rust pilot plan` |
| **S1** | Re-survey and lock the pins | `_plans/rust-plan.md` (table versions, "checked" date, builder decision, drift notes) | S0 | G0 | Every crate, tool and image in the survey re-queried; table matches; rust and UBI tags with digests recorded |
| **A1** | Example 01 workspace | `examples/01-cloud-native-principles/rust/{Cargo.toml,Cargo.lock,rust-toolchain.toml,.dockerignore}`, `rust/order-service/{Cargo.toml,src/main.rs,src/config.rs,src/routes.rs,src/error.rs,src/telemetry.rs}` | S1 | G1 | In `rust/`: `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings` and `cargo test --locked --workspace` pass, with at least 5 tests (root, healthz, readyz 503 on a lazy pool, readiness field order, 400 on a missing parameter); no `query!`; no TLS crates in the lock |
| **B1** | Example 05 workspace | `examples/05-event-driven/rust/{Cargo.toml,Cargo.lock,rust-toolchain.toml,.dockerignore}`, `rust/events/src/{lib.rs,telemetry.rs,consumer.rs}`, `rust/order-service/src/*`, `rust/shipping-consumer/src/main.rs`, `rust/notification-consumer/src/main.rs` | S1 | G1 | The same three cargo gates; tests cover `OrderPlaced` serde, the 400 path, the traceparent round trip and the Outcome classification |
| **V1** | Validator and matrix know about Rust | `scripts/validate_site.py` (add `"examples/**/rust/**/*.rs"` to `REMOVED_GLOBS`, `".rs"` to the container-engine scan suffixes), `scripts/verify-matrix.sh` (`LANGS=(cpp rust)`) | S0 | G1 | `python3 scripts/validate_site.py --self-test` OK; after A1 and B1, `validate_site.py` reports 0 errors; `verify-matrix.sh rust` lists 2 targets |
| **A2** | Example 01 image and compose | `examples/01-…/rust/{Containerfile,compose.yaml}` (project `cndp-01-rust`, `container_name: cndp-order-service`, same env names, port and healthcheck, `build.target: order-service`) | A1 | G2 (host, serial) | `cd rust && docker compose up -d --build --wait`; `cd .. && ./verify.sh` gives **13 passed, 0 failed**; glibc check (Acceptance 8); a Tempo trace exists for `order-service`; `docker compose down -v` |
| **B2** | Example 05 image and compose | `examples/05-event-driven/rust/{Containerfile,compose.yaml}` (project `cndp-05-rust`, container names `cndp-order-service`, `cndp-shipping`, `cndp-notification`) | B1, A2 (host) | G2 (host, serial) | `./verify.sh` gives **10 passed, 0 failed**; Tempo has traces for order-service and shipping-consumer; `docker compose stop` logs contain no `panicked`; down -v |
| **C1** | Rust kind in the CI selector | `scripts/ci_changed_projects.py` (MARKERS, LANG_DIRS, docstring, `rust-targets` subcommand), `scripts/test_ci_changed_projects.py` | A2, B2 (Containerfiles exist) | G3 | New tests pass (`python -I scripts/test_ci_changed_projects.py`): (a) a member `src/main.rs` change selects `examples/05-event-driven/rust` and nothing in cpp; (b) a `rust/Cargo.lock` change selects the workspace; (c) `rust/Containerfile` and `rust-toolchain.toml` select the workspace; (d) a cpp source change selects no rust; (e) `select_everything()["rust"]` == the two workspaces; (f) `rust-targets examples/05-event-driven/rust` == `order-service, shipping-consumer, notification-consumer`; (g) `rust/README.md` selects nothing. `--all` gives `rust: 2, compose: 22` |
| **D1** | Reader-facing READMEs | `examples/01-…/rust/README.md`, `examples/05-…/rust/README.md` (stack with versions, design notes, contributor cargo commands, awaited-delivery note, tests-on-runner note); the "Run it" sections of `examples/01-…/README.md` and `examples/05-…/README.md`; `examples/README.md` (Implementation column "C++, Rust" for 01 and 05; quick-start note) | A2, B2 | G3 | `scripts/voice-scan.sh` 0 ban-tier hits; watch-tier hits reviewed; `validate_site.py` 0 errors (fences only `bash`/`toml`/`rust`); no plan codes (`grep -nE '\bR[0-9]+\b' <files>` empty); no `_docs`/`_example_pages` changes. Optional: fix the stale `DATABASE_URL`/`KAFKA_BOOTSTRAP` row in the 01 README (the code reads `PG_CONNINFO`) |
| **C2** | Rust and warm-cargo CI jobs | `.github/workflows/examples.yml` (`changes` outputs `rust`; `rust` job; `warm-cargo` job; `examples-ok` needs; budget comment with Cargo arithmetic) | C1 | G4 | `actionlint` clean if available, or a YAML parse; `examples-ok` still `if: always()`; `warm-cargo` has `if: github.event_name == 'push' && github.ref == 'refs/heads/main'`; Rust jobs use `actions/cache/restore` only; the `RUST_VERSION` env matches the other two places |
| **M1** | Local measurements, C++ vs Rust | `_plans/r3-rust-pilot-results.md` (new) | A2, B2 | G5 (host, exclusive) | Every local row of the gate table filled in, following the method in the template; the CPU described by class only; `host_ids.py check` clean |
| **D2** | House docs | `CLAUDE.md` (Rust pins block replaces "Do not add Rust pins here until R3 settles them"; example layout; CI table `examples-ok` needs `cpp, rust, warm-cargo, …`; cache-budget paragraph with the Cargo key; `--all` count; Current focus row), `_plans/verification-log.md` (01/rust 13/13, 05/rust 10/10 with dates) | C2, M1 | G6 | validate, voice and host-ids clean; CLAUDE.md pins match the Cargo.toml files |
| **VAL** | Opus validation | fixes only | all | G7 | lgtm-idiomatic-review on `rust/**` (clippy plus checklist: no `unwrap` in handlers, DTO/entity split, `--locked`, errors via thiserror, no blocking calls on async threads apart from the noted Sync commit); lgtm-professional-voice on the READMEs; full acceptance list re-run |
| **PR** | Review, push, PR, cold CI | none | VAL | G8 | The review the owner chooses; push; PR; `site`, `content-ok` and `examples-ok` green; **M2** (cold CI numbers from this first run) recorded; squash-merge; tag `r3.0` |
| **M3/M4** | Warm CI numbers, then the results PR | `_plans/r3-rust-pilot-results.md`, `_plans/rust-plan.md` (R3 row: "measured, awaiting owner go/no-go") | PR merged | G9 | M3: after the main push finishes, `gh workflow run examples.yml --ref main` (selects everything). M4: draft PR `measure/r03-touch` that appends a comment line to `01/cpp/src/main.cpp`, `05/cpp/order-service/src/main.cpp` and both Rust `order-service/src/main.rs`; read its timings, close it unmerged (cache-cleanup removes its ref). Follow-up PR `docs(r3.1): Rust pilot measurements` |

Commits, conventional format:
- `docs(r3.0)` for S0, S1, D1, D2 and M1.
- `feat(r3.0): Rust workspace for example 01` (A1 and A2).
- `feat(r3.0): Rust workspace for example 05` (B1 and B2).
- `chore(r3.0)` for V1.
- `ci(r3.0)` for C1 and C2.

---

## Acceptance criteria for the whole iteration

1. `verify.sh` for the Rust stacks:
   - 01: `cd examples/01-cloud-native-principles/rust && docker compose up -d --build --wait && cd .. && ./verify.sh` prints `Results: 13 passed, 0 failed`.
   - 05: the same commands print `Results: 10 passed, 0 failed`.
   - Alternatively, `scripts/verify-matrix.sh rust` shows `PASS=2`.
2. **C++ unaffected:** `scripts/verify-matrix.sh 01-cloud-native-principles/cpp 05-event-driven/cpp` shows `PASS=2`.
3. **Cargo gates** pass in each `rust/` workspace: `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo test --locked --workspace`, each with 0 failures.
4. **Lock hygiene:**
   - `grep -nE 'version = "[0-9]+\.[0-9]+\.[0-9]+-(alpha|beta|rc|pre)' examples/*/rust/Cargo.lock` (anchored so `+wasi-snapshot-preview1` build metadata does not match) prints nothing.
   - `grep -cE '^name = "(ring|aws-lc-rs|aws-lc-sys|openssl-sys|native-tls)"' examples/*/rust/Cargo.lock` is 0.
   - `cargo metadata --locked --format-version 1 >/dev/null` succeeds.
   - Each direct dependency resolves to the exact version its manifest states, per `cargo tree --depth 1 --locked`.
5. **No compile-time query macros:** `grep -rnE 'query(_as|_scalar)?!' examples/*/rust --include=*.rs` prints nothing.
6. **Pin sync:** the Rust version (1.101.0) is identical in `examples.yml` `RUST_VERSION`, both `rust-toolchain.toml` files and both Containerfile tags, and every cargo call in the Containerfiles and CI has `--locked`.
7. **Image rules:**
   - The builder line carries a digest (`grep -c '@sha256:' rust/Containerfile` ≥ 1).
   - The runtime user is 1001/0: `docker run --rm --entrypoint id <img>` gives `uid=1001 gid=0(root)`.
   - No `:latest` anywhere.
8. **glibc:**
   - The highest `GLIBC_` symbol in the binary (`objdump -T /out/<bin> | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1`, run in the builder stage) is at most the runtime's glibc (`docker run --rm --entrypoint rpm <ubi-minimal:10.3-…> -q glibc`).
   - `readelf -d` NEEDED lists only libc, libm, libgcc_s and ld-linux.
9. **Telemetry:**
   - `curl -sf 'localhost:3200/api/search?tags=service.name%3Dorder-service&limit=5' | jq '.traces|length'` ≥ 1 for both examples.
   - The same query for `shipping-consumer` on 05 also returns ≥ 1.
10. **Selector:**
    - `python3 -I scripts/test_ci_changed_projects.py` OK, with the 7 new cases.
    - `scripts/ci_changed_projects.py --all` gives `rust: 2`, `compose: 22`, `cpp: 32`.
11. **Site:**
    - `python3 scripts/validate_site.py` gives `0 error(s)`.
    - `--self-test` OK.
    - `scripts/voice-scan.sh` gives 0 ban-tier hits.
    - `python3 scripts/deck_text.py --check` OK.
    - `git diff --stat main -- _docs _parts _example_pages _includes lgtm-presentation` is empty.
12. **Leak gate:** `~/.claude/skills/lgtm-host-scrub/scripts/host_ids.py check --repo .` is clean, and the pre-push hook is installed.
13. **CI:**
    - On the PR, `site`, `content-ok` and `examples-ok` are green.
    - `Rust — examples/01-…/rust` and `Rust — examples/05-…/rust` pass.
    - On main after the merge, `warm-cargo` succeeds and `gh cache list --key Linux-cargo-registry-` shows exactly one entry.
14. **Measurements:** `_plans/r3-rust-pilot-results.md` has every row of the gate table filled in, with the run IDs.

---

## Go/no-go measurement template (`_plans/r3-rust-pilot-results.md`)

First line of the file: the host described by class only, for example "8-core/16-thread laptop CPU, N GB RAM", plus `nproc` and the date. Runner: `ubuntu-latest` (4 vCPU).

| # | Metric | How it is captured | 01 C++ | 01 Rust | 05 C++ | 05 Rust | Suggested threshold (owner decides) |
|---|---|---|---|---|---|---|---|
| 1 | CI cold, per workspace (wall clock / runner-minutes) | C++: run 52783062308. Rust: PR run 1, before any `Linux-cargo-registry-` entry exists. Duration is `completedAt − startedAt` from `gh run view <id> --json jobs`; 05 C++ is 3 jobs (wall = max, runner-min = sum) | 19m08s | | 22m01s / 63m | | Rust ≤ C++, and ≤ 15 min |
| 2 | Cold step breakdown | `.jobs[].steps[]`: toolchain, restore, fmt, clippy, test, image build | n/a | | n/a | | image build ≤ 60% of the job |
| 3 | CI warm, nothing changed | M3 `workflow_dispatch` on main. C++ baseline is run 53012367513 (layer hit) | 34s | | 34–38s | | informational: Rust always compiles |
| 4 | CI warm, source changed (the realistic PR) | M4 draft PR timings | | | | | Rust ≤ 1.5× C++ |
| 5 | Local cold build | New builder: `docker buildx create --name cndp-r3 --driver docker-container`, then `time docker buildx build --builder cndp-r3 --target <t> -f <Containerfile> <ctx>` (05: all targets in sequence, summed). Remove the builder afterwards | | | | | informational |
| 6 | Local warm build, source changed | Append one comment line to the main source file (content change; `touch` does not invalidate BuildKit's COPY), rebuild on the same builder, then `git checkout` the file | | | | | Rust ≤ 2 min |
| 7 | Dependency cache size | Rust: `gh cache list --key Linux-cargo-registry- --json sizeInBytes` (one entry covers all workspaces). C++: the Conan entry for each lock, found from the `Cache restored from key:` line in `gh run view --job <id> --log` of run 53012367513 | | | | | Rust total ≤ 300 MB, projected for 18 workspaces |
| 8 | Image size (total / app bytes) | `docker image inspect -f '{{.Size}}' cndp-NN-<lang>-<svc>`. App bytes = total − base (`ubi-minimal:10.2-…` for C++, `10.3-…` for Rust). Compressed: `docker save <img> \| gzip -c \| wc -c` | | | | | Rust app bytes ≤ C++ app bytes × 1.2 |
| 9 | Binary size | `docker run --rm --entrypoint stat <img> -c %s /usr/local/bin/<bin>` | | | | | informational |
| 10 | Idle RSS after verify | `docker stats --no-stream --format '{{.Name}} {{.MemUsage}}'` | | | | | informational |
| 11 | Dependency count | Rust: `grep -c '^name = ' Cargo.lock`. C++: package count in `conan.lock` (`requires` + `build_requires`) | | | | | informational |
| 12 | Source lines | `wc -l` of `src/**` (Rust `.rs`; C++ `.cpp` and `.hpp`) | | | | | informational |
| 13 | verify.sh | `==> Results:` line | 13/13 | | 10/10 | | must equal C++ |
| 14 | Projected bulk-port cost | (row 1 Rust per workspace) × 18 workspaces as runner-minutes for an all-selected run; cache budget = C++ 2.0 GB + row 7 Rust | | | | | all-selected wall ≤ C++; budget ≤ 4 GB typical |
| 15 | Owner decision | GO / NO-GO / GO with changes (for example the UBI builder, or in-image registry injection) | | | | | |

---

## Risks

1. **Builder glibc newer than ubi-minimal's.** This happens if someone switches to `-trixie` or an unsuffixed tag, or if a future bookworm image drops out.
   - Detection: loud, not silent. The container exits with `GLIBC_2.xx not found` and `compose up --wait` fails. Acceptance 8 catches it before runtime.
   - Fallback: the UBI 10 + rustup builder.
2. **rdkafka `cmake-build` time.** librdkafka's C build runs twice per CI job: once on the runner (dev profile, shared by clippy and test) and once in the image (release).
   - Detection: the step breakdown (gate row 2).
   - If it dominates, two options: cache `target/` for the one rdkafka workspace only (budget cost has to be measured), or move the tests into the image build with `cargo test --release` so the release dependency build is shared.
   - Dynamic linking is not an option: bookworm's librdkafka is old and UBI does not ship it.
3. **sqlx without TLS.** A `PG_CONNINFO` with `sslmode=require` would fail at runtime with "built without TLS support".
   - Detection: this is documented in the README, and Acceptance 4 guards against a TLS backend being pulled in unnoticed.
   - Turning on `tls-rustls-aws-lc-rs` would also need clang and nasm in the builder. If TLS is ever needed, use `tls-rustls-ring`.
4. **OTel exporter.**
   - Traces can be silently dropped (a wrong endpoint, or `/v1/traces` not appended) while `verify.sh` still passes. The Tempo query (Acceptance 9) is the only thing that notices.
   - The `reqwest-blocking-client` can panic when dropped inside the tokio runtime at shutdown. Shutting down inside `spawn_blocking` avoids it, and a grep of the stop logs for `panicked` detects it.
5. **Consumer commit order.** `verify.sh` checks idempotency, not commit order, so committing before the insert would pass silently.
   - Detection: the Outcome unit test, the Opus idiom review, and an optional manual check: stop Postgres, POST an order, start Postgres, and confirm the row appears.
   - The `CommitMode::Sync` call briefly blocks a tokio worker. It is acceptable in the pilot and noted for the R4 idiom rules.
6. **Floating dependencies.** A missing `--locked`, or a prerelease arriving through a transitive dependency.
   - Detection: Acceptance 4 and 6. The CI step fails if the lock is out of date.
7. **Toolchain version drift** across the workflow env, `rust-toolchain.toml` and the Containerfile tag.
   - Detection: the CI assertion step. `rust-toolchain.toml` is kept out of the image so rustup cannot download anything during the build.
8. **Cache budget.** `cargo fetch` without `--target` pulls crates for every platform (windows-sys and so on), and `registry/src` doubles the size.
   - Both are excluded by design. Row 7 measures the result. A lock change briefly leaves two entries until the old one expires after 7 days.
9. **Image size.** OTel, rdkafka and tokio can make stripped binaries of 10 to 25 MB, and the 10.3 base differs from the C++ 10.2 base.
   - Detection: app bytes vs totals in row 8, and the CI job summary.
   - If the Rust image is larger than it should be, try `codegen-units = 1` or `opt-level = "s"`, measured.
10. **Site validators start scanning Rust.** Once `.rs` is in rule 10's scan set, a comment such as "Go to …" or any mention of the removed languages fails `content-ok`.
    - Detection: V1 plus a `validate_site.py` run in every step. Executors write comments in C++/Rust terms only.
11. **Shared host resources.** Port 8080, `cndp-postgres`, `cndp-kafka` and the network name `cndp` are fixed, so A2, B2 and M1 must run one at a time, and the C++ and Rust stacks can never be up together.
    - `verify-matrix.sh` already refuses to start if other containers are running. Timings taken while other builds run are invalid; M1 runs with the host to itself.
12. **k8s job assumption.** The k8s CI job insists that `examples/05-event-driven/k8s/overlays` contains only `cpp`. Adding a Rust overlay in R3 would fail it. Overlays wait for R8; nothing in R3 touches `k8s/`.
13. **Warm CI numbers only exist after the merge.** PR runs never write caches. The owner decides from the cold PR numbers plus the M3 and M4 post-merge numbers in the `docs(r3.1)` PR. Before that PR lands, the R3 row in `rust-plan.md` says "measured, awaiting go/no-go", not "done".

### Critical Files for Implementation
- .github/workflows/examples.yml
- scripts/ci_changed_projects.py (and scripts/test_ci_changed_projects.py)
- examples/05-event-driven/verify.sh (the contract; the C++ reference is examples/05-event-driven/cpp/order-service/src/main.cpp and cpp/shipping-consumer/src/main.cpp)
- examples/01-cloud-native-principles/verify.sh (the contract; the C++ reference is examples/01-cloud-native-principles/cpp/src/main.cpp and cpp/compose.yaml)
- scripts/validate_site.py (REMOVED_GLOBS and the container-engine scan suffixes) and CLAUDE.md
