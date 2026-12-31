// WebSocket server: binary protobuf Envelopes, groups, an acknowledgement window and resume.
// Redis pub/sub carries every group delivery between pods; the session logic is in session_hub.
#include <drogon/WebSocketController.h>
#include <drogon/drogon.h>
#include <sw/redis++/redis++.h>
#include <trantor/net/EventLoopThread.h>

#include <algorithm>
#include <atomic>
#include <cctype>
#include <charconv>
#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <expected>
#include <functional>
#include <memory>
#include <mutex>
#include <stop_token>
#include <string>
#include <string_view>
#include <thread>
#include <unordered_map>
#include <utility>

#include "session_hub.hpp"

using namespace drogon;
using cndp::ws::Clock;
using cndp::ws::Link;
namespace v1 = cndp::ws::v1;

namespace {

constexpr std::string_view kFanoutChannel = "ws:fanout";
constexpr std::size_t kMaxMessageBytes = 4096;  // /send message cap

// What the handlers share. Created in main and alive until app().run() returns.
struct Runtime {
    Runtime(std::string pod, cndp::ws::Limits limits) : hub(std::move(pod), limits) {}
    cndp::ws::SessionHub hub;
    std::unique_ptr<sw::redis::Redis> redis;
    trantor::EventLoopThread publisher{"redis-publish"};  // redis++ publish blocks: keep it off the IO loops
    std::atomic<bool> subscribed{false};
};
// Non-owning. Drogon builds WsCtrl itself with a default constructor, so the controller and the
// type registry cannot capture the Runtime; they reach it through this pointer instead.
Runtime* g_rt = nullptr;

std::size_t env_size(const char* name, std::size_t fallback) {
    const char* v = std::getenv(name);
    std::size_t out = 0;
    if (v == nullptr || std::from_chars(v, v + std::string_view(v).size(), out).ec != std::errc{} || out == 0)
        return fallback;
    return out;
}

std::string env_string(const char* name, std::string fallback) {
    const char* v = std::getenv(name);
    return v != nullptr && *v != '\0' ? v : fallback;
}

sw::redis::ConnectionOptions redis_options(std::string_view url) {
    sw::redis::ConnectionOptions opts;
    if (auto sep = url.find("://"); sep != std::string_view::npos) url.remove_prefix(sep + 3);
    const auto colon = url.find(':');
    opts.host = std::string(url.substr(0, colon));
    opts.port = 6379;
    if (colon != std::string_view::npos) {
        const auto port = url.substr(colon + 1);
        std::from_chars(port.data(), port.data() + port.size(), opts.port);
    }
    opts.socket_timeout = std::chrono::milliseconds(1000);
    return opts;
}

// ---- connection state -------------------------------------------------------------------

struct Conn {
    std::string client_id;
    trantor::EventLoop* loop = nullptr;
    std::string session_id;  // empty until Hello or Resume succeeds
    std::uint64_t generation = 0;
};

// The hub calls these from any thread. Both hop onto the connection's own loop, so frames reach
// the socket in the order the hub produced them.
Link make_link(const WebSocketConnectionPtr& conn, trantor::EventLoop* loop) {
    return Link{
        [conn, loop](std::string frame) {
            loop->queueInLoop([conn, frame = std::move(frame)] { conn->send(frame, WebSocketMessageType::Binary); });
        },
        [conn, loop](std::uint16_t code, std::string reason) {
            loop->queueInLoop([conn, code, reason = std::move(reason)] {
                conn->shutdown(static_cast<CloseCode>(code), reason);
            });
        }};
}

void reply(const WebSocketConnectionPtr& conn, const google::protobuf::Message& m) {
    conn->send(cndp::ws::encode(0, m), WebSocketMessageType::Binary);
}

void reply_error(const WebSocketConnectionPtr& conn, std::string reason) {
    v1::Error e;
    e.set_reason(std::move(reason));
    reply(conn, e);
}

// ---- type dispatch ----------------------------------------------------------------------

using Handler = std::function<void(Conn&, const WebSocketConnectionPtr&, const v1::Envelope&)>;

struct Entry {
    bool needs_session;
    Handler run;
};

template <class M>
std::string name_of() {
    return std::string(M::descriptor()->name());
}

// Wraps a handler that takes the decoded payload M; a payload that does not parse as M gets an Error.
template <class M, class F>
Handler typed(F fn) {
    return [fn = std::move(fn)](Conn& c, const WebSocketConnectionPtr& conn, const v1::Envelope& env) {
        M msg;
        if (!msg.ParseFromString(env.payload())) {
            reply_error(conn, "malformed " + name_of<M>());
            return;
        }
        fn(c, conn, msg);
    };
}

void report(const WebSocketConnectionPtr& conn, const std::expected<void, std::string>& r) {
    if (!r) reply_error(conn, r.error());
}

const std::unordered_map<std::string, Entry>& registry() {
    using namespace cndp::ws::v1;
    static const std::unordered_map<std::string, Entry> table = [] {
        std::unordered_map<std::string, Entry> t;
        t[name_of<Hello>()] = {false, typed<Hello>([](Conn& c, const WebSocketConnectionPtr& conn, const Hello& m) {
            auto at = g_rt->hub.open(c.client_id, m.mode(), make_link(conn, c.loop));
            c.session_id = at.session_id;
            c.generation = at.generation;
        })};
        t[name_of<Resume>()] = {false, typed<Resume>([](Conn& c, const WebSocketConnectionPtr& conn, const Resume& m) {
            auto at = g_rt->hub.resume(m.session_id(), m.resume_token(), m.last_acked_seq(),
                                       make_link(conn, c.loop));
            if (!at) {
                reply_error(conn, at.error());
                conn->shutdown(CloseCode::kViolation, at.error());
                return;
            }
            c.session_id = at->session_id;
            c.generation = at->generation;
        })};
        t[name_of<Subscribe>()] = {true, typed<Subscribe>([](Conn& c, const WebSocketConnectionPtr& conn, const Subscribe& m) {
            report(conn, g_rt->hub.subscribe(c.session_id, m.group()));
        })};
        t[name_of<Unsubscribe>()] = {true, typed<Unsubscribe>([](Conn& c, const WebSocketConnectionPtr& conn, const Unsubscribe& m) {
            report(conn, g_rt->hub.unsubscribe(c.session_id, m.group()));
        })};
        t[name_of<Ack>()] = {true, typed<Ack>([](Conn& c, const WebSocketConnectionPtr&, const Ack& m) {
            g_rt->hub.ack(c.session_id, m.seq());
        })};
        t[name_of<Ping>()] = {true, typed<Ping>([](Conn&, const WebSocketConnectionPtr& conn, const Ping&) {
            Pong pong;
            pong.set_pod(g_rt->hub.pod());
            reply(conn, pong);
        })};
        return t;
    }();
    return table;
}

bool valid_client_id(std::string_view id) {
    if (id.empty() || id.size() > 64) return false;
    return std::ranges::all_of(id, [](unsigned char ch) { return std::isalnum(ch) || ch == '-' || ch == '_' || ch == '.'; });
}

class WsCtrl : public WebSocketController<WsCtrl> {
public:
    void handleNewConnection(const HttpRequestPtr& req, const WebSocketConnectionPtr& conn) override {
        auto ctx = std::make_shared<Conn>();
        ctx->client_id = req->getHeader("X-Client-Id");
        ctx->loop = trantor::EventLoop::getEventLoopOfCurrentThread();
        if (!valid_client_id(ctx->client_id)) {
            conn->shutdown(CloseCode::kViolation, "client id must be 1 to 64 of [A-Za-z0-9._-]");
            return;
        }
        conn->setContext(ctx);  // only a valid id gets a context, so a racing Hello is ignored
        conn->setPingMessage("", std::chrono::seconds(10));
        LOG_INFO << "client connected id=" << ctx->client_id << " pod=" << g_rt->hub.pod();
    }

