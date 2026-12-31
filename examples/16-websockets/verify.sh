#!/usr/bin/env bash
# shellcheck disable=SC2086  # $CURL_OPTS is intentionally word-split
set -euo pipefail

RUNTIME="${RUNTIME:-docker}"
BASE="${BASE:-http://localhost:8081}"
POD1="${POD1:-$BASE}"
POD2="${POD2:-http://localhost:8082}"
CURL_OPTS="${CURL_OPTS:-}"
HERE="$(cd "$(dirname "$0")" && pwd)"

# This example runs on Docker Compose only (RUNTIME=docker); example 05's verify.sh shows the
# RUNTIME=kubernetes variant used on minikube.
case "$RUNTIME" in
    docker) ;;
    *) echo "RUNTIME=$RUNTIME not supported (docker)" >&2; exit 1 ;;
esac

# The WebSocket checks run a client built from the same proto/envelope.proto the server uses.
# Pinned packages live in a cached venv; the stamp file makes a pin bump reinstall them.
PINS="websockets==17.4 protobuf==7.37.1 grpcio-tools==1.86.1 grpcio==1.86.1"
VENV="${XDG_CACHE_HOME:-$HOME/.cache}/cndp-verify/venv"
if [ "$(cat "$VENV/.cndp-pins" 2>/dev/null || true)" != "$PINS" ]; then
    printf '  \xe2\x86\x92 installing the pinned client packages into %s\n' "$VENV"
    rm -rf "${VENV:?}"
    python3 -m venv "$VENV"
    # shellcheck disable=SC2086  # $PINS is a list of requirement specifiers
    "$VENV/bin/pip" install -q --disable-pip-version-check --only-binary=:all: $PINS
    printf '%s' "$PINS" > "$VENV/.cndp-pins"
fi
PY="$VENV/bin/python3"

GEN="$(mktemp -d)"
trap 'rm -rf "$GEN"' EXIT
"$PY" -m grpc_tools.protoc -I "$HERE/proto" --python_out="$GEN" "$HERE/proto/envelope.proto"

PASS=0
FAIL=0
pass() { printf '  \xe2\x9c\x93 %s\n' "$1"; PASS=$((PASS + 1)); }
fail() { printf '  \xe2\x9c\x97 %s\n' "$1"; FAIL=$((FAIL + 1)); }

check() {
    local desc="$1" cmd="$2" expected="$3" result
    result=$(eval "$cmd" 2>/dev/null) || result=""
    if echo "$result" | grep -q "$expected"; then
        pass "$desc"
    else
        fail "$desc (expected \"$expected\", got \"$result\")"
    fi
}

printf '==> Verifying Example 16: WebSockets at Scale\n\n'

check "ws-pod-1 healthz" "curl $CURL_OPTS -sf $POD1/healthz" '"ws-pod-1"'
check "ws-pod-2 healthz" "curl $CURL_OPTS -sf $POD2/healthz" '"ws-pod-2"'

# The client: one scenario per check, each on its own client id. It prints one line per check,
# "PASS<TAB>name" or "FAIL<TAB>name<TAB>detail". The retention-period check starts first and
# runs in the background while the others go.
cat > "$GEN/wsclient.py" <<'PYEOF'
import asyncio
import json
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

import websockets

import envelope_pb2 as pb

POD1, POD2 = sys.argv[1], sys.argv[2]
WS1, WS2 = POD1.replace("http", "ws", 1), POD2.replace("http", "ws", 1)
RUN = str(int(time.time()))  # keeps client ids unique across runs
WINDOW, RETENTION_S = 16, 10


def cid(name):
    return f"{name}-{RUN}"


def frame(msg, seq=0, version=1):
    return pb.Envelope(version=version, seq=seq, type=msg.DESCRIPTOR.name,
                       payload=msg.SerializeToString()).SerializeToString()


async def post(pod, **params):
    url = f"{pod}/send?{urllib.parse.urlencode(params)}"
    req = urllib.request.Request(url, method="POST")

    def call():
        with urllib.request.urlopen(req, timeout=5) as r:
            return r.status

    return await asyncio.to_thread(call)


async def get_json(pod, path):
    def call():
        with urllib.request.urlopen(f"{pod}{path}", timeout=5) as r:
            return json.load(r)

    return await asyncio.to_thread(call)


