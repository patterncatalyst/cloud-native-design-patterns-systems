# R0 plan: C++ edition split

Status: **APPROVED 2026-12-29**; V1 passed 2026-12-30 (Opus GO after one repair round). P1 done 2026-12-30 (public repo, one-commit main, CI green, ruleset active). Source commit of the copy:
`e1e2c9bbff0fe8046ea4e27d5108590b51bf527d` (original repo `main`); R8 restores the OpenShift
material from it. Paths are relative to the repo root. `<skills>` is the installed lgtm-skills copy.

Owner decisions already made: repo `cloud-native-design-patterns-systems`; fresh start (one orphan
commit, no history); brand name replaces the owner's personal name; all lgtm skills are used, work
runs through lgtm-relay (Opus plan, Sonnet execute, Opus validate).

## Approach

1. Mechanical work is scripted: a new `scripts/codetabs_filter.py` reduces codetabs and is verified
   byte-for-byte against the checkpoint; fixed boilerplate is regex-rewritten.
2. Delete what has no C++ path: Appendix S, `examples/05-event-driven/openshift/`, GC k8s overlays.
3. Port the one remaining Python service (the Example 28 Newman stub) to C++.
4. Scrub leaks at the source: deck title slide via an edit file, then `host_ids.py scrub` on the pptx;
   stop vendoring `scripts/host_ids.py` and drop `.host-scrub.toml` (CI fetches the scanner from public
   lgtm-skills at a pinned commit, sha256-verified).
5. Prose: one pass per half of `_docs`, limited to the R0 rule below.
6. Publish: one local orphan commit, gate scan on it, then the owner-gated push.

Rejected: hand-editing 59 codetab groups (raw guards, lua/bash/yaml in the C++ slot); keeping
Appendix S with a "pending" note (no C++ overlay, CI asserts GC overlays); re-lettering appendices
(caption and deck churn; gaps J, P, Q, S kept); keeping the Python Newman stub (keeps a python CI job);
keeping vendored `host_ids.py` with a skip in `.host-scrub.toml` (gate reports `config-change` on every
push touching it; without the skip its fixtures block the gate); copying with history (owner chose fresh).

## R0 / R1 line

R0 rewrites a sentence when it:
- (a) speaks of tabs, stacks or languages as a set ("every tab", "each of the six languages");
- (b) presents a removed language as on the page or runnable ("the .NET version uses", "`cd .../python`");
- (c) counts languages, examples or appendices, or links to removed pages (Appendix J/P/Q/S, Example 30);
- (d) is a glossary row defining a term "used in the examples" or belonging to a removed appendix
  (WCF, EF, JPA, IIS, YARP, JVM go; ORM, LTS, UI rewritten).
R0 also fixes the six/five claims in `index.html`, README, `_config.yml`, example READMEs and the
C++ deck's 5 "all six" lines.

Deferred to R1: conceptual GC/JVM/CLR/virtual-thread comparisons, polyglot illustrations (the
`05-sidecar` figure), framework names as general background. C1 writes an **R1 handoff** table
below: file:line of every prose line outside fences still matching
`spring|quarkus|\.NET|dotnet|C#|python|fastapi|golang|\bGo\b|JVM|garbage|virtual thread`
(host tooling such as `python3` filtered out).

## Steps

