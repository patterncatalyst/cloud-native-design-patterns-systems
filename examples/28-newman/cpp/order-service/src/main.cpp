// Order service for the Newman example: the HTTP contract the Postman collection tests.
//
//   POST   /orders       201 {id, sku, quantity, status}; 422 on invalid input
//   GET    /orders/{id}  200 order; 404 if absent; 422 if the id is not an integer
//   GET    /orders       200 [order, ...]
//   DELETE /orders/{id}  204 and status becomes 'cancelled'; 404 if absent or already cancelled
//   GET    /healthz      200 {"status":"ok"}

#include <charconv>
#include <chrono>
#include <cstdlib>
#include <functional>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

#include <drogon/drogon.h>
#include <json/json.h>

#include "pg_pool.hpp"

using namespace drogon;

namespace {

using Callback = std::function<void(const HttpResponsePtr&)>;

std::unique_ptr<cndp::PgPool> g_pool;

constexpr auto kCheckoutTimeout = std::chrono::milliseconds(5000);

std::string env_or(const char* name, std::string_view fallback) {
    const char* v = std::getenv(name);
    return v ? std::string(v) : std::string(fallback);
}

struct PgResultDeleter {
    void operator()(PGresult* r) const noexcept { PQclear(r); }
};
using PgResult = std::unique_ptr<PGresult, PgResultDeleter>;

// Parameterized query on a pooled connection; throws on any status other than `expected`.
// libpq calls block the calling Drogon I/O thread: acceptable for this small stub, which
// serves a short test run; a production service would move them to a worker pool.
// A broken connection is invalidated so the pool replaces it instead of reusing it.
PgResult run(cndp::ScopedConnection& conn, const char* sql,
             const std::vector<std::string>& args, ExecStatusType expected) {
    std::vector<const char*> values;
    values.reserve(args.size());
    for (const auto& a : args) values.push_back(a.c_str());
    PgResult res(PQexecParams(conn.get(), sql, static_cast<int>(values.size()), nullptr,
                              values.data(), nullptr, nullptr, 0));
    if (!res || PQresultStatus(res.get()) != expected) {
        std::string message = PQerrorMessage(conn.get());
        if (PQstatus(conn.get()) != CONNECTION_OK) conn.invalidate();
        throw std::runtime_error(message);
    }
    return res;
}

std::optional<int> parse_int(std::string_view s) {
    int value = 0;
    const auto [ptr, ec] = std::from_chars(s.data(), s.data() + s.size(), value);
    if (ec != std::errc{} || ptr != s.data() + s.size()) return std::nullopt;
    return value;
}

Json::Value order_json(const PGresult* r, int row) {
    Json::Value o;
    o["id"] = parse_int(PQgetvalue(r, row, 0)).value_or(0);
    o["sku"] = PQgetvalue(r, row, 1);
    o["quantity"] = parse_int(PQgetvalue(r, row, 2)).value_or(0);
    o["status"] = PQgetvalue(r, row, 3);
    return o;
}

HttpResponsePtr json_response(const Json::Value& body, HttpStatusCode code = k200OK) {
    auto resp = HttpResponse::newHttpJsonResponse(body);
    resp->setStatusCode(code);
    return resp;
}

HttpResponsePtr error_response(HttpStatusCode code, std::string_view error, std::string_view detail) {
    Json::Value j;
    j["error"] = std::string(error);
    j["details"] = std::string(detail);
    return json_response(j, code);
}

HttpResponsePtr validation_error(std::string_view detail) {
    return error_response(k422UnprocessableEntity, "validation_error", detail);
}

HttpResponsePtr not_found(std::string_view detail) {
    return error_response(k404NotFound, "not_found", detail);
}

// Runs a handler body that may touch the database; any exception becomes a logged 500.
template <typename F>
void guarded(const char* what, Callback& cb, F&& body) {
    try {
        cb(body());
    } catch (const std::exception& e) {
        LOG_ERROR << what << " failed: " << e.what();
        cb(error_response(k500InternalServerError, "internal_error", "internal error"));
    }
}

void create_order(const HttpRequestPtr& req, Callback&& cb) {
    const auto json = req->getJsonObject();
    if (!json || !json->isObject()) return cb(validation_error("body must be a JSON object"));
    const Json::Value& sku = (*json)["sku"];
    const Json::Value& quantity = (*json)["quantity"];
    if (!sku.isString() || sku.asString().empty()) {
        return cb(validation_error("sku: required non-empty string"));
    }
    if (!quantity.isInt() || quantity.asInt() <= 0) {
        return cb(validation_error("quantity: required integer greater than 0"));
    }
    guarded("create order", cb, [&] {
        auto conn = g_pool->acquire(kCheckoutTimeout);
        const auto res = run(conn,
            "INSERT INTO orders (sku, quantity) VALUES ($1, $2) RETURNING id, sku, quantity, status",
            {sku.asString(), std::to_string(quantity.asInt())}, PGRES_TUPLES_OK);
        const Json::Value order = order_json(res.get(), 0);
        LOG_INFO << "created order id=" << order["id"].asInt();
        return json_response(order, k201Created);
    });
}

void get_order(const HttpRequestPtr&, Callback&& cb, const std::string& id_text) {
    const auto id = parse_int(id_text);
    if (!id) return cb(validation_error("id: must be an integer"));
    guarded("get order", cb, [&] {
        auto conn = g_pool->acquire(kCheckoutTimeout);
        const auto res = run(conn, "SELECT id, sku, quantity, status FROM orders WHERE id = $1",
                             {std::to_string(*id)}, PGRES_TUPLES_OK);
        if (PQntuples(res.get()) == 0) return not_found("order not found");
        return json_response(order_json(res.get(), 0));
    });
}

void list_orders(const HttpRequestPtr&, Callback&& cb) {
    guarded("list orders", cb, [&] {
        auto conn = g_pool->acquire(kCheckoutTimeout);
        const auto res = run(conn, "SELECT id, sku, quantity, status FROM orders ORDER BY id", {},
                             PGRES_TUPLES_OK);
        Json::Value arr(Json::arrayValue);
        for (int i = 0; i < PQntuples(res.get()); ++i) arr.append(order_json(res.get(), i));
        return json_response(arr);
    });
}

void cancel_order(const HttpRequestPtr&, Callback&& cb, const std::string& id_text) {
    const auto id = parse_int(id_text);
    if (!id) return cb(validation_error("id: must be an integer"));
    guarded("cancel order", cb, [&] {
        auto conn = g_pool->acquire(kCheckoutTimeout);
        const auto res = run(conn,
            "UPDATE orders SET status = 'cancelled' WHERE id = $1 AND status = 'placed'",
            {std::to_string(*id)}, PGRES_COMMAND_OK);
        if (std::string_view(PQcmdTuples(res.get())) == "0") {
            return not_found("order not found or already cancelled");
        }
        return HttpResponse::newHttpResponse(k204NoContent, CT_NONE);
    });
}

void healthz(const HttpRequestPtr&, Callback&& cb) {
    Json::Value j;
    j["status"] = "ok";
    cb(json_response(j));
}

}  // namespace

int main() {
    const auto conninfo = env_or("PG_CONNINFO", "postgresql://appuser:apppass@postgres:5432/appdb");
    constexpr int kDefaultPoolSize = 4;
    const auto configured = parse_int(env_or("PG_POOL_SIZE", ""));
    const auto pool_size =
        static_cast<std::size_t>(configured && *configured > 0 ? *configured : kDefaultPoolSize);

    app().setLogLevel(trantor::Logger::kInfo);
    LOG_INFO << "order-service starting, pool=" << pool_size;
    g_pool = std::make_unique<cndp::PgPool>(conninfo, pool_size);
    LOG_INFO << "PostgreSQL pool ready";

    app().registerHandler("/orders", &create_order, {Post});
    app().registerHandler("/orders", &list_orders, {Get});
    app().registerHandler("/orders/{id}", &get_order, {Get});
    app().registerHandler("/orders/{id}", &cancel_order, {Delete});
    app().registerHandler("/healthz", &healthz, {Get});

    app().addListener("0.0.0.0", 8080).setThreadNum(4);
    LOG_INFO << "listening on 0.0.0.0:8080";
    app().run();
    return 0;
}
