#!/usr/bin/env bash
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${BIN:-$ROOT/target/release/ferry}"
WORK="$ROOT/testdata/e2e"
SRC="$WORK/random-256m.bin"
SMALL="$WORK/small-1m.bin"
UNICODE="$WORK/测试 数据.bin"
EMPTY="$WORK/empty.bin"
RESULTS="$WORK/results.txt"

mkdir -p "$WORK"
: > "$RESULTS"
PASS=0
FAIL=0
RECV_PID=""
RECV_PORT=""

log() {
  echo "$*" | tee -a "$RESULTS"
}

pass() {
  PASS=$((PASS + 1))
  log "PASS: $*"
}

fail() {
  FAIL=$((FAIL + 1))
  log "FAIL: $*"
}

file_hash() {
  sha256sum "$1" 2>/dev/null | awk '{print $1}'
}

line_value() {
  awk -F'：' "/$1/ {print \$2; exit}" "$2"
}

start_recv_at() {
  local dir="$1"
  local out="$2"
  shift 2
  mkdir -p "$dir"
  : > "$dir/recv.log"
  "$BIN" recv --listen 127.0.0.1:0 --out "$out" "$@" >"$dir/recv.log" 2>&1 &
  RECV_PID=$!
  RECV_PORT=""
  for _ in $(seq 1 300); do
    if [ -s "$dir/recv.log" ]; then
      RECV_PORT=$(sed -n 's/^ferry: listening on 127\.0\.0\.1:\([0-9][0-9]*\)$/\1/p' "$dir/recv.log" | head -n1)
      if [ -n "$RECV_PORT" ]; then
        return 0
      fi
    fi
    if ! kill -0 "$RECV_PID" 2>/dev/null; then
      log "接收端提前退出：$(cat "$dir/recv.log")"
      return 1
    fi
    sleep 0.02
  done
  log "等待接收端监听超时：$(cat "$dir/recv.log")"
  return 1
}

start_recv() {
  local dir="$1"
  shift
  start_recv_at "$dir" "$dir/out" "$@"
}

wait_recv() {
  local rc=0
  wait "$RECV_PID" || rc=$?
  RECV_PID=""
  return "$rc"
}

transfer_case() {
  local label="$1"
  local file="$2"
  local streams="$3"
  local dir="$WORK/$label"
  local name
  name="$(basename "$file")"
  rm -rf "$dir"
  mkdir -p "$dir/out"

  if ! start_recv "$dir"; then
    fail "$label：接收端启动失败"
    return
  fi
  local port="$RECV_PORT"
  local start_ns
  start_ns=$(date +%s%N)
  "$BIN" send "$file" --connect "127.0.0.1:$port" --streams "$streams" \
    >"$dir/send.log" 2>&1
  local send_rc=$?
  local recv_rc=0
  wait_recv || recv_rc=$?
  local end_ns
  end_ns=$(date +%s%N)
  local wall
  wall=$(awk "BEGIN{printf \"%.3f\", ($end_ns-$start_ns)/1e9}")

  local dst="$dir/out/$name"
  local src_hash
  local dst_hash
  src_hash="$(file_hash "$file")"
  dst_hash="$(file_hash "$dst")"
  local send_rate
  local recv_rate
  send_rate="$(line_value '平均吞吐' "$dir/send.log")"
  recv_rate="$(line_value '平均吞吐' "$dir/recv.log")"

  log "[$label] send_rc=$send_rc recv_rc=$recv_rc streams=$streams wall=${wall}s send_rate=${send_rate:-?} recv_rate=${recv_rate:-?} sha_match=$([ "$src_hash" = "$dst_hash" ] && echo yes || echo no)"
  if [ "$send_rc" -eq 0 ] && [ "$recv_rc" -eq 0 ] && [ -n "$dst_hash" ] && [ "$src_hash" = "$dst_hash" ]; then
    pass "$label：SHA-256 一致（$src_hash）"
  else
    fail "$label：send_rc=$send_rc recv_rc=$recv_rc src=$src_hash dst=$dst_hash"
    sed 's/^/    recv: /' "$dir/recv.log" >>"$RESULTS"
    sed 's/^/    send: /' "$dir/send.log" >>"$RESULTS"
  fi
}