| id | title | files | skill rules | depends | group | status |
|---|---|---|---|---|---|---|
| S0 | Checkpoint + plan to disk | branch `r0-work`; commit staged deletions; this file; copy `rust-plan.md` | lgtm-relay, lgtm-host-scrub | — | 0 | done |
| A1 | Codetab reducer + mechanical `_docs` sweep | new `scripts/codetabs_filter.py`; `validate_site.py` rule langs ⊆ {C++, Rust}; 25 pages with codetabs; delete `_docs/32-appendix-s-openshift-local.md`; 17 Build-run-observe boilerplate pairs (`cd examples/NN/cpp`, "with the C++ services"); repo links in 01-06, 31 → `{{ site.github_username }}/{{ site.github_repo }}` | lgtm-tutorial, CLAUDE.md site conventions | S0 | A | done |
| A2 | CI + example tooling | `examples.yml` (drop jvm, dotnet, go, python, warm-maven, warm-go; `examples-ok` needs `[changes, cpp, compose, scripts, k8s]`; k8s job asserts overlay `cpp` only; cache comment); `content.yml` host-ids job fetches pinned scanner, `self-test` + `check`; delete `scripts/host_ids.py`, `.host-scrub.toml`; `ci_changed_projects.py` cpp only (keep generic openshift support for R8); `scripts/verify-matrix.sh` `LANGS=(cpp)`; `examples/05-event-driven/k8s/*` cpp only, delete GC overlays and `openshift/`; `examples/19-ddd-hexagonal/verify.sh` default cpp + real C++ domain-purity checks; `11-observability/verify.sh` comment; `.gitignore` (+`Gemfile.lock`), `.gitattributes` | lgtm-github, lgtm-host-scrub, lgtm-minikube-stack | S0 | A | done |
| A3 | Port Example 28 Newman stub to C++ | `examples/28-newman/cpp/{compose.yaml,order-service/...}`; conanfile, conan.lock, Containerfile copied from 01 (shared lock hash); same contract (POST 201/422, GET 404, list, DELETE 204, /healthz); delete Python files; README, verify.sh header; prove with compose + `verify.sh` + `newman run` | lgtm-cpp, lgtm-idiomatic-review (C++23/Drogon/libpq), lgtm-docker-stack | S0 | A | done |
| A4 | C++ deck, licence, pptx scrub | `edits/Designing-Cloud-Native-APIs-Cpp.fix7.json` (title slide brand + 5 "all six" strings, exact `expect` counts) via `deck_edit.py` in a venv outside the repo; then `host_ids.py scrub` on the pptx (374 sandbox alt paths); `deck_text.py --write/--check`; delete 48 orphan GC edit files; `BUILD.md` for 3 decks; prune 16 GC entries in `deck-denylist.json`; delete `add_appendix_p_slides.py`; `LICENSE-docs.md` brand | lgtm-presentation, lgtm-host-scrub, lgtm-professional-voice | S0 | A | done |
| A5 | Site shell + diagrams | `_config.yml` (title, description, `github_repo`, `baseurl: /cloud-native-design-patterns-systems`); `index.html` hero/stats; `README.md`; `_example_pages/{index,prerequisites}.md`; `diagrams.html`; `gen_27_diagrams.py` Figure O.3 → C++ + ghost "any other implementation", regenerate `27-black-box`; delete 14 orphan diagram files (29-*, 30-*, 32-*) and `gen_29/30/32_diagrams.py` | lgtm-jekyll, lgtm-diagram-generator, lgtm-professional-voice | S0 | A | done |
| A6 | Example READMEs | `examples/README.md`, `PREREQUISITES.md`, `_infra/README.md`, 18 per-example READMEs, `05-event-driven/README.md`, `05-event-driven/k8s/README.md`, cpp sub-READMEs (not 28, not openshift) | lgtm-professional-voice, lgtm-docker-stack | S0 | A | done |
| B1 | Prose pass `_docs` 00-13 | apply R0 rule; 05:~567, 1302/1312; codetab-adjacent lines | lgtm-professional-voice, lgtm-tutorial | A1 | B | done |
| B2 | Prose pass `_docs` 14-31 + glossary | 16:528/533; 21; 28 (Appendix O, Figure O.3 caption, `28-newman/cpp`); 31 (Appendix R C++ only); glossary rows | lgtm-professional-voice, lgtm-tutorial, lgtm-minikube-stack | A1 | B | done |
| C1 | CLAUDE.md + plans of record | rewrite CLAUDE.md (keep C++ stack, infra pins, CI, Conan cache, minikube rules, test tools, site conventions with `langs="C++"`, deck method, publishing rule; drop GC stacks, S13/S14 GC bullets, OpenShift rules → R8 note; add Rust R3+ pointer); `verification-log.md` R0 header; this file's statuses + R1 handoff | lgtm-tutorial, lgtm-professional-voice, lgtm-host-scrub | A*, B* | C | done |
| V1 | Verify + local orphan commit | all acceptance criteria; `git checkout --orphan r0-fresh r0-work`; one commit as PatternCatalyst; rename branches (`legacy-main` never pushed); gate scan | lgtm-host-scrub, lgtm-github, lgtm-jekyll | C1 | D | done |
| P1 | **OWNER-GATED** create repo + push | `gh repo create --public` (or `PAGES=1 gh-new-repo.sh`), Pages workflow build, homepage link, watch first CI (cold Conan, long), then `gh-protect-branch.sh site content-ok examples-ok`. Never push `legacy-main`, never `--no-verify`, never `HOST_SCRUB_CONFIG_OK` | lgtm-github | V1 | E | done |

