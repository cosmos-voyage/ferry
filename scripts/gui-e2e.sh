#!/usr/bin/env bash
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
GUI="$ROOT/target/release/ferry-gui"
CLI="$ROOT/target/release/ferry"
WORK="$ROOT/testdata/gui-e2e"
SRC="$WORK/传输 样例 64MiB.bin"
PASS=0
FAIL=0

mkdir -p "$WORK"
if [ ! -f "$SRC" ]; then
  head -c 67108864 /dev/urandom >"$SRC"
fi
SRC_HASH="$(sha256sum "$SRC" | awk '{print $1}')"
NAME="$(basename "$SRC")"

log() { echo "$*"; }
pass() { PASS=$((PASS + 1)); log "PASS: $*"; }
fail() { FAIL=$((FAIL + 1)); log "FAIL: $*"; }

wait_port() {
  local file="$1"
  local pattern="$2"
  local pid="$3"
  local port=""
  for _ in $(seq 1 400); do
    port="$(sed -n "s/^${pattern}$/\1/p" "$file" 2>/dev/null | head -n1)"
    if [ -n "$port" ]; then
      echo "$port"
      return 0
    fi
    if ! kill -0 "$pid" 2>/dev/null; then
      return 1
    fi
    sleep 0.02
  done
  return 1
}

gui_to_cli() {
  local dir="$WORK/gui-to-cli"
  rm -rf "$dir"
  mkdir -p "$dir/out"
  "$CLI" recv --listen 127.0.0.1:0 --out "$dir/out" >"$dir/recv.log" 2>&1 &
  local recv_pid=$!
  local port
  if ! port="$(wait_port "$dir/recv.log" 'ferry: listening on 127\.0\.0\.1:\([0-9][0-9]*\)' "$recv_pid")"; then
    fail "gui→cli：CLI 接收端未监听"
    kill "$recv_pid" 2>/dev/null
    return
  fi
  timeout 120 "$GUI" --headless-send "$SRC" --connect "127.0.0.1:$port" --streams 8 >"$dir/send.log" 2>&1
  local send_rc=$?
  local recv_rc=0
  wait "$recv_pid" || recv_rc=$?
  local dst="$dir/out/$NAME"
  local hash=""
  [ -f "$dst" ] && hash="$(sha256sum "$dst" | awk '{print $1}')"
  log "[gui→cli] send_rc=$send_rc recv_rc=$recv_rc sha_match=$([ "$hash" = "$SRC_HASH" ] && echo yes || echo no) verified=$(grep -c 'receiver_verified true' "$dir/send.log")"
  if [ "$send_rc" -eq 0 ] && [ "$recv_rc" -eq 0 ] && [ "$hash" = "$SRC_HASH" ] && grep -q 'receiver_verified true' "$dir/send.log"; then
    pass "gui→cli：64 MiB SHA-256 一致，接收端 ACK 确认"
  else
    fail "gui→cli：send_rc=$send_rc recv_rc=$recv_rc hash=$hash"
    sed 's/^/    send: /' "$dir/send.log" >>"$WORK/results.txt"
    sed 's/^/    recv: /' "$dir/recv.log" >>"$WORK/results.txt"
  fi
}

cli_to_gui() {
  local dir="$WORK/cli-to-gui"
  rm -rf "$dir"
  mkdir -p "$dir/out"
  "$GUI" --headless-recv --listen 127.0.0.1:0 --out "$dir/out" >"$dir/recv.log" 2>&1 &
  local recv_pid=$!
  local port
  if ! port="$(wait_port "$dir/recv.log" 'ferry-gui: listening on 127\.0\.0\.1:\([0-9][0-9]*\)' "$recv_pid")"; then
    fail "cli→gui：GUI 接收端未监听"
    kill "$recv_pid" 2>/dev/null
    return
  fi
  timeout 120 "$CLI" send "$SRC" --connect "127.0.0.1:$port" --streams 8 >"$dir/send.log" 2>&1
  local send_rc=$?
  local recv_rc=0
  wait "$recv_pid" || recv_rc=$?
  local dst="$dir/out/$NAME"
  local hash=""
  [ -f "$dst" ] && hash="$(sha256sum "$dst" | awk '{print $1}')"
  log "[cli→gui] send_rc=$send_rc recv_rc=$recv_rc sha_match=$([ "$hash" = "$SRC_HASH" ] && echo yes || echo no) verified=$(grep -c 'verified true' "$dir/recv.log")"
  if [ "$send_rc" -eq 0 ] && [ "$recv_rc" -eq 0 ] && [ "$hash" = "$SRC_HASH" ] && grep -q 'verified true' "$dir/recv.log"; then
    pass "cli→gui：64 MiB SHA-256 一致"
  else
    fail "cli→gui：send_rc=$send_rc recv_rc=$recv_rc hash=$hash"
    sed 's/^/    send: /' "$dir/send.log" >>"$WORK/results.txt"
    sed 's/^/    recv: /' "$dir/recv.log" >>"$WORK/results.txt"
  fi
}

gui_to_gui() {
  local dir="$WORK/gui-to-gui"
  rm -rf "$dir"
  mkdir -p "$dir/out"
  "$GUI" --headless-recv --listen 127.0.0.1:0 --out "$dir/out" >"$dir/recv.log" 2>&1 &
  local recv_pid=$!
  local port
  if ! port="$(wait_port "$dir/recv.log" 'ferry-gui: listening on 127\.0\.0\.1:\([0-9][0-9]*\)' "$recv_pid")"; then
    fail "gui↔gui：接收端未监听"
    kill "$recv_pid" 2>/dev/null
    return
  fi
  timeout 120 "$GUI" --headless-send "$SRC" --connect "127.0.0.1:$port" --streams 8 >"$dir/send.log" 2>&1
  local send_rc=$?
  local recv_rc=0
  wait "$recv_pid" || recv_rc=$?
  local dst="$dir/out/$NAME"
  local hash=""
  [ -f "$dst" ] && hash="$(sha256sum "$dst" | awk '{print $1}')"
  log "[gui↔gui] send_rc=$send_rc recv_rc=$recv_rc sha_match=$([ "$hash" = "$SRC_HASH" ] && echo yes || echo no) send_ack=$(grep -c 'receiver_verified true' "$dir/send.log") recv_verified=$(grep -c 'verified true' "$dir/recv.log")"
  if [ "$send_rc" -eq 0 ] && [ "$recv_rc" -eq 0 ] && [ "$hash" = "$SRC_HASH" ] && grep -q 'receiver_verified true' "$dir/send.log" && grep -q 'verified true' "$dir/recv.log"; then
    pass "gui↔gui：64 MiB SHA-256 一致，双向确认"
  else
    fail "gui↔gui：send_rc=$send_rc recv_rc=$recv_rc hash=$hash"
    sed 's/^/    send: /' "$dir/send.log" >>"$WORK/results.txt"
    sed 's/^/    recv: /' "$dir/recv.log" >>"$WORK/results.txt"
  fi
}

log "== ferry GUI interop $(date -Is) =="
log "gui=$("$GUI" --version) cli=$("$CLI" --version) sha256=$SRC_HASH"
: >"$WORK/results.txt"
gui_to_cli
cli_to_gui
gui_to_gui
log "SUMMARY pass=$PASS fail=$FAIL"
[ "$FAIL" -eq 0 ]