out_file_case() {
  local dir="$WORK/out-file"
  local out="$dir/renamed-target.bin"
  local name
  name="$(basename "$SMALL")"
  rm -rf "$dir"
  mkdir -p "$dir"
  if ! start_recv_at "$dir" "$out"; then
    fail "out-file：接收端启动失败"
    return
  fi
  local port="$RECV_PORT"
  "$BIN" send "$SMALL" --connect "127.0.0.1:$port" --streams 2 \
    >"$dir/send.log" 2>&1
  local send_rc=$?
  local recv_rc=0
  wait_recv || recv_rc=$?
  local src_hash
  local dst_hash
  src_hash="$(file_hash "$SMALL")"
  dst_hash="$(file_hash "$out")"
  log "[out-file] send_rc=$send_rc recv_rc=$recv_rc expected=$out"
  if [ "$send_rc" -eq 0 ] && [ "$recv_rc" -eq 0 ] && [ "$src_hash" = "$dst_hash" ] && [ ! -e "$dir/out/$name" ]; then
    pass "out-file：--out 指定文件名生效"
  else
    fail "out-file：send_rc=$send_rc recv_rc=$recv_rc src=$src_hash dst=$dst_hash"
    sed 's/^/    recv: /' "$dir/recv.log" >>"$RESULTS"
  fi
}

force_protection_case() {
  local dir="$WORK/force-protection"
  local name
  name="$(basename "$SMALL")"
  local dst="$dir/out/$name"
  rm -rf "$dir"
  mkdir -p "$dir/out"
  cp "$SMALL" "$dst"
  printf 'sentinel-content\n' >>"$dst"
  local before
  before="$(file_hash "$dst")"
  if ! start_recv "$dir"; then
    fail "force-protection：接收端启动失败"
    return
  fi
  local port="$RECV_PORT"
  "$BIN" send "$SMALL" --connect "127.0.0.1:$port" --streams 4 \
    >"$dir/send.log" 2>&1
  local send_rc=$?
  local recv_rc=0
  wait_recv || recv_rc=$?
  local after
  after="$(file_hash "$dst")"
  log "[force-protection] send_rc=$send_rc recv_rc=$recv_rc unchanged=$([ "$before" = "$after" ] && echo yes || echo no) part_exists=$([ -e "$dst.part" ] && echo yes || echo no)"
  if [ "$recv_rc" -ne 0 ] && [ "$before" = "$after" ] && [ ! -e "$dst.part" ]; then
    pass "force-protection：无 --force 时拒绝覆盖且原文件未变"
  else
    fail "force-protection：recv_rc=$recv_rc before=$before after=$after"
    sed 's/^/    recv: /' "$dir/recv.log" >>"$RESULTS"
  fi
}

force_overwrite_case() {
  local dir="$WORK/force-overwrite"
  local name
  name="$(basename "$SMALL")"
  local dst="$dir/out/$name"
  rm -rf "$dir"
  mkdir -p "$dir/out"
  printf 'old-content\n' >"$dst"
  if ! start_recv "$dir" --force; then
    fail "force-overwrite：接收端启动失败"
    return
  fi
  local port="$RECV_PORT"
  "$BIN" send "$SMALL" --connect "127.0.0.1:$port" --streams 4 \
    >"$dir/send.log" 2>&1
  local send_rc=$?
  local recv_rc=0
  wait_recv || recv_rc=$?
  local src_hash
  local dst_hash
  src_hash="$(file_hash "$SMALL")"
  dst_hash="$(file_hash "$dst")"
  log "[force-overwrite] send_rc=$send_rc recv_rc=$recv_rc sha_match=$([ "$src_hash" = "$dst_hash" ] && echo yes || echo no)"
  if [ "$send_rc" -eq 0 ] && [ "$recv_rc" -eq 0 ] && [ "$src_hash" = "$dst_hash" ]; then
    pass "force-overwrite：--force 成功覆盖"
  else
    fail "force-overwrite：send_rc=$send_rc recv_rc=$recv_rc"
    sed 's/^/    recv: /' "$dir/recv.log" >>"$RESULTS"
  fi
}