A1-A6 touch disjoint files and run in parallel; B1/B2 start after A1; C1, V1, P1 are sequential.

### `codetabs_filter.py` spec

Stdlib only; reuses `validate_site` fence/raw masking. For each marker outside raw, absorb N fences
(skip blanks; a standalone `{% raw %}` before / `{% endraw %}` after belongs to the block: 09:130/150,
295/313; 10:155/176, 178/206). Keep the block at `langs.index("C++")` by position, not info string
(lua 22:196, bash 28:87, yaml 31:92). Rewrite marker to `langs="C++"`. Modes: `--keep C++`, `--check`,
`--verify-against <rev>` (kept block byte-identical). Error on a group with no C++. Idempotent.
Reusable for R2 in the original repo. `assets/js/codetabs.js` handles one tab (falls back to index 0).

## Acceptance criteria (V1)

Codetabs and removed material:
- `grep -rhoE 'include codetabs.html langs="[^"]*"' _docs | sort | uniq -c` → exactly `58 ... langs="C++"`.
- `codetabs_filter.py --check` and `--verify-against <S0 checkpoint>` → exit 0.
- `git ls-files examples | grep -E '/(spring-boot|quarkus|dotnet|python|go)/|30-blazor|/openshift/'` → 0.
- `git ls-files examples | grep -E '\.(py|go|java|cs|csproj)$|pom.xml|go.mod|pyproject|uv.lock' | grep -v conanfile.py` → 0.
- `ls examples/05-event-driven/k8s/overlays` → `cpp`.
- `grep -rnE 'appendix-(j|p|q|s)|30-blazor|Appendix (J|P|Q|S)\b'` over site + examples Markdown/HTML → 0.
- `grep -rniE 'six[ -]languages?|all six|six language|six implementations|five languages' --exclude-dir=.git --exclude-dir=_plans .` (minus deck edits) → 0.
- `grep -rn 'cloud-native-design-patterns[/"]' _config.yml _docs _example_pages README.md CLAUDE.md` → 0.
- `ls assets/diagrams | grep -E '^(29|30|32)-'` → 0.

Content gates: `validate_site.py` 0 errors/warnings; `voice-scan.sh` 0 ban-tier (watch tier reviewed);
`deck_text.py --check` ok; `ci_changed_projects.py --all | jq 'keys'` → `["compose","cpp","k8s","scripts"]`,
`.cpp | length` → 32 (planner undercounted; 31 existing + example 28), `.k8s` → `["examples/05-event-driven/k8s"]`.

Leak: `<skills>/lgtm-host-scrub/scripts/host_ids.py check` → 0 hits; no `.host-scrub.toml` or
`scripts/host_ids.py` tracked; gate `scan` on orphan `main` clean with no overrides; author/committer
`PatternCatalyst`; `git rev-list --count main` = 1; no home paths in `git grep` outside pptx.

Build + links: `bundle exec jekyll build --baseurl /cloud-native-design-patterns-systems` (fallback:
`ruby:3.3` container) exit 0, 30 page dirs; internal link check 0 missing; no `appendix-(j|p|q|s)|blazor`
in `_site`; spot-check single C++ tab on 05, 22, 31.

Examples: `scripts/verify-matrix.sh 01-cloud-native-principles/cpp 05-event-driven/cpp 19-ddd-hexagonal/cpp 28-newman/cpp`
→ 4 PASS (19 runs real domain checks; 28 also passes `newman run`). `kubectl kustomize` of the cpp
overlay passes `kubeconform -strict -kubernetes-version 1.36.5`. `shellcheck` clean on changed `.sh`.
Workflows parse (`actionlint` if installed).

## Risks

