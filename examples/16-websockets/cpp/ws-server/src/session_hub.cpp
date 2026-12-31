#include "session_hub.hpp"

#include <algorithm>
#include <format>
#include <random>

namespace cndp::ws {

using namespace v1;  // the generated wire types live in package cndp.ws.v1

namespace {

constexpr std::size_t kMaxGroupLength = 128;
constexpr std::size_t kMaxGroupsPerSession = 64;
constexpr std::string_view kDirectPrefix = "client:";

std::string random_hex(std::size_t bytes) {
    std::random_device rd;
    std::string out;
    out.reserve(bytes * 2);
    for (std::size_t i = 0; i < bytes; ++i) out += std::format("{:02x}", rd() & 0xffU);
    return out;
}

bool equal_constant_time(std::string_view a, std::string_view b) {
    if (a.size() != b.size()) return false;
    unsigned char diff = 0;
    for (std::size_t i = 0; i < a.size(); ++i) diff |= static_cast<unsigned char>(a[i] ^ b[i]);
    return diff == 0;
}

std::expected<void, std::string> check_group(std::string_view group) {
    if (group.empty() || group.size() > kMaxGroupLength) return std::unexpected("group name must be 1 to 128 bytes");
    if (group.starts_with(kDirectPrefix)) return std::unexpected("the client: groups are reserved");
    return {};
}

}  // namespace

std::string encode(std::uint64_t seq, std::string_view type, std::string_view payload) {
    Envelope env;
    env.set_version(kWireVersion);
    env.set_seq(seq);
    env.set_type(std::string(type));
    env.set_payload(std::string(payload));
    return env.SerializeAsString();
}

std::string encode(std::uint64_t seq, const google::protobuf::Message& payload) {
    return encode(seq, payload.GetDescriptor()->name(), payload.SerializeAsString());
}

Attachment SessionHub::open(std::string_view client_id, DeliveryMode mode, Link link) {
    std::lock_guard lock(mu_);
    Session s;
    s.id = random_hex(8);
    s.token = random_hex(16);
    s.client_id = std::string(client_id);
    s.mode = mode == LIVE_FEED ? LIVE_FEED : MUST_DELIVER;  // unspecified counts as must-deliver
    s.link = std::move(link);
    s.attached = true;
    s.generation = ++generation_;
    const std::string direct = std::string(kDirectPrefix) + s.client_id;
    s.groups.insert(direct);
    groups_[direct].insert(s.id);

    Welcome welcome;
    welcome.set_session_id(s.id);
    welcome.set_resume_token(s.token);
    welcome.set_pod(pod_);
    s.link.send_binary(encode(0, welcome));

    Attachment at{s.id, s.generation};
    sessions_.emplace(s.id, std::move(s));
    return at;
}

std::expected<Attachment, std::string> SessionHub::resume(std::string_view session_id, std::string_view token,
                                                          std::uint64_t last_acked_seq, Link link,
                                                          Clock::time_point now) {
    std::vector<PendingClose> closes;
    std::expected<Attachment, std::string> result = std::unexpected("unknown session");
    {
        std::lock_guard lock(mu_);
        auto it = sessions_.find(std::string(session_id));
        if (it == sessions_.end()) return result;
        Session& s = it->second;
        if (!equal_constant_time(s.token, token)) return std::unexpected("resume token refused");
        if (!s.attached && now - s.detached_at >= limits_.session_ttl) {
            erase_locked(s.id);
            return std::unexpected("session expired");
        }
        if (s.overflowed) return std::unexpected("retention cap exceeded while detached");
        if (last_acked_seq >= s.next_seq) return std::unexpected("last_acked_seq is ahead of the last frame sent");
        const std::uint64_t oldest = s.window.empty() ? s.next_seq : s.window.front().seq;
        if (last_acked_seq + 1 < oldest) return std::unexpected("last_acked_seq is older than the oldest retained frame");

        while (!s.window.empty() && s.window.front().seq <= last_acked_seq) s.window.pop_front();
        if (s.attached) closes.push_back({s.link.close, 1000, "superseded by a resumed connection"});
        s.link = std::move(link);
        s.attached = true;
        s.generation = ++generation_;

        Welcome welcome;
        welcome.set_session_id(s.id);
        welcome.set_resume_token(s.token);
        welcome.set_pod(pod_);
        welcome.set_replayed(static_cast<std::uint32_t>(s.window.size()));
        s.link.send_binary(encode(0, welcome));
        for (const Frame& f : s.window) s.link.send_binary(f.bytes);
        result = Attachment{s.id, s.generation};
    }
    run(closes);
    return result;
}

void SessionHub::detach(std::string_view session_id, std::uint64_t generation, Clock::time_point now) {
    std::lock_guard lock(mu_);
    auto it = sessions_.find(std::string(session_id));
    if (it == sessions_.end() || !it->second.attached || it->second.generation != generation) return;
    detach_locked(it->second, now);
}

std::expected<void, std::string> SessionHub::subscribe(std::string_view session_id, std::string_view group) {
    if (auto ok = check_group(group); !ok) return ok;
    std::lock_guard lock(mu_);
    auto it = sessions_.find(std::string(session_id));
    if (it == sessions_.end()) return std::unexpected("unknown session");
    Session& s = it->second;
    if (!s.groups.contains(std::string(group)) && s.groups.size() >= kMaxGroupsPerSession)
        return std::unexpected("too many groups");
    s.groups.insert(std::string(group));
    groups_[std::string(group)].insert(s.id);
    return {};
}

std::expected<void, std::string> SessionHub::unsubscribe(std::string_view session_id, std::string_view group) {
    if (auto ok = check_group(group); !ok) return ok;
    std::lock_guard lock(mu_);
    auto it = sessions_.find(std::string(session_id));
    if (it == sessions_.end()) return std::unexpected("unknown session");
    it->second.groups.erase(std::string(group));
    if (auto g = groups_.find(std::string(group)); g != groups_.end()) {
        g->second.erase(it->second.id);
        if (g->second.empty()) groups_.erase(g);
    }
    return {};
}

void SessionHub::ack(std::string_view session_id, std::uint64_t seq) {
    std::lock_guard lock(mu_);
    auto it = sessions_.find(std::string(session_id));
    if (it == sessions_.end()) return;
    auto& window = it->second.window;
    while (!window.empty() && window.front().seq <= seq) window.pop_front();
}

void SessionHub::deliver(const Fanout& fanout, Clock::time_point now) {
    std::vector<PendingClose> closes;
    {
        std::lock_guard lock(mu_);
        auto g = groups_.find(fanout.group());
        if (g == groups_.end()) return;
        // push() may detach or erase a session, which edits this set: walk a copy of the ids.
        const std::vector<std::string> ids(g->second.begin(), g->second.end());
        for (const std::string& id : ids) {
            if (auto it = sessions_.find(id); it != sessions_.end()) push(it->second, fanout, now, closes);
        }
    }
    run(closes);
}

// The window decision. A full window closes a must-deliver session after retaining the frame
// (the client resumes and gets it back) and makes a live-feed session skip the update.
void SessionHub::push(Session& s, const Fanout& f, Clock::time_point now, std::vector<PendingClose>& closes) {
    if (s.overflowed) return;
    const bool full = s.attached && s.window.size() >= limits_.ack_window;
    if (s.mode == LIVE_FEED && full) {
        ++s.skipped;
        return;
    }
    if (s.window.size() >= limits_.retain_frames) {
        s.overflowed = true;
        s.window.clear();
        if (s.attached) {
            closes.push_back({s.link.close, kCloseViolation, "retention cap exceeded"});
            detach_locked(s, now);
        }
        return;
    }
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

void SessionHub::detach_locked(Session& s, Clock::time_point now) {
    s.attached = false;
    s.link = {};
    s.detached_at = now;
    if (s.mode == LIVE_FEED) erase_locked(s.id);  // no replay for a live feed
}

void SessionHub::erase_locked(const std::string& id) {
    auto it = sessions_.find(id);
    if (it == sessions_.end()) return;
    for (const std::string& group : it->second.groups) {
        if (auto g = groups_.find(group); g != groups_.end()) {
            g->second.erase(id);
            if (g->second.empty()) groups_.erase(g);
        }
    }
    sessions_.erase(it);
}

void SessionHub::reap(Clock::time_point now) {
    std::lock_guard lock(mu_);
    std::vector<std::string> expired;
    for (const auto& [id, s] : sessions_)
        if (!s.attached && now - s.detached_at >= limits_.session_ttl) expired.push_back(id);
    for (const std::string& id : expired) erase_locked(id);
}

std::vector<SessionInfo> SessionHub::snapshot() const {
    std::lock_guard lock(mu_);
    std::vector<SessionInfo> out;
    out.reserve(sessions_.size());
    for (const auto& [id, s] : sessions_) {
        SessionInfo info{id, s.client_id, s.mode, s.attached, std::vector<std::string>(s.groups.begin(), s.groups.end()),
                         s.window.size(), s.skipped};
        std::ranges::sort(info.groups);
        out.push_back(std::move(info));
    }
    std::ranges::sort(out, {}, &SessionInfo::session_id);
    return out;
}

void SessionHub::run(std::vector<PendingClose>& closes) {
    for (PendingClose& c : closes)
        if (c.fn) c.fn(c.code, std::move(c.reason));
}

}  // namespace cndp::ws
