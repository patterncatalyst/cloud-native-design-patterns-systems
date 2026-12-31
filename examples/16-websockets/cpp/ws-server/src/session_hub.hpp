// Session hub: sessions, groups, the acknowledgement window, replay and the retention period.
// Plain C++ with protobuf types only, no Drogon: the transport reaches the hub through a Link
// of two callbacks, which keeps the logic unit-testable and portable.
#pragma once

#include <chrono>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <expected>
#include <functional>
#include <mutex>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

#include "backplane.pb.h"
#include "envelope.pb.h"

namespace cndp::ws {

using namespace cndp::ws::v1;  // the generated wire types live in package cndp.ws.v1

using Clock = std::chrono::steady_clock;

inline constexpr std::uint32_t kWireVersion = 1;
inline constexpr std::uint16_t kCloseViolation = 1008;  // policy violation, the resumable close

struct Limits {
    std::size_t ack_window = 16;       // frames sent and not yet acknowledged
    std::size_t retain_frames = 256;   // frames kept for a detached session
    std::chrono::seconds session_ttl{10};
};

// How the hub reaches one connection. Both callbacks must not block and must not call back
// into the hub.
struct Link {
    std::function<void(std::string)> send_binary;
    std::function<void(std::uint16_t code, std::string reason)> close;
};

struct Attachment {
    std::string session_id;
    std::uint64_t generation = 0;  // identifies this attachment, so a late close of an older one is ignored
};

struct SessionInfo {
    std::string session_id;
    std::string client_id;
    DeliveryMode mode = MUST_DELIVER;
    bool attached = false;
    std::vector<std::string> groups;
    std::size_t unacked = 0;
    std::uint64_t skipped = 0;
};

// Serializes one Envelope: version 1, the given seq, type = the payload's message name.
std::string encode(std::uint64_t seq, const google::protobuf::Message& payload);
std::string encode(std::uint64_t seq, std::string_view type, std::string_view payload);

class SessionHub {
public:
    SessionHub(std::string pod, Limits limits) : pod_(std::move(pod)), limits_(limits) {}

    // Hello: a new session. Sends Welcome (seq 0) through the link.
    Attachment open(std::string_view client_id, DeliveryMode mode, Link link);

    // Resume: attaches the link to a detached (or still attached) session and replays every
    // retained frame after last_acked_seq. The error string is the reason for the refusal.
    std::expected<Attachment, std::string> resume(std::string_view session_id, std::string_view token,
                                                  std::uint64_t last_acked_seq, Link link,
                                                  Clock::time_point now = Clock::now());

    // The connection went away. A must-deliver session keeps its window for the retention
    // period; a live-feed session is discarded.
    void detach(std::string_view session_id, std::uint64_t generation, Clock::time_point now = Clock::now());

    std::expected<void, std::string> subscribe(std::string_view session_id, std::string_view group);
    std::expected<void, std::string> unsubscribe(std::string_view session_id, std::string_view group);
    void ack(std::string_view session_id, std::uint64_t seq);

    // Delivers a backplane message to every local member of its group.
    void deliver(const Fanout& fanout, Clock::time_point now = Clock::now());

    // Drops detached sessions whose retention period has passed.
    void reap(Clock::time_point now = Clock::now());

    std::vector<SessionInfo> snapshot() const;
    const std::string& pod() const { return pod_; }
    const Limits& limits() const { return limits_; }

private:
    struct Frame {
        std::uint64_t seq;
        std::string bytes;
    };
    struct Session {
        std::string id, token, client_id;
        DeliveryMode mode = MUST_DELIVER;
        Link link;
        bool attached = false;
        std::uint64_t generation = 0;
        std::uint64_t next_seq = 1;
        std::deque<Frame> window;  // sent (or retained while detached) and not yet acknowledged
        std::unordered_set<std::string> groups;
        Clock::time_point detached_at{};
        bool overflowed = false;
        std::uint64_t skipped = 0;
    };
    struct PendingClose {
        std::function<void(std::uint16_t, std::string)> fn;
        std::uint16_t code;
        std::string reason;
    };

    void push(Session& s, const Fanout& f, Clock::time_point now, std::vector<PendingClose>& closes);
    void detach_locked(Session& s, Clock::time_point now);
    void erase_locked(const std::string& id);
    static void run(std::vector<PendingClose>& closes);

    const std::string pod_;
    const Limits limits_;
    mutable std::mutex mu_;
    std::unordered_map<std::string, Session> sessions_;
    std::unordered_map<std::string, std::unordered_set<std::string>> groups_;  // group -> session ids
    std::uint64_t generation_ = 0;
};

}  // namespace cndp::ws
