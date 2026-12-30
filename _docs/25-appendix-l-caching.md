---
title: "Caching Patterns"
marker: "L"
label: "Appendix L"
order: 25
part: "Deep-dive appendices"
description: "Six standard caching patterns (cache-aside, read-through, write-through, write-around, write-back, and refresh-ahead), each with its consistency story, its failure mode, and when to reach for it; plus the anti-patterns and a decision guide."
duration: 24 minutes
---

Caching is one of the cheapest big performance wins, and the easiest to get
subtly wrong. The six patterns in this appendix all use the same pieces: an application, a cache
(Redis here), and a database. They differ in exactly two things: *who does the work* and
*what consistency story you get*. The discipline is to pick the pattern that matches the
consistency you need and the read/write profile you have, not the one
that sounds best. Every pattern here also adds an invalidation story and a failure-mode
story, so the appendix ends on the anti-patterns and a decision guide for mixing them.

## Five things a cache earns you

A cache is worth its complexity for five concrete reasons. **Application performance**: a
cache hit is microseconds where a database round trip is milliseconds, so the hot path gets
roughly 100× faster on hits. **Backend load**: caching shields the database from repeated
reads of unchanged data, offloading 80–95% of queries on read-heavy workloads with a sensible
TTL. **Throughput**: the same Pod fleet serves far more requests because it spends less time
waiting on the database. **Predictable performance**: p99 latency stops tracking database
load, because the hot path no longer contends on the same lock-bound resource as everyone
else. And **database cost**: fewer queries means smaller or fewer DB instances, a smaller
IOPS budget, and less replication bandwidth; the cache tier is almost always cheaper than the
DB tier it offloads. The trade-off, in one line: every cache adds a consistency story, an
invalidation story, and a failure-mode story, so pick the pattern that matches what you need.

## Cache-aside (look-aside): the default

Cache-aside is where everyone starts and the right choice for most reads: the application is
in charge. Try the cache; on a miss, read the database, populate the cache on the way back,
and return. It is explicit, debuggable, and has no magic: the cache is just a key-value store
and the app decides what to cache and when. The costs are that every read carries the if/else,
a miss costs two round trips, and the logic repeats across services unless you extract it. The
TTL is the consistency knob: longer means fewer DB hits and more stale-read risk. The one
discipline that keeps it correct is invalidating on writes.

{% include excalidraw.html
   file="24-cache-aside"
   alt="A client calls the application, which reads the cache (GET), falls back to the database with a SELECT on a miss, then populates the cache with SETEX before returning. The application coordinates every step."
   caption="Figure L.1: Cache-aside: the application coordinates; a miss costs two round trips" %}

{% include codetabs.html langs="C++" %}

```cpp
{% raw %}// Cache-aside with sw/redis++ + libpq.
#include <sw/redis++/redis++.h>
constexpr int TTL = 60;                       // seconds

Task<> Products::get(HttpRequestPtr req, auto cb, std::string pid) {
  auto key = "product:" + pid;
  if (auto cached = cache_.get(key)) {        // 1. lookup
    cb(json_response(*cached)); co_return;    //    hit
  }
  PgConn conn = co_await pg_.acquire();
  auto row = conn.exec_params(                // 2. miss → DB
    "SELECT id, name, price_cents FROM products WHERE id = $1", pid);
  if (row.empty()) throw HttpException{404};
  auto body = to_json(row).dump();
  cache_.setex(key, TTL, body);               // 3. populate
  cb(json_response(body));
}

Task<> Products::update(HttpRequestPtr req, auto cb, std::string pid) {
  auto body = req->bodyJson();
  PgConn conn = co_await pg_.acquire();
  conn.exec_params("UPDATE products SET name=$1, price_cents=$2 WHERE id=$3",
                   body["name"], body["price_cents"], pid);
  cache_.del("product:" + pid);               // 4. invalidate
  cb(json_response({{"ok", true}}));
}{% endraw %}
```

## Read-through: the cache fetches on miss

Read-through moves the database call from the application into the cache layer: the app calls
`cache.get()` and gets the value back, not knowing or caring whether the cache had it or had to
fetch it. The semantics are identical to cache-aside; the win is cleaner code with a single read
interface and no if/else in every caller. The cost is less control over what triggers a DB hit,
and you need a cache library that supports loaders. The platform frameworks supply this
declaratively (Spring's `@Cacheable`, Quarkus's `@CacheResult` and `Cache.get`, .NET HybridCache's
`GetOrCreateAsync`); with the raw Redis clients you wrap it yourself.

{% include excalidraw.html
   file="24-read-through"
   alt="A client calls the application, which calls cache.get on a single interface. On a miss the cache itself runs a loader against the database. The application never sees the database directly."
   caption="Figure L.2: Read-through: the cache library owns the miss; the app sees one interface" %}

