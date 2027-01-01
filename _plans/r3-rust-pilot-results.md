Host: a 16-core x86-64 laptop-class machine, Linux, Docker 29.10 with BuildKit 0.35 (containerd image store), measured 2026-12-31 to 2027-01-01. CI runner for the CI rows: `ubuntu-latest` (4 vCPU).

# R3 Rust pilot: go/no-go measurements

Status: all measured rows filled (local M1 on 2026-12-31, CI M2 to M4 on 2027-01-01). Owner decision 2027-01-01: GO with changes (row 15).

## Gate table

C++ is `examples/NN/cpp`, Rust is `examples/NN/rust`. All durations are the median of 3 runs with the range in parentheses. Sizes are bytes / 10^6 (MB). For 05, "os / sh / nc" means order-service / shipping-consumer / notification-consumer.

| # | Metric | 01 C++ | 01 Rust | 05 C++ | 05 Rust | Suggested threshold (owner decides) |
|---|---|---|---|---|---|---|
| 1 | CI cold, per workspace (wall clock / runner-minutes) | 19m08s (run 52783062308) | **3m01s** (run 53155190557) | 22m01s / 63m | **4m33s** (run 53155190557) | Rust ≤ C++, and ≤ 15 min |
| 2 | Cold step breakdown | n/a | toolchain 8s, clippy 36s, test 34s, image build 97s (54%) | n/a | toolchain 10s, clippy 48s, test 33s, image build 176s (64%) | image build ≤ 60% of the job: met for 01, **not met** for 05 |
| 3 | CI warm, nothing changed | 34s | **2m32s** (run 53157629248) | 34 to 38s | **3m16s** (run 53157629248) | informational: Rust always compiles |
| 4 | CI warm, source changed | **1m18s** (run 53157656962) | **2m31s** | os **1m24s** (run 53157656962) | **3m31s** | Rust ≤ 1.5× C++: **not met** (1.9× for 01, 2.5× for 05) |
| 5 | Local cold build (seconds) | **577.4** (570.7 to 586.6) | **47.8** (47.3 to 56.3) | **562.6** (557.9 to 566.8), 3 targets summed | **78.5** (73.1 to 79.9), 3 targets summed | informational |
| 6 | Local warm build, source changed (seconds) | **10.9** (10.8 to 13.6) | **9.4** (9.4 to 10.0) | **7.7** (7.6 to 8.6) | **10.3** (9.4 to 10.3) | Rust ≤ 2 min: met (about 10 s) |
| 7 | Dependency cache size | Conan: 22 entries, 1,623 MiB for all 32 C++ projects | Cargo: 1 entry, 20.9 MiB for both workspaces | (shared Conan entries) | (shared Cargo entry) | Rust total ≤ 300 MB, projected for 18 workspaces |
| 8a | Image size, total (uncompressed) | **149.27 MB** | **135.05 MB** | os 153.53 / sh 150.00 / nc 150.00 MB (sum 453.53) | os 138.78 / sh 138.53 / nc 138.53 MB (sum 415.83) | |
| 8b | Image size, app bytes (total minus base) | **21.56 MB** | **7.79 MB** | os 25.81 / sh 22.28 / nc 22.28 MB (sum 70.37) | os 11.52 / sh 11.27 / nc 11.27 MB (sum 34.06) | Rust ≤ C++ × 1.2: met (Rust is 0.36× and 0.48×) |
| 8c | Image size, compressed (`docker save \| gzip`) | 41.06 MB | 36.99 MB | os 42.25 / sh 41.14 / nc 41.14 MB | os 38.03 / sh 37.94 / nc 37.94 MB | |
| 9 | Binary size (stripped) | 15.04 MB | 5.39 MB | os 18.10 / sh 15.69 / nc 15.69 MB | os 8.08 / sh 7.92 / nc 7.92 MB | informational |
| 10a | Idle RSS after verify, `VmRSS` of PID 1 (MiB) | **13.0** (12.9 to 13.0) | **8.0** (7.9 to 8.2) | os **14.9** (14.8 to 14.9) / sh **13.0** (12.9 to 13.1) / nc **13.1** (12.9 to 13.1) | os **10.7** (10.5 to 10.8) / sh **10.6** (10.6 to 10.8) / nc **10.8** (10.7 to 10.9) | informational |
| 10b | Idle RSS after verify, `docker stats` MemUsage (MiB), first method | 3.3 / 4.0 / 2.9 | 3.5 / 3.4 / 3.4 | see raw data | see raw data | informational, unreliable (see notes) |
| 11 | Dependency count | 31 (16 requires + 15 build_requires) | 202 (`Cargo.lock` `name =` entries, includes the workspace crate) | os 32 / sh 28 / nc 28 (three separate locks, 15 build tools in each) | 220 (one lock, includes 4 workspace crates) | informational |
| 12 | Source lines (`wc -l` of `src/**`) | 494 | 626 | 1002 (408 + 297 + 297) | 1212 (events 683, order-service 495, shipping 17, notification 17) | informational |
| 13 | verify.sh `==> Results:` line | 13 passed, 0 failed (3 of 3 runs) | 13 passed, 0 failed (3 of 3 runs) | 10 passed, 0 failed (3 of 3 runs) | 10 passed, 0 failed (3 of 3 runs) | must equal C++: met |
| 14 | Projected bulk-port cost | all-selected run wall 3m51s with 2 Rust workspaces (run 53157629248) | 18 workspaces at about 2.5 to 3.5 min each add about 45 to 65 runner-minutes per all-selected run; with 50 matrix jobs against the 20-job concurrency limit, wall clock grows by roughly one extra Rust wave (3 to 4 min) | | Cargo cache projected under 100 MiB; total stays near 1.7 GB, well under 4 GB | all-selected wall ≤ C++ cold: met; budget ≤ 4 GB: met | all-selected wall ≤ C++; budget ≤ 4 GB typical (needs rows 1 and 7) |
| 15 | Owner decision (2027-01-01) | **GO with changes** | | | | before the bulk port, add a dependency-only build layer (cargo-chef style) with a small `type=gha` layer cache for Rust, then re-measure rows 3 and 4 | GO / NO-GO / GO with changes |

