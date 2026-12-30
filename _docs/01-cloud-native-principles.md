---
title: "Cloud-Native Principles"
order: 1
part: "Foundations & the system"
description: "Cloud-native as a set of runtime properties, not a stack of tools: the six pillars, leaning on the platform, design-first contracts, and the twelve-factor app reframed by who owns each factor."
duration: 17 minutes
---

Before any pattern, the principles that justify them. "Cloud-native" is not a
list of products you adopt; it is a set of **runtime properties** a system has,
and every later choice in this book either earns or spends one of them.

## Six pillars

A cloud-native service exhibits six runtime properties, and the platform exists to
make each of them the default:

{% include excalidraw.html
   file="01-six-pillars"
   alt="A central hub labelled Cloud-native API on Kubernetes radiates spokes to six surrounding pillars: Disposable (fast start, clean stop, no local state), Resilient (timeouts, retries, circuit breakers, graceful degradation), Automatable (declarative config, GitOps and CRDs, self-healing), Observable (traces, metrics, logs, health, RED/USE signals), Elastic (scale to load, scale to zero with KEDA), and Loosely coupled (contracts not calls, async where it fits, independent deploy). A note reads: cloud-native is a set of runtime properties an API must exhibit to thrive on Kubernetes, not a checklist of tools."
   caption="Figure 1.1: Cloud-native in six pillars: the runtime properties an API must exhibit on Kubernetes" %}

Read each as a behaviour you design toward, not a product you install:

- **Disposable**: twelve-factor: fast start, clean stop, no local state, so the
  platform can move or restart it at will.
- **Observable**: it emits traces, metrics, and logs, and exposes health probes.
- **Resilient**: timeouts, retries, circuit breakers, graceful degradation.
- **Elastic**: it scales to load, and to zero.
- **Automatable**: declarative config, GitOps, self-healing.
- **Loosely coupled**: contracts not calls, async where it fits.

These six are the rubric for every pattern in this book. Hold each design decision up
to them.

## Lean on the platform

The most important move is to **lean on the platform instead of reimplementing
it.** Don't write your own retry library when the mesh does it at the wire; don't
build a bespoke autoscaler when KEDA scales on lag and request rate; don't
hand-roll metrics plumbing when OpenTelemetry and the LGTM stack give it to you.
Every line of resilience code you write *per service* is a line you maintain
forever and that drifts between teams. The platform makes the good behaviour the
default; your job is to stay out of its way and use it.

## Design-first: the contract precedes the code

Design-first is the cultural prerequisite for everything that follows. The
contract (OpenAPI, `.proto`, AsyncAPI) is agreed and registered *before* code
is written, owned by the producing domain, and gated in CI. Consumers code
against the contract and its generated stubs, never against your database. That
is what delivers independent deployability: the contract *is* the
service boundary. Skip it and you get distributed coupling: the worst of both
worlds.

## The twelve-factor app, revisited

The twelve-factor app is the 2011 Heroku methodology that first codified what we
now call cloud-native. It predates Kubernetes yet maps onto it almost perfectly.
Here are all twelve, one line each.

{% include excalidraw.html
   file="01-twelve-factors"
   alt="A grid of the twelve factors, each with a number, name, and one-line summary: 01 codebase (one repo, many deploys), 02 dependencies (declare and isolate), 03 config (read from the environment), 04 backing services (treat as attached resources), 05 build/release/run (keep the stages separate), 06 processes (stateless, share-nothing), 07 port binding (export a service via a port), 08 concurrency (scale out with processes), 09 disposability (fast start, graceful stop), 10 dev/prod parity (keep environments alike), 11 logs (treat as event streams), 12 admin processes (run as one-off tasks)."
   caption="Figure 1.2: The twelve factors at a glance" %}

The useful way to read it today is not to recite all twelve, but to split them by
**who owns each one**: the few you still write, versus the many the platform now
provides built in.

{% include excalidraw.html
   file="01-twelve-factor-ownership"
   alt="Two columns: the factors you still write per service (config from the environment, stateless processes, fast clean start and stop, logs as event streams, health and readiness probes) versus the factors the platform provides (build/release/run, concurrency and scaling, disposability, port binding, backing services, retries and timeouts)"
   caption="Figure 1.3: The twelve factors, split by who owns them" %}

The left column is your job; the right column is the platform's. The whole point
of a cloud-native service is to do the left column well and trust the right
column, which is exactly what this code does.

## Twelve factors, mapped to our system

Grouped by what each factor *asks of you*, the twelve land on concrete choices in
the running example, and most resolve to a platform default rather than code you
write.

{% include excalidraw.html
   file="01-factors-mapped"
   alt="Five rows mapping groups of factors to the system: build and ship becomes built once, run anywhere (one repo, pinned requirements, one image per release); configure becomes config from the environment (pydantic-settings, per-profile, secrets injected); run on the platform becomes disposable, stateless, scaled (KEDA scale-out and to-zero, fast start/stop, behind Istio); attach resources becomes backing services as swappable URLs (Postgres, Kafka via Strimzi, Apicurio, never in-process); operate becomes signals and admin off the hot path (OpenTelemetry to LGTM, admin as Jobs and CronJobs). Each row carries a section reference."
   caption="Figure 1.4: The twelve factors grouped by ask, mapped to where each lives in the system" %}