class Client:
    def __init__(self, ws):
        self.ws = ws

    @classmethod
    async def open(cls, base, client_id):
        return cls(await websockets.connect(f"{base}/ws/{client_id}", max_size=1 << 20))

    async def send(self, msg, **kw):
        await self.ws.send(frame(msg, **kw))

    async def recv_raw(self, timeout=5):
        return await asyncio.wait_for(self.ws.recv(), timeout)

    async def recv(self, timeout=5):
        raw = await self.recv_raw(timeout)
        env = pb.Envelope()
        env.ParseFromString(raw)
        return env

    async def hello(self, mode=pb.MUST_DELIVER):
        await self.send(pb.Hello(mode=mode))
        return await self.welcome()

    async def welcome(self):
        env = await self.recv()
        assert env.type == "Welcome", f"expected Welcome, got {env.type}"
        w = pb.Welcome()
        w.ParseFromString(env.payload)
        return w

    async def barrier(self):
        """A Ping answered with Pong proves everything sent before it was processed."""
        await self.send(pb.Ping())
        while True:
            env = await self.recv()
            if env.type == "Pong":
                return env

    async def notices(self, n, timeout=5):
        out = []
        while len(out) < n:
            env = await self.recv(timeout)
            if env.type == "Notice":
                n_msg = pb.Notice()
                n_msg.ParseFromString(env.payload)
                out.append((env.seq, n_msg))
        return out

    async def expect_close(self, timeout=5):
        """Reads until the server closes; returns (close code, frames seen)."""
        seen = []
        try:
            while True:
                seen.append(await self.recv(timeout))
        except websockets.ConnectionClosed as exc:
            return (exc.rcvd.code if exc.rcvd else None), seen

    async def silent(self, seconds=1.5):
        try:
            await self.recv_raw(seconds)
        except TimeoutError:
            return True
        except websockets.ConnectionClosed:
            return False
        return False

    async def close(self):
        await self.ws.close()


async def resume(base, client_id, welcome, last_acked, token=None):
    c = await Client.open(base, client_id)
    await c.send(pb.Resume(session_id=welcome.session_id,
                           resume_token=welcome.resume_token if token is None else token,
                           last_acked_seq=last_acked))
    return c


results = {}


def record(name, ok, detail=""):
    results[name] = (ok, detail)