interrupt_case() {
  local dir="$WORK/interrupt"
  local big="$WORK/big-1g.bin"
  local name
  name="$(basename "$big")"
  rm -rf "$dir"
  mkdir -p "$dir/out"
  if [ ! -f "$big" ]; then
    truncate -s 1073741824 "$big"
  fi
  if ! start_recv "$dir"; then
    fail "interrupt：接收端启动失败"
    return
  fi
  local port="$RECV_PORT"
  "$BIN" send "$big" --connect "127.0.0.1:$port" --streams 1 \
    >"$dir/send.log" 2>&1 &
  local send_pid=$!
  for _ in $(seq 1 600); do
    grep -q '^接收：' "$dir/recv.log" && break
    if ! kill -0 "$send_pid" 2>/dev/null; then
      break
    fi
    sleep 0.01
  done
  sleep 0.05
  kill -9 "$send_pid" 2>/dev/null
  wait "$send_pid" 2>/dev/null

  local hung=yes
  for _ in $(seq 1 200); do
    if ! kill -0 "$RECV_PID" 2>/dev/null; then
      hung=no
      break
    fi
    sleep 0.05
  done
  local recv_rc=0
  if [ "$hung" = "yes" ]; then
    kill -9 "$RECV_PID" 2>/dev/null
    wait "$RECV_PID" 2>/dev/null
    RECV_PID=""
  else
    wait_recv || recv_rc=$?
  fi
  local part="$dir/out/$name.part"
  log "[interrupt] recv_rc=$recv_rc receiver_hung=$hung part_kept=$([ -f "$part" ] && echo yes || echo no)"
  if [ "$hung" = "no" ] && [ "$recv_rc" -ne 0 ] && [ -f "$part" ]; then
    pass "interrupt：发送端被 kill 后接收端未挂死，保留 .part"
  else
    fail "interrupt：recv_rc=$recv_rc hung=$hung part=$([ -f "$part" ] && echo yes || echo no)"
    sed 's/^/    recv: /' "$dir/recv.log" >>"$RESULTS"
  fi
  rm -f "$big"
  rm -rf "$dir/out"
}

cli_validation_case() {
  "$BIN" send "$SMALL" --connect 127.0.0.1:1 --streams 33 >"$WORK/cli-invalid.log" 2>&1
  local rc=$?
  log "[cli] streams=33 rc=$rc"
  if [ "$rc" -ne 0 ]; then
    pass "cli：--streams 33 被拒绝"
  else
    fail "cli：--streams 33 未被拒绝"
  fi
}

log "== ferry e2e $(date -Is) =="
log "binary=$BIN"
"$BIN" --version | tee -a "$RESULTS"

if [ ! -f "$SRC" ]; then
  echo "生成 256MB 随机文件 …"
  head -c 268435456 /dev/urandom >"$SRC"
fi
if [ ! -f "$SMALL" ]; then
  head -c 1048576 /dev/urandom >"$SMALL"
fi
if [ ! -f "$UNICODE" ]; then
  head -c 8388608 /dev/urandom >"$UNICODE"
fi
: >"$EMPTY"

for streams in 1 4 8; do
  transfer_case "streams-$streams" "$SRC" "$streams"
done
transfer_case "empty" "$EMPTY" 4
transfer_case "unicode" "$UNICODE" 4
out_file_case
force_protection_case
force_overwrite_case
cli_validation_case
interrupt_case

log "SUMMARY pass=$PASS fail=$FAIL"
[ "$FAIL" -eq 0 ]
