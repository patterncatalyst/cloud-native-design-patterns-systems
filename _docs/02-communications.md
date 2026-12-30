---
title: "Communications"
order: 2
part: "Foundations & the system"
description: "Four interaction styles and four defaults (REST at the edge, gRPC for internal calls, GraphQL for composed reads, async events for facts) and pushing resilience onto the mesh instead of into your code."
duration: 20 minutes
---

A service talks to the world and to its peers, and the mistake is using one wire
for everything. There are four interaction styles, and each has a default that
fits it. Real systems use all four; the skill is matching each call to the right
one.

- **REST** for the public, edge surface: reach and caching matter most.
- **gRPC** for internal service-to-service calls: latency and streaming matter.
- **GraphQL** for client-driven reads that compose many sources in one round trip.
- **Async events** for decoupled facts that fan out to whoever cares.

{% include excalidraw.html
   file="02-pick-protocol"
   alt="Four columns of interaction styles, each tagged sync or async: REST/HTTP (public and edge surface, wide reach, cacheable, resource-shaped, OpenAPI-described), sync; gRPC (internal service-to-service, low latency, streaming, schema-first proto, grpc + protobuf), sync; GraphQL (client-driven reads, compose many sources, one round-trip, schema (SDL) + resolvers), sync; and Async/events (fire-and-forget facts, decoupled in time, fan-out to many, Kafka/Pulsar), async."
   caption="Figure 2.1: Four interaction styles, four defaults: three synchronous, one asynchronous" %}

Read it by the sync/async tags along the bottom: REST, gRPC, and GraphQL are all
request/response (the caller waits) while events are fire-and-forget. Three of the
four couple the caller to the callee's availability for the duration of the call; only
the fourth breaks that coupling. Choosing a style is therefore choosing how much
availability you are willing to inherit: the thread that runs through this chapter.
REST wins where reach and caching matter; gRPC where an internal hop must be fast and
strongly typed; GraphQL where one client read would otherwise be a handful of round
trips; and events wherever immediacy is not strictly required.

Two interaction styles are deferred from this chapter. **GraphQL** gets
its own treatment in **03 · Composition**, because GraphQL is fundamentally a
composition pattern: a gateway that fans out to REST and gRPC back-ends, and that
context matters more than the wire format. **WebSockets** are covered in
**Appendix C · WebSockets at Scale**, because long-lived, stateful sockets behave so
differently on Kubernetes (pinned to a pod, fighting the HPA, needing a backplane) that
mixing them into this chapter would bury the scaling concerns that define them.

## REST at the edge

This is the public surface: in our system, `order-service`. Four things teams
routinely get wrong, and the code gets right: resource-shaped URLs (nouns, not
verbs), request and response contracts validated before bad input reaches your
logic, correct status codes (**201** on create, not 200), and **cursor**
pagination rather than offset (offset breaks under concurrent writes and slows
down at depth).

{% include codetabs.html langs="C++" %}

```cpp
// orders_controller.h — Drogon controller; the OpenAPI YAML is the contract
struct OrderIn { std::string sku; int quantity; };
struct Order   { std::string id, sku, status; int quantity; };

class Orders : public drogon::HttpController<Orders> {
 public:
  METHOD_LIST_BEGIN
    ADD_METHOD_TO(Orders::place, "/orders", Post);
    ADD_METHOD_TO(Orders::list,  "/orders?after={1}&limit={2}", Get);
  METHOD_LIST_END
};

// orders_controller.cc — body validated against the YAML, 201 on create
Task<> Orders::place(HttpRequestPtr req, auto cb) {
  auto in = co_await parse_validated<OrderIn>(req);    // throws → 400
  Order o = co_await orders.create(in);
  co_await events.publish("order.placed", o);          // emit (made safe in ch. 04)
  auto r  = HttpResponse::newHttpJsonResponse(to_json(o));
  r->setStatusCode(k201Created);                       // 201, not 200
  cb(r);
}
```

The `events.publish("order.placed", …)` line is shown in simplified form here so the focus
stays on the edge concerns; **04 · Data** makes that emission transactionally safe
with the outbox. Drogon generates no OpenAPI document from its handlers, so the OpenAPI YAML is
written first and registered as the contract, and the controller implements it.

## gRPC for internal calls

Between internal services (`order-service` calling `inventory`), reach for gRPC:
binary, multiplexed over HTTP/2, fast, and streaming-capable. The crucial point is
that the **`.proto` is the contract**, and it lives in the registry exactly like
OpenAPI. Any language can use the same file; each side generates typed stubs
from it, so nobody hand-writes JSON parsing.

```proto
// inventory.proto — the contract, registered in the API registry
syntax = "proto3";
service Inventory {
  rpc ReserveStock (ReserveRequest) returns (ReserveReply);
}
message ReserveRequest { string sku = 1; int32 quantity = 2; }
message ReserveReply   { bool reserved = 1; int32 remaining = 2; }
```

