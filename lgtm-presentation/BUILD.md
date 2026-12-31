# Designing Cloud-Native APIs in C++: deck build record

Red Hat-branded 16:9 `.pptx` decks in the house style (Overpass / Red Hat Text /
Red Hat Mono, `#EE0000` accents, logo on every slide, thick speaker notes). The C++
deck carries the whole book; two policy decks and their Markdown and Word companions
sit beside it. The title slide author is set to the brand.

## The three decks

| Deck | Stack | Slides |
|------|-------|-------:|
| `Designing-Cloud-Native-APIs-Cpp.pptx` | C++23 · GCC 15 · rdkafka++ | 282 |
| `K8s-Environment-Access-Policies.pptx` | Kubernetes environment access policies | 18 |
| `Network-Policy-Process-Advisory.pptx` | Network policy process advisory | 20 |

The slide counts are the number of `## [NNN]` sections in the matching file under
`text/`. The two policy decks are accompanied by `k8s-environment-policies.md` and
`network-policy-process-advisory.md` (the source of the `.docx` of the same name).

The C++ deck ends with Appendix R (Example 05 on minikube: a divider and eight numbered
slides) and its agenda lists it. There are no Appendix S slides: OpenShift Local is not
covered in the decks, and nothing in them depends on it.

## How the decks are maintained

No generator source exists for these decks, so every change is an in-place edit of the
committed `.pptx` and `.docx` files with a small toolkit under `scripts/`:

| Tool | Role |
|------|------|
| `scripts/deck_text.py` | pptx/docx to Markdown (standard library only); `--write` regenerates `text/`, `--check` fails on drift, a missing or extra copy, or a slide without notes |
| `scripts/deck_edit.py` | applies an edit file to a deck in place (python-pptx and lxml): `replace`, `set_notes`, `set_code`, `set_text`, `clone_slide`, `replace_picture` and layout operations; slides are addressed by `sldId`; `--dry-run` prints the text diff |
| `scripts/deck_render.sh` | soffice to PDF to PNG for selected slides; refuses to run without the brand fonts |
| `scripts/deck_fit.py` | checks a render for text outside its frame, over the page number or logo, off the slide, or on top of other text |
| `lgtm-presentation/edits/` | the committed edit files: `_shared.json` (replacements shared by the decks), `<deck>.json` (the rest of that deck's edits in apply order), `<deck>.fixN.json` (later repairs, each applied once) and `png/` with the replacement figures and their SVG sources in `png/src/` |

Rules for an edit:

- Edit files are applied once, to the committed deck. Every `replace` carries the exact
  match count it expects, so a second run fails instead of changing anything.
- The decks carry site links as plain text only (no hyperlink relationships), plus a QR image
  of the site URL. When the site URL changes, replace the text with `replace` ops and
  regenerate the QR PNG (segno, scale 11, border 4) into `png/`, then use `replace_picture`.
- New slides are clones of existing slides of the same deck; their figures come from
  `assets/diagrams/` or `png/src/`, rendered with cairosvg.
- `examples/` is the authority for code. A code slide is an excerpt of an example file
  (at most 22 lines, 95 columns) and names the example in its first comment line.
- After an edit run `python3 scripts/deck_text.py --write`, then the CI checks (`validate_site.py`, `voice-scan.sh`, `deck_text.py --check`), and
  render every changed slide with the brand fonts installed
  (`sudo dnf install -y redhat-text-fonts redhat-display-fonts overpass-fonts`).

Recent repairs (`Designing-Cloud-Native-APIs-Cpp.fixN.json`):

- `fix13`: Appendix C matches example 16 after its protobuf rewrite. Slide 372 shows the
  `Envelope` from `examples/16-websockets/proto/envelope.proto` (version 1, seq 2, type 3,
  payload 4) with the example's `encode` and `reply`; the notes of slide 373 describe the
  acknowledgement window, retention for resume and resume by token; the checklist bullet on
  slide 374 bounds unacknowledged frames per connection.
- `fix14`: validation repairs. The subtitle of slide 372 names the roles of the envelope, `type`
  and `seq` in plain words, and the notes of slide 373 lose two em dashes.
- `fix15`: the subtitle of slide 372 credits protobuf for the small frames and keeps `type`
  for dispatch and `seq` for resume.

Run the tools from the repository root. `deck_edit.py` and `deck_fit.py` need
python-pptx 1.0.2 (lxml comes with it); the figure renders use cairosvg 2.9.1; keep them
in a virtual environment, never global. `deck_text.py` runs with the system Python.
`DECK_BACKUP_DIR` keeps the pre-edit backup somewhere other than the default, and
`LO_PROFILE` selects the LibreOffice profile for rendering.

## The text copies and the CI gate

`text/<name>.md` is a Markdown copy of every deck and document: one section per slide
(`## [NNN] EYEBROW · Title (sldId N)`), code boxes as fenced blocks tagged with the chip
language, speaker notes as a `>` block. The `content-ok` job runs
`python3 scripts/deck_text.py --check`, the voice scan (ban tier) over `lgtm-presentation`
and `scripts/validate_site.py`, which applies the positional and old-engine checks and
the stale-stack denylist (`scripts/deck-denylist.json`) to the text copies, so a
deck cannot drift from its text, regress to a replaced library, or reintroduce hype or
positional language unnoticed.

## Pins

The deck names the same versions as the site and `examples/`:

- Language and libraries: C++23 on GCC 15 with CMake 4.4.4 and librdkafka 2.14.2.
- Platform: Kafka 4.3.1, Postgres 18, Redis 8.10.2 (AGPLv3 option), Debezium 3.7.0.Final,
  Apicurio Registry 3.3.3, flagd v0.17.0, grafana/otel-lgtm 0.36.0, Envoy v1.39.3.
- Kubernetes: minikube v1.39.0 with Kubernetes v1.36.5, Strimzi 1.2.0, Helm v4.3.0,
  kubeconform v0.8.0.
- Tests and CI: newman 6.2.3, `actions/checkout@v7`, `actions/upload-artifact@v7`.
- Container runtime: Docker Engine with `docker compose`; images are UBI 10.

The locked stack is listed in `CLAUDE.md`; the full pin table is in
`_plans/modernization-plan.md`.

## C++ stack

The deck uses C++23, Drogon, grpc++, cppgraphqlgen, the librdkafka C++ API (`rdkafka++`),
libpq, redis-plus-plus, jwt-cpp, boost::sml, sol2 with Lua, and OpenTelemetry C++ with spdlog.

The valet key and claim check follow `examples/12-security/cpp`: a signed ticket the
service mints and verifies itself (an HS256 JWT), with object storage described
generically. No cloud SDK appears anywhere.

## Image alt text

The figures were built outside this repository, so the build step left sandbox paths in
the image alt attributes. `python3 ~/.claude/skills/lgtm-host-scrub/scripts/host_ids.py scrub <deck>`
rewrites them and must run after every `deck_edit.py` run, because `deck_edit.py` rewrites
the archive. The repository leak check scans the Office archives.

## QA record

- `deck_text.py --check` passes for all three decks, and every slide has notes.
- The voice scan reports no ban-tier hits over `lgtm-presentation`; the watch-tier hits
  that remain are recorded in `_plans/s12-manifest/watch-ledger.md` with a reason each.
- Every changed or added slide was rendered with the brand fonts and inspected;
  `deck_fit.py` is the layout check for a render.
- Code slides stay within 22 lines and their box; comment colouring is checked for `//`,
  `#`, `--` and `/* */` comments.
