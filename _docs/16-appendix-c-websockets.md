---
title: "WebSockets at Scale"
marker: "C"
label: "Appendix C"
order: 16
part: "Deep-dive appendices"
description: "The protocol we left out of the main interaction styles, because it behaves so differently on Kubernetes: why long-lived sockets fight stateless scaling, and the pub/sub backplane plus resume-don't-restart posture that fix it."
duration: 28 minutes
---

WebSockets get their own appendix instead of a place in the main interaction-styles
discussion because they behave so differently on Kubernetes. A WebSocket is long-lived,
stateful, and **pinned to a pod**: the opposite of the disposable, stateless
request the platform is built around.

## A WebSocket endpoint and the problem hiding in it

This is an ordinary WebSocket endpoint. Look at its connection registry: it's
**per-pod, not shared.** That single fact is the entire scaling problem.

{% include codetabs.html langs="C++" %}

```cpp
// Drogon WebSocket endpoint — per-pod state; the scaling problem starts here.
class OrderWs : public drogon::WebSocketController<OrderWs> {
 public:
  WS_PATH_LIST_BEGIN
    WS_PATH_ADD("/ws", drogon::Get);
  WS_PATH_LIST_END
  // handleNewMessage and handleConnectionClosed omitted
  void handleNewConnection(const HttpRequestPtr& req,
                           const WebSocketConnectionPtr& conn) override {
    std::lock_guard lk{mu_};
    clients_[req->getHeader("X-Client-Id")] = conn;  // THIS pod owns it; not shared!
  }
 private:
  std::mutex mu_;
  std::unordered_map<std::string, WebSocketConnectionPtr> clients_;
};
```

Drogon WebSocket routes do not bind `{name}` path parameters, so the example's pre-routing advice rewrites
`/ws/<id>` to `/ws` and passes the id in the `X-Client-Id` header.

## Why WebSockets fight Kubernetes scaling

Once a connection is established through the load balancer, it is pinned to one pod
for its whole lifetime. Two problems follow:

- **Scale-up**: the HPA or KEDA adds `ws-pod-3`, but it gets *zero* existing
  connections. New pods only receive *new* connections, so load stays lopsided and
  the new capacity barely helps the pods already saturated.
- **Scale-down**: killing a pod drops *every* connection it held at once. The
  clients must all reconnect simultaneously: a thundering herd you caused
  yourself.

And because the registry is per-pod, a message for user X is undeliverable from any
pod that doesn't happen to hold X's socket.

{% include excalidraw.html
   file="16-ws-scaling-problem"
   alt="Clients hold long-lived ws connections through a Service or load balancer that is sticky per connection. ws-pod-1 holds 120 connections and ws-pod-2 holds 118, but a newly added ws-pod-3 holds 0: the scale-up problem, since a new pod gets no existing connections, only new ones. Killing a pod is the scale-down or rollout problem: it drops every connection it was holding at once."
   caption="Figure C.1: A WebSocket pins to a pod, so scale-up leaves new pods idle and scale-down drops every connection at once" %}

## Scaling out: a pub/sub backplane

The fix keeps the part that's fine (each pod still owns only its own sockets) and
adds a shared **backplane** that every pod subscribes and publishes to: **Redis
pub/sub** for low latency, or a **Kafka topic** when you want durability and replay.
To send to user X, any pod publishes to the backplane; the pod that holds
X's socket is subscribed, receives it, and writes it down the wire. No pod needs to
know where any client lives.

{% include excalidraw.html
   file="16-ws-backplane"
   alt="Three WebSocket pods each own only their own sockets; all subscribe and publish to a shared Redis or Kafka backplane. A message for client X arrives at ws-pod-1, which publishes to the backplane; the backplane delivers it to ws-pod-2, which holds X's socket"
   caption="Figure C.2: Externalised fan-out: the backplane routes each message to whichever pod holds the client" %}

For the payload itself, frame messages as **binary protobuf** rather than JSON
text: smaller and faster on a hot socket, and versioned by the same field-number
rules as gRPC (see **Appendix B**).

## Failure handling: resume, don't restart

The cloud-native posture is to treat every connection as disposable and design for
its loss:

- **Heartbeats** (ping/pong) detect a dead link in seconds; raw TCP can hang for
  minutes before noticing.
- On a drop, the client **reconnects with exponential backoff plus jitter**, so a
  mass disconnect doesn't become a synchronised reconnect storm.
- The client **resumes from the last acknowledged sequence number** (a monotonic
  per-connection counter) so the server replays only what was missed instead of
  restarting the stream. Resume, don't restart.

