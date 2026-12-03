#!/usr/bin/env bash
# Measures what Restify adds to a request: the same posts served by handlers written by hand
# (A, `/api/plain/posts`) and by Restify (B, `/api/restify/posts`), on PostgreSQL or SQLite, in
# Docker.
#
#   bench/run.sh [label]
#
# `label` names the folder the results go to, `bench/results/<label>/`, such as `before` and
# `after`. Settings, as environment variables: DB (postgres, or sqlite), RUNS (3), DURATION (10s),
# WARMUP (3s), CONCURRENCY ("10 50"), ROWS (10000), RESTIFY_TARGET_VOLUME
# (restify-rust-target-bench), NAME (bench), which names the containers so that two runs don't
# remove each other's, ONLY, a regular expression that keeps only the scenarios whose names
# match, such as 'show', and BINARY, the path in the build volume of a server built earlier, to
# measure it instead of building this code, such as the one from before a change. At the end it runs `weight.sh`, which measures each feature combination's
# build; set SKIP_WEIGHT=1 to leave that out.
#
# Everything runs in containers on one Docker network, each on its own CPUs: the server on 0-3,
# the load tool on 4-7, PostgreSQL on 8-11. SQLite's file is in a Docker volume. The containers,
# the network and that volume are removed at the end; the build volume is kept for the next run
# (`docker volume rm` it when done).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LABEL="${1:-current}"
RUNS="${RUNS:-3}"
DURATION="${DURATION:-10s}"
WARMUP="${WARMUP:-3s}"
CONCURRENCY="${CONCURRENCY:-10 50}"
ROWS="${ROWS:-10000}"
VOLUME="${RESTIFY_TARGET_VOLUME:-restify-rust-target-bench}"
DB="${DB:-postgres}"
NAME="${NAME:-bench}"
IMAGE="rust:1.99-bookworm"
POSTGRES="postgres:18-alpine"
NETWORK="restify-$NAME-net"
PG="restify-pg-$NAME"
SERVER="restify-$NAME-server"
# Holds SQLite's file, on the Docker VM's own disk: a folder shared from macOS locks slowly.
DATA="restify-$NAME-data"
OUT="$ROOT/bench/results/$LABEL"
if [ "$DB" = sqlite ]; then
    DATABASE_URL="sqlite:///data/bench.sqlite?mode=rwc"
else
    DATABASE_URL="postgres://postgres@$PG/restify_bench"
fi
# The server only answers requests for its own host, `APP_URL`, so every request uses that name.
BASE="http://$SERVER:8000"

cleanup() {
    docker rm -f -v "$SERVER" "$PG" >/dev/null 2>&1 || true
    docker network rm "$NETWORK" >/dev/null 2>&1 || true
    docker volume rm "$DATA" >/dev/null 2>&1 || true
}
trap cleanup EXIT

# Runs a command in the build image with the build volume and SQLite's volume mounted.
in_image() {
    docker run --rm --network "$NETWORK" -v "$VOLUME":/target -v "$DATA":/data "$@"
}

if [ -n "${BINARY:-}" ]; then
    echo "==> Measuring $BINARY, a server built earlier"
else
    BINARY="/target/bench/restify-bench-$LABEL"
    echo "==> Building the benchmark server (release)"
    RESTIFY_TARGET_VOLUME="$VOLUME" "$ROOT/bin/cargo" build --release -p restify-bench -j 4
    docker run --rm -v "$VOLUME":/target "$IMAGE" sh -c \
        "mkdir -p /target/bench && cp /target/release/restify-bench $BINARY"
fi

echo "==> Installing oha, the load tool, into the build volume if it isn't there"
docker run --rm -v restify-rust-cargo:/usr/local/cargo/registry -v "$VOLUME":/target "$IMAGE" sh -c \
    'test -x /target/tools/bin/oha || CARGO_TARGET_DIR=/target/tools-build cargo install oha --locked --root /target/tools -j 4; rm -rf /target/tools-build'
OHA_VERSION="$(docker run --rm -v "$VOLUME":/target "$IMAGE" /target/tools/bin/oha --version)"

cleanup
docker network create "$NETWORK" >/dev/null
docker volume create "$DATA" >/dev/null
if [ "$DB" = postgres ]; then
    echo "==> Starting PostgreSQL"
    docker run -d --name "$PG" --network "$NETWORK" --cpuset-cpus 8-11 \
        -e POSTGRES_HOST_AUTH_METHOD=trust -e POSTGRES_DB=restify_bench "$POSTGRES" >/dev/null
    until docker exec "$PG" pg_isready -U postgres -d restify_bench >/dev/null 2>&1; do sleep 1; done
    sleep 2
fi