The field numbers (`= 1`, `= 2`) are the wire contract, not cosmetic: **Appendix B**
explains exactly why they can never be reused. Generate stubs with `protoc` or `buf`,
and both sides share types.

The server side is generated too: you implement the service interface the `.proto`
produces and fill in the one method, never touching the wire format itself.

{% include codetabs.html langs="C++" %}

```cpp
// inventory_service.cc — grpc++ sync API; generated Inventory::Service base
class InventoryServiceImpl final : public Inventory::Service {
  grpc::Status ReserveStock(grpc::ServerContext* ctx,
                            const ReserveRequest* req,
                            ReserveReply* reply) override {
    int remaining = stock_.reserve(req->sku(), req->quantity());  // generated accessors
    reply->set_reserved(remaining >= 0);
    reply->set_remaining(std::max(remaining, 0));
    return grpc::Status::OK;
  }
  Stock stock_;
};
```

There is no socket code, no serialisation, no HTTP/2 framing: the generated base class
handles all of it. Your method receives a typed `ReserveRequest` and returns a typed
`ReserveReply`, and you implement the one `ReserveStock` method.

## Synchronous coupling vs. asynchronous facts

This is the central trade-off of the whole book in one picture. A synchronous
call couples caller to callee in *time* and *availability*: if `payment` is down,
the order request fails too, and availability multiplies downward across a chain.
Emitting `order.placed` as a fact lets the order succeed immediately; consumers
that were down catch up from the log later.

{% include excalidraw.html
   file="02-sync-vs-async"
   alt="Top row: order makes a synchronous call to payment and blocks on it, so if payment is down the order fails. Bottom row: order emits an order.placed fact to Kafka, and consumers catch up from the log independently"
   caption="Figure 2.2: A blocking call couples availability; a published fact decouples it" %}

The rule: reach for async wherever immediacy isn't strictly required. A call you
*must* wait for is a call whose availability you have inherited.

## Resilience as configuration, not per-call code

Your app speaks plain HTTP or gRPC to localhost; the Istio sidecar (Envoy)
intercepts and adds mTLS, retries, timeouts, and telemetry **on the wire**,
uniformly, for every service, with zero application code. This ties straight back
to the principles chapter: resilience and security become platform defaults, not
per-service reimplementations.

{% include excalidraw.html
   file="02-mesh-handles-wire"
   alt="Two pods, each containing an app (a REST or gRPC server speaking plain localhost) beside an istio-proxy Envoy sidecar that handles mTLS, retries, timeouts, and traces. The two sidecars communicate over mutual TLS, encrypted and authenticated. The istiod control plane distributes policy, SPIFFE identity, and telemetry config to both pods."
   caption="Figure 2.3: The mesh moves cross-cutting concerns off your code: sidecars handle mTLS, retries, timeouts, and telemetry, configured by istiod" %}

Each pod runs your service next to an Envoy sidecar. Your code talks plain HTTP or gRPC
to localhost; the sidecar intercepts every call, adds mutual TLS so traffic between pods
is encrypted and authenticated by SPIFFE identity, and applies the retry and timeout
policy. The istiod control plane distributes that policy and identity to every sidecar,
so the behaviour is uniform and centrally configured rather than coded per service. The
`VirtualService` is how that policy is expressed:

```yaml
# Istio VirtualService — retries and timeout for inventory, as config not code
apiVersion: networking.istio.io/v1
kind: VirtualService
metadata: { name: inventory }
spec:
  hosts: [inventory]
  http:
    - timeout: 2s
      retries:
        attempts: 2                 # bounded — never an unbounded retry storm
        perTryTimeout: 800ms
        retryOn: connect-failure,unavailable
      route:
        - destination: { host: inventory }
```

The critical word is **bounded**: `attempts: 2`, not infinite. Unbounded
client-side retries are how a brief blip becomes a full outage: every caller
piles onto the struggling service in a retry storm. Putting the policy in the mesh
means one bounded, observable rule for every caller, instead of each team
re-inventing (and mis-tuning) retries in code.

## Build, run, observe

```bash
cd examples/02-communications/cpp
docker compose up -d --build --wait
cd ..
./verify.sh
```

`verify.sh` runs the language-agnostic end-to-end checks against the running stack (10/10 with the C++ services), asserting a create returns `201` with an id and status, a bad
body returns `422` before business logic runs, cursor pagination returns a page with a
`next_cursor`, an order with available stock comes back confirmed while one exceeding stock
is rejected (the gRPC stock reservation), a GraphQL orders query returns data, and the
`order.placed` Kafka topic exists after a create.

Use plain tools. `curl` and Postman exercise the REST contract: confirm a create
returns **201** and that a bad body returns **400** before your logic runs.
`ghz` throws gRPC load at `inventory` so you can watch the Istio timeout and
bounded retries behave under pressure rather than trusting they do.

The code is in [`examples/02-communications/`](https://github.com/{{ site.github_username }}/{{ site.github_repo }}/tree/main/examples/02-communications/). The run script there builds and runs
it; its `README.md` covers what it does and how to drive it.