    void handleNewMessage(const WebSocketConnectionPtr& conn, std::string&& message,
                          const WebSocketMessageType& type) override {
        if (type == WebSocketMessageType::Text) {  // binary only
            conn->shutdown(CloseCode::kInvalidMessage, "binary frames only");
            return;
        }
        if (type != WebSocketMessageType::Binary) return;
        auto ctx = conn->getContext<Conn>();
        if (!ctx) return;

        v1::Envelope env;
        if (!env.ParseFromString(message)) {
            reply_error(conn, "frame is not an Envelope");
            return;
        }
        if (env.version() != cndp::ws::kWireVersion) {
            reply_error(conn, "unsupported envelope version " + std::to_string(env.version()));
            return;
        }
        const auto& table = registry();
        const auto it = table.find(env.type());
        const bool open = !ctx->session_id.empty();
        if (!open && (it == table.end() || it->second.needs_session)) {
            reply_error(conn, "the first frame must be Hello or Resume");
            conn->shutdown(CloseCode::kViolation, "handshake required");
            return;
        }
        if (it == table.end()) {
            reply_error(conn, "unknown type " + env.type());
            return;
        }
        if (open && !it->second.needs_session) {
            reply_error(conn, env.type() + " is only valid as the first frame");
            return;
        }
        it->second.run(*ctx, conn, env);
    }

