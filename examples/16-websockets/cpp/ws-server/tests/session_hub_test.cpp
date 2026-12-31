// Unit tests for the session hub: handshake, group fan-out, the acknowledgement window, replay,
// resume and the retention period. Run by ctest in the image build.
// A plain CHECK macro and main() keep a test framework out of this example's conan.lock.

#include <chrono>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

#include "session_hub.hpp"

namespace {
int failures = 0;

void check(bool ok, const char* what, int line) {
    if (!ok) {
        std::fprintf(stderr, "FAIL line %d: %s\n", line, what);
        ++failures;
    }
}
#define CHECK(c) check((c), #c, __LINE__)

using namespace cndp::ws;
using namespace cndp::ws::v1;
using std::chrono::seconds;

// A connection that records what the hub sends and how it is closed.
struct Wire {
    std::vector<Envelope> frames;
    int closes = 0;
    std::uint16_t code = 0;
    std::string reason;

    Link link() {
        return Link{[this](std::string bytes) {
                        Envelope env;
                        CHECK(env.ParseFromString(bytes));
                        frames.push_back(std::move(env));
                    },
                    [this](std::uint16_t c, std::string r) {
                        ++closes;
                        code = c;
                        reason = std::move(r);
                    }};
    }
    std::vector<std::uint64_t> seqs() const {
        std::vector<std::uint64_t> out;
        for (const Envelope& e : frames)
            if (e.seq() != 0) out.push_back(e.seq());
        return out;
    }
};

Fanout notice(const std::string& group, const std::string& text) {
    Notice n;
    n.set_group(group);
    n.set_text(text);
    Fanout f;
    f.set_group(group);
    f.set_type("Notice");
    f.set_payload(n.SerializeAsString());
    f.set_origin_pod("pod-x");
    return f;
}

Welcome welcome_of(const Wire& w) {
    Welcome out;
    CHECK(!w.frames.empty());
    CHECK(w.frames.front().type() == "Welcome");
    CHECK(out.ParseFromString(w.frames.front().payload()));
    return out;
}

using Seqs = std::vector<std::uint64_t>;
const Limits kLimits{4, 8, seconds(10)};
const auto t0 = Clock::time_point{} + seconds(100);

void test_handshake_and_groups() {
    SessionHub hub("pod-1", kLimits);
    Wire a, b;
    auto sa = hub.open("alice", DELIVERY_MODE_UNSPECIFIED, a.link());
    auto sb = hub.open("bob", MUST_DELIVER, b.link());

    CHECK(a.frames.size() == 1);
    CHECK(a.frames[0].version() == 1 && a.frames[0].seq() == 0 && a.frames[0].type() == "Welcome");
    Welcome w = welcome_of(a);
    CHECK(w.session_id() == sa.session_id && !w.resume_token().empty() && w.pod() == "pod-1");

    hub.deliver(notice("client:alice", "hi"), t0);  // direct group: only alice
    CHECK(a.seqs() == Seqs({1}));
    CHECK(b.seqs().empty());

    CHECK(hub.subscribe(sb.session_id, "orders").has_value());
    hub.deliver(notice("orders", "o1"), t0);
    CHECK(b.seqs() == Seqs({1}));
    CHECK(a.seqs() == Seqs({1}));  // alice is not a member
    CHECK(a.frames.back().type() == "Notice");

    CHECK(hub.unsubscribe(sb.session_id, "orders").has_value());
    hub.deliver(notice("orders", "o2"), t0);
    CHECK(b.seqs() == Seqs({1}));

    CHECK(!hub.subscribe(sb.session_id, "client:alice").has_value());  // reserved
    CHECK(!hub.subscribe(sb.session_id, "").has_value());
    CHECK(!hub.subscribe("no-such-session", "orders").has_value());
}

void test_must_deliver_window() {
    SessionHub hub("pod-1", kLimits);
    Wire a;
    auto sa = hub.open("alice", MUST_DELIVER, a.link());
    for (int i = 0; i < 4; ++i) hub.deliver(notice("client:alice", "m"), t0);
    CHECK(a.seqs() == Seqs({1, 2, 3, 4}));
    CHECK(a.closes == 0);

    hub.deliver(notice("client:alice", "m5"), t0);  // window is full: retain, close, detach
    CHECK(a.closes == 1 && a.code == kCloseViolation && a.reason == "ack window full");
    CHECK(a.seqs() == Seqs({1, 2, 3, 4}));  // frame 5 was not sent

    hub.deliver(notice("client:alice", "m6"), t0 + seconds(1));  // detached: retained, not sent
    CHECK(a.seqs() == Seqs({1, 2, 3, 4}));

    // The client processed 2 before the close: resume replays 3..6.
    Wire a2;
    auto at = hub.resume(sa.session_id, welcome_of(a).resume_token(), 2, a2.link(), t0 + seconds(2));
    CHECK(at.has_value());
    CHECK(a2.frames.size() == 5);
    CHECK(welcome_of(a2).replayed() == 4);
    CHECK(a2.seqs() == Seqs({3, 4, 5, 6}));

    // The late close of the first connection must not detach the resumed one.
    hub.detach(sa.session_id, sa.generation, t0 + seconds(3));
    hub.deliver(notice("client:alice", "m7"), t0 + seconds(3));
    CHECK(a2.seqs() == Seqs({3, 4, 5, 6}));  // 3..6 fill the window of 4: the next frame closes it
    CHECK(a2.closes == 1 && a2.code == kCloseViolation);
}

void test_ack_frees_window() {
    SessionHub hub("pod-1", kLimits);
    Wire a;
    auto sa = hub.open("alice", MUST_DELIVER, a.link());
    for (int i = 0; i < 4; ++i) hub.deliver(notice("client:alice", "m"), t0);
    hub.ack(sa.session_id, 4);
    hub.deliver(notice("client:alice", "next"), t0);
    CHECK(a.closes == 0);
    CHECK(a.seqs() == Seqs({1, 2, 3, 4, 5}));
    for (const auto& i : hub.snapshot()) CHECK(i.unacked == 1);
}

void test_live_feed_skips() {
    SessionHub hub("pod-1", kLimits);
    Wire a;
    auto sa = hub.open("alice", LIVE_FEED, a.link());
    for (int i = 0; i < 7; ++i) hub.deliver(notice("client:alice", "m"), t0);
    CHECK(a.seqs() == Seqs({1, 2, 3, 4}));  // skipped updates take no seq
    CHECK(a.closes == 0);
    CHECK(hub.snapshot().front().skipped == 3);
    hub.ack(sa.session_id, 4);
    hub.deliver(notice("client:alice", "next"), t0);
    CHECK(a.seqs() == Seqs({1, 2, 3, 4, 5}));  // gap-free

    // a live feed is discarded on disconnect: nothing to resume
    auto token = welcome_of(a).resume_token();
    hub.detach(sa.session_id, sa.generation, t0);
    CHECK(hub.snapshot().empty());
    Wire a2;
    CHECK(!hub.resume(sa.session_id, token, 5, a2.link(), t0).has_value());
}

void test_resume_refusals() {
    SessionHub hub("pod-1", kLimits);
    Wire a;
    auto sa = hub.open("alice", MUST_DELIVER, a.link());
    const std::string token = welcome_of(a).resume_token();
    for (int i = 0; i < 3; ++i) hub.deliver(notice("client:alice", "m"), t0);
    hub.detach(sa.session_id, sa.generation, t0);

    Wire w1;
    CHECK(!hub.resume(sa.session_id, "wrong", 0, w1.link(), t0).has_value());
    CHECK(w1.frames.empty());
    Wire w2;
    CHECK(!hub.resume("unknown", token, 0, w2.link(), t0).has_value());
    Wire w3;
    CHECK(!hub.resume(sa.session_id, token, 9, w3.link(), t0).has_value());  // ahead of the last frame
    Wire w4;
    hub.ack(sa.session_id, 2);  // 3 is the only frame left; a client that claims 0 lost 1 and 2
    CHECK(!hub.resume(sa.session_id, token, 0, w4.link(), t0).has_value());
    Wire w5;
    CHECK(hub.resume(sa.session_id, token, 2, w5.link(), t0).has_value());
    CHECK(w5.seqs() == Seqs({3}));
}

void test_retention_period() {
    SessionHub hub("pod-1", kLimits);
    Wire a, b;
    auto sa = hub.open("alice", MUST_DELIVER, a.link());
    auto sb = hub.open("bob", MUST_DELIVER, b.link());
    const std::string token = welcome_of(a).resume_token();
    hub.detach(sa.session_id, sa.generation, t0);
    hub.detach(sb.session_id, sb.generation, t0 + seconds(5));

    hub.reap(t0 + seconds(9));
    CHECK(hub.snapshot().size() == 2);
    hub.reap(t0 + seconds(10));  // alice's retention period is over
    CHECK(hub.snapshot().size() == 1);
    Wire w;
    CHECK(!hub.resume(sa.session_id, token, 0, w.link(), t0 + seconds(10)).has_value());

    // resume checks the period itself when the reaper has not run yet
    const std::string token_b = welcome_of(b).resume_token();
    Wire w2;
    auto refused = hub.resume(sb.session_id, token_b, 0, w2.link(), t0 + seconds(15));
    CHECK(!refused.has_value() && refused.error() == "session expired");
    CHECK(hub.snapshot().empty());
}

void test_retention_cap() {
    SessionHub hub("pod-1", kLimits);  // retain 8
    Wire a;
    auto sa = hub.open("alice", MUST_DELIVER, a.link());
    const std::string token = welcome_of(a).resume_token();
    hub.detach(sa.session_id, sa.generation, t0);
    for (int i = 0; i < 9; ++i) hub.deliver(notice("client:alice", "m"), t0);
    Wire w;
    auto refused = hub.resume(sa.session_id, token, 0, w.link(), t0);
    CHECK(!refused.has_value());
    CHECK(refused.error().find("retention cap") != std::string::npos);
}

void test_superseded_connection() {
    SessionHub hub("pod-1", kLimits);
    Wire a;
    auto sa = hub.open("alice", MUST_DELIVER, a.link());
    const std::string token = welcome_of(a).resume_token();
    Wire a2;
    CHECK(hub.resume(sa.session_id, token, 0, a2.link(), t0).has_value());
    CHECK(a.closes == 1 && a.code == 1000);
    hub.detach(sa.session_id, sa.generation, t0);  // stale generation: ignored
    hub.deliver(notice("client:alice", "m"), t0);
    CHECK(a2.seqs() == Seqs({1}));
}

void test_encode() {
    Ping ping;
    Envelope env;
    CHECK(env.ParseFromString(encode(7, ping)));
    CHECK(env.version() == 1 && env.seq() == 7 && env.type() == "Ping" && env.payload().empty());
}
}  // namespace

int main() {
    test_handshake_and_groups();
    test_must_deliver_window();
    test_ack_frees_window();
    test_live_feed_skips();
    test_resume_refusals();
    test_retention_period();
    test_retention_cap();
    test_superseded_connection();
    test_encode();
    if (failures != 0) {
        std::fprintf(stderr, "%d check(s) failed\n", failures);
        return 1;
    }
    std::puts("session_hub_test: all checks passed");
    return 0;
}
