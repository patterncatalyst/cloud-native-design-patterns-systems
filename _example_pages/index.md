---
title: "Runnable Examples"
description: "Twenty runnable C++23 examples demonstrating cloud-native patterns, each with automated verification."
marker: "▶"
label: "Examples"
permalink: /examples/
order: 1
wide: true
---

Each example lives in `examples/NN-slug/` and ships with a language-agnostic
`verify.sh` that tests the running system end-to-end. Choose a language
implementation, start the stack, and run the verifier.

```bash
cd examples/01-cloud-native-principles/cpp
docker compose up -d --build --wait   # start the stack
cd ..
./verify.sh                       # run the automated checks
```

See [Prerequisites & Setup]({{ '/examples/prerequisites/' | relative_url }})
for install instructions.

---

## Foundations & the system

| # | Example | Demonstrates | C++ | Infra |
|---|---------|-------------|:---:|-------|
| 01 | [Cloud-Native Principles]({{ '/docs/01-cloud-native-principles/' | relative_url }}) | ✓ | ✓ |
| 02 | [Communications]({{ '/docs/02-communications/' | relative_url }}) | ✓ | ✓ |
| 03 | [Composition]({{ '/docs/03-composition/' | relative_url }}) | ✓ | ✓ |
| 04 | [Data Patterns]({{ '/docs/04-data/' | relative_url }}) | ✓ | ✓ |
| 05 | [Event-Driven]({{ '/docs/05-event-driven/' | relative_url }}) | ✓ | ✓ |
| 06 | [Stream Processing]({{ '/docs/06-stream-processing/' | relative_url }}) | ✓ | ✓ |

## The operational platform

| # | Example | Demonstrates | C++ | Infra |
|---|---------|-------------|:---:|-------|
| 09 | [API Registry]({{ '/docs/09-api-registry/' | relative_url }}) | ✓ | n/a |
| 11 | [Observability]({{ '/docs/11-observability/' | relative_url }}) | ✓ | ✓ |

## Security

| # | Example | Demonstrates | C++ | Infra |
|---|---------|-------------|:---:|-------|
| 12 | [Security Patterns]({{ '/docs/12-security/' | relative_url }}) | ✓ | ✓ |

## Deep-dive appendices

| # | Example | Demonstrates | C++ | Infra |
|---|---------|-------------|:---:|-------|
| 16 | [WebSockets at Scale]({{ '/docs/16-appendix-c-websockets/' | relative_url }}) | ✓ | ✓ |
| 17 | [Saga State & Compensation]({{ '/docs/17-appendix-d-sagas/' | relative_url }}) | ✓ | ✓ |
| 18 | [API Error Handling]({{ '/docs/18-appendix-e-errors/' | relative_url }}) | ✓ | ✓ |
| 19 | [DDD & Hexagonal]({{ '/docs/19-appendix-f-ddd-hexagonal/' | relative_url }}) | ✓ | ✓ |
| 21 | [Graceful Shutdown]({{ '/docs/21-appendix-h-shutdown/' | relative_url }}) | ✓ | ✓ |
| 22 | [L7 Routing]({{ '/docs/22-appendix-i-l7-routing/' | relative_url }}) | ✓ | ✓ |
| 24 | [Monolith to Microservices]({{ '/docs/24-appendix-k-monolith-to-microservices/' | relative_url }}) | ✓ | ✓ |
| 25 | [Caching Patterns]({{ '/docs/25-appendix-l-caching/' | relative_url }}) | ✓ | ✓ |
| 26 | [Failure Modes]({{ '/docs/26-appendix-m-failure-modes/' | relative_url }}) | ✓ | ✓ |
| 27 | [Feature Flags]({{ '/docs/27-appendix-n-feature-flags/' | relative_url }}) | ✓ | ✓ |
| 28 | [Newman API Testing]({{ '/docs/28-appendix-o-newman/' | relative_url }}) | ✓ | n/a |

**Legend:** ✓ = available, n/a = no application code (infrastructure or tooling only)

---

## Directory structure

```
examples/
  _infra/                    # shared composable infrastructure (Postgres, Kafka, LGTM, Redis, ...)
  NN-slug/
    verify.sh                # automated checks
    README.md                # how to run + what to observe
    db/init/                 # shared SQL schema (where applicable)
    cpp/
      compose.yaml
      Containerfile / services  # Drogon application code
```

Each implementation exposes its HTTP API on fixed ports with fixed container names, so
`verify.sh` needs no per-example configuration. A later Rust edition adds a `rust/`
directory beside `cpp/` that exposes the same API, so the same `verify.sh` validates both.

---

## Source code

All examples are in the
[`examples/`](https://github.com/{{ site.github_username }}/{{ site.github_repo }}/tree/main/examples)
directory of the GitHub repository.
