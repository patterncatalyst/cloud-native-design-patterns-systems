---
title: "Stream Processing"
order: 6
part: "Foundations & the system"
description: "Deriving new streams from streams: stateful, changelog-backed windowed aggregation, and KEDA scaling workers on consumer lag rather than CPU, down to zero when the topic is quiet."
duration: 18 minutes
---

A consumer reacts to one event at a time. A *stream processor* does something more:
it treats the stream as input to a standing computation and emits a new stream.
The previous chapter established that the log is a replayable source of truth; this
chapter builds standing computations on top of it.

## Derive new streams from streams

A stream-processing app is a **topology**: sources (input topics), stateful
processors (filter, join, window, aggregate), and sinks (output topics or stores).
The output of one topology is just another stream that other services consume.

{% include excalidraw.html
   file="06-derive-streams"
   alt="A streaming topology: the orders and payments topics feed a join-and-window operator (keyed by orderId, 5-minute tumbling, with a local state store); its output feeds an aggregate operator (count, sum, rate per merchant); that emits a derived revenue topic, which a Grafana dashboard reads."
   caption="Figure 6.1: A streaming app is a topology of sources, processors, and sinks; each output is just another stream" %}

Reading the topology left to right makes the pattern concrete: two input topics
(`orders` and `payments`) are joined and bucketed into five-minute tumbling windows
keyed by order id; the windowed result is aggregated into per-merchant counts, sums,
and rates; and that aggregate is published as a brand-new `revenue` topic that a
dashboard, or any other service, can consume. Nothing here calls another service
synchronously; each stage only reads a stream and writes a stream.

The word that matters is **stateful**. Unlike a simple consumer, these processors
keep local state (running totals, window buffers), and that state must survive
restarts. The fault-tolerance trick is a **changelog**: the local state store is
backed by a compacted Kafka topic, so if the pod dies, the state rebuilds by
replaying the changelog. That is fault-tolerant local state with no external
database in the hot path.

## A windowed aggregation

Here is the canonical example, revenue per merchant in tumbling five-minute
windows. The C++ example keeps bounded state in-process and reaches for Flink only
when the state outgrows a single worker.

{% include codetabs.html langs="C++" %}

```cpp
// stream-processor (excerpt, simplified): order.placed -> per-merchant tumbling
// windows -> revenue.by-merchant. Bounded state fits in-process; joins: Flink.
std::unordered_map<std::string, cndp::MerchantWindows> merchants_;  // open windows

void aggregate(const std::string& merchant, int64_t ts, const cndp::Decimal& amount) {
  auto it = merchants_.try_emplace(merchant,
                cndp::MerchantWindows(window_seconds_)).first;   // WINDOW_SECONDS
  auto update = it->second.apply(ts, amount);    // nullopt: late record, dropped
  if (!update) return;
  send("revenue.by-merchant", merchant,           // running total for the window
       cndp::revenue_json(merchant, *update), 0);
}

bool commit_batch() {                            // after each batch of up to 500
  producer_->flush(30000);                       // outputs delivery-reported first
  if (reports_.failed() > 0) return false;       // else exit, replay from last commit
  consumer_->commitSync();                       // then commit the input offsets
  return true;
}
// The example re-keys order.placed through a repartition topic first, so each
// merchant's records land on one partition and one instance.
```

### How the code works

The topology is: read `order.placed`, group by merchant, bucket into
five-minute windows, fold each window into a running total, and write the result to
a derived `revenue.by-merchant` stream. A changelog-backed store (the state store and changelog pair from
**05 · Event-Driven**) would let a window survive a pod kill, because the state
rebuilds by replaying the changelog topic. The C++ code keeps the window map in process,
which is fine while the state is bounded; once you need joins or state larger than a
worker, that is the signal to move to a dedicated engine like Flink rather than
hand-roll it.

## Delivery guarantees in stream processing

The windowed aggregation has a silent assumption: what happens when the worker
crashes mid-window, or when a message is delivered twice? Stream processing has three
delivery guarantee levels, and picking the right one is a design decision:

**At-most-once**: process each message zero or one times. Commit the offset *before*
processing. If the worker crashes after committing but before processing, the message
is lost. Fast but lossy; acceptable for metrics that tolerate sampling.

**At-least-once**: process each message one or more times. Commit the offset *after*
processing. If the worker crashes after processing but before committing, the message
is redelivered and processed again. This is the default in most Kafka consumers and
the approach this book prefers; paired with **idempotent handlers** (the same
discipline from the event-driven and workflows chapters), reprocessing is a no-op
and the combination is effectively once.

**Exactly-once**: process each message exactly once, even across crashes. Kafka
transactions wrap the consume-transform-produce cycle: the producer writes the
output records and the consumer's offsets in one transaction
(`send_offsets_to_transaction`), so a crash either rolls back both or commits both. The cost is higher latency (transaction
coordination) and the requirement that both input and output live on the same Kafka
cluster.

```properties
transactional.id=stream-processor-0   # producer: stable per instance; implies idempotence
isolation.level=read_committed        # consumer: skips aborted transactions
enable.auto.commit=false              # consumer: offsets commit inside the transaction
# Requires: Kafka broker >= 2.5
```

The example in this chapter does not set these: it runs at-least-once.

For most services in this stack, **at-least-once plus idempotency** is the right
default: it is simpler, works across cluster boundaries, and the idempotency
discipline is already required by Jobs, CronJobs, and queue workers anyway.
Exactly-once is worth the cost when the output of the stream processor is a *derived
fact* (like the revenue aggregation) that other services treat as authoritative and
where double-counting would be incorrect rather than merely redundant.

