# R4: Rust rules for lgtm-idiomatic-review

Status: DONE (2027-01-01). Plan approved by the owner with the 05
`CommitMode::Sync` watch hit kept as intended. Merged in lgtm-skills PR #112
(squash `e3bd723`) and installed with `install-all.sh`.

Work happens in the lgtm-skills repo on branch `feat/idiomatic-review-rust`
(edit the repo first, then `scripts/install-all.sh lgtm-idiomatic-review`).
Skill dir below: `skills/lgtm-idiomatic-review/`.

## Repo facts that shape the plan

- `scan.sh` has no `--stack` flag. Rows are scoped by the `only` column
  (extensions, or exact file names such as `CMakeLists.txt`) and an optional
  `if` column (the same file must also match an ERE).
- `patterns.tsv` columns: `tier case label regex [only [if]]`, tiers `ban` and
  `watch`. Bash `read` with `IFS=$'\t'` collapses consecutive tabs, so an empty
  column must be written as `-`.
- The default extension list has no `rs`. Only `Containerfile`, `Dockerfile`
  and `CMakeLists.txt` are picked up by name. `target` is already pruned.
- `--help` prints `sed -n '2,29p'`; bump the range if the header grows.
- Dialect: bash plus GNU `grep -E` (`\b`, `\s` already used). No `grep -P`.
- No scanner self-test exists today. CI (`.github/workflows/skills.yml`) runs
  frontmatter checks, `bash -n`, `shellcheck --severity=error`, the
  `host_ids.py` self-test and check, a leak-gate `cmp`, and a
  `docs/CATALOG.md` regen-and-diff.
- The stack list appears in the SKILL.md frontmatter description, the
  per-stack table, procedure step 1, the References list, README.md (lines 27
  and 133-140) and the generated `docs/CATALOG.md`.
- Real Rust code facts: all tests are in a column-0 `#[cfg(test)] mod tests {`
  at file end (22 unwrap/expect lines there, none outside); `eprintln!` twice
  in telemetry `shutdown()`; `CommitMode::Sync` once at 05
  `events/src/consumer.rs:266`; tracing macros use format interpolation; 01
  `telemetry.rs` returns `anyhow::Result` from a non-main module; the
  `examples.yml` workflow has `- name: cargo clippy` lines.

## Approach

Add Rust as one more `patterns.tsv` section plus three backward-compatible
`scan.sh` changes: pick up `rs` and `Cargo.toml`; do not scan Rust test code;
add an optional 7th `unless` column (a matching output line is dropped). A new
`scripts/self-test.sh` with heredoc fixtures runs in CI. A new
`references/rust-idioms.md` holds the nuanced rules. Rules that would fire on
the accepted patterns of the real code stay checklist-only.

Rejected: a `--stack` flag (every row would need a column); clippy alone for
unwrap (the scanner catches projects without the lint config); pruning every
`tests/` dir (changes other stacks); adding `toml` to default extensions
(exposes `pyproject.toml`); negative lookahead (needs `grep -P`); committed
fixture files (they would ship in the installed skill).

## Steps

| # | Step | Files | Status |
|---|------|-------|--------|
| 1 | `scan.sh` plumbing | `scripts/scan.sh` | done |
| 2 | Rust rows | `scripts/patterns.tsv` | done |
| 3 | Self-test | `scripts/self-test.sh` (new) | done |
| 4 | Checklist | `references/rust-idioms.md` (new) | done |
| 5 | SKILL.md | `SKILL.md` | done |
| 6 | README and catalog | `README.md`, `docs/CATALOG.md` | done |
| 7 | CI step | `.github/workflows/skills.yml` | done |
| 8 | Verify, install, PR | | done |

### 1. scan.sh

- Add `rs` to `default_exts` and the help text; add `-o -name Cargo.toml` to
  `find_args`.