Additional local observations:
- `docker compose up -d --no-build --wait` (postgres, lgtm and the service, or with kafka for 05) to healthy: 01 Rust 12.0 to 12.2 s, 01 C++ 12.0 to 17.4 s, 05 Rust 11.9 to 12.1 s, 05 C++ 12.0 to 12.4 s. The time is dominated by the shared lgtm, postgres and kafka health checks, so it does not separate the two stacks.
- Stop logs: no `panicked` lines in the compose logs for any of the four stacks after verify.sh.
- The Rust order-service is 8 MB idle RSS against 13 MB for C++ in 01, and 10.7 against 14.9 MB in 05.

## Method

Everything runs on an otherwise idle Docker host: one stack at a time, `docker compose down -v` between runs, `docker compose ls` empty before and after. Background load on the machine during the runs was a load average around 4 from unrelated processes, so small differences (under about 2 s on warm builds) are noise.

**What "cold" means, applied to both stacks.** Each cold run creates a brand-new builder (`docker buildx create --driver docker-container`) and removes it afterwards. A new builder has no layer cache and no cache-mount contents. That matters because both stacks keep dependencies in BuildKit cache mounts:
- C++: `cndp-conan2` (the Conan home, shared by every C++ service that uses that builder).
- Rust: `cndp-cargo-registry` and `cndp-rust-NN-target`.

`--no-cache` alone does not empty cache mounts, so it was not used. A fresh builder does the same job for both stacks without editing Containerfiles and without pruning any shared cache. A cold run therefore includes pulling the base images, the apt or dnf installs, the toolchain download where there is one (CMake, Ninja, Conan from pip), every dependency download (ConanCenter, crates.io), and a full compile of every dependency (libpq and Drogon and OpenTelemetry C++ for C++; about 175 crates plus the rdkafka C library for Rust). The C++ build also runs `ctest` in the builder stage; the Rust image build does not run tests (they run on the CI runner). The export was `--load` into the local image store, and that time is inside every measurement.