1. Leak-gate surprises on first push: V1 scans the exact orphan commit before P1.
2. Codetab script mangling a block: `--verify-against`, validator counts, raw balance, rendered spot-check.
3. Example 19 passing vacuously today for C++: new branch must report named domain checks.
4. 28 port changing the contract: unchanged `verify.sh` + Postman collection must pass; shared lock hash.
5. CI scanner fetch drift: pinned SHA + sha256 fails loudly.
6. First CI run: 31 C++ legs on a cold Conan cache; ruleset applied only after green.
7. Jekyll on local Ruby 4.0: `ruby:3.3` container fallback (matches CI).
8. `Gemfile.lock` / `vendor/bundle` leaking into the commit: `.gitignore` + `git status` check.
9. Prose contradicting the page: R0 rules + six/five grep + R1 handoff table.
10. Parallel executor collisions: disjoint file ownership; B waits for A1.

## Inventory

- Codetabs: 59 groups / 26 pages; 58 six-language; the one without C++ is in Appendix S (deleted).
- Only non-C++ code left: `examples/28-newman/order-service` (Python).
- Example 05: k8s overlays for six languages (keep cpp); openshift overlays GC-only.
- After R0: 30 docs (setup + 13 chapters + 15 appendices + glossary), 20 examples, 3 decks (C++ 282 slides + 2 policy).
- Leak scan: 374 sandbox alt paths in the C++ pptx; owner name in README, LICENSE-docs, deck + text copy;
  `local-path` x4 in examples.yml (go cache, removed with go jobs); 31 fixture hits in vendored `host_ids.py`.

## Owner decisions (confirmed 2026-12-29)

1. Site title **"Cloud-Native Design Patterns in C++ and Rust"**.
2. Brand spelling `PatternCatalyst`.
3. Remove Appendix S in R0; R8 restores it with C++/Rust.
4. Port the 28 stub to C++ in R0 (`examples/28-newman/cpp/`).
5. Fix the deck's 5 "all six" lines in R0.

## R1 handoff

Superseded by `_plans/r1-gc-prose-plan.md`.

Deferred conceptual mentions (outside code fences; line numbers as of the B1 commit). C1 merges B2's list.

| file:line | mention | reason |
|---|---|---|
| 01:151-152 | Spring Boot Actuator / SmallRye / ASP.NET health checks | framework background |
| 02:78 | FastAPI / Spring emit OpenAPI | framework background |
| 03:91-92 | HotChocolate / Strawberry / JVM DataLoaders | framework background |
| 04:169 | Quarkus `debezium-quarkus-outbox` | framework background |
| 05:180 | Kafka Streams "JVM-only" | conceptual comparison |
| 05:489 | JVM stream frameworks provide the store | conceptual comparison |
| 05:503-504 | Kafka Streams, Streamiz, faust-streaming, goka | framework background |
| 06:43 | Kafka Streams is the JVM route | conceptual comparison |
| 06:76-77 | changelog-backed stores in those libraries | conceptual comparison |
| 06:123 | window types in Kafka Streams / faust / Streamiz | framework background |
| 06:148 | Kafka Streams grace period | framework background |
| 06:155-156 | Flink vs Kafka Streams / faust / Streamiz / goka | framework background |
| 12:248-249 | Resilience4j / SmallRye / System.Threading.RateLimiting | framework background |
| 16:248-276 | SignalR section, "non-.NET clients" | .NET background |
| 18:178 | Spring Kafka, SmallRye Reactive Messaging | framework background |
| 21 (refs) | Kubernetes pod lifecycle / preStop reference replaced the Quarkus and uvicorn refs | confirm reference |
| 22:48 | Spring Cloud Gateway | framework background |
| 24:46-47 | import-linter (Python), JVM and .NET module rules | conceptual comparison |
| 25:86 | Spring @Cacheable, Quarkus @CacheResult, .NET HybridCache | framework background |
| 25:136 | @CachePut (Spring), SetAsync (FusionCache) | framework background |
| 29:81 | DI / CDI glossary row (Jakarta CDI) | framework background |
| 29:35, 60, 102, 118 | SOAP/WSDL, MSMQ, AD/NTLM, ETW glossary rows | legacy migration rows |
| figures (14-31) | alt text not scanned for language names | figure illustration |
| examples/21-graceful-shutdown/verify.sh | check text "(143 on the JVM)" | check wording, JVM reference |
| figures | polyglot alt text and captions (05 sidecar: "service A in Go, service B in Python") | figure illustration |