## Beyond tumbling windows

The revenue example uses a tumbling window: fixed-size, non-overlapping buckets.
Stream processors offer other window types, each suited to a different access
pattern:

{% include excalidraw.html
   file="06-window-types"
   alt="Three rows of window types. Tumbling: fixed 5-minute buckets with no overlap, so an event lands in exactly one window. Hopping (sliding): 5-minute windows that advance every 1 minute, overlapping, so an event lands in multiple windows, giving a smoothed view. Session: variable-length windows defined by an inactivity gap; no events for 10 minutes closes the window, suited to user-activity sessions."
   caption="Figure 6.3: Three window types: tumbling (fixed, no overlap), hopping (fixed, overlapping), and session (variable, gap-based)" %}

**Tumbling windows**: fixed-size, non-overlapping. Every event lands in exactly one
window. The revenue-per-merchant aggregation uses this: a clean five-minute bucket,
no overlap.

**Hopping (sliding) windows**: fixed-size, but the window advances by a smaller
interval. A five-minute window that advances every one minute produces overlapping
windows, giving a **smoothed** view: each output reflects the last five minutes of
data, updated every minute. Good for dashboards where a hard bucket boundary would
cause a visible cliff.

**Session windows**: variable-length, defined by an **inactivity gap**. No events
for the gap duration (say, 10 minutes) closes the window. This fits user-activity
patterns: a user's browsing session is a cluster of events with quiet gaps between
them, and the session window captures that shape without you picking an arbitrary
bucket size.

**Late-arriving data**: an event whose timestamp falls inside an already-closed
window. A **grace period** keeps a window open for an additional duration after its
nominal close, accepting late events. Events that arrive after the grace period are
dropped (or routed to a dead-letter topic). The example sets no grace period, so it
drops late records.
Flink extends this with **watermarks**, a system-wide notion of "how far behind
event-time we expect to be", which is essential for multi-source joins where
sources have different latencies.

**When to reach for Flink**: in-process stream processing, such as the C++
loop in this chapter's example, works well for single-topic,
bounded-state computations. Once you need **stream-to-stream joins** (correlate
orders with payments by key and time), **state larger than a single worker's
memory**, or **exactly-once across multiple Kafka clusters**, a dedicated engine
like Apache Flink is the right tool. Flink manages state snapshots, checkpointing,
and watermarks at a scale that in-process libraries don't attempt.

## Scale on the signal that matters

A stream processor's load is *backlog*, not CPU. The right scaling signal is
**consumer lag**: how far behind the log the workers are. KEDA reads that lag and
scales workers up, and **down to zero** when there is no lag. For
synchronous HTTP services the same KEDA closes the loop on request rate instead.
One mechanism, two signals.

{% include excalidraw.html
   file="06-scale-on-lag"
   alt="KEDA reads the consumer lag on the order.placed topic and scales the payment-consumer pods up when lag grows and down to zero when the topic is idle"
   caption="Figure 6.2: Scale on lag, not CPU, and to zero when the topic is quiet" %}

```yaml
# event-driven: scale consumers on Kafka lag
apiVersion: keda.sh/v1alpha1
kind: ScaledObject
metadata: { name: payment-consumer }
spec:
  scaleTargetRef: { name: payment-consumer }
  minReplicaCount: 0                     # scale to zero when there is no lag
  maxReplicaCount: 20
  triggers:
    - type: kafka
      metadata: { bootstrapServers: "cndp-kafka-bootstrap:9092", topic: order.placed,
                  consumerGroup: payment, lagThreshold: "100" }
---
# synchronous: scale the HTTP service on concurrent requests (KEDA http-add-on)
apiVersion: http.keda.sh/v1alpha1
kind: HTTPScaledObject
metadata: { name: order-service }
spec:
  hosts: [orders.example.com]
  scaleTargetRef: { name: order-service, service: order-service, port: 8080 }
  replicas: { min: 0, max: 30 }
```

The `lagThreshold: "100"` is the tuning knob: how many messages of backlog a
single worker is allowed before KEDA adds another. `minReplicaCount: 0` is the cost
lever: true scale-to-zero when the topic is quiet, springing back the moment lag
builds. Picking the signal (lag for events, request rate for HTTP) is the whole
point; scaling a backlog-bound consumer on CPU would miss the load entirely.

## Build, run, observe

```bash
cd examples/06-stream-processing/cpp
docker compose up -d --build --wait
cd ..
./verify.sh
```

`verify.sh` runs the language-agnostic end-to-end checks against the running stack (11/11 with the C++ services), asserting orders for two merchants land in the derived
`revenue.by-merchant` topic with a per-merchant aggregation, the `stream-processor` consumer
group exists, pausing that consumer and sending a burst of orders makes its lag on
`order.placed` rise above zero, resuming it drains the lag back down, and the burst's
merchant eventually shows up in the revenue stream (the windowed aggregation catching up
end to end).

Make lag visible, then make it move. Pause the `payment-consumer`, publish a burst
of `order.placed` with `hey` driving `order-service`, and watch the consumer-group
lag climb. Resume it and watch KEDA add replicas until the lag drains, then settle
back toward zero. The replica count tracking the lag curve, not CPU, is the
behaviour to confirm.

The code is in [`examples/06-stream-processing/`](https://github.com/{{ site.github_username }}/{{ site.github_repo }}/tree/main/examples/06-stream-processing/). The run script there builds and
runs it; its `README.md` covers what it does and how to drive it.
