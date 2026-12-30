#!/usr/bin/env bash
# shellcheck disable=SC2086  # $CURL_OPTS is intentionally word-split
set -euo pipefail

RUNTIME="${RUNTIME:-docker}"
BASE="${BASE:-http://localhost:8080}"
CURL_OPTS="${CURL_OPTS:-}"

# Container operations go through these helpers so the checks do not hard-code
# an engine. This example runs on Docker Compose only (RUNTIME=docker); Example 05's
# verify.sh shows the RUNTIME=kubernetes variant used on minikube.
case "$RUNTIME" in
    docker) ;;
    *) echo "RUNTIME=$RUNTIME not supported (docker)" >&2; exit 1 ;;
esac
ctr_exec()    { docker exec "$@"; }
ctr_logs()    { docker logs "$@"; }
ctr_stop()    { docker stop "$@"; }
ctr_start()   { docker start "$@"; }
ctr_rm()      { docker rm "$@"; }
ctr_kill()    { docker kill --signal "${2:-KILL}" "$1"; }  # ctr_kill <container> [signal]
ctr_pause()   { docker pause "$@"; }
ctr_unpause() { docker unpause "$@"; }
ctr_compose() { docker compose "$@"; }

PASS=0
FAIL=0

check() {
    local desc="$1" cmd="$2" expected="$3"
    result=$(eval "$cmd" 2>/dev/null) || result=""
    if echo "$result" | grep -q "$expected"; then
        printf '  \xe2\x9c\x93 %s\n' "$desc"
        PASS=$((PASS + 1))
    else
        printf '  \xe2\x9c\x97 %s (expected "%s", got "%s")\n' "$desc" "$expected" "$result"
        FAIL=$((FAIL + 1))
    fi
}

check_empty() {
    local desc="$1" cmd="$2"
    result=$(eval "$cmd" 2>/dev/null) || result=""
    if [ -z "$result" ]; then
        printf '  \xe2\x9c\x93 %s\n' "$desc"
        PASS=$((PASS + 1))
    else
        printf '  \xe2\x9c\x97 %s (found: %s)\n' "$desc" "$result"
        FAIL=$((FAIL + 1))
    fi
}

printf '==> Verifying Example 19: DDD & Hexagonal Architecture\n\n'

# ===================================================================
# 1. Domain isolation — the core cross-check
# ===================================================================
printf -- '--- 1. Domain isolation (zero framework imports) ---\n'

# The domain checks are static (grep over the source), so they run without the stack:
#   STATIC_ONLY=1 ./verify.sh
cd "$(dirname "${BASH_SOURCE[0]}")"
LANG_DIR="${LANG_DIR:-cpp}"
[ "$LANG_DIR" = "cpp" ] || { echo "LANG_DIR=$LANG_DIR not supported (cpp)" >&2; exit 1; }

DOMAIN_DIR="$LANG_DIR/order-service/src/domain"

check "domain/ has the three headers (models, ports, service)" \
    "ls $DOMAIN_DIR | tr '\n' ' '" \
    "models.hpp ports.hpp service.hpp"

check_empty "no Drogon includes in domain/" \
    "grep -rE '#include *[<\"]drogon/' $DOMAIN_DIR"

check_empty "no trantor includes in domain/" \
    "grep -rE '#include *[<\"]trantor/' $DOMAIN_DIR"

check_empty "no libpq includes in domain/" \
    "grep -rE '#include *[<\"](libpq-fe|postgres_ext|pg_config)\.h' $DOMAIN_DIR"

check_empty "no JSON library includes in domain/" \
    "grep -rE '#include *[<\"](nlohmann/|json/|jsoncpp/|rapidjson/|simdjson)' $DOMAIN_DIR"

check_empty "no logging, Kafka or OTel includes in domain/" \
    "grep -rE '#include *[<\"](spdlog/|librdkafka/|opentelemetry/)' $DOMAIN_DIR"

check_empty "domain/ does not include adapters or pg_pool" \
    "grep -rE '#include *\"[^\"]*(adapters/|pg_pool)' $DOMAIN_DIR"

check_empty "service.hpp includes only domain headers and std headers" \
    "grep '^#include' $DOMAIN_DIR/service.hpp | grep -vE '^#include (\"(models|ports)\.hpp\"|<[a-z_]+>)\$'"

