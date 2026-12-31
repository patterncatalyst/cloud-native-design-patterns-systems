# Example 16: WebSockets at Scale

Two WebSocket server pods share a Redis pub/sub backplane, so a message published through one
pod reaches clients connected to the other. Every frame is a versioned protobuf `Envelope` in a
binary WebSocket frame. Clients join groups, acknowledge what they have processed, and resume a
dropped session without losing frames. The wire contract in `proto/` is language-neutral: the
Rust edition reuses the same files.

## Prerequisites

- [Docker Engine](https://docs.docker.com/engine/install/) with the Compose plugin, on
  Fedora or RHEL (see [Prerequisites](../PREREQUISITES.md))
- `curl` and `jq` for driving the API
- `python3` with the `venv` module and network access on the first run: `verify.sh` installs its
  pinned test client into a cached virtual environment (see [Prerequisites](../PREREQUISITES.md))
- About 2 GB free memory (LGTM, Redis and two ws-server pods)

See the [shared infrastructure README](../_infra/README.md) for ports,
credentials, and the container naming convention.

## What it shows

| Pattern | Where | What |
|---------|-------|------|
| Redis pub/sub backplane | both ws-pods | One `Fanout` per delivery on `ws:fanout`; every pod, the sender included, delivers to its local members |
| Binary protobuf envelope | `proto/envelope.proto` | `version`, `seq`, `type` and `payload` in every frame; text frames are refused |
| Type dispatch | `WsCtrl` | A registry maps `Envelope.type` to a typed handler; unknown types get an `Error`, the connection stays open |
| Groups | `Subscribe`, `Unsubscribe`, `/send?group=` | Every session also joins `client:<id>`, so a direct send is a group send |
| Acknowledgement window | `session_hub.cpp` | At most 16 unacknowledged frames per connection; a must-deliver client is closed with 1008, a live-feed client skips the update |
| Resume | `Hello`, `Resume` | A detached must-deliver session keeps its window for 10 s and replays what the client had not acknowledged |

## Architecture

![Architecture](architecture.svg)

## Wire contract

Connect to `ws://<pod>/ws/<client_id>` (the id is 1 to 64 characters of `A-Za-z0-9._-`). Send and
receive binary frames only; a text frame closes the connection with code 1003. Each frame is one
`Envelope`:

| Field | Number | Meaning |
|-------|--------|---------|
| `version` | 1 | Always 1. Another value gets an `Error` and the connection stays open |
| `seq` | 2 | Group deliveries are numbered from 1 per session, without gaps. Control replies carry 0 |
| `type` | 3 | The payload's message name, for example `Notice` |
| `payload` | 4 | That message, serialized |

The first frame must be `Hello` (a new session) or `Resume`; anything else gets an `Error` and a
close with 1008. Tokens travel in a frame, never in the URL, so they stay out of access logs.

| Client sends | Server answers |
|--------------|----------------|
| `Hello{mode}` | `Welcome{session_id, resume_token, pod}`. `mode` is `MUST_DELIVER` (the default) or `LIVE_FEED` |
| `Resume{session_id, resume_token, last_acked_seq}` | `Welcome{..., replayed}`, then every retained frame after `last_acked_seq` |
| `Subscribe{group}`, `Unsubscribe{group}` | nothing, or `Error` for an empty, reserved or oversized name (the `client:` groups are reserved), and for `Subscribe` past 64 groups |
| `Ack{seq}` | nothing; frees the window up to and including `seq` |
| `Ping{}` | `Pong{pod}` |
| any other type | `Error{reason}` |

Deliveries arrive as `Notice{group, text, origin_pod}` with `seq >= 1`.

### Limits

| Setting | Value | Where it is set |
|---------|-------|-----------------|
| `ACK_WINDOW` | 16 frames sent and not acknowledged | `cpp/compose.yaml` |
| `RETAIN_FRAMES` | 256 frames kept for a detached session | `cpp/compose.yaml` |
| `SESSION_TTL_SECONDS` | 10 s of retention after a disconnect | `cpp/compose.yaml` |
| `/send` message | 4 KiB; a larger one gets 413 | `main.cpp` |

When the window is full, a must-deliver session keeps the new frame, is closed with 1008 and
detaches; it can resume. A live-feed session skips the update, without giving it a `seq`, so the
client sees no gap. A live-feed session is discarded when it disconnects.

`Resume` is refused with an `Error` and a close with 1008 when the token is wrong, the session
expired, more than `RETAIN_FRAMES` frames arrived while detached, `last_acked_seq` is older than
the oldest retained frame, or `last_acked_seq` is ahead of the last frame sent. The window lives in the memory of the pod that holds the session, so
resume goes back to the same pod.

Control replies (`Pong`, `Error`) are not counted in the window, and the replay after a resume is
sent in full whatever the window size. A resume after a long absence can replay up to `RETAIN_FRAMES` frames at once, and the next delivery
closes the session again unless the client acks the replay promptly. A client waits for `Welcome`
before it sends other frames: `Welcome` and the replay are queued on the event loop while replies
are written directly, so a pipelined `Ping` can be answered first.

Resume checks the session id and token only, not that the `/ws/<client_id>` path matches the
session's client id; the token is the credential. Client ids and `/send` are not authenticated and there is no per-pod session cap; production
authenticates on connect, as the Appendix C checklist says.

## Run it

Start the stack:

```bash
cd cpp && docker compose up -d --build --wait
```

Wait for all services:

```bash
docker compose ps
```

## Drive it

REST on either pod publishes through the backplane, and `/info` lists the sessions on one pod:

```bash
# Check both pods
curl -s localhost:8081/healthz | jq .
curl -s localhost:8082/healthz | jq .

# Send to every member of a group, or directly to one client id, through pod-2
curl -s -X POST 'localhost:8082/send?group=order-99&message=shipped' | jq .
curl -s -X POST 'localhost:8082/send?target=my-client&message=hello' | jq .

# Sessions on pod-1: attached, groups, unacked frames and skipped updates
curl -s localhost:8081/info | jq .
```

A client needs the protobuf codec. `verify.sh` builds one from `proto/envelope.proto` and is the
reference for opening a session, subscribing and resuming.

## Verify

From the example root (not `cpp/`):

```bash
cd ..  # if you're in cpp/
./verify.sh
```

It asserts 20 checks: both pods healthy, the binary handshake and the envelope bytes against the
documented field numbers, type dispatch, the text-frame refusal, delivery across pods, groups, gap-free
sequence numbers, the acknowledgement window for both delivery modes, and four resume cases (a clean
reconnect, a reconnect after the window close, a wrong token and an expired session).

## Observe

Follow the pods with `docker logs -f cndp-ws-pod-1`: the limits at startup, connects and
disconnects are logged. `/info` shows the unacknowledged and skipped counts per session.

## Ports

| Service | Port |
|---------|------|
| ws-pod-1 | 8081 |
| ws-pod-2 | 8082 |
| Redis | 6379 |
| Grafana | 3000 |
| OTLP HTTP | 4318 |