Five groups cover all twelve. *Build & ship* (codebase, dependencies, build/release/run,
parity) becomes one repo and one image per release. *Configure* (config) is read from
the environment. *Run on the platform* (stateless processes, concurrency, disposability,
port binding) is the runtime's job: KEDA scales it, Istio fronts it, the platform
disposes of it. *Attach resources* (backing services) makes Postgres, Kafka, and the
schema registry swappable URLs, never libraries compiled in. And *operate* (logs, admin
processes) pushes telemetry and one-off tasks off the request hot path, into
OpenTelemetry and Kubernetes Jobs. The section tags on each row point to where that
group is treated in depth: most of the twelve are now adopted, not authored.

## A twelve-factor service, ready for the platform

Two factors dominate the code you write: **config from the environment**
(factor III) and **health and readiness probes** the platform calls. Here it is
in C++.

{% include codetabs.html langs="C++" %}

```cpp
// main.cpp (excerpt), examples/01-cloud-native-principles/cpp; conan.lock pins every library
using Callback = std::function<void(const HttpResponsePtr&)>;
const char* env(const char* name, const char* fallback) {   // config from env, factor III
  const char* v = std::getenv(name);  return v ? v : fallback;   // unset: the default
}
int main() {
  g_version = env("SERVICE_VERSION", "1.0.0");
  g_pool = std::make_unique<cndp::PgPool>(
      env("PG_CONNINFO", "postgresql://appuser:apppass@postgres:5432/appdb"),
      std::atoi(env("PG_POOL_SIZE", "4")));
  app().registerHandler("/healthz", [](const HttpRequestPtr&, Callback&& cb) {
    Json::Value j;  j["status"] = "ok";  cb(HttpResponse::newHttpJsonResponse(j));  // liveness
  }, {Get});
  app().registerHandler("/readyz", [](const HttpRequestPtr&, Callback&& cb) {
    const bool db_ok = db_ready();             // SELECT 1 via the libpq pool (retry elided)
    Json::Value j;  j["status"] = db_ok ? "ready" : "down";
    auto resp = HttpResponse::newHttpJsonResponse(j);
    if (!db_ok) resp->setStatusCode(k503ServiceUnavailable);   // down: out of rotation
    cb(resp);
  }, {Get});
  app().addListener("0.0.0.0", 8080).run();    // factor VII: port binding
}
```

### How the code works

Two ideas run through that code:

1. **Config comes from the environment, never from a baked-in file.** The service
   reads `PG_CONNINFO`, `PG_POOL_SIZE` and `SERVICE_VERSION` through `std::getenv`
   and falls back to a default when a variable is unset. One
   image, many environments: factor III, and the thing that lets the same
   artifact run in dev, staging, and production unchanged.
2. **Two probes, not one.** *Liveness* answers "is the process up?" If it fails,
   the platform restarts the pod. *Readiness* answers "are my dependencies
   reachable?" If it fails, the platform stops routing traffic to this instance
   but leaves it running. Conflating the two is a classic mistake: a readiness
   blip should drain traffic, not trigger a restart loop. The probe reads the
   **status code**, not the body: Kubernetes counts any answer from 200 to 399 as
   ready, so `/readyz` answers `503` (with `"status": "down"` in the body for
   people) when the database is unreachable. The service writes the two handlers by
   hand and serves `/healthz` and `/readyz`; Spring Boot Actuator, SmallRye Health
   and ASP.NET Core health checks are the framework routes to the same pair, and
   Kubernetes calls them the same way.

Notice what *isn't* here: no retry logic, no scaling code, no port-binding
plumbing. Those are the right column of Figure 1.3: the platform's job.

## Build, run, observe

```bash
cd examples/01-cloud-native-principles/cpp
docker compose up -d --build --wait
cd ..
./verify.sh
```

`verify.sh` runs the language-agnostic end-to-end checks against the running stack (13/13 with the C++ services), asserting the service reports its name, version and config
source from the environment (Factor III), liveness stays `200` while readiness flips from
`200` to `503` and back as Postgres is stopped and restarted, and a CRUD round trip
(create an order, list it back) succeeds while the database is up.

With the service running, the probes are just HTTP. Hit liveness and readiness
with `curl` and confirm liveness returns healthy while the database is down but
readiness does *not*. That difference is the whole point. `curl -i
localhost:8080/readyz` should flip from `200` ready to `503` down as you stop the
database and back as you start it, without the process ever restarting.

The code is in [`examples/01-cloud-native-principles/`](https://github.com/{{ site.github_username }}/{{ site.github_repo }}/tree/main/examples/01-cloud-native-principles/). The run script there builds
and runs it; its `README.md` covers what it does and how to drive it.