- Rust test code, in the temp mirror only:
  - Skip a `.rs` file when its basename is `build.rs` or `tests.rs`, when it
    has a line matching `^#!\[cfg\(test\)\]`, or when its path has a `/tests/`
    or `/benches/` segment whose prefix directory contains a `Cargo.toml`
    (tutorial trees under `examples/` must still be scanned).
  - Otherwise copy through awk: from a column-0 `#[cfg(test)]` line followed
    by a line matching
    `^(pub(\([^)]*\))?[[:space:]]+)?mod[[:space:]]+[A-Za-z0-9_]+[[:space:]]*\{`,
    print blank lines to EOF (keeps line numbers). POSIX classes in awk.
- 7th column: `read -r t c l r x y z`; treat `-` in `if` like `only`; store
  `unlesses+=("${z:-}")`; in `grep_pat` pipe through `grep -vE -e "$unless"`
  on both return paths.
- Bump the help `sed` range. Document all of this in the header.

### 2. patterns.tsv

Document the `unless` column and the Rust test-region rule in the header.
Append after the C++ section, all rows case-sensitive (`c`):

| # | Tier | Label | Regex | only | if | unless |
|---|------|-------|-------|------|----|--------|
| 1 | ban | .unwrap() outside tests (return a typed error with ?) | `^([^/]\|/[^/])*\.unwrap\(\)` | rs | | |
| 2 | watch | .expect() outside tests (fine for a documented invariant; otherwise ?) | `^([^/]\|/[^/])*\.expect\(` | rs | | |
| 3 | ban | todo!/unimplemented!/dbg! left in example code | `\b(todo\|unimplemented\|dbg)!\(` | rs | | |
| 4 | ban | try! macro (removed; use ?) | `\btry!\(` | rs | | |
| 5 | ban | std::mem::uninitialized (use MaybeUninit) | `\bmem::uninitialized\b` | rs | | |
| 6 | ban | lazy_static (use std LazyLock / OnceLock, stable since 1.80) | `\blazy_static\b` | rs,Cargo.toml | | |
| 7 | watch | once_cell (std LazyLock / OnceLock cover most uses since 1.80) | `\bonce_cell\b` | rs,Cargo.toml | | |
| 8 | ban | failure / error-chain crate (unmaintained; thiserror for libraries, anyhow for binaries) | `\b(failure\|error_chain)::\|\berror_chain!\|^\s*(failure\|error-chain)\s*=` | rs,Cargo.toml | | |
| 9 | watch | async-trait (native async fn in traits since 1.75; keep only for dyn Trait) | `#\[async_trait\]\|\basync[-_]trait\b` | rs,Cargo.toml | | |
| 10 | ban | axum 0.7 path syntax /:param or /*rest (axum 0.8 uses /{param} and /{*rest}) | `\.(route\|nest\|route_service\|nest_service)\(\s*"[^"]*/[:*][A-Za-z_]` | rs | `axum` | |
| 11 | ban | axum::Server / hyper::Server (removed; tokio TcpListener + axum::serve) | `\baxum::Server\b\|\bhyper::Server::bind\b` | rs | | |
| 12 | watch | plain axum extractor (default plaintext rejection; take Result<_, XRejection> or a custom extractor) | `\b(Json\|Query\|Path\|Form)\([^)]*\)\s*:\s*(Json\|Query\|Path\|Form)<` | rs | `axum` | |
| 13 | watch | one #[derive] with FromRow and Serialize (split the DB row from the API DTO) | `#\[derive\([^)]*\bFromRow\b[^)]*\bSerialize\b\|#\[derive\([^)]*\bSerialize\b[^)]*\bFromRow\b` | rs | | |
| 14 | ban | SQL built with format! (bind parameters: $1 and .bind()) | `\bquery(_as\|_scalar)?(::<[^>]*>)?\(\s*&?format!\(` | rs | | |
| 15 | watch | sqlx query! macros (need a live database or committed .sqlx offline data in the build) | `\bquery(_as\|_scalar)?(_unchecked)?!\(` | rs | | |
| 16 | watch | Arc around a handle that is already cheap to clone (PgPool, FutureProducer, reqwest::Client) | `\bArc<\s*((sqlx::)?(PgPool\|MySqlPool\|SqlitePool\|Pool<)\|(rdkafka::producer::)?FutureProducer>\|reqwest::Client>)` | rs | | |
| 17 | watch | std::thread::sleep in async code (tokio::time::sleep) | `\bthread::sleep\(` | rs | `\basync fn\b` | |
| 18 | watch | blocking I/O in async code (std::fs, reqwest::blocking; tokio::fs or spawn_blocking) | `\bstd::fs::\|\breqwest::blocking\b` | rs | `\basync fn\b` | |
| 19 | watch | block_on in async code (await it; block_on panics on a runtime thread) | `\bblock_on\(` | rs | `\basync fn\b` | |
| 20 | watch | rdkafka CommitMode::Sync on an async task (blocks a worker; store_offset + auto-commit, or CommitMode::Async) | `\bCommitMode::Sync\b` | rs | `\basync fn\b` | |
| 21 | watch | rdkafka BaseConsumer in async code (StreamConsumer::recv().await) | `\bBaseConsumer\b` | rs | `\basync fn\b` | |
| 22 | watch | enable.auto.commit=true (check offsets are stored only after processing) | `"enable\.auto\.commit"\s*,\s*"true"` | rs | | |
| 23 | watch | println!/print! in a crate that uses tracing (use tracing macros) | `^([^/]\|/[^/])*\b(println\|print)!\(` | rs | `\btracing\b` | |
| 24 | watch | log crate / env_logger in a tracing service | `\blog::(trace\|debug\|info\|warn\|error)!\|\benv_logger\b\|^\s*(log\|env_logger)\s*=` | rs,Cargo.toml | | |
| 25 | watch | format! passed to a tracing macro (use the macro's formatting or fields) | `\b(trace\|debug\|info\|warn\|error)!\(\s*&?format!\(` | rs | | |
| 26 | watch | error flattened to a String (keep the typed error; thiserror #[from]) | `map_err\(\|[a-z_]+\|\s*([a-z_]+\.to_string\(\)\|format!\()` | rs | | |
| 27 | watch | lint opt-out: allow(warnings) or allow(clippy::all/pedantic/unwrap_used/expect_used) (use #[expect(..., reason = ...)]) | `#!?\[allow\([^)]*\b(warnings\|clippy::(all\|pedantic\|unwrap_used\|expect_used))\b` | rs | | |
| 28 | watch | unsafe in example code (needs a SAFETY comment and a reason) | `\bunsafe\s*(\{\|fn\b\|impl\b\|extern\b)` | rs | | |
| 29 | watch | extern crate / #[macro_use] (2015-edition idiom; use paths) | `^\s*(#\[macro_use\]\s*)?extern crate\b` | rs | | |
| 30 | watch | edition older than 2024 | `^\s*edition\s*=\s*"20(15\|18\|21)"` | Cargo.toml | | |
| 31 | ban | cargo without --locked in a container or CI build (commit Cargo.lock; --locked everywhere) | `(^\s*\|[;&\|(]\s*\|\brun:\s*\|\bRUN\s+)cargo\s+(build\|test\|check\|clippy\|run\|install\|fetch\|doc\|bench\|nextest)\b` | Containerfile,Dockerfile,yml,yaml | `-` | `--locked\|--frozen` |

In the table `\|` is an escaped pipe for Markdown; the TSV uses a bare `|`.
10 ban, 21 watch. Row 23 excludes `eprintln!` because `\b` does not match
after the `e`.

Checklist-only (not safely greppable): format-interpolated tracing messages;
missing `with_ansi(stdout().is_terminal())`; anyhow outside `main`; committed
`Cargo.lock`; `[workspace.lints]` presence; `deps` stage shape; a std `Mutex`
guard across `.await`; `#[tokio::main]` flavour; `Box<dyn Error>` returns;
chrono vs time (explicitly not a rule).

### 3. self-test.sh

`set -euo pipefail`, `mktemp -d` with trap cleanup, heredoc fixtures:
`rust-bad/` (each row's anti-pattern on one known line), `rust-good/` (the
idiomatic shape of the real code), and test-region cases: (a) unwrap in
`#[cfg(test)] mod tests {` gives 0; (b) `#[cfg(test)] fn helper()` then a
production unwrap gives 1; (c) `tests/it.rs` beside `Cargo.toml` gives 0; (d)
`examples/x/src/main.rs` unwrap gives 1; (e) `build.rs` and `src/tests.rs`
give 0; (f) `#![cfg(test)]` file gives 0; (g) `cargo build --release` in a
Containerfile gives 1, with `--locked` gives 0. Assert per-label counts, 0 on
good, and `--fail --tier ban` exit codes 1 and 0. Structure as `case_<stack>`
functions. No home paths or project names.

### 4. rust-idioms.md outline

Intro (pins, authority, tiers; clippy is the first reviewer). Sections: 1 `?`
with typed errors; 2 thiserror vs anyhow; 3 one error type mapped to HTTP; 4
axum 0.8; 5 DTOs apart from rows; 6 sqlx; 7 no blocking on runtime threads; 8
rdkafka StreamConsumer and commit after processing; 9 shutdown; 10 tracing; 11
state and statics; 12 configuration; 13 workspace, lints and pins; 14
container build; 15 tests; 16 deprecated or superseded (table); 17 do not
flag. House voice.

### 5-7

SKILL.md description, per-stack table row, procedure step 1, scan section
note on Rust test code, verify-step cargo gates, References list. README lines
27 and 136; regen `docs/CATALOG.md`. CI `scripts` job runs `self-test.sh`.

## Acceptance criteria

1. `bash -n` and `shellcheck --severity=error` pass on `scan.sh` and
   `self-test.sh`.
2. `self-test.sh` exits 0: all 31 Rust rows hit the bad fixture with the
   recorded counts; good fixture 0; cases a-g match; ban-gate exit codes 1/0.
3. `scan.sh examples/01-cloud-native-principles/rust` prints
   `total: 0 matching lines (0 ban-tier)`.
4. `scan.sh examples/05-event-driven/rust` prints exactly 1 watch line, the
   CommitMode::Sync label at `events/src/consumer.rs:266`; `--tier ban --fail`
   exits 0 (owner-approved intended hit).
5. Non-Rust trees (C++, Python, Quarkus examples) give byte-identical scanner
   output before and after (baseline: the scanner and patterns from lgtm-skills
   `main` before this change).
6. `gen-catalog.py` regen is clean; SKILL.md and README list Rust.
7. CI `skills-ok` green, including the self-test step.
8. Voice scan of new prose: 0 ban-tier, 0 em dashes; no home paths, plan
   codes or downstream project names in new files.
9. `install-all.sh lgtm-idiomatic-review` succeeds and the installed copy
   matches the repo.
10. The pre-push leak gate passes.

## Risks

- Empty TSV columns collapse: self-test requires every row to hit.
- `unless` filters the excerpt in `--hits` mode; multi-line cargo commands
  would false-positive (house style keeps them on one line): case g.
- Test-region handling is heuristic and errs toward missed findings: cases
  a-f.
- Watch rows may be noisy elsewhere: they are watch tier with "Do not flag"
  entries.
- Version drift (axum 0.9, a new edition): labels name versions.
- Help-range drift: check `--help` by hand.

## Outcome

- Validation: first pass NO-GO (two regex defects: a ban-tier false positive
  on `failure = Some(e);` and a tracing `format!` row that only matched code
  that does not compile, plus five factual errors in the checklist; 17
  findings in the validator report, which is not kept). Repair
  round 1 fixed all 17 findings; re-validation GO-WITH-NITS; repair round 2
  fixed the five nits.
- Code review (Single): APPROVE, no BLOCK. Fixed before push: backslash
  continuations in Containerfiles are joined in the scan mirror (line numbers
  kept), so the `--locked` rule no longer flags multi-line `RUN` commands; a
  shared self-test case guards the plumbing for Python, Java, Go and C++;
  help text ends at a sentinel.
- Final: 31 Rust rows (10 ban, 21 watch); self-test 65 checks, run in CI;
  01 Rust 0 hits; 05 Rust one watch hit (`CommitMode::Sync`,
  `events/src/consumer.rs:266`), ban gate passes; non-Rust scanner output
  byte-identical to main on both repos' example trees; lgtm-skills CI green.
- Follow-up: raise the lgtm-skills CI shellcheck gate to `--severity=warning`
  after existing scripts are cleaned (they fail at warning today).
