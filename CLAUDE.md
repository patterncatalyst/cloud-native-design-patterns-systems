# CLAUDE.md: cloud-native-design-patterns-systems

Project context for Claude Code. Read this first.

## What this repo is

A Jekyll / GitHub Pages tutorial site teaching cloud-native API design, titled
**"Cloud-Native Design Patterns in C++ and Rust"**. It is the C++ edition split from the original
six-language book; Rust joins as a second code tab from iteration R3 (`_plans/rust-plan.md`). Code
tabs hold one language block per group, paired **SVG + Excalidraw** diagrams, and a companion
**three-deck set** in `lgtm-presentation/`.

- Live site: https://patterncatalyst.github.io/cloud-native-design-patterns-systems/
- Owner: `patterncatalyst`. Deploy: GitHub Actions to Pages (`.github/workflows/pages.yml`).
- `baseurl` is `/cloud-native-design-patterns-systems`.
- Run locally: `bundle exec jekyll serve --baseurl ""` then http://localhost:4000

Content: 30 docs (setup, 13 chapters, 15 appendices A-I, K-O and R, glossary) and 20 examples (19 with C++ services, plus the registry-only 09).
The letters J, P, Q and S are gaps left by the split; do not reuse them.

## Current focus

| Iteration | Status | Notes |
|-----------|--------|-------|
| R0 C++ split | done | Published 2026-12-30 as one commit; ruleset active. GC languages, Example 30 and Appendices J/P/Q/S removed; codetabs cut to C++; CI trimmed; site renamed; Example 28 Newman target ported to C++. `_plans/r0-split-plan.md` has the step table and decisions. |
| R1 GC-prose rewrite | done | Conceptual mentions of the removed languages and frameworks that R0 left in place, plus a removed-stack CI guard. `_plans/r1-gc-prose-plan.md` has the rule, per-site table and step table. |
| R1b WebSockets + protobuf | done (PR #2) | Example 16 sends a versioned protobuf `Envelope` in binary frames with `type` dispatch and groups (the role SignalR played), with new `verify.sh` checks; Appendix C's protobuf section grows a C++ tab. Rust maps it onto axum WebSockets + prost in R7 (no maintained SignalR server exists for Rust). Plan: `_plans/r1b-websockets-protobuf-plan.md`. |
| R3+ Rust | R3 GO with changes | 01 and 05 ported and verified (13/13, 10/10), merged as PR #3; local and CI measurements in `_plans/r3-rust-pilot-results.md`. Owner decision 2027-01-01: GO with changes; r3.2 and r3.3 merged (PRs #6 and #9): the Rust CI cache works, and the owner accepted 05 at about 1.8x. The pilot is the go/no-go gate (`_plans/r3-rust-pilot-plan.md`), then the bulk port, per `_plans/rust-plan.md` (crate stack table, iteration plan, risks). R4 done (lgtm-skills PR #112): lgtm-idiomatic-review has Rust rules, a checklist and a CI self-test; R5 (hard examples: 02, 03, 04, 06), the first phase of the bulk port, is in progress (r5.1: example 04, r5.2: example 02) per `_plans/r5-rust-hard-examples-plan.md`; cache budget decided (accept ~5.9 GB peak, 8 GB guard). |
| R8 OpenShift Local | planned | Restores Appendix S and `examples/05-event-driven/openshift/` for C++ and Rust from the original repo's commit `e1e2c9b`. Until then OpenShift rules are not carried here. |

Examples flip to **verified** (record in `_plans/verification-log.md`) only after their `verify.sh`
runs green. Read the plan before starting a step and update its status table when a step lands.

## CI and branch protection

`main` is protected by a repository ruleset: **PR-only, squash merge, zero required
approvals**, no direct pushes. The ruleset is active. The
required checks are summary jobs that always report:

| Check | Workflow | Covers |
|-------|----------|--------|
| `site` | `pages.yml` | Jekyll build (deploys only on a push to main) |
| `content-ok` | `content.yml` | `scripts/validate_site.py` (the "Validate before commit" rules, including the positional and stale-stack checks over `lgtm-presentation/`, the removed-stack and fence-language checks), voice scan, ban tier (`scripts/voice-scan.sh`), `scripts/deck_text.py --check` (the deck text copies), and the `host-ids` leak scan |
| `examples-ok` | `examples.yml` | needs the jobs `cpp`, `rust`, `warm-cargo`, `compose`, `scripts` and `k8s`; `rust` runs two legs per workspace, a `check` leg and an `image` leg (job name "Rust", the directory, then the leg) |

Workflows trigger on `push: branches: [main]` plus `pull_request:` (no `paths:` filters).
`examples.yml` selects projects with `scripts/ci_changed_projects.py` (`--base origin/main` for a
diff, `--all` for the full set: 32 C++ projects, 4 Rust workspaces). Run `python3 scripts/validate_site.py` and
`scripts/voice-scan.sh` before committing doc changes. Work on a branch, open a PR, wait for the
three checks, squash-merge.

## Example layout

```
examples/
  _infra/            # shared docker compose base: Kafka, Postgres, OTel, LGTM
  NN-<slug>/
    verify.sh        # shared: asserts expected behaviour (language-agnostic HTTP tests)
    README.md        # how to run + what to observe
    db/init/         # shared SQL schema (where applicable)
    cpp/
      compose.yaml   # includes ../../_infra/..., volumes ../db/init
      Containerfile  # or per-service Containerfiles inside service dirs
      conanfile.py, conan.lock, CMakeLists.txt
      <service code>
    rust/            # present for 01, 02, 04 and 05 so far (rest from the bulk port): same API contract,
                     # same verify.sh; virtual Cargo workspace, Containerfile, compose.yaml
```

Example 28 (Newman runner) targets a small Drogon + libpq order service in `examples/28-newman/cpp/`
that shares example 01's `conan.lock`.

Default infra: **Docker Engine with `docker compose`** on Fedora/RHEL (`lgtm-docker-stack`
patterns). Run an example with `docker compose up -d --build --wait` and tear it down with
`docker compose down -v`. All examples run on compose. Each example must run standalone.

Example 05 also runs on minikube (`examples/05-event-driven/k8s/`, overlay `cpp` only, Appendix R):
profile `cndp-k8s` (docker driver, containerd, Kubernetes v1.36.5), NodePorts 30080 and 30300
published on 127.0.0.1 at creation, Strimzi 1.2.0 for Kafka, kustomize manifests,
`RUNTIME=kubernetes ./verify.sh`. Always pass `--keep-context` to `minikube start` (setup-profile.sh
also restores the prior current-context, because minikube's restart path overrides the flag) and
`--context cndp-k8s` to kubectl; never use port-forward, `minikube tunnel` or `minikube service`.
Prometheus/Mimir is published on host port 19090 (Cockpit holds 9090 on Fedora/RHEL).

OpenShift Local (R8): the original appendix and `openshift/` directory were removed in R0. Restore
them for C++ and Rust from commit `e1e2c9b` of the original `cloud-native-design-patterns` repo.

## Running-example domain

Five services exchanging the `order.placed` fact: **order, payment, inventory,
notification, shipping**. Local = Docker; prod = plain Kubernetes (no managed cloud) with
CloudNativePG, Strimzi/Kafka, Apicurio, Istio, KEDA, Debezium, and OTel to the LGTM stack.

## Infrastructure images (pinned, fully qualified)

All shared infra lives in `examples/_infra/` and uses fully qualified names, never `:latest`:
`docker.io/apache/kafka:4.3.1` (KRaft), `docker.io/library/postgres:18.6-alpine` (the volume mounts at
`/var/lib/postgresql`, not `/data`: PGDATA moved to `/var/lib/postgresql/18/docker`),
`docker.io/library/redis:8.10.2-alpine`, `quay.io/debezium/connect:3.7.0.Final`,
`docker.io/apicurio/apicurio-registry:3.3.3`, `ghcr.io/open-feature/flagd:v0.17.0`,
`docker.io/grafana/otel-lgtm:0.36.0`, `docker.io/envoyproxy/envoy:v1.39.3`. kafka-ui is gone: inspect topics
with `kcat` or `kafka-console-consumer.sh` inside the `kafka` container. Test tools: newman 6.2.3 +
newman-reporter-htmlextra 1.23.1, hey v0.1.5, ghz v0.121.0, conftest 0.71.1.
Redis 8 is tri-licensed (RSALv2 / SSPLv1 / AGPLv3); we take the free AGPLv3 open-source option, no license key needed.

## CI cache budget

The repo gets 10 GB of Actions cache. Policy in `examples.yml` (its comment has the arithmetic): every
run restores caches, only a push to `main` writes them. Conan is one entry per distinct `conan.lock`
(21 distinct locks across the 32 C++ projects), pruned of sources, build trees and downloads before it
is saved; on a main miss the builder stage is forced to run so the cache mount is never empty.
BuildKit layers are `type=gha,mode=min`. Budget: Conan 21 x 80 MB typical (135 MB largest), layers
0.25 GB, Pages 0.05 GB; typical about 2.0 GB, bound about 3.1 GB, peak about 6 GB when a Conan key bump
or bulk lock change leaves superseded entries (they age out after 7 days unused). Re-measure with
`gh cache list --key Linux-conan2-` after the first main run of this edition.
Cargo is one entry for all Rust workspaces: key prefix `Linux-cargo-registry-` plus a hash of
`examples/*/rust/Cargo.lock`, holding the registry index, crate archives and git db. Only the
`warm-cargo` job saves it, on a push to `main`; PR jobs restore only. Measured 20.9 MiB
(2027-01-01) for the two workspaces then in the repo.
Each Rust workspace also has a `type=gha` layer cache, scope `rust-<dir>`, `mode=max` (the bake
build exports runtime targets, so builder and deps are intermediate), zstd level 9, read on every
run and written on `main` only, by the first runtime target. The image leg is one
`docker/bake-action` build: a separate `docker buildx build` in a `run:` step has no cache token.
Estimated 0.32 GB of shared base layers plus about 0.21 GB for 01 and 0.25 GB for 05, so the
typical total is about 2.8 GB and the bound about 4.1 GB. Measured after r3.3 (2027-01-01): total
usage 2.89 GB, with two `index-rust-` entries per workspace until the superseded one ages out;
check with `gh cache list --key index-rust-`.
`cache-cleanup.yml` drops a PR ref's caches when the PR closes (same-repo PRs only).

Check usage with `gh api repos/patterncatalyst/cloud-native-design-patterns-systems/actions/cache/usage`.
Drop one PR's caches with
`gh cache list --ref refs/pull/<N>/merge --limit 100 --json id --jq '.[].id' | xargs -r -n1 gh cache delete`.
Current Conan keys start `Linux-conan2-`. Do not use `gh cache delete --all`: it also removes the
entries the current policy just wrote.

## Locked language stack (do not substitute)

- **C++**: C++23 (`CMAKE_CXX_STANDARD 23`, required, no extensions); Drogon (REST +
  WebSocket); grpc++ sync; cppgraphqlgen; **librdkafka C++ API (`rdkafka++`)** for Kafka
  (modern-cpp-kafka is archived upstream); **libpq direct (not libpqxx)**; sw/redis++;
  jwt-cpp; boost::sml (saga); sol2 + Lua; OTel C++ + spdlog; Conan 2.33.0 + CMake 4.4.4 +
  Ninja 1.13.2 + GCC 15 (`gcc-toolset-15`).
  - C++ builds use `ubi10/ubi:10.2` (pinned) as the builder with `gcc-toolset-15`; CMake and Ninja
    come from the upstream release binaries (sha256-verified; UBI ships cmake 3.31 / ninja 1.11)
    and Conan from a pinned pip venv. The runtime is `ubi10/ubi-minimal` with libstdc++/libgcc linked
    statically (the toolset's libstdc++ is newer than the one in the minimal image).
  - ConanCenter lags upstream for some libraries (see `_plans/modernization-plan.md` S7); take the newest
    ConanCenter version and record the gap. cppgraphqlgen is not on ConanCenter: its recipe lives next to
    the examples that use it.
  - Locks are regenerated with `conan lock create --update` (no lockfile in) so transitive packages take
    the newest ConanCenter version; stale transitive pins are lifted with `override=True` in the
    conanfile (fmt, lz4, util-linux-libuuid, jsoncpp). Held back: abseil 20260107.1 (protobuf 6.33.5),
    protobuf 6.33.5 (grpc is below 7; example 16 has no gRPC and takes protobuf 7.36.2, the ConanCenter newest, upstream 7.37.1, with abseil 20260107.1 capped by the protobuf recipe), opentelemetry-proto 1.7.0 (opentelemetry-cpp), taocpp-pegtl 3.2.8
    (cppgraphqlgen needs 3.x), lua 5.4.8 (sol2), openssl 3.6.x (drogon needs <4), and, with ConanCenter behind
    upstream, librdkafka 2.14.2 (2.16.0), opentelemetry-cpp 1.26.0 (1.29.0), drogon 1.9.13 (1.9.14) and trantor
    1.5.28 (1.5.29). Last checked 2026-10-15: libcurl moved to 8.23.0; nothing else in range changed.
    flex and bison get `MAKEINFO=true` through a scoped Conan conf, not a fake binary.
    The Conan cache mount id is `cndp-conan2`; CI persists it with buildkit-cache-dance.
  - Logging: Drogon services use Drogon's `LOG_*`; services without Drogon use spdlog.
    `std::cout`/`std::cerr` only for CLI and test output.
  - Adding a Conan dependency to an existing lock uses `conan lock create --lockfile=conan.lock
    --lockfile-partial`, so the other pins stay.
- **Rust** (from R3): crate picks are in `_plans/rust-plan.md` ("Rust crate stack"); the C++ stack
  above is the contract to match. Pins below are the direct dependencies in the workspace
  `Cargo.toml` files (present for 01, 02, 04 and 05); a new crate is added there and here together.
  - Toolchain 1.101.0 (`rust-toolchain.toml`, edition 2024, resolver 3). Builds use
    `docker.io/library/rust:1.101.0-slim-bookworm@sha256:caa025454039d15b7ee1b7b546feda744fd691614fb9a9299c92b33459e0d7de`
    as the builder and `registry.access.redhat.com/ubi10/ubi-minimal:10.3-1797938795` as the runtime
    (uid 1001, gid 0). Each Containerfile has a `deps` stage (placeholder sources, compiled
    dependencies kept in a layer) and a `builder` stage `FROM deps` that builds with `--offline`;
    there are no cache mounts. 01 and 04 install no packages; 02 and 05 install `cmake`, `g++` and `make`
    (librdkafka builds from source).
    The glibc-linked binary uses symbols up to 2.34 and the runtime has 2.39.
  - Crates: tokio 1.55.1, axum 0.8.9, tower 0.5.3, tower-http 0.7.1, http-body-util
    0.1.5, serde 1.0.230, serde_json 1.0.158, thiserror 2.0.31, anyhow 1.0.106, tracing 0.1.45,
    tracing-subscriber 0.3.24, opentelemetry 0.33.1, opentelemetry_sdk 0.33.1, opentelemetry-otlp
    0.33.1, opentelemetry-http 0.33.1, tracing-opentelemetry 0.34.0, sqlx 0.9.1 (no TLS, no macros; the `json` feature is on in 04 for the outbox payload),
    rdkafka 0.40.0 (`cmake-build` + `libz-static`, bundled librdkafka 2.16.0 from rdkafka-sys
    4.11.1), uuid 1.30.1, tonic 0.14.11 (defaults, no TLS), tonic-prost 0.14.11, prost 0.14.6,
    tonic-prost-build 0.14.11 and protoc-bin-vendored 3.3.0 (build dependencies of the proto
    crate in 02; the bundled protoc is libprotoc 36.2; prost-build is not a direct dependency
    because tonic-prost-build re-exports `Config`), async-graphql 7.2.1 (`default-features = false`)
    and async-graphql-axum 7.2.1.
  - Protobuf: a `rust/proto/` copy of the `.proto` file, byte-identical to the C++ one (a selector test
    checks it), and a library crate whose `build.rs` generates the tonic code, with no system `protoc`.
  - Rules: commit `Cargo.lock` and pass `--locked` everywhere; manifests state three-part versions
    with no `=`; no `query!` macros (they need a live database at compile time).
- **Idiomatic rules that carry over:** `db/init` owns every schema; HTTP responses are DTOs, never
  serialized entities. Caching (25): a framework cache serves read-through only; the other strategies
  keep explicit Redis clients so they can report `"source"` and survive a Redis outage.
- **Resilience (26):** C++ has no maintained breaker or bulkhead library on ConanCenter, so both stay in
  the service, in Drogon coroutine handlers that never block an event-loop thread. Shared contract (the
  Rust port keeps it): a full bulkhead refuses at once with 429 (never queues); `/breaker-state` is
  `{name, state}` with `closed|open|half-open`. Breaker settings: 5 failures open it, 10 s open, 2 trial
  successes close it.

## House test tools (prefer these; don't introduce alternatives)

curl + Postman for calls, **hey** for HTTP load, **ghz** for gRPC load, **newman** for
API-test runs (Appendix O is the newman runner, `examples/28-newman/`). Avoid HTTPie/xh,
k6, Locust.

## Site-authoring conventions (when editing docs)

- **Code tabs:** `{% include codetabs.html langs="C++" %}` followed by **one fenced block**
  (`cpp`). `{{` in C++ must be `{% raw %}`-guarded or restructured. Rust becomes a second tab in R7
  (`langs="C++|Rust"`, blocks `cpp, rust`). `scripts/codetabs_filter.py` (`--keep`, `--check`, `--verify-against`)
  and `validate_site.py` enforce langs as a subset of {C++, Rust}.
- **Diagrams:** `scripts/generate_diagram.py`: `emit(name, w, h, bands, nodes, edges, notes)`;
  node styles `box/sub/accent/kernel/user/ghost/ink`; edges `amber/dashed/bidir`. Every figure
  ships **both** `name.svg` and `name.excalidraw` in `assets/diagrams/`. QA-render with
  `rsvg-convert` or `cairosvg` (or `soffice --headless --convert-to png`).
- Figure captions **unique and sequential per doc**. Sort version-aware:
  `float("5.10") == 5.1` is a known trap.
- **No positional language** anywhere (slides or site): no "above / below / next slide /
  previous section / see slide N". Cross-reference the **concept**, not a number.
- Hands-on chapters end with a `## Build, run, observe` section: the example's
  `verify.sh` command (start the stack, run the language-agnostic checks) and what it asserts,
  plus the observe guidance. **No reader-facing `*Verification status: ...*` footer** on the page:
  run records live in `_plans/verification-log.md` (the `plans` collection is `output: false`).
  Conceptual chapters have no Build, run, observe section. When an example's `verify.sh` runs
  green, update `_plans/verification-log.md`, not a chapter footer.
- **Validate before commit:** front-matter parses; raw-guard balance; **0 unguarded `{{`**;
  each codetab block-count == its `langs` count; referenced figures exist (`.svg` + `.excalidraw`);
  **0 positional terms**; **0 removed-stack names** (Spring, Quarkus, .NET, C#, Python, Go, JVM, their
  frameworks and libraries) anywhere in the site, examples, figures or deck text copies, code fences
  included, except the content-matched entries in `scripts/removed-stack.json` (each with a `why`; an
  entry that matches nothing fails the build); fence info strings limited to the language-neutral set
  in `validate_site.py` (no `csharp`, `go`, `python`, `java`). `--report` lists hits without failing;
  `--self-test` checks the rule itself.
- **Professional voice:** `scripts/voice-scan.sh` must report 0 ban-tier hits (CI gate in
  `content-ok`). Watch-tier hits are reviewed in context: rewrite them unless the word is
  literal (a machine that fails silently, minikube as the subject, a result table). Scope:
  `_docs`, `_parts`, `_example_pages`, `_includes`, `_layouts`, `index.html`, `README.md`,
  `assets/diagrams/*.svg`, `examples/**/*.md`, and the Markdown in `lgtm-presentation/` (the text copies under `text/`, the policy-deck companions, `BUILD.md`; the `.pptx` and `.docx` files are not scanned). When a
  diagram label changes, change the SVG, both `text` and `originalText` in the `.excalidraw`,
  and any alt text or caption that repeats it. The scanner is vendored from lgtm-skills
  (`scripts/voice/README.md`): fix it upstream and re-vendor, never edit the copy.
  Check a few files while writing with `scripts/voice-scan.sh --tier all --hits all <paths>`
  (paths relative to the current directory; `examples/` paths are scanned as Markdown).

## The decks (`lgtm-presentation/`)

Three decks: `Designing-Cloud-Native-APIs-Cpp.pptx` (282 slides, Appendix R on minikube, title slide
author is the brand PatternCatalyst), plus `K8s-Environment-Access-Policies` and
`Network-Policy-Process-Advisory` with their `.md` and `.docx` companions. No generator exists: change a deck
in place with `scripts/deck_edit.py` and an edit file under `lgtm-presentation/edits/` (applied once, to the
committed deck; the S12 venv holds python-pptx and cairosvg), then run `python3 scripts/deck_text.py --write`
to refresh the Markdown copies in `lgtm-presentation/text/`. CI fails when a copy is stale
(`deck_text.py --check`). `scripts/deck_render.sh` renders slides for inspection (brand fonts required) and
`scripts/deck_fit.py` checks a render for overflow. Code on a slide follows `examples/`; the decks are
vendor-neutral and name no cloud SDK. `lgtm-presentation/BUILD.md` records the method, slide counts and pins.

## Workflow in Claude Code

- Edit files in place, run docker, builds and tests directly, commit normally.
- **Conventional Commits**, scopes used in this project: `docs / site / demo / ci / chore /
  fix / feat / refactor / style` with `§N`, `demo-NN`, or `rNN.x` qualifiers.
- Iterations are `rNN.x` (R0, R1, ...); each lands as a squash-merged PR.

## Reference authors

Geewax, Zimmermann, Amundsen, Newman, Kleppmann, Bellemare. (The event-driven chapter
is a full event-driven-microservices treatment drawn from Bellemare's
*Building Event-Driven Microservices*.)

## Plans

- `_plans/r0-split-plan.md`: the C++ split, step table, decisions, R1 handoff.
- `_plans/r1-gc-prose-plan.md`: the GC-prose rewrite, per-site table, removed-stack guard.
- `_plans/r1b-websockets-protobuf-plan.md`: protobuf Envelopes, groups, ack window and resume in example 16.
- `_plans/rust-plan.md`: Rust crate stack, iteration plan (R3 pilot to R8), risks.
- `_plans/r3-rust-pilot-plan.md` and `_plans/r3-rust-pilot-results.md`: the Rust pilot (01 and 05) and its
  local and CI measurements, including the r3.2 re-measure.
- `_plans/r3.2-rust-layer-cache-plan.md`: Rust dependency stage, layer cache and split CI legs.
- `_plans/r4-rust-idiom-rules-plan.md`: Rust rules for the lgtm-idiomatic-review skill (done).
- `_plans/r5-rust-hard-examples-plan.md`: Rust ports of 02, 03, 04 and 06 (in progress).
- Historical, inherited from the original six-language repo (kept for context, not current work):
  `_plans/modernization-plan.md` (pins, S0-S14 status), `_plans/examples-plan.md` (examples
  manifest). Other `_plans/` files (the s9-s14 plans,
  audits, manifests) are inherited too.

## Publishing rule: nothing identifies the machine or its owner

The repo is public, so no tracked file may name the development machine, its owner
or anything that helps locate or attack it later:

- No absolute home-directory path (under /home or /Users), no account name, no hostname.
  Write `<repo>/...` or `~/...`; scripts derive the repo root from `__file__` or `git rev-parse`.
- No laptop model (DMI `product_name` is `"redacted"`), no CPU model or model number. The
  CPU is a class ("Intel 8-core/16-thread laptop CPU"); prose names its properties
  (SMT, cache sizes, frequency driver), never the part.
- No host kernel build number or build date: give `major.minor` and the preempt model.
- No `/etc/machine-id`, DMI serial or UUID, MAC or IP address, `root=UUID=` or BOOT_IMAGE.
- The scanner is not vendored. CI (`host-ids` job in `content.yml`) downloads
  `skills/lgtm-host-scrub/scripts/host_ids.py` from public `patterncatalyst/lgtm-skills` at a pinned
  commit and sha256, then runs `self-test` and `check`; bump both pins together. Locally use the
  installed lgtm-host-scrub skill copy (`~/.claude/skills/lgtm-host-scrub/scripts/host_ids.py`):
  `check`, `scrub <dir>` on a results directory, `filter` on a captured log.
- `check` is required through `content-ok` and fails the build on a hit. Never write this machine's
  values into any config or allowlist.