SERVER_ENV=(
    -e APP_ENV=production -e APP_DEBUG=false -e APP_URL="$BASE"
    -e SERVER_HOST=0.0.0.0 -e SERVER_PORT=8000 -e LOG_LEVEL=warn
    -e DB_CONNECTION="$DB" -e DATABASE_URL="$DATABASE_URL"
)
APP_KEY="$(in_image "${SERVER_ENV[@]}" "$IMAGE" "$BINARY" key:generate --show | tail -1)"
SERVER_ENV+=(-e APP_KEY="$APP_KEY")
[ "$DB" = sqlite ] || in_image "${SERVER_ENV[@]}" "$IMAGE" "$BINARY" migrate --force >/dev/null

# Empties the tables and seeds one user, its token and ROWS posts, so every measurement starts
# from the same data: the store measurements add rows, which would otherwise slow the later
# lists' count query. SQLite starts from a new file, in SQLite's default journal mode.
seed() {
    if [ "$DB" = sqlite ]; then
        # `migrate` lists the migrations on the error output: shown only when the seed fails.
        local output
        output="$(in_image "${SERVER_ENV[@]}" -v "$ROOT/bench":/bench:ro "$IMAGE" sh -c \
            "rm -f /data/bench.sqlite* && $BINARY migrate --force \
             && python3 -I /bench/seed_sqlite.py /data/bench.sqlite '$TOKEN_SECRET' $ROWS" 2>&1)" || {
            echo "$output" >&2
            exit 1
        }
        return
    fi
    docker exec -i "$PG" psql -q -U postgres -d restify_bench >/dev/null <<SQL
TRUNCATE comments, posts, users, personal_access_tokens RESTART IDENTITY CASCADE;
INSERT INTO users (name, email, password, created_at, updated_at)
    VALUES ('Bench', 'bench@example.com', 'x', now(), now());
INSERT INTO personal_access_tokens (tokenable_type, tokenable_id, name, token, abilities, created_at, updated_at)
    VALUES ('App\\Models\\User', 1, 'bench', encode(sha256('$TOKEN_SECRET'::bytea), 'hex'), '["*"]', now(), now());
INSERT INTO posts (user_id, title, body, votes, featured, published_at, created_at, updated_at)
    SELECT 1, 'Post ' || n, repeat('Some text of post ' || n || '. ', 10), n % 100, n % 10 = 0,
           CASE WHEN n % 2 = 0 THEN now() END, now(), now()
    FROM generate_series(1, $ROWS) AS n;
ANALYZE;
SQL
}

# Starts the server, with the settings a scenario's name asks for: `-cached` turns on the Sanctum
# guard's cache, and `-wal` SQLite's write-ahead log, through `journal_mode=wal` in `DATABASE_URL`
# (the later `-e` wins).
start_server() {
    local settings=()
    [[ "${1:-}" == *-cached ]] && settings+=(-e SANCTUM_CACHE=30)
    [[ "${1:-}" == *-wal ]] && settings+=(-e DATABASE_URL="$DATABASE_URL&journal_mode=wal")
    docker run -d --name "$SERVER" --network "$NETWORK" --cpuset-cpus 0-3 -v "$VOLUME":/target:ro \
        -v "$DATA":/data "${SERVER_ENV[@]}" ${settings[@]+"${settings[@]}"} "$IMAGE" "$BINARY" >/dev/null
    for _ in $(seq 1 150); do
        docker exec "$SERVER" curl -sf "$BASE/up" >/dev/null 2>&1 && return
        sleep 0.2
    done
    echo "The server didn't answer $BASE/up within 30 seconds:" >&2
    docker logs "$SERVER" >&2
    exit 1
}

stop_server() {
    docker rm -f -v "$SERVER" >/dev/null
}

# The Sanctum token of the seeded user, sent by the `-token` scenarios. Only its hash is stored.
TOKEN_SECRET="bench-token-secret"
TOKEN_HEADER="authorization: Bearer 1|$TOKEN_SECRET"
MCP_HEADER="accept: application/json, text/event-stream"
MCP_INDEX='{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"posts-index","arguments":{"perPage":15}}}'
NEW_POST='{"title":"A benchmark post","body":"Some text","votes":1}'
SHOW_ID=$((ROWS / 2))

# name|method|path|body
SCENARIOS=(
    "index15-A|GET|/api/plain/posts?perPage=15|"
    "index15-B|GET|/api/restify/posts?perPage=15|"
    "index100-A|GET|/api/plain/posts?perPage=100|"
    "index100-B|GET|/api/restify/posts?perPage=100|"
    "show-A|GET|/api/plain/posts/$SHOW_ID|"
    "show-B|GET|/api/restify/posts/$SHOW_ID|"
    "index15-token|GET|/api/restify/token-posts?perPage=15|"
    "show-token-A|GET|/api/plain/token-posts/$SHOW_ID|"
    "show-token|GET|/api/restify/token-posts/$SHOW_ID|"
    "show-token-cached|GET|/api/restify/token-posts/$SHOW_ID|"
    "store-A|POST|/api/plain/posts|$NEW_POST"
    "store-B|POST|/api/restify/posts|$NEW_POST"
    "store-token|POST|/api/restify/token-posts|$NEW_POST"
    "store-token-wal|POST|/api/restify/token-posts|$NEW_POST"
    "mcp-index15|POST|/mcp/restify|$MCP_INDEX"
)

