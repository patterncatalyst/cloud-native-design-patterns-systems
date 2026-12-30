# Cloud-Native Design Patterns in C++ and Rust

A chaptered guide to designing cloud-native APIs, with patterns, anti-patterns, and
runnable examples in **C++23** (Drogon, librdkafka, libpq, grpc++, cppgraphqlgen, and
OpenTelemetry C++). Rust joins as a second language in a later edition. It is the
companion site to the *Designing Cloud-Native APIs* deck series; the decks themselves
live in [`lgtm-presentation/`](lgtm-presentation/).

This is the systems-language edition of
[Cloud-Native Design Patterns](https://github.com/patterncatalyst/cloud-native-design-patterns),
which covers Spring Boot, Quarkus, .NET, Python, and Go.

**Live site:** <https://patterncatalyst.github.io/cloud-native-design-patterns-systems/>

## What's inside

- **A setup guide, 13 chapters, 15 deep-dive appendices, and a glossary**:
  covering REST, gRPC, GraphQL, WebSockets, event-driven architecture, schemas and
  versioning, observability, resilience, and the patterns that tie them together.
- **C++23 samples**: every code sample is C++23, and each chapter's example builds
  and runs in containers.
- **Paired diagrams**: every figure ships as a themed `name.svg` plus an editable
  `name.excalidraw` source under `assets/diagrams/`.
- **A companion deck series**: three Red Hat-branded decks in
  [`lgtm-presentation/`](lgtm-presentation/): the C++ deck and two policy decks, each edited in place with the toolkit
  in `scripts/` and mirrored as Markdown text copies under `lgtm-presentation/text/`,
  which CI checks.

## The running example

The whole guide builds one system (`order`, `payment`, `inventory`, `notification`,
and `shipping` services exchanging the `order.placed` fact) on infrastructure you can
run yourself: Docker Engine locally and plain Kubernetes in production (no managed cloud),
with Kafka (Strimzi), PostgreSQL (CloudNativePG), Apicurio (schema registry), Istio,
KEDA, Debezium, and the Grafana LGTM observability stack.

## Run locally

```bash
bundle install
bundle exec jekyll serve --baseurl ""
```

Then open <http://localhost:4000>.

## Run the examples

The examples run on Docker Engine with the Compose plugin on Fedora or RHEL. See
[`examples/PREREQUISITES.md`](examples/PREREQUISITES.md) for the install steps, then:

```bash
cd examples/01-cloud-native-principles/cpp
docker compose up -d --build --wait
cd .. && ./verify.sh
cd cpp && docker compose down -v
```

## Repository layout

| Path | What it holds |
|---|---|
| `_parts/` | the Parts that form the homepage cards |
| `_docs/` | the setup guide, chapters, appendices, and the glossary |
| `assets/diagrams/` | paired `name.svg` + `name.excalidraw` figures |
| `lgtm-presentation/` | the three decks (the C++ deck and two policy decks), their text copies in `text/`, the edit files in `edits/`, and the `BUILD.md` record |
| `_plans/` | internal planning notes |

## Deploy

Push to GitHub and set **Settings → Pages → Source: GitHub Actions** once. The
workflow in `.github/workflows/pages.yml` builds the site on every push and deploys
from `main`.

---

Open source · Apache 2.0

## License

This project is dual-licensed to separate the code from the writing:

- **Code**: everything under `examples/`, plus build and helper scripts and
  inline code snippets, is licensed under the **Apache License 2.0**
  ([`LICENSE`](LICENSE)).
- **Content**: the tutorial and book prose (chapters under `_docs/`),
  diagrams and images under `assets/`, and the slide decks under
  `presentation/`, is licensed under **Creative Commons Attribution 4.0
  International (CC BY 4.0)** ([`LICENSE-docs.md`](LICENSE-docs.md)).

Copyright 2026 PatternCatalyst.