**Commands.** `docker buildx build --builder <fresh> -f <Containerfile> [--target <stage>] --load -t <tag> <context>`, timed with `date`.
- 01: one target per stack.
- 05 C++: the three services in sequence, each with its own Containerfile and context. They share one `cndp-conan2` mount inside the builder, so shipping and notification only compile their own code (8 to 11 s each) after order-service has built the dependencies.
- 05 Rust: the three stages in sequence from one Containerfile. The builder stage is layer-cached after the first, so the second and third targets cost 1 to 2 s each.
- The 05 cold number is the sum of the three targets. Per-target numbers are in the raw data below.

**Warm rebuild.** On the same builder right after its cold build, one comment line was appended to the main source file (`src/main.cpp` for 01 C++, `order-service/src/main.rs` for Rust, `order-service/src/main.cpp` for 05 C++), the `order-service` target was rebuilt, and the file was restored from a copy (md5 of all four files verified unchanged; git status clean). For 05 only the order-service target is rebuilt on both stacks, the realistic "edit one service" case. The dependency layers stay cached for C++ (the Conan layer) and for Rust (the cache mounts), so the rebuild is the application compile only. For Rust the log shows a single `Compiling order-service` and about 9 s of release compile.

**Runtime rows (8, 9, 10, 13).** The images built by the cold runs were tagged `r3m1/*` and started through the real `compose.yaml` files with a temporary override file that sets `image:` and `pull_policy: never`, so the compose service definitions, ports, container names, health checks and environment are the repository's. `docker compose up -d --no-build --wait`, then `verify.sh` from the example directory, then a 10 s settle, then measurement, then `docker compose down -v`. Three full cycles per stack.

**Sizes.** `docker image inspect -f '{{.Size}}'` for total. App bytes is total minus the base image size (`ubi-minimal:10.2-1791444377` is 127,717,940 bytes for C++, `ubi-minimal:10.3-1797938795` is 127,257,251 bytes for Rust). Compressed is `docker save <img> | gzip -c | wc -c`. Binary size is `stat -c %s` on `/usr/local/bin/<bin>` inside the image.

**RSS.** The template names `docker stats --no-stream`. On this host (cgroup v2, containerd image store) it reported 2.9 to 11.5 MiB for processes whose `VmRSS` is 8 to 15 MB, and the numbers moved by 3× between identical runs (for example the 05 C++ notification-consumer read 11.5, 3.0 and 2.9 MiB), because it subtracts file-backed pages and reads a counter that lags after the verify.sh restarts. So the table uses `VmRSS` of PID 1 from `/proc/1/status` inside each container (`docker exec <c> grep VmRSS /proc/1/status`) as the primary figure, taken in a second set of three cycles using the same method as above. The `docker stats` values from the first set are kept in the raw data. Each of the 3 runs gave values inside the ranges shown.

**Counts.** Rust dependencies: `grep -c '^name = ' Cargo.lock`. C++ dependencies: `requires` plus `build_requires` per `conan.lock` (for 05 each service has its own lock, and the 15 build tools repeat). Source lines: `wc -l` over `src/**` (`.cpp`, `.hpp`, `.rs`), which counts blank and comment lines.

## Reading the numbers

- A cold local build is about 12× faster for Rust in 01 (48 s against 577 s) and about 7× faster in 05 (79 s against 563 s). Most of the C++ time is compiling libpq and the Conan dependency closure from source, and the C++ image build also runs `ctest`; C++ CI normally restores a Conan cache, so these cold figures are the worst case for C++.
- Warm rebuilds after a one-line source change are equal within noise: 8 to 11 s for all four. Both are far under the 2-minute threshold.
- Rust images are 14 MB smaller in 01 and about 12 MB smaller per 05 service. App bytes are about a third to a half of the C++ app bytes. The binaries are about a third to a half of the C++ binaries.
- Idle memory is lower for Rust: 8 against 13 MB in 01, and 10.7 against 13 to 15 MB in 05.
- The Rust lock files are larger (202 and 220 packages against 31 and 32 per C++ service), a result of crates being counted individually where Conan counts a few large libraries. Source is about 25% larger in 01 and 20% larger in 05, counting the shared `events` library once.
- Not measured here, and where Rust could still lose: the CI cold run. It compiles on the runner for clippy and test, and again in the image, with no persistent target cache; rows 1 to 4 decide that.