def varint(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        out.append(b | (0x80 if n else 0))
        if not n:
            return bytes(out)


def ld(field, data):
    return varint(field << 3 | 2) + varint(len(data)) + data


async def scenario(names, fn):
    """Runs fn; any exception fails the checks it owns that have no result yet."""
    try:
        await fn()
    except BaseException as exc:  # noqa: BLE001
        for n in names:
            if n not in results:
                record(n, False, f"{type(exc).__name__}: {exc}")


N3 = "handshake: Welcome arrives in a binary frame (opcode 0x2)"
N4 = "envelope: Welcome decodes with version 1, seq 0, type Welcome, session id and resume token"
N5 = "envelope: wire bytes carry fields 1-4 in the documented numbering"
N6 = "type dispatch: Ping answered with Pong from ws-pod-1"
N7 = "type dispatch: unknown type answered with Error, connection stays open"
N8 = "type dispatch: envelope version 2 answered with Error"
N9 = "text frame refused with close code 1003"
N10 = "backplane: direct send via ws-pod-2 reaches its client on ws-pod-1"
N11 = "groups: message to order-99 via ws-pod-2 reaches members on both pods"
N12 = "groups: non-member and unsubscribed client receive nothing"
N13 = "seq: a burst of 5 is monotonic and gap-free"
N14 = "ack window: must-deliver client closed with 1008 after 16 unacked frames"
N15 = "ack window: live-feed client skips past the window and stays open"
N16 = "ack window: acking frees the window (next update arrives as seq 17)"
N17 = "resume: clean reconnect replays exactly seqs 4,5, then live seq 6"
N18 = "resume: after the 1008 close, last_acked 10 replays exactly seqs 11..17"
N19 = "resume: wrong resume token refused"
N20 = "resume: refused after the 10 s retention period"
ORDER = [N3, N4, N5, N6, N7, N8, N9, N10, N11, N12, N13, N14, N15, N16, N17, N18, N19, N20]


async def s_handshake_and_wire():
    c = await Client.open(WS1, cid("hs"))
    await c.send(pb.Hello())
    raw = await c.recv_raw()
    record(N3, isinstance(raw, bytes), f"got {type(raw).__name__}")
    env = pb.Envelope()
    env.ParseFromString(raw)
    w = pb.Welcome()
    w.ParseFromString(env.payload)
    record(N4, env.version == 1 and env.seq == 0 and env.type == "Welcome"
           and bool(w.session_id) and bool(w.resume_token) and w.pod == "ws-pod-1",
           f"version={env.version} seq={env.seq} type={env.type} pod={w.pod}")
    pong = await c.barrier()
    p = pb.Pong()
    p.ParseFromString(pong.payload)
    record(N6, p.pod == "ws-pod-1", f"pod={p.pod}")

    # Wire bytes of a delivery, built by hand from the documented numbering: Envelope
    # 1 version, 2 seq, 3 type, 4 payload; Notice 1 group, 2 text, 3 origin_pod.
    await post(POD2, target=cid("hs"), message="wire")
    raw = await c.recv_raw()
    notice = ld(1, f"client:{cid('hs')}".encode()) + ld(2, b"wire") + ld(3, b"ws-pod-2")
    expected = b"\x08\x01" + b"\x10\x01" + ld(3, b"Notice") + ld(4, notice)
    record(N5, raw == expected, f"got {raw.hex()} expected {expected.hex()}")
    await c.close()


async def s_dispatch():
    c = await Client.open(WS1, cid("disp"))
    await c.hello()
    await c.ws.send(pb.Envelope(version=1, type="NoSuchType").SerializeToString())
    err = await c.recv()
    await c.barrier()  # a Pong after the Error: the connection is still open
    record(N7, err.type == "Error", f"type={err.type}")
    await c.ws.send(frame(pb.Ping(), version=2))
    err = await c.recv()
    await c.barrier()
    record(N8, err.type == "Error", f"type={err.type}")
    await c.close()


async def s_text_frame():
    c = await Client.open(WS1, cid("txt"))
    await c.hello()
    await c.ws.send("not a protobuf frame")
    code, _ = await c.expect_close()
    record(N9, code == 1003, f"close code {code}")


async def s_backplane():
    c = await Client.open(WS1, cid("bp"))
    await c.hello()
    await c.barrier()
    await post(POD2, target=cid("bp"), message="hello-from-pod2")
    (seq, n), = await c.notices(1)
    record(N10, n.text == "hello-from-pod2" and n.origin_pod == "ws-pod-2" and seq == 1,
           f"seq={seq} text={n.text} origin={n.origin_pod}")
    await c.close()


async def s_groups():
    group = "order-99"
    a = await Client.open(WS1, cid("ga"))
    b = await Client.open(WS2, cid("gb"))
    outsider = await Client.open(WS1, cid("gc"))
    dropped = await Client.open(WS2, cid("gd"))
    for c in (a, b, outsider, dropped):
        await c.hello()
    for c in (a, b, dropped):
        await c.send(pb.Subscribe(group=group))
    await dropped.send(pb.Unsubscribe(group=group))
    for c in (a, b, outsider, dropped):
        await c.barrier()
    await post(POD2, group=group, message="shipped")
    (sa, na), = await a.notices(1)
    (sb, nb), = await b.notices(1)
    record(N11, na.text == nb.text == "shipped" and na.group == nb.group == group,
           f"a={na.text!r} b={nb.text!r}")
    quiet = await asyncio.gather(outsider.silent(), dropped.silent())
    record(N12, all(quiet), f"quiet={quiet}")
    for c in (a, b, outsider, dropped):
        await c.close()


async def s_seq():
    c = await Client.open(WS1, cid("seq"))
    await c.hello()
    await c.barrier()
    for i in range(5):
        await post(POD1, target=cid("seq"), message=f"m{i}")
    got = await c.notices(5)
    seqs = [s for s, _ in got]
    record(N13, seqs == [1, 2, 3, 4, 5], f"seqs={seqs}")
    await c.close()


async def s_window_and_resume_after_close():
    name = cid("win")
    c = await Client.open(WS1, name)
    w = await c.hello()
    await c.barrier()
    for i in range(WINDOW + 1):
        await post(POD1, target=name, message=f"m{i + 1}")
    got = await c.notices(WINDOW)  # 1..16, never acknowledged
    code, extra = await c.expect_close()
    seqs = [s for s, _ in got]
    record(N14, seqs == list(range(1, WINDOW + 1)) and code == 1008 and not extra,
           f"frames={len(got)} close={code} extra={len(extra)}")
    r = await resume(WS1, name, w, 10)
    w2 = await r.welcome()
    got = await r.notices(7)
    seqs = [s for s, _ in got]
    ok = seqs == list(range(11, 18)) and w2.session_id == w.session_id and w2.replayed == 7
    await r.barrier()
    record(N18, ok, f"seqs={seqs} replayed={w2.replayed}")
    await r.close()


async def s_live_feed():
    name = cid("live")
    c = await Client.open(WS1, name)
    await c.hello(pb.LIVE_FEED)
    await c.barrier()
    for i in range(WINDOW + 4):
        await post(POD1, target=name, message=f"m{i + 1}")
    got = await c.notices(WINDOW)
    seqs = [s for s, _ in got]
    quiet = await c.silent()
    await c.barrier()  # still open
    info = await get_json(POD1, "/info")
    mine = [s for s in info["sessions"] if s["client"] == name]
    skipped = mine[0]["skipped"] if mine else -1
    record(N15, seqs == list(range(1, WINDOW + 1)) and quiet and skipped == 4,
           f"seqs={seqs[-3:]} quiet={quiet} skipped={skipped}")
    await c.close()


async def s_ack_frees():
    name = cid("ack")
    c = await Client.open(WS1, name)
    await c.hello()
    await c.barrier()
    for i in range(WINDOW):
        await post(POD1, target=name, message=f"m{i + 1}")
    await c.notices(WINDOW)
    await c.send(pb.Ack(seq=WINDOW))
    await c.barrier()
    await post(POD1, target=name, message="after-ack")
    (seq, n), = await c.notices(1)
    await c.barrier()  # still open
    record(N16, seq == WINDOW + 1 and n.text == "after-ack", f"seq={seq}")
    await c.close()


async def s_clean_resume():
    name = cid("res")
    c = await Client.open(WS1, name)
    w = await c.hello()
    await c.barrier()
    for i in range(5):
        await post(POD1, target=name, message=f"m{i + 1}")
    await c.notices(5)
    await c.send(pb.Ack(seq=3))
    await c.barrier()
    await c.close()
    await asyncio.sleep(0.3)
    r = await resume(WS1, name, w, 3)
    w2 = await r.welcome()
    replay = await r.notices(2)
    await post(POD1, target=name, message="live")
    live = await r.notices(1)
    seqs = [s for s, _ in replay] + [s for s, _ in live]
    record(N17, seqs == [4, 5, 6] and w2.replayed == 2 and live[0][1].text == "live",
           f"seqs={seqs} replayed={w2.replayed}")
    await r.close()


async def s_wrong_token():
    name = cid("tok")
    c = await Client.open(WS1, name)
    w = await c.hello()
    await c.close()
    await asyncio.sleep(0.3)
    r = await resume(WS1, name, w, 0, token="0" * 32)
    code, seen = await r.expect_close()
    types = [e.type for e in seen]
    record(N19, code == 1008 and types == ["Error"], f"close={code} frames={types}")


async def s_retention():
    name = cid("ttl")
    c = await Client.open(WS1, name)
    w = await c.hello()
    await c.close()
    await asyncio.sleep(RETENTION_S + 1.5)
    r = await resume(WS1, name, w, 0)
    code, seen = await r.expect_close()
    types = [e.type for e in seen]
    record(N20, code == 1008 and types == ["Error"], f"close={code} frames={types}")


async def main():
    ttl = asyncio.create_task(scenario([N20], s_retention))
    for names, fn in [
        ([N3, N4, N5, N6], s_handshake_and_wire),
        ([N7, N8], s_dispatch),
        ([N9], s_text_frame),
        ([N10], s_backplane),
        ([N11, N12], s_groups),
        ([N13], s_seq),
        ([N14, N18], s_window_and_resume_after_close),
        ([N15], s_live_feed),
        ([N16], s_ack_frees),
        ([N17], s_clean_resume),
        ([N19], s_wrong_token),
    ]:
        await scenario(names, fn)
    await ttl
    for name in ORDER:
        ok, detail = results.get(name, (False, "did not run"))
        print(f"PASS\t{name}" if ok else f"FAIL\t{name}\t{detail}", flush=True)


asyncio.run(main())
PYEOF

printf '  \xe2\x86\x92 running the WebSocket scenarios (about 15 s: one waits out the retention period)...\n'
"$PY" "$GEN/wsclient.py" "$POD1" "$POD2" > "$GEN/results.tsv" 2> "$GEN/client.err" || true
SEEN=0
while IFS=$'\t' read -r status name detail; do
    SEEN=$((SEEN + 1))
    if [ "$status" = PASS ]; then pass "$name"; else fail "$name (${detail:-no detail})"; fi
done < "$GEN/results.tsv"
if [ "$SEEN" -ne 18 ]; then
    fail "the client reported $SEEN of 18 checks"
    cat "$GEN/client.err" >&2
fi

printf '\n==> Results: %d passed, %d failed\n' "$PASS" "$FAIL"
[[ $FAIL -eq 0 ]] && printf '==> PASS\n' || { printf '==> FAIL\n'; exit 1; }