    void handleConnectionClosed(const WebSocketConnectionPtr& conn) override {
        auto ctx = conn->getContext<Conn>();
        if (!ctx || ctx->session_id.empty()) return;
        g_rt->hub.detach(ctx->session_id, ctx->generation);
        LOG_INFO << "client disconnected id=" << ctx->client_id << " pod=" << g_rt->hub.pod();
    }

    WS_PATH_LIST_BEGIN
    WS_PATH_ADD("/ws", Get);
    WS_PATH_LIST_END
};

// ---- backplane --------------------------------------------------------------------------

void subscriber_loop(const std::stop_token& stop) {
    while (!stop.stop_requested()) {
        try {
            auto sub = g_rt->redis->subscriber();
            sub.on_meta([](sw::redis::Subscriber::MsgType type, sw::redis::OptionalString, long long) {
                if (type == sw::redis::Subscriber::MsgType::SUBSCRIBE) g_rt->subscribed = true;
            });
            sub.on_message([](std::string, std::string msg) {
                v1::Fanout fanout;
                if (fanout.ParseFromString(msg)) g_rt->hub.deliver(fanout);
            });
            sub.subscribe(std::string(kFanoutChannel));
            while (!stop.stop_requested()) {
                try {
                    sub.consume();
                } catch (const sw::redis::TimeoutError&) {
                    // no message in this interval
                }
            }
        } catch (const std::exception& e) {
            g_rt->subscribed = false;
            LOG_ERROR << "redis subscriber: " << e.what();
            // Back off for a second, but wake at once when stop is requested.
            std::mutex m;
            std::condition_variable_any cv;
            std::unique_lock lock(m);
            cv.wait_for(lock, stop, std::chrono::seconds(1), [] { return false; });
        }
    }
}

// ---- REST -------------------------------------------------------------------------------

HttpResponsePtr json_error(HttpStatusCode code, std::string message) {
    Json::Value body;
    body["error"] = std::move(message);
    auto resp = HttpResponse::newHttpJsonResponse(body);
    resp->setStatusCode(code);
    return resp;
}

// POST /send?group=<g>&message=<text> or ?target=<client_id>&message=<text>.
// One Fanout goes to Redis; every pod, this one included, delivers it from its subscriber.
Task<HttpResponsePtr> send_handler(HttpRequestPtr req) {
    auto* io_loop = trantor::EventLoop::getEventLoopOfCurrentThread();
    const std::string group = req->getParameter("group");
    const std::string target = req->getParameter("target");
    std::string message = req->getParameter("message");
    if (group.empty() == target.empty()) co_return json_error(k400BadRequest, "give exactly one of group or target");
    if (message.empty()) message = "hello";
    if (message.size() > kMaxMessageBytes) co_return json_error(k413RequestEntityTooLarge, "message is over 4096 bytes");

    const std::string dest = target.empty() ? group : "client:" + target;
    v1::Notice notice;
    notice.set_group(dest);
    notice.set_text(message);
    notice.set_origin_pod(g_rt->hub.pod());
    v1::Fanout fanout;
    fanout.set_group(dest);
    fanout.set_type(v1::Notice::descriptor()->name());
    fanout.set_payload(notice.SerializeAsString());
    fanout.set_origin_pod(g_rt->hub.pod());
    const std::string wire = fanout.SerializeAsString();

    try {
        // The blocking redis++ call runs on the publisher thread; the handler resumes on its IO loop.
        co_await queueInLoopCoro(
            g_rt->publisher.getLoop(),
            [&wire] { g_rt->redis->publish(std::string(kFanoutChannel), wire); }, io_loop);
    } catch (const std::exception& e) {
        LOG_ERROR << "redis publish: " << e.what();
        co_return json_error(k503ServiceUnavailable, "backplane unavailable");
    }
    Json::Value r;
    r["sent"] = true;
    r["pod"] = g_rt->hub.pod();
    r["group"] = dest;
    co_return HttpResponse::newHttpJsonResponse(r);
}

HttpResponsePtr info_response() {
    Json::Value r;
    r["pod"] = g_rt->hub.pod();
    Json::Value sessions(Json::arrayValue);
    for (const auto& s : g_rt->hub.snapshot()) {
        Json::Value j;
        j["id"] = s.session_id;
        j["client"] = s.client_id;
        j["mode"] = s.mode == v1::LIVE_FEED ? "live_feed" : "must_deliver";
        j["attached"] = s.attached;
        Json::Value groups(Json::arrayValue);
        for (const auto& g : s.groups) groups.append(g);
        j["groups"] = groups;
        j["unacked"] = static_cast<Json::UInt64>(s.unacked);
        j["skipped"] = static_cast<Json::UInt64>(s.skipped);
        sessions.append(j);
    }
    r["sessions"] = sessions;
    return HttpResponse::newHttpJsonResponse(r);
}

}  // namespace

