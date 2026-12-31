# R1 plan: GC-prose rewrite

Status: **DONE 2026-12-31** (PR #1 merged; R1b continues in `_plans/r1b-websockets-protobuf-plan.md`). Approved 2026-12-30. Owner decisions: (1) cut the 16 SignalR section; (2) one Kafka Streams credit in 05; (3) fix the C++ source comments in R1; (4) keep pybind11 on slide 441; (5) keep README:11 sibling link; (6) replace deck raster images that show removed names; (7) tighten 21 exit check to `^0$`; (8) drop MDC. Step status: S0, A1-A6, C1, V1 done (GO after repair round 1 and an F7/N8-N10 follow-up) (A1-A6 committed per step; leftovers in 06 cpp README/conanfile and 26 verify.sh fixed by the orchestrator); V1 next. Follow-up owner decision 2026-12-30: R1b (own iteration after R1) turns Appendix C's protobuf section into a runnable example-16 feature (Envelope binary frames, `type` dispatch, groups, verify.sh checks); Rust in R7 via axum WebSockets + prost. R1b also adds the ack-driven backpressure window to example 16 and restores a C++ backpressure tab in Appendix C. Rust has no maintained SignalR server (signalrs 0.2.0, last release 2024); socketioxide (Socket.IO) is maintained but has no C++ server counterpart. Branch `release/r01`. Paths are relative to the repo root.

Repair round 1: B1 (Appendix C backpressure code tab removed, prose rewritten around a per-connection ack window), F1-F6 (Kafka Streams wording, 06 verify.sh comment, I routing sentence, probes wording, GC-runtime restatements in 26 and deck fix11, tightened removed-stack guard with per-entry `terms`), N1, N2 and N6 are fixed. Codetab groups now number 58 over 25 pages.


I re-grepped everything at HEAD `91986b8`. The handoff table missed about a dozen sites. The worst ones are **bare C# and Go code fences in `_docs/16` lines 219-241**, which R0's codetab filter never saw because they sit outside any codetab group. It also missed **five figures** (it only knew about 05-sidecar) and **Drools/NRules/durable-rules, YARP, Polly, Confluent.Kafka/aiokafka**. Those last names are not in the given pattern; a wider sweep found them. The deck text copy has 28 lines to edit. Baseline today: `validate_site.py` reports 38 files, 0 errors; `codetabs_filter.py --check` exits 0; the alt-text parity check prints ok for all 5 figures.

## Approach

### Decision rule (your six points, refined)
1. **Keep** a product name only if the reader runs it as its own process and writes no code in its language. That covers Kafka, Pulsar, Flink, Spark, NiFi, Debezium, Kafka Connect, Apicurio, Istio, Envoy, Keycloak, Kong, Traefik, HAProxy, nginx, APISIX, Dapr, Temporal and Redis. Spring Cloud Gateway, YARP, Drools and Kafka Streams fail this test: each is a library you program in its own language. **Canonical credit**: at most one per concept for the whole book, worded as where the idea came from, never as an option for the reader, and never in a figure. Proposed single credit: `05` "Kafka Streams introduced this store-plus-changelog pair as its `KTable`".
2. **Comparisons with GC runtimes** get rewritten in C++ terms and stated positively: what the C++ service does, with no "unlike Java" framing. **Rejected: Rust clauses in R1.** R3 is a go/no-go gate, R7 owns the Rust prose and tabs, and a Rust sentence with no Rust tab beside it is a claim the page cannot show.
3. **Framework name-drops** get cut, or replaced by what the C++ example actually does: Drogon handlers, cppgraphqlgen `RequestState`, an RAII permit, the `ReadThrough<T>` over redis++, the rdkafka++ loop, sol2 + Lua. Where the C++ approach is already stated nearby, just cut.
4. **Glossary** rows stay only if the term appears on some page other than the glossary (checkable with grep). All seven removed-stack rows fail that test.
5. **Figures**: relabel to running-example service names, not language tags, so R7 does not have to redraw them. None of the five affected figures has a generator spec (I checked `gen_*.py` and `generate_example_diagrams.py`), so the edits are by hand: SVG `<text>`, the Excalidraw `text` and `originalText`, recomputed `width`/`x` for centred labels, the alt text in `_docs` and the matching alt in `diagrams.html`. Then a QA render with `rsvg-convert`. The "ghost Rust slot" is not used, because none of these figures has the ghost convention.
6. **Voice** as you listed it. In addition, "any language" and "polyglot" stay wherever they describe a property of a pattern (sidecar, registry, `verify.sh`), because those statements are true for a C++ reader too.

### Rejected alternatives
- Mechanical regex replace: the sites need judgement, and figures and the deck need their own tools.
- Keeping framework names as "background": it contradicts the C++-only page and keeps the grep noisy for ever.
- Relabelling the sidecar figure "C++ / Rust": it pre-empts R3's go/no-go; service names cost nothing to keep.
- Extending `voice-scan --patterns` for the guard: the scanner is vendored and blanks code fences, so it would miss the 16 fences.
- Extending `deck-denylist.json`: it only covers the deck text copies.

## Per-site table

`_docs/` file numbers are given as NN. Actions: keep, rewrite, cut, relabel.

### Chapters 01-06

| file:line | current | action | new wording or treatment |
|---|---|---|---|
| 01:151-153 | "…by hand and serves `/healthz` and `/readyz`; Spring Boot Actuator, SmallRye Health and ASP.NET Core health checks are the framework routes…" | rewrite | "The service writes the two handlers by hand and serves them at `/healthz` and `/readyz`, the paths the Deployment's probes name." |
| 02:78-79 | "FastAPI, Spring, and the others also emit an OpenAPI document automatically, which becomes the registered contract." | rewrite | "Drogon generates no OpenAPI document from its handlers, so the OpenAPI YAML is written first and registered as the contract, and the controller implements it." This matches the code comment at 02:53 and deck slide 265. |
| 03:91-92 | "HotChocolate ships one; Strawberry, the JVM servers, and the others have equivalents." | rewrite | "The C++ gateway keeps a per-request loader in cppgraphqlgen's `RequestState`: the query resolvers register the SKUs they return, and the first `stock` resolver makes one `GetStockBatch` call for all of them." Source: `examples/03-composition/cpp/README.md`. |
| 04:168-171 | "Frameworks such as Quarkus can hide the row… `debezium-quarkus-outbox`, which brings its own table layout; the example writes…" | cut clause | "…atomicity. The example writes a plain `outbox` row, so one table and one connector serve every service." |
| 05:172 (alt) | "Flink, with alternatives Kafka Streams and Spark Structured Streaming" | rewrite | "Flink, with alternatives an in-process librdkafka loop and Spark Structured Streaming". Same string in `diagrams.html:55`. |
| 05:180-181 | "lighter alternatives are Kafka Streams (JVM-only) and Spark Structured Streaming" | rewrite | "lighter alternatives are an in-process consumer loop on librdkafka (the kind **06 · Stream Processing** builds) and Spark Structured Streaming" |
| 05:381 (alt) | "Two pods, service A in Go and service B in Python…" | relabel | "Two pods, order-service and payment-service. In each, …" (rest unchanged, including "pure and polyglot"). Same string in `diagrams.html:61`. |
| 05:384-388 | "**Polyglot**: … any language … services in different languages integrate identically" | keep | This is a property of the pattern, not a removed language. |
| 05:408 | Dapr | keep | Infrastructure (rule 1). |
| 05:488-489 | "…machinery that the JVM stream-processing frameworks provide and that C++ assembles by hand:" | rewrite | "Maintaining a per-customer running total needs an embedded store plus a changelog. The C++ service builds both from parts it already has, an in-process map and the librdkafka producer:" |
| 05:494 (cpp comment) | `// no Kafka Streams in C++: keep a local store, mirror each write to a compacted topic` | rewrite | `// local state store; each write is mirrored to a compacted changelog topic` |
| 05:503-506 | "Kafka Streams (Spring, Quarkus), its .NET port Streamiz, Python's faust-streaming and Go's **goka** give you…" | rewrite | "Kafka Streams introduced this store-plus-changelog pair as its `KTable`. The C++ service keeps the store and mirrors each write to a compacted topic itself, which is more code for the identical pattern." This is the single canonical credit. |
| 06:42-44 | "Kafka Streams is the JVM route to the same aggregation." | cut | Delete the sentence. |
| 06:75-78 | "Libraries such as Kafka Streams, Streamiz, faust-streaming and goka give a window a changelog-backed store: kill the pod…" | rewrite | "A changelog-backed store (the state store and changelog pair from **05 · Event-Driven**) would let a window survive a pod kill, because the state rebuilds by replaying the changelog topic. The C++ code keeps…" Use the exact chapter title from the 05 front matter. |
| 06:101-110 | "Kafka's `processing.guarantee=exactly_once_v2` wraps…", then a yaml fence `# Kafka Streams config for exactly-once (JVM stacks)` | rewrite prose and fence | Prose: "Kafka transactions wrap the consume-transform-produce cycle: the producer writes the output records and the consumer's offsets in one transaction (`send_offsets_to_transaction`), so a crash either rolls back both or commits both." Fence becomes ```` ```properties ```` with `transactional.id=stream-processor-0` (stable per instance, implies idempotence), `isolation.level=read_committed`, `enable.auto.commit=false`, `# Requires: Kafka broker >= 2.5`. |
| 06:122-123 | "Kafka Streams, faust-streaming, and Streamiz support three other window types…" | rewrite | "Stream processors offer other window types, each suited to a different access pattern:" |
| 06:147-148 | "Kafka Streams handles this with a **grace period**: windows stay open…" | rewrite | "A **grace period** keeps a window open for an additional duration after its nominal close, accepting late events. The example sets no grace period, so it drops late records." Grounded in the 06 cpp README. |
| 06:155-156 | "in-process stream processing (Kafka Streams, faust-streaming, Streamiz, goka, the C++ loop…)" | rewrite | "in-process stream processing, such as the C++ loop in this chapter's example, works well for single-topic, bounded-state computations." |
| 06:202, 08:76 | "springing", `filters.network` | keep | False positives. |

### Chapter 12 and appendices

| file:line | current | action | new wording or treatment |
|---|---|---|---|
| 12:248-249 | "JVM services take the bulkhead from a resilience library (Resilience4j, SmallRye Fault Tolerance) and .NET from System.Threading.RateLimiting." | rewrite | "The bulkhead is service code: a counter per tenant and an RAII permit whose destructor gives the slot back on every exit path, including an exception or an early `co_return`." The Istio sentence stays. |
| 12:200 | Rego `:=` | keep | False positive. |
| 16:217-241 | **Bare C# and Go fences, outside any codetab** | rewrite (SUPERSEDED by repair round 1: block cut, prose only, count stays 58; R1b restores a tab) | One `{% include codetabs.html langs="C++" %}` with one `cpp` block of 20 lines or fewer: Drogon `WebSocketConnectionPtr`, a bounded `std::deque` per client with a drop-oldest branch and a disconnect branch. Confirm the close-code enum name against Drogon 1.9.13 headers. Follow the example's `ClientState` (`MAX_BUFFER = 100`, drop-oldest, doubles as the resume window) and run an lgtm-idiomatic-review pass. Codetab groups go from 58 to 59. |
| 16:244 | "The same pattern applies in any language:" | keep | Neutral. |
| 16:248-276 | SignalR section (including `ws.SendAsync`/`c.Write` at 250, "non-.NET clients" at 276) | **owner decision**; default is cut | (A, recommended) delete the section; the checklist already covers binary framing and the backplane. (B) Replace it with a neutral 3-sentence "framework real-time layer" paragraph that names no product. (C) Keep it, with allowlist entries. |
| 18:178-181 | "Spring Kafka, SmallRye Reactive Messaging express the policy declaratively; with `Confluent.Kafka`, `aiokafka` and `rdkafka++` you write the loop yourself" | rewrite | "With `rdkafka++` the service writes the loop itself, which makes the invariant explicit: the commit happens on *every* branch." |
| 21:185 (refs) | Kubernetes pod-lifecycle and preStop links | keep | Confirmed: no Quarkus or uvicorn left. |
| 22:47-48 | "(Kong, an Istio gateway, Spring Cloud Gateway)" | rewrite | "(Kong, an Istio gateway, Apache APISIX)" |
| 22:189 (alt) | "a rule engine (Drools, NRules or durable-rules, all forward chaining; Lua in C++)" | rewrite | "a rule engine (Lua rules run through sol2 in a sandboxed interpreter)". Same in `diagrams.html:137`. |
| 22:259 | "a forward-chaining rule engine (Drools, NRules, durable-rules, or Lua)" | rewrite | "The rule engine (Lua rules run through sol2, edited as a `.lua` file) evaluates the enriched fact and produces a `where_to` list, and a small dispatcher fans the input out to each destination." Drop "The shapes converge". |
| 24:46-47 | "(import-linter or modulegraph rules in Python; module-system or build-dependency rules on the JVM and .NET)" | rewrite | "(in C++, each module is a CMake library target whose internal include directory is PRIVATE, so another module cannot include it, plus a CI include check like the domain checks of **Appendix F**)" |
| 24:106 (alt) | "(nginx, Envoy, HAProxy, or YARP)" | rewrite | "(nginx, Envoy, or HAProxy)". Same in `diagrams.html:144`. `Orders.svc` stays: it reads as k8s DNS shorthand, as in 09 and 10. |
| 25:85-87 | "The platform frameworks supply this declaratively (Spring's `@Cacheable`, Quarkus's `@CacheResult`…, .NET HybridCache's `GetOrCreateAsync`); with the raw Redis clients you wrap it yourself." | rewrite | "…you need a cache layer that takes a loader. In C++ that layer is a small class template over redis++: the caller passes a loader, and `get()` runs it on a miss and stores the result with a TTL." |
| 25:135-136 | "The platform frameworks express it as `@CachePut` (Spring) or a direct `SetAsync` (FusionCache)." | rewrite | "In code it is two calls in order: the database write, then a redis++ `set` with the TTL." |
| 29:35 | SOAP / WSDL | cut | Used on no page. |
| 29:51 | MSDTC | cut | Unused; Windows only (my find). |
| 29:60 | MSMQ | cut | Unused. |
| 29:81 | DI / CDI (Jakarta) | cut | Unused. |
| 29:102 | AD / NTLM | cut | Unused. |
| 29:118 | ETW | cut | Unused (the only "hit" was inside "NETWORK" in 26 alt text). |
| 29:116 | MDC | cut (owner confirm) | Unused; it is a JVM-logging term. |

### Site shell, includes and examples

| file:line | current | action | new wording or treatment |
|---|---|---|---|
| `_includes/codetabs.html:11-30` | Usage comment shows six languages (R0 miss) | rewrite | Usage `langs="C++|Rust"` with ```` ```cpp ```` and ```` ```rust ```` blocks; "A single label (`langs="C++"`) renders one tab; validate_site.py allows C++ and Rust." |
| `assets/js/codetabs.js:7` | "a reader who picks ".NET" keeps seeing .NET" | rewrite | "a reader who picks Rust keeps seeing Rust everywhere" |
| `README.md:11` | sibling-repo link "which covers Spring Boot, Quarkus, .NET, Python, and Go" | keep (owner confirm) | The house rule allows a single sibling link; add an allowlist entry. |
| `_example_pages/prerequisites.md:146-151,236,270`; `examples/PREREQUISITES.md:142-147,232,267`; `examples/12-security/README.md:14`; `examples/24-monolith-to-microservices/README.md:12`; `examples/16-websockets/README.md:13,54-60`; `examples/16-websockets/verify.sh:28-37` and its heredocs | python3, host Python, Conan pip | keep | Host tooling. |
| `examples/22-l7-routing/cpp/router-service/README.md:12` | `collectgarbage` | keep | Lua API name. |
| `examples/28-newman/*` | JUnit XML | keep | Report format. |
| `examples/06-stream-processing/verify.sh:122-123` | "stream frameworks also put their own internal topics in the group (Faust reads its changelog without committing)" | rewrite comment | "the group also reads its repartition topic (stream-processor-by-merchant), so count lag on order.placed only." |
| `examples/21-graceful-shutdown/verify.sh:111-113,155-157` | "exit code is 0 (143 on the JVM)", regex `^\(0\|143\)$` | rewrite and tighten | Label "exit code is 0" and "docker stop: exit code is 0 (137 would mean SIGKILL)"; regex `^0$`. The C++ `main` returns 0 after `app().quit()`. Needs a local run (owner decision 7). |
| `examples/26-failure-modes/verify.sh:182-184` | "the libraries end the open period at slightly different moments… (Polly closes after one success, the others after two)" | rewrite comment | "Poll rather than wait a fixed time: the open period ends shortly after 10 s, and the breaker closes after 2 successful trial calls in half-open." |
| C++ source comments (outside the scope you gave): `03/cpp/gateway/src/stock_loader.hpp:57` ("like the Python gateway"), `06/cpp/stream-processor/src/main.cpp:4-5` ("mirrors the Go (goka) version"), `06/.../aggregation.hpp:154` ("Kafka Streams / Go versions"), `06/.../tests/aggregation_test.cpp:78` | removed-version references | **owner decision**; recommend rewrite | Restate each rule on its own terms. `aggregation.hpp:236` (`TimeWindows.ofSizeWithNoGrace`) stays as a semantic reference. Editing these rebuilds the 03 and 06 cpp legs in CI. |
| `examples/05-event-driven/k8s/{setup-profile.sh:61, verify-matrix.sh:26}` | quarkus-agent container label | keep | Host tooling; allowlist. |

### Figures

| figure | current label | action | new label |
|---|---|---|---|
| `05-sidecar` (.svg, .excalidraw) | "Pod: service A (Go)", "Pod: service B (Python)" | relabel | "Pod: order-service", "Pod: payment-service". Left-aligned, no geometry change. |
| `05-tools-landscape` | "alts: Kafka Streams (JVM)," / "Spark Structured Streaming" | relabel | "alts: librdkafka loop," / "Spark Structured Streaming". SVG anchor is middle at x=520; Excalidraw is left at x=380. Recompute width. |
| `12-bulkhead` | "…semaphore-bounded operations (Resilience4j, Polly, Istio per-destination pools)" | relabel | "…semaphore-bounded operations (an RAII permit per call, Istio per-destination pools)". Its alt has no names. |
| `22-business-rule-routing` | "Drools · NRules · durable-rules" / "Lua in C++" / "(forward chaining)" | relabel | "sol2 + Lua" / "rules in .lua files" / "(sandboxed interpreter)" |
| `24-proxy-step-zero` | "nginx / Envoy / HAProxy / YARP" | relabel | "nginx / Envoy / HAProxy" |

False positives, all keep: lowercase "go" in `04-saga`, `05-ecst-vs-notification`, `11-signals-in-depth`, `13-antipatterns-grid` and `21-per-workload`. The 50 example `architecture.svg` files are clean.

### Deck: `lgtm-presentation/text/Designing-Cloud-Native-APIs-Cpp.md`
Edit file `edits/…Cpp.fix10.json`. Every op is a `replace` with an exact `expect`; run it with `--dry-run` first.

| line | sldId | scope | find | replace with |
|---|---|---|---|---|
| 11 | 256 | notes | "Like its siblings (Python/FastAPI, Java/Quarkus, Spring Boot, .NET 10, Go), it carries the same five-service running example end to end" | "It carries the five-service running example end to end" |
| 58 | 258 | notes | "Same ordering as the Python/Quarkus/Spring/.NET decks. " | "" |
| 131 | 265 | slide | " the way FastAPI does" | "" |
| 137 | 265 | notes | "doesn't have the FastAPI-style 'free' generation:" | "has no generation from handler code:" (check the quote characters) |
| 591 | 294 | notes | "Compute lives in Flink (Java/Scala) — … None of these have native C++ alternatives we'd recommend over the JVM-based incumbents." | "Compute lives in Flink, run as its own platform service; the Stream Processing section frames this as 'stream processing as a pipeline'. Movement is operational tooling, not application code. C++ services reach all three over their wire protocols." |
| 617 | 297 | notes | "Flink (JVM)." | "Flink." |
| 694 | 300 | notes | "For Python or JVM services … dominates. Worth checking your specific Drogon image's" | "Check your Drogon image's" |
| 712 | 302 | notes | "written in Go, Java, or TypeScript. The workflow code itself lives in that polyglot worker;" | "built on one of Temporal's SDKs. The workflow code itself lives in that worker;" |
| 857 | 313 | notes | "(since C++ doesn't auto-generate it the way FastAPI does)" | "(Drogon generates no OpenAPI from handlers)" |
| 881 | 316 | notes | "Most teams turn on profiling … JVM or Python because the data is so much more directly actionable." | "Turn profiling on early in C++ services: with symbols, each sample maps straight to a source line." |
| 900 | 318 | slide | "Native auto-injection support for C++ is more limited than for JVM or Python;" | "The Operator has no C++ agent to inject;" |
| 901 | 318 | slide | "Less framework auto-coverage than Python; more deterministic." | "Every span is one you wrote, so the trace is deterministic." |
| 902 | 318 | slide | "Auto in C++ covers fewer frameworks than in Python/JVM," | "Auto-instrumentation in C++ covers few libraries," |
| 906 | 318 | notes, two ops | "Python and JVM have far more ready-made auto-instrumentation libraries; for C++," | "For C++," |
| 906 | 318 | notes | "is JVM/Python/Node-first; C++ services typically link" | "has no C++ agent; C++ services link" |
| 1045 | 327 | notes | "the Container and Code layers carry slightly different idioms than managed runtimes: minimal base images get even smaller (no JVM, no Python interpreter — a statically-linked C++ binary in distroless or scratch is realistic)," | "the Container layer gets a small image (a statically linked C++ binary needs no interpreter or language runtime, so distroless or scratch is realistic)," |
| 1081 | 330 | notes | "your C++ binary, your Java binary, your Python binary all get" | "every workload gets" |
| 1357 | 346 | notes | "the temptation profile is slightly different from Python or JVM. C++ developers reach for in-process shared state readily because it's cheap;" | "in-process shared state is cheap, so developers reach for it readily;" |
| 1370 | 347 | notes | "The universal ones come straight from the Python deck; the C++-specific one matters because C++ makes shared memory tempting in a way Python or JVM don't." | "The C++-specific one matters because C++ makes shared memory cheap and tempting." |
| 1422 | 351 | notes | the asyncpg/Pydantic sentence | "Two C++-specific entries: libpq, the PostgreSQL client library, and nlohmann::json. Serialisation and validation are separate concerns in C++: nlohmann::json does the deserialisation, and validation rides on top through JSON Schema or hand-rolled checks." |
| 1433 | 352 | notes | " & runtime row replacing the Python deck's WSGI/ASGI/GIL/venv row." | " and runtime row." |
| 1467 | 356 | notes | "JSON parse cost in C++ with nlohmann::json is competitive with Java/.NET but slower than protobuf by 5-10x for the same payload." | "JSON parsing with nlohmann::json runs 5-10x slower than protobuf for the same payload." |
| 1699 | 369 | notes | " (vs Python's few thousand)" | "" |
| 1793 | 376 | notes | "written in Go/Java/TS (since C++ has no first-class Temporal SDK)" | "built on a Temporal SDK (Temporal ships no C++ SDK)" |
| 2020 | 387 | notes | "is more verbose than Python but mechanically identical." | "is verbose but mechanical." |
| 2574 | 429 | slide | "Spring Cloud Gateway:" | "Apache APISIX:" |
| 2825 | 441 | slide | "the rules-engine ecosystem is thinner in C++ than in JVM/Python." | "few rule engines target C++." Option "(3) embed Python via pybind11" is owner decision 4; default keep, since it is a C++ library, with an allowlist entry. |
| 2829 | 441 | notes | "The Python deck uses durable-rules; for C++ services we recommend" | "For C++ services we recommend" |
| 3304 | 470 | notes | "Compared to Python's dynamic version, the C++ version forces you to declare the type but rewards you" | "The C++ version makes you declare the type and rewards you" |
| 4252 | 532 | notes | " for the JVM and .NET images" | "" |
| 1577 | 363 | code | "old clients read garbage" | keep (literal) |

Raster pictures in the deck could also contain removed names, and the text copy cannot show that: slides with `11c-event-tooling-landscape.png`, `105-security-bulkhead.png` and `84/85-appK-strangler-proxy*.png`. Inspect them with `deck_render.sh` (owner decision 6). I checked the pptx slide XML: none of the figure strings appear as text.

## Steps
Parallel executors own disjoint files.

| id | title | files (exclusive) | depends | group |
|---|---|---|---|---|
| S0 | Plan to disk and status flips | `_plans/r1-gc-prose-plan.md` (new: rule, this table, step table with status column, acceptance, owner decisions); `CLAUDE.md` (line 13 becomes "Live site: …/cloud-native-design-patterns-systems/"; line 25 R0 row status done, note "published 2026-12-30; ruleset active"; line 26 R1 row in progress pointing at the new plan; line 35-36 "The ruleset is applied after the first green run" becomes "The ruleset is active"; add the R1 plan to the Plans list); `_plans/r0-split-plan.md` (status line 3 "P1 done 2026-12-30"; P1 row status done; above the R1 handoff table "superseded by `_plans/r1-gc-prose-plan.md`"). Before flipping, confirm with `gh api repos/patterncatalyst/cloud-native-design-patterns-systems/rulesets` and the Pages URL returning 200. | — | 0 |
| A1 | Chapters 01-06 prose and alt text | `_docs/01,02,03,04,05,06` | S0 | A |
| A2 | Chapter 12 and appendices | `_docs/12,16,18,22,24,25,29`. The 16 code block goes through lgtm-idiomatic-review (C++23/Drogon). Waits for owner decision 1 or uses the default. | S0 | A |
| A3 | Includes, JS, example scripts and comments | `_includes/codetabs.html`, `assets/js/codetabs.js`, `examples/{06,21,26}/verify.sh`, plus the 4 C++ comment files if decision 3 is yes; run `scripts/verify-matrix.sh 21-graceful-shutdown/cpp` (plus `03-composition/cpp 06-stream-processing/cpp` if sources changed); shellcheck | S0 | A |
| A4 | Figures | `assets/diagrams/{05-sidecar,05-tools-landscape,12-bulkhead,22-business-rule-routing,24-proxy-step-zero}.{svg,excalidraw}`, `diagrams.html` (alts at 55, 61, 137, 144, copied byte for byte from this table); QA render to a temp dir outside the repo | S0 | A |
| A5 | Deck | `lgtm-presentation/edits/Designing-Cloud-Native-APIs-Cpp.fix10.json`, the `.pptx`, `lgtm-presentation/text/*.md` (via `deck_text.py --write`). Run `deck_edit.py --dry-run` first, in the S12 venv outside the repo. `deck_render.sh` and `deck_fit.py` on slides 265, 318, 429, 441 and the 4 raster slides. | S0 | A |
| A6 | CI guard | `scripts/validate_site.py` (new rule 10 removed-stack, rule 11 fence languages, `--self-test`), new `scripts/removed-stack.json`. Develop in report mode; it becomes a gate after A1-A5. | S0 | A |
| C1 | Docs of record | `CLAUDE.md` (Validate-before-commit gains rules 10 and 11 and the allowlist file; the `content-ok` row mentions the removed-stack check), `_plans/r1-gc-prose-plan.md` statuses. Annotate the rust-plan "59 groups" line as now true again. | A1-A6 | C |
| V1 | Opus validation | all acceptance criteria | C1 | D |
| P1 | PR | branch `release/r01`, title `docs(r1.0): rewrite GC-language prose for the C++ edition`; the three checks green; squash. | V1 | E |

## CI guard: recommend yes

Your "automation over advisory" rule applies here: R0's hand grep missed 2 fences, 4 figures and about 10 names. The guard runs inside `content-ok` at no extra CI cost.

**Rule 10 (removed-stack)**
- Config file `scripts/removed-stack.json`: `{"terms":[{id, regex, flags?}], "allow":[{path (fnmatch glob), line (regex), why}]}`.
- Terms, case-sensitive unless marked:
  - `\bSpring\b`, `Quarkus`(i), `SmallRye`(i)
  - `(?<![\w.])\.NET\b`, `\bdotnet\b`, `C#`, `ASP\.NET`, `SignalR`
  - `FastAPI`, `Strawberry`, `HotChocolate`, `\bpython\b`(i) (does not match `python3`), `\bgolang\b`, `\bGo\b`
  - `\bJVM\b`, `\bCLR\b`, `garbage[- ]collect`(i), `virtual threads?`(i)
  - `Jakarta`, `\bCDI\b`, `Streamiz`, `\bfaust\b`(i), `\bgoka\b`
  - `Resilience4j`, `\bPolly\b`, `HybridCache`, `FusionCache`
  - `Drools`, `NRules`, `durable-rules`, `\bYARP\b`
  - `Confluent\.Kafka`, `aiokafka`, `asyncpg`, `Pydantic`
  - `\bJava\b`, `Kotlin`, `Blazor`, `Kafka Streams`
- **Scan set**: `_docs`, `_parts`, `_example_pages`, `_includes`, `_layouts`, `index.html`, `README.md`, `diagrams.html`, `bibliography.md`, `assets/js/*.js`, `assets/diagrams/*.svg`, the Excalidraw `text` and `originalText` values (parsed as JSON), `examples/**/*.md`, `examples/**/verify.sh`, `examples/**/k8s/*.sh`, `examples/**/cpp/**/*.{cpp,hpp,h}` (if decision 3 is yes), and `lgtm-presentation/text/*.md`. **Code fences are scanned too.** `_plans` is excluded.
- Allowlist entries match by line content, not line number, so they survive drift. **An allow entry that matches nothing is an error**, which keeps the list tight.
- Starting allowlist:
  - `host Python` in both prerequisites files
  - `Python 3 with` and ``Python `websockets` `` (16 README and verify.sh)
  - the README sibling link
  - `Kafka Streams introduced` (05)
  - `TimeWindows` (aggregation.hpp)
  - `quarkus-agent` (k8s scripts)
  - `pybind11` (deck, if kept)

**Rule 11 (fence languages)**: info strings in `_docs`, `_parts`, `_example_pages` and `examples/**/*.md` must be one of {cpp, rust, bash, sh, yaml, json, proto, graphql, lua, http, properties, sql, text, toml, dockerfile, empty}. This would have caught 16:219 and 16:231.

**`--self-test`**: fixed positive and negative strings. "Spring Boot" and "in Go" must hit; "springing", "filters.network", "python3", "go deep" and "read garbage" must not.

## Acceptance criteria

1. `python3 scripts/validate_site.py` prints `validate_site: 38 files, 0 error(s), 0 warning(s)` with rules 10 and 11 active, and `python3 scripts/validate_site.py --self-test` exits 0.
2. Independent grep, which should print only the allowlisted lines (README:11, the host-Python lines, 05 "Kafka Streams introduced", quarkus-agent):
   `P='spring|quarkus|smallrye|(?<![\w.])\.NET\b|dotnet|C#|asp\.net|signalr|fastapi|strawberry|hotchocolate|\bpython\b|golang|JVM|\bCLR\b|garbage[- ]collect|virtual thread|jakarta|\bCDI\b|streamiz|faust|goka|resilience4j|\bpolly\b|hybridcache|fusioncache|drools|nrules|durable-rules|\byarp\b|aiokafka|confluent\.kafka'; { grep -rnPi "$P" _docs _parts _example_pages _includes _layouts index.html README.md diagrams.html assets/js assets/diagrams lgtm-presentation/text --include='*' ; grep -rnPi "$P" examples --include='*.md' --include='verify.sh'; grep -rnP '\bGo\b' _docs _includes assets/diagrams lgtm-presentation/text examples --include='*.md' --include='*.svg' --include='*.excalidraw' --include='verify.sh'; } | grep -v springing`
3. `grep -rnE '^\s*```(csharp|cs|go|python|py|java|kotlin)\b' _docs _parts _example_pages examples --include='*.md'` prints nothing.
4. `grep -rhoE 'include codetabs.html langs="[^"]*"' _docs | sort | uniq -c` prints `59 include codetabs.html langs="C++"`, and `python3 scripts/codetabs_filter.py --check` exits 0.
5. Alt parity loop prints 5 lines ending "ok": `for f in 05-sidecar 05-tools-landscape 12-bulkhead 22-business-rule-routing 24-proxy-step-zero; do a=$(grep -h -A2 "file=\"$f\"" _docs/*.md | grep -oP 'alt="\K[^"]+'); b=$(grep -oP "file=\"$f\" alt=\"\K[^\"]+" diagrams.html); [ "$a" = "$b" ] && echo "$f ok" || echo "$f DIFF"; done`
6. A Python one-liner over the 5 `.excalidraw` files shows `text == originalText` for every text element. Each SVG renders with `rsvg-convert` with no label outside its box (visual check).
7. Glossary: `grep -cE '^\| (SOAP|MSDTC|MSMQ|DI / CDI|AD / NTLM|ETW|MDC) ' _docs/29-glossary.md` prints `0`.
8. `scripts/voice-scan.sh` prints `voice scan: 0 ban-tier hits`. Watch tier is reviewed with `scripts/voice-scan.sh --tier all --hits all <changed files>`. The new text has no em dashes.
9. `python3 scripts/deck_text.py --check` passes. `deck_fit.py` reports no overflow on slides 265, 318, 429 and 441.
10. `scripts/verify-matrix.sh 21-graceful-shutdown/cpp` gives PASS 17/17 with the `^0$` check (plus 03 and 06 PASS if C++ comments changed). `shellcheck` is clean on the 3 changed `verify.sh` files.
11. `bundle exec jekyll build --baseurl /cloud-native-design-patterns-systems` exits 0. Spot-check: 16 shows one C++ tab in the backpressure section, 05 shows the relabelled sidecar, 06 the new properties fence.
12. `grep -n 'not yet published' CLAUDE.md` prints nothing; the R0 row says done and R1 says in progress; `grep -E '^\| P1 .*\| done \|$' _plans/r0-split-plan.md` matches.
13. `~/.claude/skills/lgtm-host-scrub/scripts/host_ids.py check` reports 0 hits.

## Risks

1. **Deck `replace` counts**: run splits, curly quotes and the existing em dashes inside find strings (D15, 591) can break exact matching. Run `--dry-run` per op and fix the find strings from its diff.
2. **Raster figures in the deck** may show Resilience4j, YARP or "Kafka Streams (JVM)". There is no generator, so a fix needs a new PNG plus `replace_picture`. Inspect before deciding.
3. **Figure overflow** after relabelling: centred labels need recomputed Excalidraw `x`/`width`. Check the QA render.
4. **Alt drift** between `_docs` (A1, A2) and `diagrams.html` (A4) under parallel edits: the table gives exact strings and criterion 5 checks them.
5. **Tightening 21 to `^0$`** changes behaviour. CI only shellchecks `verify.sh` changes (`ci_changed_projects.py` puts them in `scripts`), so the local run is the proof.
6. **Guard false positives** (a sentence starting with "Go", for example) cause allowlist churn. Content-matched entries and the stale-entry error keep that small.
7. **The new 16 C++ block** must not claim a bounded-send API Drogon lacks. Keep it faithful to the example's `ClientState` deque and confirm the close-code enum name.
8. **Losing reader cues**: with Kafka Streams cut everywhere except one credit, 06 must still say clearly what the C++ loop gives up (no changelog store). The 06:75 rewrite does that.
9. (Superseded by repair round 1: the count stays 58 until R1b.) **The codetab count goes from 58 to 59.** R0's acceptance said 58, but that is a historical record; R7 tooling counts groups dynamically.

## Owner decisions needed

1. **16 SignalR section**: cut (recommended), neutral paragraph, or keep.
2. **Canonical Kafka Streams credit**: one line in 05 (recommended), or none.
3. **C++ source comments** naming the Go, Python and Kafka Streams versions (03, 06): fix in R1 (recommended; rebuilds 2 cpp legs) or defer to R3.
4. **Deck slide 441**: keep "(3) embed Python via pybind11" (recommended, since pybind11 is a C++ library) or replace it.
5. **README:11** sibling link with its language list: keep (recommended) or shorten to the link alone.
6. **Deck raster images** that turn out to carry removed names: replace in R1, or accept until R9 rebuilds the decks.
7. **Tighten 21 `verify.sh` exit check to `^0$`**: recommended.
8. **MDC glossary row**: drop (recommended).

Outside R1 scope: deck slide 2566 notes contain "(next-slide content)". The validator's `next\s+slide` misses the hyphenated form; it is worth a follow-up.