check_empty "ports.hpp and models.hpp include only domain headers and std headers" \
    "grep -h '^#include' $DOMAIN_DIR/ports.hpp $DOMAIN_DIR/models.hpp | grep -vE '^#include (\"models\.hpp\"|<[a-z_]+>)\$'"

if [ -n "${STATIC_ONLY:-}" ]; then
    printf '\n==> Results: %d passed, %d failed (static checks only)\n' "$PASS" "$FAIL"
    [[ $FAIL -eq 0 ]] && printf '==> PASS\n' || { printf '==> FAIL\n'; exit 1; }
    exit 0
fi

# ===================================================================
# 2. REST driving adapter — place and retrieve orders
# ===================================================================
printf '\n--- 2. REST driving adapter ---\n'

check "healthz returns ok" \
    "curl $CURL_OPTS -sf $BASE/healthz" \
    '"status": *"\(ok\|UP\)"'

ORDER_JSON=$(curl $CURL_OPTS -sf -X POST "$BASE/orders" \
    -H 'Content-Type: application/json' \
    -d '{"sku":"widget-a","quantity":3}' 2>/dev/null) || ORDER_JSON=""

ORDER_ID=$(echo "$ORDER_JSON" | python3 -c "import sys,json; print(json.load(sys.stdin)['id'])" 2>/dev/null) || ORDER_ID=""

if [ -n "$ORDER_ID" ]; then
    printf '  \xe2\x9c\x93 POST /orders returned order id\n'
    PASS=$((PASS + 1))
else
    printf '  \xe2\x9c\x97 POST /orders did not return an id\n'
    FAIL=$((FAIL + 1))
fi

check "POST /orders returns status=placed" \
    "echo '$ORDER_JSON'" \
    '"status":"placed"'

check "GET /orders/{id} returns the order" \
    "curl $CURL_OPTS -sf $BASE/orders/$ORDER_ID" \
    "$ORDER_ID"

check "GET /orders lists at least one order" \
    "curl $CURL_OPTS -sf $BASE/orders | python3 -c \"import sys,json; print(len(json.load(sys.stdin)))\"" \
    "^[1-9]"

check "POST /orders rejects invalid input (422)" \
    "curl $CURL_OPTS -s -o /dev/null -w '%{http_code}' -X POST $BASE/orders -H 'Content-Type: application/json' -d '{\"sku\":\"\",\"quantity\":0}'" \
    "422"

# ===================================================================
# 3. CLI driving adapter — same use case, different entry point
# ===================================================================
printf '\n--- 3. CLI driving adapter (replaceability proof) ---\n'

CLI_OUTPUT=$(ctr_exec cndp-order-service cli-place-order bolt-x 5 2>/dev/null) || CLI_OUTPUT=""

check "CLI adapter creates order via same use case" \
    "echo '$CLI_OUTPUT'" \
    "CLI_ORDER_CREATED"

check "CLI order has correct sku" \
    "echo '$CLI_OUTPUT'" \
    "sku=bolt-x"

check "CLI order has correct quantity" \
    "echo '$CLI_OUTPUT'" \
    "qty=5"

CLI_ORDER_ID=$(echo "$CLI_OUTPUT" | awk '{ for (i = 2; i <= NF; i++) if ($i ~ /^id=./) { print substr($i, 4); exit } }') || CLI_ORDER_ID=""

if [ -n "$CLI_ORDER_ID" ]; then
    check "CLI-created order visible via REST GET" \
        "curl $CURL_OPTS -sf $BASE/orders/$CLI_ORDER_ID" \
        "$CLI_ORDER_ID"
else
    printf '  \xe2\x9c\x97 CLI-created order visible via REST GET (no CLI order id)\n'
    FAIL=$((FAIL + 1))
fi

# ===================================================================
# 4. Domain event published
# ===================================================================
printf '\n--- 4. Domain events ---\n'

check "OrderPlaced event logged for REST order" \
    "ctr_logs cndp-order-service 2>&1" \
    "EVENT OrderPlaced"

printf '\n==> Results: %d passed, %d failed\n' "$PASS" "$FAIL"
[[ $FAIL -eq 0 ]] && printf '==> PASS\n' || { printf '==> FAIL\n'; exit 1; }