{% include excalidraw.html
   file="16-ws-resume"
   alt="A sequence between a client and a ws-pod. A ping/pong heartbeat detects a dead link; the connection is lost; the client reconnects with backoff and jitter; it resumes by sending its last acknowledged sequence number (1042); the pod replays only the missed events (1043 to 1050), which are idempotent; the stream is live again, at-least-once and deduplicated by sequence."
   caption="Figure C.3: Resume, don't restart: detect the drop, reconnect with backoff, and replay only what was missed from the last acked sequence" %}

## Binary framing with protobuf over WebSockets

The backplane section said to frame messages as binary protobuf; here is what that
means on the wire. Every message is one versioned **Envelope**: a thin protobuf
wrapper carrying a `version`, the per-connection `seq` that resume already relies on,
a `type` discriminator, and the actual event as nested `payload` bytes. It is sent
as a WebSocket *binary* frame, not a text frame.

```proto
syntax = "proto3";

package cndp.ws.v1;

// Every frame on the client wire is one Envelope in a binary WebSocket frame.
// `type` is the payload's message name (for example "Notice"); `payload` is that
// message, serialized. Only group deliveries are numbered (seq >= 1); control
// replies carry seq 0.
message Envelope {
  uint32 version = 1;
  uint64 seq = 2;
  string type = 3;
  bytes payload = 4;
}

enum DeliveryMode {
  DELIVERY_MODE_UNSPECIFIED = 0;  // treated as MUST_DELIVER
  MUST_DELIVER = 1;
  LIVE_FEED = 2;
}
```

{% include excalidraw.html
   file="16-ws-protobuf-envelope"
   alt="A producer encodes to bytes; the bytes travel inside a WebSocket binary frame (opcode 0x2) made of four fields: version (uint32 = 1), seq (uint64 = 1043), type (the string OrderPlaced), and payload (protobuf bytes, highlighted); a consumer decodes and dispatches. The envelope is versioned by field number like gRPC: add fields, never renumber."
   caption="Figure C.4: A versioned protobuf Envelope carried in one binary WebSocket frame" %}

The wins are the same three gRPC gets from protobuf: the frame is **smaller** (no
field names on the wire), **cheaper to parse** than re-parsing JSON on every hot
message, and **versioned by field number**: add a field, never renumber, exactly as
in **Appendix B**. `encode` builds the Envelope, stamps it with wire version 1, and
`reply` writes it as one binary frame. `type` carries the payload's protobuf message name,
so the sender never keeps a separate list of strings.

{% include codetabs.html langs="C++" %}

```cpp
// Encode one Envelope; reply() sends it as a binary frame
std::string encode(std::uint64_t seq, std::string_view type, std::string_view payload) {
    Envelope env;
    env.set_version(kWireVersion);
    env.set_seq(seq);
    env.set_type(std::string(type));
    env.set_payload(std::string(payload));
    return env.SerializeAsString();
}
void reply(const WebSocketConnectionPtr& conn, const google::protobuf::Message& m) {
    conn->send(cndp::ws::encode(0, m), WebSocketMessageType::Binary);
}
```

### Receiving and dispatching the envelope

The receive side parses the `Envelope`, checks its version, and looks `type` up in a
registry of handlers. Each handler is wrapped by `typed<M>`, which parses the payload as
its message type and answers a malformed payload with an `Error`. An unknown type or a
version other than 1 also gets an `Error`, and the connection stays open. The server
speaks binary only: a text frame closes the connection with code 1003.

{% include codetabs.html langs="C++" %}

```cpp
// A registry entry: the handler, and whether the session must be open first
struct Entry {
    bool needs_session;
    Handler run;
};

// Ping's handler, as registered
    t[name_of<Ping>()] = {true, typed<Ping>([](Conn&, const WebSocketConnectionPtr& conn, const Ping&) {
        Pong pong;
        pong.set_pod(g_rt->hub.pod());
        reply(conn, pong);
    })};

// Look up the type and run the handler
        const auto& table = registry();
        const auto it = table.find(env.type());
        if (it == table.end()) {
            reply_error(conn, "unknown type " + env.type());
            return;
        }
        it->second.run(*ctx, conn, env);
```

### Groups

A session joins groups with `Subscribe` and leaves them with `Unsubscribe`. Every session
also joins the group `client:<id>` on its own, so a message to one client is a message to a
group of one, and the server has a single fan-out path. A delivery to a group is one
`Notice`:

```proto
message Subscribe { string group = 1; }
message Unsubscribe { string group = 1; }
message Notice {
  string group = 1;
  string text = 2;
  string origin_pod = 3;
}
```

`POST /send` publishes one `Fanout` to the Redis channel `ws:fanout`. Every pod is subscribed
and delivers it to its own members of the group, the sender's pod included, so a delivery takes
the same path whichever pod received the request.