echo "==> Checking that A and B answer with the same JSON"
seed
start_server
fetch() {
    docker exec "$SERVER" curl -sf "$BASE$1" | sed 's#/api/plain/#/api/restify/#g'
}
# Exits 0 when the two lines on its input are the same JSON, whatever the order of the keys.
same_json() {
    docker run --rm -i "$IMAGE" python3 -I -c \
        'import json, sys; a, b = sys.stdin.read().split("\n", 1); sys.exit(json.loads(a) != json.loads(b))'
}
for path in "posts?perPage=15" "posts?perPage=100&page=3" "posts/$SHOW_ID"; do
    if ! printf '%s\n%s' "$(fetch "/api/plain/$path")" "$(fetch "/api/restify/$path")" | same_json; then
        echo "A and B answer /$path with different JSON:" >&2
        diff <(fetch "/api/plain/$path") <(fetch "/api/restify/$path") >&2 || true
        exit 1
    fi
done
for path in /api/plain/posts /api/restify/posts; do
    status="$(docker exec "$SERVER" curl -s -o /dev/null -w '%{http_code}' -X POST \
        -H 'content-type: application/json' -H 'accept: application/json' -d "$NEW_POST" "$BASE$path")"
    [ "$status" = 201 ] || { echo "POST $path answered $status, not 201" >&2; exit 1; }
done
# A `-token` scenario answers 200 with the token, and 401 without one.
for auth in yes no; do
    want=200; header=(-H "$TOKEN_HEADER")
    [ "$auth" = no ] && want=401 && header=()
    status="$(docker exec "$SERVER" curl -s -o /dev/null -w '%{http_code}' -H 'accept: application/json' \
        ${header[@]+"${header[@]}"} "$BASE/api/restify/token-posts/$SHOW_ID")"
    [ "$status" = "$want" ] || { echo "GET token-posts with token=$auth answered $status, not $want" >&2; exit 1; }
done
stop_server

rm -rf "$OUT"
mkdir -p "$OUT"
{
    echo "label: $LABEL"
    echo "database: $DB"
    echo "date: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    echo "commit: $(git -C "$ROOT" rev-parse --short HEAD)$(git -C "$ROOT" diff --quiet -- . || echo ' (with uncommitted changes)')"
    echo "load tool: $OHA_VERSION"
    echo "runs: $RUNS, duration: $DURATION, warmup: $WARMUP, concurrency: $CONCURRENCY, rows: $ROWS"
    echo "docker: $(docker info --format '{{.NCPU}} CPUs, {{.MemTotal}} bytes, {{.OperatingSystem}}')"
} >"$OUT/environment.txt"
cat "$OUT/environment.txt"

# Each measurement gets fresh data and a fresh server, so its peak memory is its own. The runs
# alternate A and B, so a slow minute of the machine hits both.
for run in $(seq 1 "$RUNS"); do
    for concurrency in $CONCURRENCY; do
        for scenario in "${SCENARIOS[@]}"; do
            IFS='|' read -r name method path body <<<"$scenario"
            [[ "$name" =~ ${ONLY:-.} ]] || continue
            # The write-ahead log is SQLite's.
            [[ "$name" == *-wal && "$DB" != sqlite ]] && continue
            args=(-m "$method" -H "accept: application/json")
            if [[ "$name" == *-token* ]]; then
                args+=(-H "$TOKEN_HEADER")
            fi
            if [ -n "$body" ]; then
                args+=(-H "content-type: application/json" -d "$body")
            fi
            if [[ "$name" == mcp-* ]]; then
                args=(-m POST -H "content-type: application/json" -H "$MCP_HEADER" -d "$body")
            fi
            url="$BASE$path"
            file="$OUT/$name-c$concurrency-run$run"
            echo "--> run $run, $concurrency connections, $name"

            seed
            start_server "$name"
            in_image --cpuset-cpus 4-7 "$IMAGE" /target/tools/bin/oha --no-tui -z "$WARMUP" -c "$concurrency" \
                "${args[@]}" "$url" >/dev/null
            in_image --cpuset-cpus 4-7 "$IMAGE" /target/tools/bin/oha --no-tui --output-format json \
                -z "$DURATION" -c "$concurrency" "${args[@]}" "$url" >"$file.json"
            docker exec "$SERVER" grep VmHWM /proc/1/status | awk '{print $2}' >"$file.rss"
            stop_server
        done
    done
done

docker run --rm -v "$ROOT/bench":/bench:ro -v "$OUT":/out "$IMAGE" \
    python3 -I /bench/summarize.py /out | tee "$OUT/summary.md"

# The load is over, so the clean builds of `weight.sh` can't slow a measurement down.
cleanup
if [ "${SKIP_WEIGHT:-0}" != 1 ]; then
    echo "==> Measuring each feature combination's dependencies, build time and binary size"
    RESTIFY_TARGET_VOLUME="$VOLUME" "$(dirname "$0")/weight.sh" "$LABEL"
fi