{% include codetabs.html langs="C++" %}

```cpp
// Read-through wrapper. Caller calls get(); the template handles the rest.
template <typename T>
class ReadThrough {
  using Loader = std::function<Task<std::optional<T>>(const std::string&)>;
  sw::redis::Redis& redis_;
  Loader loader_;
  int ttl_;
  std::string prefix_;
 public:
  ReadThrough(sw::redis::Redis& r, Loader l, int ttl, std::string p)
    : redis_(r), loader_(std::move(l)), ttl_(ttl), prefix_(std::move(p)) {}

  Task<std::optional<T>> get(const std::string& id) {
    auto key = prefix_ + id;
    if (auto hit = redis_.get(key))           // cache hit
      co_return T::from_json(json::parse(*hit));
    auto value = co_await loader_(id);        // miss → loader
    if (value)
      redis_.setex(key, ttl_, value->to_json().dump());
    co_return value;
  }
};
// Wire once at startup — callers don't see Redis directly:
ReadThrough<Product> products{ redis_, &load_product_from_db, 60, "product:" };

Task<> Products::get(HttpRequestPtr req, auto cb, std::string pid) {
  auto p = co_await products.get(pid);
  cb(p ? json_response(*p) : not_found());
}
```

## Write-through: cache and DB written synchronously

When stale reads after a write are not acceptable, write-through updates both stores on the write
path: write the database, then write the cache, before the response returns. A read immediately
after a write sees the new value, and the cache is never stale for the writer. The costs are that
write latency is the sum of both stores, and there is no two-phase commit, so the discipline is to
write the DB first (the source of truth), write the cache second with a `SET` rather than an
invalidate, and pair it with a short TTL so any window of inconsistency self-heals. The platform
frameworks express it as `@CachePut` (Spring) or a direct `SetAsync` (FusionCache).

{% include excalidraw.html
   file="24-write-through"
   alt="A client sends a write to the application, which writes the database first as the source of truth, then writes (SET) the cache second, before responding. Both stores are updated on the write path."
   caption="Figure L.3: Write-through: DB first, cache second (SET, not invalidate); never stale, pays both latencies" %}

{% include codetabs.html langs="C++" %}

```cpp
{% raw %}Task<> Products::update(HttpRequestPtr req, auto cb, std::string pid) {
  auto body = req->bodyJson();
  auto key  = "product:" + pid;
  PgTxn txn = co_await pg_.begin();
  // 1. write the DB first — it's the source of truth
  txn.exec_params("UPDATE products SET name=$1, price_cents=$2 WHERE id=$3",
                  body["name"], body["price_cents"], pid);
  auto updated = txn.fetch_one(
    "SELECT id, name, price_cents FROM products WHERE id=$1", pid);
  co_await txn.commit();
  // 2. write the cache second — set, don't invalidate
  cache_.setex(key, TTL, to_json(updated).dump());
  cb(json_response({{"ok", true}}));
}{% endraw %}
```

## Write-around: writes skip the cache

When data is written far more often than it is read (audit logs, event records, telemetry), caching
every write is wasteful, because most entries expire before anyone reads them. Write-around writes
the database and leaves the cache alone; the next reader pays the miss and populates it. The cache
then holds only things being read, with no pollution by write-only data. The cost is that
the first read after every write is slow, so you pair write-around on the write side with cache-aside
or read-through on the read side. It is the right pattern for any append-heavy or mostly-written
workload.

{% include excalidraw.html
   file="24-write-around"
   alt="A client sends a write to the application, which writes only the database; the cache is untouched. A later read populates the cache lazily."
   caption="Figure L.4: Write-around: writes go to the DB only; the next read populates the cache" %}

{% include codetabs.html langs="C++" %}

```cpp
{% raw %}// Append-heavy data: events, logs, telemetry. Writes go straight to the DB.
Task<> Events::record(HttpRequestPtr req, auto cb) {
  auto body = req->bodyJson();
  PgTxn txn = co_await pg_.begin();
  txn.exec_params(
    "INSERT INTO events (id, type, payload, ts) VALUES ($1, $2, $3, NOW())",
    body["id"], body["type"], body["payload"].dump());
  co_await txn.commit();
  // deliberately NOT writing to cache — most events are never read again
  cb(json_response({{"ok", true}}));
}

// Read side is standard cache-aside
Task<> Events::get(HttpRequestPtr req, auto cb, std::string eid) {
  auto key = "event:" + eid;
  if (auto hit = cache_.get(key)) { cb(json_response(*hit)); co_return; }
  auto row = co_await pg_.fetch_one("SELECT * FROM events WHERE id=$1", eid);
  if (row.empty()) throw HttpException{404};
  auto body = to_json(row).dump();
  cache_.setex(key, 60, body);
  cb(json_response(body));
}{% endraw %}
```