### Resuming a session

The first frame on a new connection is either `Hello`, which opens a session, or `Resume`,
which reattaches to one. `Welcome` answers both, carrying the session id and a resume
token. The token travels in a frame, never in the URL, so it stays out of access logs.

When a must-deliver connection drops, the session stays in pod memory for 10 seconds,
keeping up to 256 frames. A reconnecting client sends `Resume` with its session id, the
token, and the last `seq` it acknowledged. The server drops everything up to that `seq`
and replays the rest, in order, before any new delivery. It refuses the resume with an
`Error` and a close of 1008 when the token is wrong, the session has expired, more than
256 frames arrived while the client was away, the client's `seq` is older than the
oldest retained frame, or the client's `seq` is ahead of the last frame sent.

The example keeps the window in the memory of one pod, so a resume goes back to the pod
that holds the session. Keeping the retained frames in a Redis stream keyed by `seq`
extends resume to any pod, which is what failover relies on. A
live-feed session is discarded on disconnect.

## Failover without interruption

Resume is the client-side mechanic; **failover** is what it buys you when a whole pod
goes away: a rollout, a scale-down, or a crash. The socket drops, the client
reconnects through the Service, and the load balancer lands it on *some other* pod,
never the dead one. That only works because the backplane already decoupled delivery
from placement: any pod can serve any client, so the new pod is as good as the old
one. The client then resumes from its last acked `seq`, and the new pod replays only
the missed range. The user sees a brief reconnect, not a lost stream.

{% include excalidraw.html
   file="16-ws-failover"
   alt="A client that resumes at seq 1043 reconnects with backoff through the LB or Service. The dashed path to ws-pod-2, now terminated, is marked gone; the client lands instead on ws-pod-5, which holds the new socket. ws-pod-5 subscribes to the Redis or Kafka backplane and replays events with seq greater than 1042. The takeaway: backplane plus per-connection seq means a pod dies and the client loses nothing."
   caption="Figure C.5: Failover without interruption: reconnect lands on a live pod, which replays the gap from the backplane" %}

The one requirement is that the missed range be *reconstructable* from somewhere the
new pod can reach. A Kafka backplane with retention provides this directly: the new pod
seeks to `seq + 1` and replays. With Redis pub/sub, which has no history, pair it with
a short server-side window (or a Redis stream) keyed by sequence so the gap can
be re-sent. The retained window in "Resuming a session" is that structure held in one
pod's memory; a Redis stream makes it reachable from every pod. Either way the contract is
at-least-once, deduplicated by `seq`.

## Performance

A WebSocket's entire value is amortising one handshake across thousands of messages,
so performance work is mostly about keeping the *per-message* cost low and the
*per-connection* memory bounded.

| Lever | Why it matters |
|---|---|
| **Binary protobuf frames** | fewer bytes and a cheaper parse than JSON text on every hot message |
| **One upgrade, then raw frames** | no per-message HTTP request/response or header overhead: the handshake is paid once |
| **Bounded unacknowledged frames per connection (backpressure)** | a slow consumer cannot grow the window without limit; skip the update or close the connection rather than OOM |
| **Coalesce small messages** | batch a burst into one frame to cut syscalls and framing overhead |
| **Tuned heartbeats** | ping often enough to detect a dead link in seconds, rarely enough not to wake every idle connection constantly |
| **Per-pod connection caps** | memory-per-connection × cap sizes the pod; scale and trigger on connection count, not CPU |

The throughline of the WebSocket patterns: most of these are the same levers
that make the system *scale*: bounded buffers and connection caps are what let the
HPA reason about a pod, and binary framing is what keeps the backplane cheap.

## Backpressure in practice

The performance table lists bounding unacknowledged frames as a lever; here is what that looks
like with Drogon. `WebSocketConnection::send` never blocks: it queues whatever the socket does not take
at once in the connection's output buffer, and that buffer has no limit. A client that reads slower
than the server writes therefore grows the buffer until the pod runs out of memory, and
the server cannot see the problem from `send` alone.

The bound has to be counted by the application. Keep a window of frames each connection
has not yet acknowledged: the client acks a sequence number, and every frame up to that
number leaves the window. When the window is full, the policy depends on the feed. A
**must-deliver** client is closed with close code 1008 (policy violation), because it is
stuck and a reconnect with resume replays what it missed. A **live feed** such as a
dashboard skips the new update, because the next update replaces the stale one anyway.

The example counts the window in `SessionHub::push`. It allows 16 unacknowledged frames
per connection and keeps up to 256 frames for a detached session. The decision runs under
the hub's lock, so sequence numbers match the order frames reach the wire:

{% include codetabs.html langs="C++" %}

```cpp
void SessionHub::push(Session& s, const Fanout& f, Clock::time_point now, std::vector<PendingClose>& closes) {
    const bool full = s.attached && s.window.size() >= limits_.ack_window;
    if (s.mode == LIVE_FEED && full) {
        ++s.skipped;
        return;
    }
    // (the retention-cap check sits here)
    const std::uint64_t seq = s.next_seq++;
    std::string bytes = encode(seq, f.type(), f.payload());
    s.window.push_back({seq, bytes});
    if (!s.attached) return;
    if (full) {
        closes.push_back({s.link.close, kCloseViolation, "ack window full"});
        detach_locked(s, now);
        return;
    }
    s.link.send_binary(std::move(bytes));
}
```

{% include excalidraw.html
   file="16-ws-ack-window"
   alt="Diagram of the ack window for one client: frames with seq 1 to 16 are in flight and none is acked, so the window is full. When the next update needs a slot, a must-deliver session is closed with 1008 and its frames are retained for resume, while a live-feed session skips the update without assigning a seq."
   caption="Figure C.6: The ack window. When 16 frames are unacked and another update arrives, a must-deliver session closes with 1008 and keeps its frames for resume. A live-feed session skips the update and takes no seq." %}

A must-deliver session at its limit keeps the new frame, is closed with 1008, and detaches;
the client resumes and receives it back. A live-feed session skips the update and counts it
in `skipped`. The skipped update takes no `seq`, so the client sees no gap. `Ack` removes
every frame up to its `seq` from the window and frees slots for the next deliveries.
The `/send` endpoint caps a message at 4 KiB, so the retained frames are bounded in bytes as
well as in count. Group deliveries are bounded by the window and the retained frames. Control replies such as
`Pong` and `Error` are not counted in the window, and the replay after a resume is sent in full,
bounded only by the retained frames.

## A cloud-native WebSocket checklist

- **Authenticate on connect**: verify the client's identity during the upgrade, before it
  joins any group.
- **Externalise fan-out** to a backplane (Redis or Kafka); never assume one pod
  holds the client.
- **Scale and trigger on connection count and memory, not CPU**, and set realistic
  per-pod connection caps.
- **Drain gracefully on shutdown**: stop accepting new connections, signal clients
  to reconnect, and give them time to land on another pod before the pod exits
  (which is exactly the graceful-shutdown discipline of **Appendix H**).
- **Frame binary and versioned**: protobuf `Envelope`s (version + seq + type +
  payload) in binary frames, and bound the unacknowledged frames per connection so a
  slow client triggers a skip or a close instead of exhausting the pod.

## Build, run, observe

Prove the backplane carries messages between pods. Connect a client to `ws-pod-1`, then send it a
message through `ws-pod-2`: with the backplane wired up it arrives; rip the backplane
out and it vanishes, because no other pod can reach that socket. The example then exercises
the window and resume against the same two pods.

```bash
cd examples/16-websockets/cpp
docker compose up -d --build --wait
cd ..
./verify.sh
```

`verify.sh` generates a protobuf client from the same `proto/envelope.proto` the server
builds from and runs 20 checks against the running stack:

- **Health**: both pods report healthy.
- **Handshake and envelope**: `Welcome` arrives in a binary frame (opcode 0x2), decodes with
  version 1, seq 0, the type name, a session id and a resume token, and the wire bytes carry
  fields 1 to 4 in the documented numbering.
- **Type dispatch**: `Ping` is answered with `Pong` from the right pod; an unknown type and
  an envelope with version 2 each get an `Error` while the connection stays open; a text
  frame is refused with close code 1003.
- **Backplane and groups**: a direct send through `ws-pod-2` reaches a client on `ws-pod-1`;
  a group message reaches members on both pods; a non-member and an unsubscribed client
  receive nothing; a burst of five deliveries has monotonic, gap-free `seq`.
- **Acknowledgement window**: a must-deliver client is closed with 1008 after 16
  unacknowledged frames; a live-feed client skips past the window and stays open; acking
  frees the window, so the next update arrives as `seq` 17.
- **Resume**: a clean reconnect replays exactly the unacknowledged frames and then goes
  live; after the 1008 close, a resume from `last_acked_seq` 10 replays exactly `seq` 11 to
  17; a wrong token is refused; a resume after the 10 second retention period is refused.

To drive it by hand, `curl -X POST 'localhost:8082/send?group=order-99&message=shipped'`
publishes through `ws-pod-2`, and `curl localhost:8081/info` lists the sessions on
`ws-pod-1` with their groups, unacknowledged frames, and skipped updates.