## Not measured locally

- Rows 1 to 4, 7 and 14 come from CI runs 53155190557 (PR, cold), 53157629248 (main dispatch, warm) and 53157656962 (draft PR #4, one-line change, closed unmerged).
- Startup-to-healthy per service: the template does not list it, and with `compose up --wait` it is dominated by lgtm, postgres and kafka health checks. The whole-stack time is in the observations above.
- `docker stats` per-container memory could not be made stable on this host; `VmRSS` is used instead.

## Raw data

Per-run numbers (seconds for builds, `/proc` kB for RSS). Logs and the scripts are kept outside the repo.

Cold builds (per target, then the sum used above):

| Stack | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| 01 Rust | 56.3 | 47.8 | 47.3 |
| 01 C++ | 586.6 | 570.7 | 577.4 |
| 05 Rust (os + sh + nc) | 70.9 + 1.2 + 1.0 = 73.1 | 75.7 + 1.6 + 1.2 = 78.5 | 77.1 + 1.5 + 1.3 = 79.9 |
| 05 C++ (os + sh + nc) | 541.3 + 8.5 + 8.1 = 557.9 | 541.4 + 11.3 + 9.9 = 562.6 | 550.1 + 8.6 + 8.1 = 566.8 |

Warm builds (order-service, one-line source change):

| Stack | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| 01 Rust | 10.0 | 9.4 | 9.4 |
| 01 C++ | 10.9 | 13.6 | 10.8 |
| 05 Rust | 9.4 | 10.3 | 10.3 |
| 05 C++ | 7.7 | 8.6 | 7.6 |

`VmRSS` in kB after verify.sh plus 10 s:

| Stack | Service | Run 1 | Run 2 | Run 3 |
|---|---|---|---|---|
| 01 Rust | order-service | 8116 | 8200 | 8364 |
| 01 C++ | order-service | 13180 | 13336 | 13316 |
| 05 Rust | order-service | 10908 | 10784 | 11024 |
| 05 Rust | shipping-consumer | 11056 | 10900 | 10828 |
| 05 Rust | notification-consumer | 11016 | 11200 | 11004 |
| 05 C++ | order-service | 15300 | 15260 | 15176 |
| 05 C++ | shipping-consumer | 13176 | 13264 | 13416 |
| 05 C++ | notification-consumer | 13216 | 13412 | 13408 |

`docker stats` MemUsage in MiB (first set of cycles, see the RSS note):

| Stack | Service | Run 1 | Run 2 | Run 3 |
|---|---|---|---|---|
| 01 Rust | order-service | 3.52 | 3.40 | 3.40 |
| 01 C++ | order-service | 3.35 | 3.98 | 2.90 |
| 05 Rust | order-service | 4.85 | 4.65 | 4.59 |
| 05 Rust | shipping-consumer | 5.55 | 4.84 | 4.58 |
| 05 Rust | notification-consumer | 9.41 | 4.82 | 4.83 |
| 05 C++ | order-service | 9.47 | 6.49 | 2.98 |
| 05 C++ | shipping-consumer | 7.39 | 6.61 | 2.85 |
| 05 C++ | notification-consumer | 11.52 | 3.01 | 2.87 |

## CI findings (M2 to M4)

- Cold CI: Rust takes 3m01s (01) and 4m33s (05) against 19 to 22 minutes for the C++ cold builds measured in the original run. Rust meets the cold threshold by a wide margin.
- Warm CI is where Rust loses. C++ restores compiled Conan packages and its image build reuses the GitHub Actions layer cache, so a warm C++ job takes about 35 seconds and a one-line change about 80 seconds. The Rust job restores only the Cargo registry (downloaded sources); the image build compiles every crate again inside Docker because Rust has no layer cache in CI by design. A warm Rust job therefore costs 2.5 to 3.5 minutes whether or not the source changed.
- Row 4 misses its threshold (1.9× and 2.5×), and row 2 misses it for 05 (image build 64% of the job). Both come from the same cause: the image build recompiles the dependency tree.
- Options for the owner, none applied: (a) accept the cost, since every Rust job stays under 4 minutes; (b) add a dependency-only layer (for example `cargo-chef`, or a manifest-only `cargo build` stage) and let Rust use the `type=gha` layer cache, which the plan ruled out to keep the cache budget small; (c) copy the binaries built by `cargo test`/`clippy` on the runner into the image instead of building inside Docker, which changes the Containerfile contract readers see.
- The Cargo cache is 20.9 MiB, far under the 100 to 150 MB estimate in `examples.yml`; the budget comment can be lowered when the bulk port starts.

## R3.2 re-measure (dependency stage)

Local rows only. Host: the same laptop-class machine as R3. Measured 2027-01-01 on an otherwise idle Docker host. The CI rows stay blank until the r3.2 PR has run.

Method: the R3 method applied to the Rust Containerfiles with the `deps` stage. Each of the 3 runs creates a brand-new `docker buildx create --driver docker-container` builder (empty layers, no cache mounts are in use any more), builds the targets cold, then on the same builder:
- 6b: appends one comment line to `order-service/src/main.rs` and rebuilds the `order-service` target;
- 6c: restores that file, appends one comment line to the workspace `Cargo.toml` (not `Cargo.lock`, so `--locked` stays valid) and rebuilds the `order-service` target. This invalidates the `deps` stage without changing any dependency.

Both files were restored after each build and their md5 checked (6 of 6 matched, git status clean). Builds used `--progress=plain` and `--load`. 05 cold is the sum of the three targets, as in R3. Durations are the median of 3 runs with the range in parentheses, in seconds.

| # | Metric | 01 C++ | 01 Rust | 05 C++ | 05 Rust | Gate |
|---|---|---|---|---|---|---|
| 1b | CI cold (r3.2 PR #6 run; workspace wall = first leg start to last leg end) | n/a | **2m00s** (check 63s, image 120s) | n/a | **3m15s** (check 89s, image 195s) | informational (R3: 3m01s and 4m33s) |
| 2b | Image part share, warm one-line | n/a | the image leg runs beside the check leg, so it no longer adds to the check time; inside the leg the cached build is 78% | n/a | same; inside the image leg the cached build is 84% (95 of 113 s) | at most 60%: no longer meaningful with split legs; row 4b is the gate that matters |
| 3b | CI warm, nothing changed (M3, run 53172698707) | 33s | **87s** | 30 to 39s | **201s** (see CI defect below) | informational |
| 4b | CI warm, one-line change (M4, run 53173286547, attempts 1 to 3, median) | **73s** (72, 73, 76) | **79s** (67, 79, 90) | os **63s** (62, 63, 84) | **113s** (113, 113, 128) | Rust at most 1.5x C++: **met for 01 (1.08x)**, **not met for 05 (1.79x)** |
| 5b | Local cold image build (s) | 577.4 (570.7 to 586.6), R3 | **47.0** (45.4 to 48.4) | 562.6 (557.9 to 566.8), R3 | **78.0** (76.1 to 85.2), 3 targets summed | informational |
| 6b | Local warm, `main.rs` changed (s) | 10.9 (10.8 to 13.6), R3 | **10.2** (10.1 to 10.3) | 7.7 (7.6 to 8.6), R3 | **24.7** (24.6 to 26.1) | at most 2 min: met |
| 6c | Local warm, `Cargo.toml` changed (s) | | **34.8** (34.3 to 35.1) | | **61.0** (59.2 to 65.6) | informational |
| 7b | Rust layer cache bytes and total usage | | 2 `index-rust-` entries, both on `refs/heads/main` | | 0.89 GB of cache blobs written after the merge | at most 4 GB typical: met (total usage 2.00 GB after the merge run) | at most 4 GB typical |
| 16 | Owner decision after r3.2 (2027-01-01) | **Fix the CI defect, accept 05** | | | | r3.3 fixes the nothing-changed cache miss; multi-service workspaces like 05 are accepted at about 1.8x on a one-line change; then R4 and the bulk port | |

R3 Rust values for comparison (cache mounts, no dependency stage): 5 was 47.8 (01) and 78.5 (05); 6 was 9.4 (01) and 10.3 (05).

Notes:
- The `deps` `cargo build` step shows CACHED in all 6 of the 6b logs (3 per workspace) and is rebuilt in the 6c logs (24.4 s for 01, 38.6 s for 05, inside the 34.8 s and 61.0 s totals).
- Cold builds match R3, so the dependency stage costs nothing on a cold builder.
- 01 6b matches R3. 05 6b is 24.7 s against 10.3 s in R3: the builder starts from `deps`, where `cargo clean --workspace` removed every workspace crate's output, so all four workspace crates (`events` and the three services) compile on any source change. The R3 mount-based build compiled only the changed crate. The dependencies are not rebuilt.
- In 05 the second and third cold targets take about 1 s each, as in R3.
- `deps` stage, uncompressed: the compiled dependencies and registry layer is 639 MB for 01 and 744 MB for 05 (`docker history`). 05 also has a 152 MB apt layer for cmake, g++ and make. The loaded `--target deps` image is 2.11 GB (01) and 2.46 GB (05) in total, including the 832 MB rust base. The plan's compressed estimates (about 165 MB and 190 MB as zstd blobs) are checked by row 7b after the PR.
- Raw data: `/tmp/r32-m1/raw/` (`summary.txt`, one plain-progress log per build, `NN-deps-history.txt`), script `/tmp/r32-m1/build.sh`.

### R3.2 CI findings

- Cold CI improved: 2m00s for 01 and 3m15s for 05, against 3m01s and 4m33s in R3, because the check and image legs run in parallel.
- Example 01 now meets the warm gate: a one-line change takes 79 s against 73 s for C++ (1.08x).
- Example 05 still misses it: 113 s against 63 s for the C++ order-service (1.79x). The image leg is the long one. Its cached build takes 95 s: pulling the roughly 540 MB layer cache, compiling the four workspace crates (the `deps` stage removes their output, so all four rebuild) and linking three binaries with thin LTO.
- CI defect found in the nothing-changed case (row 3b, 05: 201 s). When every step of the builder target is a cache hit, `build-push-action` resolves the result from the cache manifest without pulling the layers into the builder. The stage loop that follows runs `docker buildx build` without `--cache-from` (a `run:` step has no cache token), finds nothing local and recompiles the dependencies from scratch (179 s). The one-line runs are not affected, because the builder stage runs and pulls the layers. Fix options: load the builder target (`load: true`) so the layers are materialised first, or build the runtime stages inside `build-push-action` as well.

## R3.3 re-measure (cache miss fixed)

The image leg now builds every runtime stage in one `docker/bake-action` build that reads the layer cache (PR #9, tag r3.3).

| # | Metric | 01 C++ | 01 Rust | 05 C++ | 05 Rust | Gate |
|---|---|---|---|---|---|---|
| 3c | CI, nothing changed, reading the r3.2 cache (PR #9 run) | 36s | image 48s, workspace 78s | 31 to 37s | image **51s** (r3.2: 201s), workspace 65s | informational |
| 3d | CI, nothing changed, reading the r3.3 cache (main dispatch 53198366806) | 24s | image 16s, workspace 74s | 34 to 39s | image 64s, workspace 92s | informational |
| 7c | Cache after the r3.3 main run | | 2 `index-rust-` entries per workspace on `refs/heads/main` (the r3.2 entry ages out within 7 days) | | total usage 2.89 GB | at most 4 GB typical: met |

- The dispatch log for the 05 image leg has no `Compiling` line for any dependency: the runtime stages come from the cache.
- With the image leg cached, the check leg (fmt, clippy and test on the runner) is now the longer leg in both workspaces.
- Row 4b (one-line change) is unchanged by this fix: 01 meets the 1.5x gate, and 05 stays at about 1.8x, accepted by the owner on 2027-01-01.