## Write-back (write-behind): fast writes, eventual durability

Write-back is the fastest-write pattern and the one with the most caveats. The client writes to the
cache and gets an immediate ack (the cache is the source of truth for that window) while a
background flusher drains the cache to the database, batching writes for efficiency. Write latency
equals cache latency (microseconds), which is enormous throughput on write-heavy workloads. The cost
is durability: a cache crash before the flusher catches up loses unflushed writes, so the cache must
be configured for persistence (Redis AOF or RDB) and you must have thought about what "lost the last
few seconds of writes" means for the business. Reserve it for cases where write throughput is the
constraint *and* eventual durability is acceptable: real-time game state, telemetry with a
downstream aggregator, write-heavy buffering ahead of a slower store.

The API reflects the contract: a write answers `202 Accepted` because the value is queued, not yet
durable. A failed flush re-queues its entries and retries with backoff, up to a bounded number of
attempts, logging each failure; an entry that exhausts its attempts is parked on a failed set with its
value still in the cache, so an outage never drops a write silently.

{% include excalidraw.html
   file="24-write-back"
   alt="A client writes to the application, which writes to the cache and acks immediately. A background flusher drains dirty keys from the cache to the database asynchronously in batches."
   caption="Figure L.5: Write-back: ack at cache speed; a background flusher persists later; a crash before flush loses unpersisted writes" %}

{% include codetabs.html langs="C++" %}

```cpp
// cache-service main.cpp (excerpt), examples/25-caching/cpp: write-back
app().registerHandler("/write-back/metrics/{id}",   // cache_val {id, payload}; body {ok, ...}
    [](const HttpRequestPtr& req, Callback&& callback, const std::string& id) {
      redis_set("metric:" + id, writer.write(cache_val), std::chrono::hours(1));  // 1. cache
      redis_sadd("writeback:dirty", "metric:" + id);  // 2. mark dirty
      auto resp = HttpResponse::newHttpJsonResponse(body);  resp->setStatusCode(k202Accepted);
      callback(resp);                                 // 3. 202: queued, not yet durable
    }, {Put});
void writeback_flusher() {                          // std::thread, joined at shutdown
  std::map<std::string, int> attempts;  int failures = 0;   // per-key failure count
  while (!g_shutdown) {   // ... each cycle first sleeps std::min(2 << failures, 8) s
    for (const auto& key : redis_smembers("writeback:dirty")) {  // key -> id, cached payload
      auto res = g_flush_db->exec("INSERT INTO metrics (id, payload) VALUES ($1, $2) "
          "ON CONFLICT (id) DO UPDATE SET payload = EXCLUDED.payload, ts = NOW()",
          {id, payload});
      if (res && PQresultStatus(res.get()) == PGRES_COMMAND_OK) {
        redis_srem("writeback:dirty", key);  attempts.erase(key);  continue;  // DB has it
      }                                             // failed: stays dirty, retried next cycle
      if (++attempts[key] >= kMaxFlushAttempts)     // bounded: park after 5 attempts
        { redis_sadd("writeback:failed", key);  redis_srem("writeback:dirty", key); }
    }   // ... failures + 1 (at most 2) after a cycle with a failure, 0 after a clean one
  }
}
```

## Refresh-ahead: keep hot keys warm

Plain cache-aside has a latency cliff: while a key is cached reads are fast, but the instant its TTL
expires the next reader pays the slow DB fetch. For homepage data, top products, or frequently-queried
entities that spike is user-visible. Refresh-ahead pre-empts it: a background task tracks a set of hot
keys and refreshes their values from the database *before* the TTL fires, so users always read warm
cache. The cost is extra DB load for keys that might not be requested again, plus the need to identify
which keys are hot: typically by touching a Redis sorted set on every read. Use it where miss latency
on a small hot set matters more than DB throughput.

{% include excalidraw.html
   file="24-refresh-ahead"
   alt="A client reads through the application from a cache that is always warm. A background refresher tracks hot keys and fetches them from the database before their TTL expires, refreshing the cache so users never hit a cold miss."
   caption="Figure L.6: Refresh-ahead: a background task re-warms hot keys before TTL, eliminating user-visible cold misses" %}

{% include codetabs.html langs="C++" %}

