# R1b plan: protobuf WebSockets in example 16

Status: **APPROVED 2026-12-31**; S0, B1, B2, V1, C1, F1, D1, K1 and R1 done, VAL done (two validation rounds, all findings fixed; deck fix14 and fix15), code review and PR next; all eight owner decisions at their recommendations (shared proto + CI example-root context; protobuf 7.36.2 in 16; grpcio-tools client with raw-byte check; same-pod resume; binary only; deck fix13 now; Figure C.6 + regenerated architecture figure; limits 16/256/10 s/4 KiB). Planned against release/r01 content; branch `release/r01b` from main after R1 (PR #1) merges, then commit this file (S0). Paths are relative to the repo root.


I read CLAUDE.md, `_plans/r1-gc-prose-plan.md`, `_docs/16-appendix-c-websockets.md`, all of `examples/16-websockets/`, `scripts/ci_changed_projects.py`, `.github/workflows/examples.yml`, `scripts/removed-stack.json`, the WebSocket deck slides (sldId 367 to 374) and example 27 (the only protobuf example without gRPC). Nothing was edited. Today's baseline: 58 codetab groups, `validate_site: 38 files, 0 error(s)`, `voice scan: 0 ban-tier hits`, and the 16 lock is unique (21 distinct locks).

Five findings change the plan:
- **CI can't build a shared proto directory today.** `cpp_context()` only returns the service directory or its parent `cpp/`. A proto in `examples/16-websockets/proto/` means CI must use the example root as the build context.
- **The deck contradicts the appendix.** Slide 372 numbers the Envelope fields `type=2, payload=3, seq=4`; Appendix C uses `seq=2, type=3, payload=4`. This is a correctness fault, so the deck should be fixed in R1b.
- **The protobuf 6.33.5 hold doesn't bind example 16.** Its reason is "grpc is below 7", and 16 has no gRPC. ConanCenter's newest protobuf is 7.36.2 (upstream 7.37.1). The protobuf recipe caps abseil at 20260107.1, although abseil 20260817.0 exists.
- **The `/send` handler blocks an event-loop thread.** It calls the synchronous redis++ `publish`. It also delivers locally and then filters its own pod out of the subscriber, which gives two delivery paths.
- **The host Python is 3.15.3.** Every candidate wheel has cp315 builds: websockets 17.4, protobuf 7.37.1 (abi3), grpcio-tools 1.86.1 and grpcio 1.86.1. grpcio-tools requires `protobuf>=7.35.1,<8`.

## Approach

**Wire contract** (shared by C++ now and Rust in R7, written down in the 16 README):
- **`examples/16-websockets/proto/envelope.proto`** (`syntax = "proto3"; package cndp.ws.v1;`):
  - `Envelope { uint32 version = 1; uint64 seq = 2; string type = 3; bytes payload = 4; }`, exactly as Appendix C has it.
  - Payload messages: `Hello { DeliveryMode mode = 1; }`, `Welcome { string session_id = 1; string resume_token = 2; string pod = 3; uint32 replayed = 4; }`, `Resume { string session_id = 1; string resume_token = 2; uint64 last_acked_seq = 3; }`, `Subscribe { string group = 1; }`, `Unsubscribe { string group = 1; }`, `Ack { uint64 seq = 1; }`, `Ping {}`, `Pong { string pod = 1; }`, `Notice { string group = 1; string text = 2; string origin_pod = 3; }`, `Error { string reason = 1; }`.
  - `enum DeliveryMode { DELIVERY_MODE_UNSPECIFIED = 0; MUST_DELIVER = 1; LIVE_FEED = 2; }`. Unspecified is treated as must-deliver.
- **`proto/backplane.proto`**: `Fanout { string group = 1; string type = 2; bytes payload = 3; string origin_pod = 4; }`. This is the pod-to-pod message, kept apart from the client wire.
- **`Envelope.type` is the payload's protobuf message name** (`M::descriptor()->name()` in C++; prost `Name::NAME` in R7).
- **Only group deliveries are numbered.** They take `seq >= 1` and enter the window. Control replies (Welcome, Pong, Error) carry `seq = 0` and are not retained.
- **Handshake:** connect to `/ws/<client_id>`. The first frame must be `Hello` (new session) or `Resume`. Anything else gets an `Error` and a close with 1008. Tokens go in a frame, not the URL, so they stay out of access logs.
- **Groups:** every session joins `client:<id>` automatically, so a direct send is just a group send (one fan-out path). The REST API is `POST /send?group=<g>&message=<text>` or `?target=<client_id>`. It publishes one `Fanout` to Redis channel `ws:fanout`, and every pod, the sender included, delivers from its subscriber. `GET /info` returns JSON: pod, sessions (id, mode, attached, groups, unacked, skipped).
- **Type dispatch:** a registry `std::unordered_map<std::string, Handler>` built with `typed<M>(fn)`, which parses the payload into `M` and replies `Error` on a parse failure. An unknown type or a `version != 1` gets an `Error` reply and the connection stays open. A text frame is closed with 1003 (`CloseCode::kInvalidMessage`), so the server speaks binary only.
- **Ack window:**
  - `ACK_WINDOW` (default 16) bounds the frames sent but not yet acked.
  - When the window is full, a must-deliver session appends the frame to its retained window and is then closed with 1008 (`kViolation`, reason "ack window full") and detached. It can resume.
  - A full live-feed session skips the update. The skipped update gets no seq, so the client's seq stays gap-free, and `skipped` is incremented.
  - `Ack{seq}` trims everything up to and including `seq`.
- **Resume:**
  - A detached must-deliver session keeps its window for `SESSION_TTL_SECONDS` (compose: 10), capped at `RETAIN_FRAMES` (256).
  - `Resume` checks the token and replays the frames after `last_acked_seq` (anything at or below it counts as acked). It is refused with `Error` plus a close with 1008 if the token is wrong, the session has expired, the retention cap overflowed, or `last_acked_seq` is older than the oldest retained frame.
  - A live-feed session is discarded on disconnect.
  - A reaper runs on `app().getLoop()->runEvery(1.0, ...)`.
- **Heartbeat:** `conn->setPingMessage("", 10s)`.

**C++ layout (C++23, Drogon idioms):**
- `src/session_hub.{hpp,cpp}` holds sessions, groups, window, replay and TTL as plain C++ with no Drogon types. A `Link` struct with `send_binary` and `close(code, reason)` callbacks keeps the hub unit-testable and makes it map onto a Rust trait.
- Sends happen under the hub mutex, so seq order matches wire order; Drogon's `send` is non-blocking. Closes are collected and run after unlock, to avoid re-entering the mutex.
- `src/main.cpp` holds the Drogon wiring: a `WsCtrl` binary-only handler with registry dispatch, and `/send` as a coroutine handler that hops to a dedicated `trantor::EventLoopThread` with `co_await drogon::queueInLoopCoro(...)` for the redis++ `publish`, so no event-loop thread blocks.
- The subscriber becomes a `std::jthread` with a `stop_token`. The custom `std::signal` handlers go, because Drogon's `run()` already owns SIGTERM and SIGINT.
- Logging uses `LOG_*`. JSON stays only for `/healthz` and `/info`.
- `tests/session_hub_test.cpp` follows the dependency-free CHECK style of example 06 and runs under ctest in the image build.

**Build:**
- The conanfile adds `requires("protobuf/7.36.2")` plus `tool_requires("protobuf/7.36.2")`. The recipe's `protobuf-conan-protoc-target.cmake` finds the build-context protoc through CMakeToolchain's program path.
- CMake: `find_package(protobuf CONFIG REQUIRED)`, then `protobuf_generate(TARGET ws-server PROTOS ${PROTO_DIR}/envelope.proto ${PROTO_DIR}/backplane.proto IMPORT_DIRS ${PROTO_DIR} PROTOC_OUT_DIR ${CMAKE_CURRENT_BINARY_DIR}/gen)`. `PROTO_DIR` is a cache variable that defaults to `${CMAKE_CURRENT_SOURCE_DIR}/../../proto`.
- The lock is extended with `conan lock create . --lockfile=conan.lock --lockfile-partial --lockfile-out=conan.lock -s build_type=Release -s compiler.cppstd=23`, run inside the builder image against the `cndp-conan2` cache.
- Compose: `context: ..`, `dockerfile: cpp/ws-server/Containerfile`. The Containerfile copies `cpp/ws-server/{conanfile.py,conan.lock}`, then `proto/`, `cpp/ws-server/CMakeLists.txt`, `src/` and `tests/`.

**Test client:**
- verify.sh always uses the venv `~/.cache/cndp-verify/venv`, with a `.cndp-pins` stamp so a pin bump reinstalls. The host-Python shortcut is dropped because it would hide the pins.
- Pins: `websockets==17.4 protobuf==7.37.1 grpcio-tools==1.86.1 grpcio==1.86.1`. aiohttp is dropped in favour of stdlib `urllib` through `asyncio.to_thread`.
- On each run, `python -m grpc_tools.protoc -I proto --python_out=$GEN` compiles the same `envelope.proto` into a `mktemp -d` directory (removed by `trap`). A single client program, written from a heredoc into `$GEN/wsclient.py`, runs one scenario per check. Keeping it in a heredoc leaves no `.py` file in examples/.
- One check compares raw bytes against the documented field numbers, so the codegen can't hide a renumbering.

**Rejected alternatives:**
- Keeping JSON text frames next to binary: two protocols to test, and R7 would have to port both.
- Socket.IO or another framework layer: Socket.IO has no maintained C++ server, and Rust has no maintained SignalR server.
- A hand-written varint codec in verify.sh: a fourth copy of the schema (proto, C++ gen, prost, codec) that grows with every message.
- `protoc` generated with grpcio-tools but no raw-byte check: a renumbering would still pass while the appendix went wrong.
- Drogon's `nosql::RedisClient`: the locked stack names sw/redis++, and it would need drogon rebuilt `with_redis`.
- Resume state in a Redis stream (resume on any pod): more moving parts. Offered as owner decision 4.
- A Drogon bounded send queue: no such API exists; the application's window is the bound.
- `add_custom_command` codegen as in 27: `protobuf_generate` ships in the Conan package, is shorter and tracks dependencies. There is no gRPC plugin to wire.
- Compose `additional_contexts` for the proto: CI's `build-push-action` never reads compose.
- The proto under `cpp/ws-server/proto/`: R7 would reach into `cpp/` or move the file.
- Holding protobuf 6.33.5 in 16: its hold reason doesn't apply here (owner decision 2).

## Steps

| id | title | files (exclusive) | depends | parallel group |
|---|---|---|---|---|
| S0 | Plan to disk, status flips | new `_plans/r1b-websockets-protobuf-plan.md` (this plan plus a step table with status); `CLAUDE.md` R1b row set to "in progress" with a pointer to the plan; the R1 plan status line points to the new plan | R1 merged, branch `release/r01b` from main | 0 |
| B1 | Build plumbing | `examples/16-websockets/proto/{envelope,backplane}.proto` (new); `cpp/ws-server/{conanfile.py,conan.lock,CMakeLists.txt,Containerfile}`; `cpp/compose.yaml` (context `..`, dockerfile path, env `ACK_WINDOW=16`, `RETAIN_FRAMES=256`, `SESSION_TTL_SECONDS=10`; healthcheck unchanged). After the lock is regenerated, confirm the Drogon names in the cached header: `grep -n 'kViolation\|kInvalidMessage\|void shutdown\|setPingMessage' $(find /root/.conan2 -name WebSocketConnection.h)` and `grep -n queueInLoopCoro .../drogon/utils/coroutine.h` | S0 | A |
| B2 | Server code | `cpp/ws-server/src/{main.cpp,session_hub.hpp,session_hub.cpp}`, `cpp/ws-server/tests/session_hub_test.cpp`. B1 owns CMakeLists and declares the test target. Finish with an lgtm-idiomatic-review pass (C++23/Drogon) before D1 copies any code | B1 (same executor, sequential) | A |
| C1 | CI build context | `scripts/ci_changed_projects.py`: `cpp_context()` gains a rule. When the Containerfile has `^COPY ... <lang>/<svc>/`, the context is the example root (`d.parent.parent`); update the docstring. `.github/workflows/examples.yml`: the comment at lines 98-100 only. Both files trigger a run of every project | S0 | A |
| V1 | verify.sh and host-tooling text | `examples/16-websockets/verify.sh` (rewrite, 20 checks below); `scripts/removed-stack.json` (re-match or delete the 16 verify.sh and README entries and the two prerequisites entries; write new lines with `python3`/`venv` and without the bare word to need fewer entries); `examples/PREREQUISITES.md` and `_example_pages/prerequisites.md` (same sentence, new packages, no "when the host Python lacks them"); `examples/16-websockets/README.md` (wire contract, limits, Drive it with curl `/send` and `/info`, Verify, a "What it shows" row for groups, window and resume) | B1 (proto fixed); runs against B2 | A (after B1) |
| F1 | Figures | new `scripts/gen_16_diagrams.py`, which emits `assets/diagrams/16-ws-ack-window.{svg,excalidraw}`. Content: frames seq 1..16 in flight, an acked pointer, an amber full-window marker, and two branches: "must-deliver: close 1008, retain for resume (10 s, 256 frames)" and "live feed: skip, no seq". Update `gen_16()` in `scripts/generate_example_diagrams.py` (Envelope binary frames, `ws:fanout`, groups) and run only that function (`cd scripts && python3 -c 'import generate_example_diagrams as g; g.gen_16()'`), so the other 19 example figures don't churn from new seeds. QA render with `rsvg-convert` to a temp dir outside the repo | S0 | A |
| D1 | Appendix C | `_docs/16-appendix-c-websockets.md`, `diagrams.html` (add the C.6 line, alt byte-identical to the doc). Edits listed after this table | B2, F1 | B |
| K1 | Deck fix13 | `lgtm-presentation/edits/Designing-Cloud-Native-APIs-Cpp.fix13.json`, the `.pptx`, `lgtm-presentation/text/*.md` (via `deck_text.py --write`), `lgtm-presentation/BUILD.md` (fix13 entry). Ops: `set_code` on sldId 372 (the proto from the example plus its real send function, at most about 22 lines); `replace` in the 373 notes (the "ring buffer of the last N frames" sentence becomes the ack window plus retained window, resume token and last acked seq); optionally a `replace` on the 374 checklist bullet to add "bound unacked frames per connection". `--dry-run` first, then `deck_render.sh` and `deck_fit.py` on 372 to 374 | B2 | B (parallel with D1) |
| R1 | Records | `_plans/verification-log.md` (16 entry: 20/20 with C++ on Docker Engine, date); `_plans/rust-plan.md` (line 36: 59 groups; line 72: prost and prost-build from `examples/16-websockets/proto/`); `CLAUDE.md` (held-back list: "protobuf 7.36.2 in 16, the ConanCenter newest, upstream 7.37.1; abseil 20260107.1 capped by the protobuf recipe; 6.33.5 stays for the gRPC examples"; R1b row); R1b plan statuses | D1, K1, V1, C1 | C |
| VAL | Opus validation | every acceptance criterion | R1 | D |
| P | PR | `feat(r1b): protobuf envelopes, groups, ack window and resume in example 16`; three checks green; squash-merge | VAL | E |

B1/B2, C1 and F1 touch disjoint files and can run in parallel. V1 can start once the proto lands in B1. D1 and K1 run in parallel after B2.

**D1 edits to Appendix C (voice rules apply; no "R1b" on the page):**
- Line 18: "Look at the connection registry in every one" becomes "Look at its connection registry".
- The protobuf section's `proto` fence is replaced by the Envelope copied verbatim from the proto file, with `syntax` and `package`. The send tab becomes the example's encode-and-send function. The receive tab becomes the registry plus dispatch from `main.cpp` (at most 20 lines each).
- A new `### Groups` subsection after the receive tab: prose plus a `proto` fence for Subscribe, Unsubscribe and Notice. This is not a codetab.
- In "Backpressure in practice", the "today" paragraph is replaced with the example's actual behaviour. Add one `{% include codetabs.html langs="C++" %}` with the hub's window decision from `session_hub.cpp` (at most 25 lines; this is the 59th group). Add Figure C.6 `16-ws-ack-window`, which comes last in the page, so nothing is renumbered.
- A new subsection on resume in the example: Hello or Resume as the first frame, the token, TTL and retention cap. State that the example keeps the window in pod memory, so its resume goes back to the same pod, and that a Redis stream keyed by seq extends this to any pod. One sentence in the Failover section points to the concept.
- The performance-table row and the checklist bullet move from "send buffer" to "unacknowledged frames per connection".
- "Build, run, observe" is rewritten for compose and the 20 checks, and the Deployment scale-down sentence goes.
- No em dashes and no "X, not Y" kickers in new text; guard `{{` in C++ with `{% raw %}`.

**verify.sh checks, exact names:**
1. `ws-pod-1 healthz`
2. `ws-pod-2 healthz`
3. `handshake: Welcome arrives in a binary frame (opcode 0x2)`
4. `envelope: Welcome decodes with version 1, seq 0, type Welcome, session id and resume token`
5. `envelope: wire bytes carry fields 1-4 in the documented numbering`
6. `type dispatch: Ping answered with Pong from ws-pod-1`
7. `type dispatch: unknown type answered with Error, connection stays open`
8. `type dispatch: envelope version 2 answered with Error`
9. `text frame refused with close code 1003`
10. `backplane: direct send via ws-pod-2 reaches its client on ws-pod-1`
11. `groups: message to order-99 via ws-pod-2 reaches members on both pods`
12. `groups: non-member and unsubscribed client receive nothing`
13. `seq: a burst of 5 is monotonic and gap-free`
14. `ack window: must-deliver client closed with 1008 after 16 unacked frames`
15. `ack window: live-feed client skips past the window and stays open`
16. `ack window: acking frees the window (next update arrives as seq 17)`
17. `resume: clean reconnect replays exactly seqs 4,5, then live seq 6`
18. `resume: after the 1008 close, last_acked 10 replays exactly seqs 11..17`
19. `resume: wrong resume token refused`
20. `resume: refused after the 10 s retention period`

A Ping/Pong round trip after Subscribe or Unsubscribe acts as an ordering barrier. "Receives nothing" means a 1.5 s timeout.

## Acceptance criteria

1. `scripts/verify-matrix.sh 16-websockets/cpp` prints `16-websockets/cpp  PASS ... 20 passed, 0 failed`, and the summary line is `PASS=1`.
2. The image build log shows the session_hub ctest passing: `100% tests passed`.
3. `python3 scripts/validate_site.py` prints `validate_site: 38 files, 0 error(s), 0 warning(s)`, and `--self-test` exits 0. No stale allow entries.
4. `scripts/voice-scan.sh` prints `voice scan: 0 ban-tier hits`. A watch-tier review with `--tier all --hits all` covers the changed `.md` and `.svg` files.
5. `grep -rhoE 'include codetabs.html langs="[^"]*"' _docs | sort | uniq -c` prints `59 include codetabs.html langs="C++"`, and `python3 scripts/codetabs_filter.py --check` exits 0.
6. `python3 scripts/deck_text.py --check` exits 0. `deck_fit.py` reports no overflow on 372 to 374. The slide-372 field numbers match the proto: `grep -A6 'message Envelope' lgtm-presentation/text/Designing-Cloud-Native-APIs-Cpp.md` shows `seq = 2`, `type = 3`, `payload = 4`.
7. `python3 scripts/ci_changed_projects.py cpp-context examples/16-websockets/cpp/ws-server` prints `examples/16-websockets`. For `examples/02-communications/cpp/order-service` it still prints `examples/02-communications/cpp`, and for `examples/27-feature-flags/cpp/flag-service` it prints that directory. `--files examples/16-websockets/proto/envelope.proto` selects `examples/16-websockets/cpp/ws-server`.
8. `(cd examples/16-websockets/cpp && docker compose config -q)` exits 0, and `shellcheck examples/16-websockets/verify.sh` is clean.
9. The lock only gains entries: `git diff -U0 origin/main -- examples/16-websockets/cpp/ws-server/conan.lock | grep '^-[^-]'` prints nothing, and `grep -c 'protobuf/7.36.2' .../conan.lock` prints 2 (requires and build_requires).
10. The doc's Envelope fence matches the proto file: compare the `message Envelope {...}` blocks of `_docs/16-...md` and `proto/envelope.proto` with whitespace normalised; the diff is empty. Every code line of the backpressure tab appears in `session_hub.cpp` (`grep -F` each non-blank, non-comment line).
11. Figure parity: both `16-ws-ack-window` files exist, Excalidraw `text == originalText` for every element, the alt in the doc and in `diagrams.html` is byte-identical, and the captions run C.1 to C.6 in order.
12. `bundle exec jekyll build --baseurl /cloud-native-design-patterns-systems` exits 0.
13. `~/.claude/skills/lgtm-host-scrub/scripts/host_ids.py check` reports 0 hits.
14. CI: all three required checks are green on the PR. Every one of the 32 cpp legs runs once because of C1.

## Risks

1. **The new protobuf major plus abseil add build time and cache size.** Detect with the 16 leg duration against the 120 min timeout, and with the "built packages left" and `du` lines in the prune step. The expected entry is about 130 MB, in line with the largest today; the count of distinct locks stays 21.
2. **tool_requires plus requires might pull two protoc builds, or none gets found.** Detect with the `conan install` graph output and a CMake configure message showing the `Protobuf_PROTOC_EXECUTABLE` path.
3. **Drogon API names may differ in 1.9.13** (`CloseCode::kViolation` and `kInvalidMessage`, `shutdown(code, reason)`, `queueInLoopCoro`). Detect with the header grep in B1, then compile.
4. **Lock or deadlock and ordering bugs.** A close under the hub mutex can re-enter it; sends outside the mutex can reorder seqs. Detect with checks 13 and 17 and a `-fsanitize=thread` local build of the unit test.
5. **verify.sh timing flakiness** in the no-receive and TTL checks. Detect with three back-to-back `verify-matrix` runs; Ping barriers and fixed timeouts keep it deterministic.
6. **Python gencode and runtime mismatch** (grpcio-tools' bundled protoc newer than protobuf 7.37.1). Detect on the first verify run (`ValidateProtobufRuntimeVersion` error).
7. **Rule-10 allow entries go stale** when verify.sh or the prerequisites text is reworded. Detect with `validate_site.py`.
8. **The C1 change selects everything**, so an unrelated flaky leg can block the PR. Detect from the CI matrix, and re-run single legs.
9. **Prose can drift from the example** (16, 10 s, 256, the same-pod resume limit). Detect with criterion 10 and a validator read of the compose env against the page.
10. **Deck code overflow, or `{{` in the C++ tab.** Detect with `deck_fit.py` and the validator's raw-guard rule.
11. **A frame-size hazard on a raised window.** Retention is bounded by frame count, not bytes, and Notice text is client-controlled through `/send`. Cap `message` length in `/send` (for example 4 KiB, returning 413) and say so in the README.

## Owner decisions needed

1. **Proto location and CI context:** a shared `examples/16-websockets/proto/` plus the `cpp_context` example-root rule now, accepting one run of every project. **Recommended**, since R3 and R7 change the CI files anyway and Rust needs the same context. The alternative is `cpp/ws-server/proto/` now, moved in R7.
2. **protobuf for 16:** 7.36.2, the ConanCenter newest under the newest-GA rule; abseil 20260107.1 is capped by the recipe. **Recommended**, with the hold recorded. The alternative is 6.33.5 everywhere, for one protobuf in the book.
3. **Test client:** grpcio-tools codegen from the shared proto plus the raw-byte field check, with pins websockets 17.4, protobuf 7.37.1, grpcio-tools 1.86.1 and grpcio 1.86.1; aiohttp dropped in favour of urllib. **Recommended.** The alternative is a hand-written codec with no new pins.
4. **Resume scope:** same-pod retention in pod memory, with the page saying a Redis stream extends it to any pod. **Recommended.** The alternative is a Redis-stream window with cross-pod resume and a 21st check (scale one pod down).
5. **JSON text protocol:** replace it with binary only; text frames are closed with 1003, and the old 6 checks are folded into the 20. **Recommended.**
6. **Deck:** fix13 now (372 code, 373 notes, optionally the 374 bullet). **Recommended**, because the field numbers currently contradict the appendix. The alternative is deferring to the deck rebuild.
7. **Figures:** a new Figure C.6 `16-ws-ack-window`, plus a regenerated example `architecture.svg`. **Recommended.** No groups figure, which keeps the captions in order without renumbering.
8. **Limits in compose:** `ACK_WINDOW=16`, `RETAIN_FRAMES=256`, `SESSION_TTL_SECONDS=10`, and a 4 KiB cap on `/send` messages. **Recommended.**

## Handoff notes (2026-12-31)

- F1 done. D1 uses this alt text byte for byte in `_docs/16` and `diagrams.html` for `16-ws-ack-window`:
  "Diagram of the ack window for one client: frames with seq 1 to 16 are in flight and none is acked, so the window is full. When the next update needs a slot, a must-deliver session is closed with 1008 and its frames are retained for resume, while a live-feed session skips the update without assigning a seq."
  Caption: "Figure C.6: The ack window. When 16 frames are unacked, a must-deliver session closes with 1008 and keeps its frames for resume (10 s, 256 frames). A live-feed session skips the update and takes no seq."
- D1 must also fix `assets/diagrams/16-ws-protobuf-envelope.{svg,excalidraw}` (and its alt in `_docs/16` and `diagrams.html`): it shows "version uint32 = 2"; the wire contract uses version 1 (version 2 is the "unknown version" check). Same for any `set_version(2)` in the Appendix C snippets.
- C1 done: CI uses the example root only when the Containerfile COPYs from `cpp/ws-server/...`; example 16's Containerfile must do so.
