#!/usr/bin/env bash
# Starts or stops the ntfy server that the core's integration tests talk to.
#
#   scripts/ntfy-test-server.sh start   # then: cargo test -p ntfy-shuo-core -- --include-ignored
#   scripts/ntfy-test-server.sh stop
#
# The server runs in Docker and keeps nothing: stopping it removes the container
# and everything in it. The account below exists only inside that container.
#
# What the tests rely on:
#   - anyone may read and write every topic, except those named "private-*"
#   - the user "tester" may read and write "private-*"
#   - a keepalive every 5 seconds (the shortest ntfy allows), so the tests need not wait 45
set -euo pipefail

# Git Bash on Windows would turn the paths inside the container into Windows ones.
export MSYS_NO_PATHCONV=1

NAME="${NTFY_TEST_CONTAINER:-ntfy-shuo-test}"
PORT="${NTFY_TEST_PORT:-2586}"
# The version the tests were last seen to pass against. Raise it on purpose: how a server replays
# and delivers messages has changed between versions, and the engine's catching up rests on it.
IMAGE="${NTFY_TEST_IMAGE:-binwiederhier/ntfy:v2.40.0}"
TEST_USER="${NTFY_TEST_USER:-tester}"
TEST_PASSWORD="${NTFY_TEST_PASSWORD:-ntfy-shuo-test-password}"

stop() {
  docker rm -f "$NAME" > /dev/null 2>&1 || true
}

start() {
  stop
  docker run -d --name "$NAME" -p "127.0.0.1:$PORT:80" --tmpfs /var/lib/ntfy \
    -e NTFY_BASE_URL="http://127.0.0.1:$PORT" \
    -e NTFY_CACHE_FILE=/var/lib/ntfy/cache.db \
    -e NTFY_AUTH_FILE=/var/lib/ntfy/auth.db \
    -e NTFY_AUTH_DEFAULT_ACCESS=read-write \
    -e NTFY_KEEPALIVE_INTERVAL=5s \
    -e NTFY_VISITOR_REQUEST_LIMIT_BURST=100000 \
    -e NTFY_VISITOR_SUBSCRIPTION_LIMIT=10000 \
    -e NTFY_VISITOR_AUTH_FAILURE_LIMIT_BURST=100000 \
    -e NTFY_VISITOR_MESSAGE_DAILY_LIMIT=0 \
    -e NTFY_ENABLE_LOGIN=true \
    "$IMAGE" serve > /dev/null

  for _ in $(seq 1 50); do
    if curl -fsS "http://127.0.0.1:$PORT/v1/health" > /dev/null 2>&1; then
      break
    fi
    sleep 0.2
  done
  curl -fsS "http://127.0.0.1:$PORT/v1/health" > /dev/null

  docker exec -e NTFY_PASSWORD="$TEST_PASSWORD" "$NAME" ntfy user add "$TEST_USER" > /dev/null
  docker exec "$NAME" ntfy access everyone 'private-*' deny > /dev/null
  docker exec "$NAME" ntfy access "$TEST_USER" 'private-*' read-write > /dev/null

  echo "ntfy test server: http://127.0.0.1:$PORT ($(docker exec "$NAME" ntfy --version 2> /dev/null | head -1))"
}

case "${1:-}" in
  start) start ;;
  stop) stop ;;
  *)
    echo "usage: $0 start|stop" >&2
    exit 2
    ;;
esac