int main() {
    // docker logs reads a pipe: line-buffer stdout so LOG_* lines show up as they are written.
    std::setvbuf(stdout, nullptr, _IOLBF, 0);

    cndp::ws::Limits limits;
    limits.ack_window = env_size("ACK_WINDOW", limits.ack_window);
    limits.retain_frames = env_size("RETAIN_FRAMES", limits.retain_frames);
    limits.session_ttl = std::chrono::seconds(env_size("SESSION_TTL_SECONDS", 10));

    Runtime rt(env_string("POD_NAME", "ws-pod-unknown"), limits);
    g_rt = &rt;
    rt.redis = std::make_unique<sw::redis::Redis>(redis_options(env_string("REDIS_URL", "redis://redis:6379")));
    rt.publisher.run();
    std::jthread subscriber(subscriber_loop);

    app().setLogLevel(trantor::Logger::kInfo);
    app().addListener("0.0.0.0", 8080);
    app().setUploadPath("/tmp");

    // /ws/<client id> is routed to the /ws controller with the id in a header.
    app().registerPreRoutingAdvice([](const HttpRequestPtr& req, AdviceCallback&&, AdviceChainCallback&& pass) {
        if (req->path().starts_with("/ws/")) {
            req->addHeader("X-Client-Id", req->path().substr(4));
            req->setPath("/ws");
        }
        pass();
    });

    // Ready once the backplane subscription is confirmed, so compose --wait only returns when
    // a message sent through either pod can reach clients on both.
    app().registerHandler(
        "/healthz",
        [](const HttpRequestPtr&, std::function<void(const HttpResponsePtr&)>&& callback) {
            Json::Value r;
            r["status"] = g_rt->subscribed ? "ok" : "starting";
            r["pod"] = g_rt->hub.pod();
            auto resp = HttpResponse::newHttpJsonResponse(r);
            if (!g_rt->subscribed) resp->setStatusCode(k503ServiceUnavailable);
            callback(resp);
        },
        {Get});
    app().registerHandler(
        "/info",
        [](const HttpRequestPtr&, std::function<void(const HttpResponsePtr&)>&& callback) { callback(info_response()); },
        {Get});
    app().registerHandler("/send", &send_handler, {Post});

    // Drop detached sessions whose retention period has passed.
    app().registerBeginningAdvice([] {
        app().getLoop()->runEvery(1.0, [] { g_rt->hub.reap(); });
    });

    LOG_INFO << "ws-server started pod=" << g_rt->hub.pod() << " ack_window=" << limits.ack_window
             << " retain_frames=" << limits.retain_frames << " ttl=" << limits.session_ttl.count() << "s";
    app().run();
    return 0;
}