```cpp
// A jthread refreshes hot keys (a sorted set, touched at read time) before TTL.
constexpr int TTL_S = 60;
constexpr int REFRESH_BEFORE_S = 10;

Task<> Products::get(HttpRequestPtr req, auto cb, std::string pid) {
  auto key = "product:" + pid;
  cache_.zadd("product:hot", pid, now_seconds());  // touch
  if (auto hit = cache_.get(key)) { cb(json_response(*hit)); co_return; }
  auto row = co_await pg_.fetch_one("SELECT * FROM products WHERE id=$1", pid);
  if (row.empty()) throw HttpException{404};
  auto body = to_json(row).dump();
  cache_.setex(key, TTL_S, body);
  cb(json_response(body));
}

void refresher(std::stop_token st) {
  while (!st.stop_requested()) {
    std::this_thread::sleep_for(5s);
    cache_.zremrangebyscore("product:hot", 0, now_seconds() - 300);
    std::vector<std::string> hot;
    cache_.zrange("product:hot", 0, -1, std::back_inserter(hot));
    for (auto& pid : hot) {
      auto ttl = cache_.ttl("product:" + pid);
      if (ttl > 0 && ttl < REFRESH_BEFORE_S) {     // danger zone
        auto row = pg_.fetch_one("SELECT * FROM products WHERE id=$1", pid);
        if (!row.empty())
          cache_.setex("product:" + pid, TTL_S, to_json(row).dump());
      }
    }
  }
}
```

## When not to cache, and what to watch for

Caching is a complexity tax, only worth paying when reads hurt: the cheapest cache is no
cache, so if reads are already fast, don't add one. The failure modes to design against:

- **Don't cache rarely-read data.** Caching write-once-read-never data thrashes the cache and gains
  nothing. Profile read patterns first.
- **Don't cache without a TTL.** An unbounded cache grows until it evicts at random, a failure that is
  hard to diagnose because it is unpredictable. Always set an explicit TTL or a `maxmemory-policy`
  (`allkeys-lru` is the typical default); an unbounded Redis with no eviction policy will OOM-kill
  itself.
- **Avoid cache stampedes (thundering herd).** When a hot key expires and many concurrent readers all
  miss at once, they all hit the database simultaneously and it can tip over. Mitigate with a per-key
  lock in the loader (only one fetches, the rest wait), with refresh-ahead, or by jittering TTLs
  slightly per entry so similar keys don't expire together.
- **Watch cache-aside or write-around without invalidation.** The write goes to the DB but a stale
  cached value can persist for the full TTL: the most common stale-data bug in production. Invalidate
  on every write, or use a shorter TTL.
- **Never treat the cache as the source of truth.** A cache outage must mean slower reads, not data
  loss, so always have a DB fallback path, and test it by stopping Redis in staging.

## Choosing the right caching pattern

The patterns are not mutually exclusive; matching them to read/write profiles is the engineering work.
**Cache-aside** is the default for most reads: explicit control, reads dominating writes.
**Read-through** is the same semantics with cleaner code when you have a loader-capable library.
**Write-through** trades write latency for zero stale-read risk, and fits read-heavy data with
infrequent but consistency-critical writes (financial, healthcare, regulatory). **Write-around** suits
append-heavy workloads (telemetry, events, logs) where re-reads are rare. **Write-back** is the niche
extreme-write-throughput pattern, valid only when eventual durability is acceptable and the cache is
configured for persistence. **Refresh-ahead** is the hot-key pattern, eliminating user-visible misses on
a small identified hot set at the cost of extra DB load on it. Most production systems run cache-aside
for the bulk of traffic, layer refresh-ahead on the hot keys they have identified, and use write-through
only where stale reads are forbidden: a mix, not a single rule.

## Build, run, observe

```bash
cd examples/25-caching/cpp
docker compose up -d --build --wait
cd ..
./verify.sh
```

`verify.sh` runs the language-agnostic end-to-end checks against the running stack (29/29 with the C++ services), asserting cache-aside with invalidation on update, read-through,
write-through, write-around, write-back with a 202 and a flush retry across a Postgres outage,
refresh-ahead with hot-set tracking, and degradation (not failure) when Redis is stopped and
restarted.

Prove the two properties that matter: the cache offloads the database, and a cache outage
degrades rather than breaks. Put read load on the cache-aside endpoint with `hey` and watch the
database's query counter (Postgres `pg_stat_statements`, or the query log): after the first miss per
key the DB call count should flatten while throughput climbs, and p99 should drop sharply: that is the
offload working. Then, with load still running, **stop Redis**. The correct behaviour is that latency
rises (every read becomes a DB read) but requests still return `200`; if you instead see `5xx`, the
cache is wired as a source of truth rather than an optimisation, which is the one caching mistake you
cannot ship. Finally, for write-through, write a key and immediately read it back: the read must return
the new value with no DB round trip; for write-around, write then read and confirm the first read is a
miss (the DB log shows the `SELECT`) while the second is a hit.
