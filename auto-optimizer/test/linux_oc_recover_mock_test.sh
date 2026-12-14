#!/usr/bin/env bash
# Linux mock tests for linux_oc_recover.sh.
#
# No GPU and no root are required: the recovery functions are sourced with
# /sys/bus/pci/{devices,drivers} redirected to a fake tree, and setpci /
# lsmod / rmmod / modprobe are fake binaries backed by state files.
#
# The four high-priority cases from the 2026-12-05 SBR safety review:
#   1. reset_method without "bus" -> strict SBR refuses
#   2. assert write returns 0 but bit 6 is never set -> assert-not-seen
#   3. assert writer survives the deadline grace -> reset-state-unknown
#   4. rmmod nvidia fails but the GPU is healthy -> tier5-*-unrebuilt
# plus topology, sibling-residue and raw second-pass regressions.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
SRC="$ROOT/auto-optimizer/test/linux_oc_recover.sh"

TMP="$(mktemp -d)" || exit 1
cleanup() {
  # Kill the deliberately delayed assert writer, if any, then remove the tree.
  if [[ -f "$TMP/state/ASSERT_SLEEP_PID" ]]; then
    kill "$(cat "$TMP/state/ASSERT_SLEEP_PID")" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

SYS="$TMP/sys"
BRIDGE="$SYS/devices/pci0000:00/0000:00:01.0"
TARGET="$BRIDGE/0000:ce:00.0"
SIBLING="$BRIDGE/0000:ce:00.1"
STATE="$TMP/state"
BIN="$TMP/bin"
MOD_STATE="$TMP/modules"
mkdir -p "$STATE" "$BIN" "$SYS/bus/pci/devices" "$SYS/bus/pci/drivers/snd_hda_intel"

# MSYS/Git Bash: default `ln -s` copies directories instead of linking, which
# would make readlink -f point at the wrong path.
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) export MSYS=winsymlinks:nativestrict ;;
esac

# ---------------------------------------------------------------------------
# Fake setpci: FLR registers + Bridge Control (secondary bus reset bit 6).
# ---------------------------------------------------------------------------
cat >"$BIN/setpci" <<'EOS'
#!/usr/bin/env bash
[[ "$1" == "-s" ]] && shift 2
reg="$1"; shift
S="${FAKE_PCI_STATE:?}"
case "$reg" in
  CAP_EXP+4.l) cat "$S/DEVCAP" ;;
  CAP_EXP+a.w) cat "$S/DEVSTA" ;;
  CAP_EXP+8.w=*)
    v="${reg#*=}"; echo "$v" >"$S/DEVCTL"
    (( (16#$v & 0x8000) != 0 )) && echo 1 >"$S/FLR_PENDING" ;;
  CAP_EXP+8.w)
    if [[ -f "$S/FLR_PENDING" ]]; then
      if [[ "${FAKE_FLR_STUCK:-0}" == 1 ]]; then
        echo 8000 >"$S/DEVCTL"
      else
        echo 0000 >"$S/DEVCTL"; rm -f "$S/FLR_PENDING"
      fi
    fi
    cat "$S/DEVCTL" ;;
  3e.w=*)
    v="${reg#*=}"
    if (( (16#$v & 0x40) != 0 )); then
      # Assert. Some bridges accept the write but never latch the bit; a
      # timed-out writer keeps running and lands only much later.
      [[ "${FAKE_SBR_ASSERT_IGNORED:-0}" == 1 ]] && exit 0
      if [[ "${FAKE_SBR_ASSERT_SLEEP:-0}" != 0 ]]; then
        echo "$$" >"$S/ASSERT_SLEEP_PID"
        i=0
        while (( i < FAKE_SBR_ASSERT_SLEEP )); do sleep 1; i=$((i + 1)); done
      fi
    else
      [[ "${FAKE_DEASSERT_FAIL:-0}" == 1 ]] && exit 1
      [[ "${FAKE_DEASSERT_STUCK:-0}" == 1 ]] && exit 0
    fi
    echo "$v" >"$S/BRIDGE_CTL" ;;
  3e.w) cat "$S/BRIDGE_CTL" ;;
  0.w) [[ "${FAKE_SBR_DEAD:-0}" == 1 ]] && echo ffff || echo 10de ;;
  *) echo "fake setpci: unknown reg $reg" >&2; exit 1 ;;
esac
EOS

cat >"$BIN/lsmod" <<'EOS'
#!/usr/bin/env bash
echo "Module                  Size  Used by"
[[ -f "$FAKE_MOD_STATE" ]] && while read -r m; do
  [[ -n "$m" ]] && printf '%-22s 1234  0\n' "$m"
done <"$FAKE_MOD_STATE"
EOS

cat >"$BIN/rmmod" <<'EOS'
#!/usr/bin/env bash
m="$1"
if [[ "$m" == nvidia && "${FAKE_RMMOD_NVIDIA_FAIL:-0}" == 1 ]]; then
  echo "rmmod: ERROR: Module nvidia is in use" >&2
  exit 1
fi
[[ -f "$FAKE_MOD_STATE" ]] || exit 0
grep -vx "$m" "$FAKE_MOD_STATE" >"$FAKE_MOD_STATE.tmp" || true
mv "$FAKE_MOD_STATE.tmp" "$FAKE_MOD_STATE"
EOS

cat >"$BIN/modprobe" <<'EOS'
#!/usr/bin/env bash
m="$1"
[[ -f "$FAKE_MOD_STATE" ]] || : >"$FAKE_MOD_STATE"
grep -qx "$m" "$FAKE_MOD_STATE" || echo "$m" >>"$FAKE_MOD_STATE"
EOS

# Fake systemctl: unit state files under FAKE_SVC_STATE/<unit>.active;
# stop/start log to FAKE_SVC_LOG. `systemctl stop` can optionally block
# (FAKE_STOP_BLOCK=unit) to exercise the deadline path.
cat >"$BIN/systemctl" <<'EOS'
#!/usr/bin/env bash
S="${FAKE_SVC_STATE:?}"; LOG="${FAKE_SVC_LOG:?}"
case "$1" in
  is-active)
    shift
    while [[ "${1:-}" == -* ]]; do shift; done
    [[ -f "$S/${1:-}.active" ]]; exit $? ;;
  stop)
    if [[ "$2" == "${FAKE_STOP_BLOCK:-}" ]]; then
      sleep 30
    fi
    rm -f "$S/$2.active"; echo "stop $2" >>"$LOG"; exit 0 ;;
  start)
    touch "$S/$2.active"; echo "start $2" >>"$LOG"; exit 0 ;;
esac
exit 0
EOS
chmod +x "$BIN"/*

# ---------------------------------------------------------------------------
# Source the recovery functions with sysfs redirected to the fake tree.
# ---------------------------------------------------------------------------
awk '/^if \(\( ! SINGLE \)\); then/{exit} {print}' "$SRC" \
  | grep -v '^\[\[ "\$(id -u)" == "0" \]\]' >"$TMP/lib.raw"
sed -e "s#/sys/bus/pci/devices#$SYS/bus/pci/devices#g" \
    -e "s#/sys/bus/pci/drivers#$SYS/bus/pci/drivers#g" \
    "$TMP/lib.raw" >"$TMP/lib.sh"

export PATH="$BIN:$PATH"
export FAKE_PCI_STATE="$STATE"
export FAKE_MOD_STATE="$MOD_STATE"
export FAKE_SVC_STATE="$STATE/svc"
export FAKE_SVC_LOG="$STATE/svc.log"
mkdir -p "$FAKE_SVC_STATE"
: >"$FAKE_SVC_LOG"
set --
SINGLE=1
TIMEOUT_SYSFS=1
TIMEOUT_MOD=1
TIMEOUT_PROBE=2
TIMEOUT_RAW_DRAIN=5
# shellcheck disable=SC1090
. "$TMP/lib.sh"
trap - EXIT INT TERM   # the script's service-restore trap is not wanted here
SINGLE=1

PASS=0
FAIL=0
check_eq() { # $1 desc, $2 expected, $3 actual
  if [[ "$2" == "$3" ]]; then
    echo "PASS: $1"
    PASS=$((PASS + 1))
  else
    echo "FAIL: $1 (expected [$2], got [$3])"
    FAIL=$((FAIL + 1))
  fi
}
check_contains() { # $1 desc, $2 literal, $3 file
  if grep -Fq -- "$2" "$3"; then
    echo "PASS: $1"
    PASS=$((PASS + 1))
  else
    echo "FAIL: $1 (missing [$2] in $3)"
    FAIL=$((FAIL + 1))
  fi
}

make_topology() {
  rm -rf "$SYS"
  mkdir -p "$SYS/bus/pci/devices" "$SYS/bus/pci/drivers/snd_hda_intel" \
    "$SYS/bus/pci/drivers/nvidia" "$TARGET"
  printf '206\n' >"$BRIDGE/secondary_bus_number"
  printf '0x10de\n' >"$TARGET/vendor"
  printf '0x030000\n' >"$TARGET/class"
  printf 'flr bus\n' >"$TARGET/reset_method"
  ln -s "$TARGET" "$SYS/bus/pci/devices/0000:ce:00.0"
  : >"$SYS/bus/pci/drivers/snd_hda_intel/unbind"
  : >"$SYS/bus/pci/drivers/snd_hda_intel/bind"
}

make_state() {
  printf '0000\n' >"$STATE/BRIDGE_CTL"
  printf '10000000\n' >"$STATE/DEVCAP"
  printf '0000\n' >"$STATE/DEVSTA"
  printf '0000\n' >"$STATE/DEVCTL"
  rm -f "$STATE"/FLR_PENDING "$STATE"/ASSERT_SLEEP_PID
}

reset_globals() {
  gpu_pci="0000:ce:00.0"
  RAW_SBR_SIBLINGS=0
  SBR_BRIDGE=""
  SBR_SIBLINGS=()
  SBR_UNBOUND=()
  SBR_ASSERT_SEEN=0
  SBR_ASSERT_WRITER_PID=""
  SBR_WRITER_ALIVE=0
  SBR_DEASSERT_UNKNOWN=0
  SBR_SIBLING_UNBIND_FAILED=0
  SBR_SIBLING_REBIND_FAILED=0
  RAW_TIER=""
  RAW_RESULT=""
  RAW_SBR_STAGE=""
  RAW_FLR_STAGE=""
  TIER5_REBUILT=0
  HOLDER_PID=""
  HOSTENGINE_STOPPED=0
  SVC_HOSTENGINE_AT_START=0
}

ctl() { cat "$STATE/BRIDGE_CTL"; }
ctl_num() { printf '%d' "$((16#$(cat "$STATE/BRIDGE_CTL")))"; }

# ---------------------------------------------------------------------------
# 1. Strict SBR: BDF-derived bus works without the endpoint bus_number file;
#    the kernel's reset_method "bus" gate is mandatory.
# ---------------------------------------------------------------------------
make_topology
reset_globals
make_state
printf 'flr\n' >"$TARGET/reset_method"
raw_sbr_deliver >"$TMP/out" 2>&1
check_eq "strict refuses when reset_method has no bus" 1 "$?"
check_eq "  stage is topology" topology "$RAW_SBR_STAGE"

make_topology
reset_globals
make_state
printf 'flr bus\n' >"$TARGET/reset_method"
[[ ! -e "$TARGET/bus_number" ]] && echo "PASS: fixture has no endpoint bus_number" && PASS=$((PASS + 1))
raw_sbr_deliver >"$TMP/out" 2>&1
check_eq "strict SBR succeeds with BDF-derived bus" 0 "$?"
check_eq "  stage is delivered" delivered "$RAW_SBR_STAGE"
check_eq "  bit 6 observed" 1 "$SBR_ASSERT_SEEN"
check_eq "  bridge control cleared" 0 "$(ctl_num)"

# ---------------------------------------------------------------------------
# 2. Assert write returns 0 but the bridge never latches bit 6.
# ---------------------------------------------------------------------------
make_topology
reset_globals
make_state
export FAKE_SBR_ASSERT_IGNORED=1
raw_sbr_deliver >"$TMP/out" 2>&1
rc=$?
unset FAKE_SBR_ASSERT_IGNORED
check_eq "ignored assert is not delivered" 1 "$rc"
check_eq "  stage is assert-not-seen" assert-not-seen "$RAW_SBR_STAGE"
check_contains "  explicit not-delivered message" "bit 6 was never observed set" "$TMP/out"
check_eq "  bridge control stays clear" 0 "$(ctl_num)"

# ---------------------------------------------------------------------------
# 3. Assert writer survives the grace period; a transient bit6==0 is not proof.
# ---------------------------------------------------------------------------
make_topology
reset_globals
make_state
export FAKE_SBR_ASSERT_SLEEP=30
raw_sbr_deliver >"$TMP/out" 2>&1
rc=$?
if [[ -f "$STATE/ASSERT_SLEEP_PID" ]]; then
  kill "$(cat "$STATE/ASSERT_SLEEP_PID")" 2>/dev/null || true
fi
unset FAKE_SBR_ASSERT_SLEEP
check_eq "delayed writer is not reported as a safe deassert" 1 "$rc"
check_eq "  stage is reset-state-unknown" reset-state-unknown "$RAW_SBR_STAGE"
check_contains "  unknown-state warning" "final bus state is UNKNOWN" "$TMP/out"

# ---------------------------------------------------------------------------
# 4. rmmod nvidia fails but the GPU is healthy: the stack was not rebuilt.
# ---------------------------------------------------------------------------
make_topology
reset_globals
printf 'nvidia\nnvidia_uvm\nnvidia_drm\n' >"$MOD_STATE"
export FAKE_RMMOD_NVIDIA_FAIL=1
pci_to_index() { echo 0; }
gpu_healthy() { return 0; }
FORCE_RELOAD=1
tier5_module_reload >"$TMP/out" 2>&1
rc=$?
unset FAKE_RMMOD_NVIDIA_FAIL
check_eq "health after a failed nvidia unload returns success" 0 "$rc"
check_eq "  TIER5_REBUILT is 0" 0 "$TIER5_REBUILT"
check_contains "  reload-skipped message" "reload skipped: nvidia is still in use" "$TMP/out"

# The raw rescue must not use a purge-skipping tier5-raw* label in this case.
make_topology
reset_globals
gpu_node_holders() { return 0; }
refresh_diagnosis() { DIAG_STUCK_WRITERS=0; return 0; }
T3_RC=1; T4_RC=1; T5_RC=0; T5_REBUILT=0
tier3_flr_rebind() { return "$T3_RC"; }
tier4_remove_rescan() { return "$T4_RC"; }
tier5_module_reload() { TIER5_REBUILT="$T5_REBUILT"; return "$T5_RC"; }
raw_rescue_drain_reload "" FLR >"$TMP/out" 2>&1
check_eq "raw rescue succeeds via the healthy GPU" 0 "$?"
check_eq "  label records the unrebuilt stack" tier5-rawflr-unrebuilt "$RAW_TIER"
check_eq "  result is reset-only" reset-only "$RAW_RESULT"

# ---------------------------------------------------------------------------
# 5. Raw second pass: tier3 -> tier4 -> full reload, with the right labels.
# ---------------------------------------------------------------------------
make_topology
reset_globals
T3_RC=0; T4_RC=1; T5_RC=1
raw_rescue_drain_reload "" FLR >"$TMP/out" 2>&1
check_eq "tier3 second pass label" tier3-rawflr "$RAW_TIER"
T3_RC=1; T4_RC=0; T5_RC=1
raw_rescue_drain_reload "" FLR >"$TMP/out" 2>&1
check_eq "tier4 second pass label" tier4-rawflr "$RAW_TIER"
T3_RC=1; T4_RC=1; T5_RC=0; T5_REBUILT=1
raw_rescue_drain_reload "" FLR >"$TMP/out" 2>&1
check_eq "full reload label" tier5-rawflr "$RAW_TIER"
T3_RC=1; T4_RC=1; T5_RC=1; T5_REBUILT=0
raw_rescue_drain_reload "" FLR >"$TMP/out" 2>&1
check_eq "all retries failing returns 1" 1 "$?"

# ---------------------------------------------------------------------------
# 6. --raw-drain: parse and wait-skip (before section 7 stubs the drain helper).
# ---------------------------------------------------------------------------
# Flag parsing happens in the sourced argument loop. The probe sources a
# TRUNCATED lib: everything up to the root-check line (env defaults, globals,
# usage, argument loop) and NOTHING after it. Cutting at the parent-block gate
# instead pulled the single-card target validation into the probe, which hung
# the runner (rc=124, zero output) because that code expects a positional BDF.
# The cut pattern avoids line-end anchors: the repo checks the file out with
# CRLF on Windows and LF on Linux, and a `$`-anchored match silently fails on
# one of the two.
awk '/"Run with sudo"/{exit} {print}' "$SRC" >"$TMP/parse_lib.raw"
sed -e "s#/sys/bus/pci/devices#$SYS/bus/pci/devices#g" \
    -e "s#/sys/bus/pci/drivers#$SYS/bus/pci/drivers#g" \
    "$TMP/parse_lib.raw" >"$TMP/parse_lib.sh"

cat >"$TMP/parse_probe.sh" <<EOF
#!/usr/bin/env bash
SINGLE=1; TIMEOUT_SYSFS=1
. "$TMP/parse_lib.sh" </dev/null
printf 'TIMEOUT_RAW_DRAIN=%s RAW_DRAIN_SET=%s KILL_HOLDERS=%s\n' "\$TIMEOUT_RAW_DRAIN" "\$RAW_DRAIN_SET" "\$KILL_HOLDERS"
EOF
chmod +x "$TMP/parse_probe.sh"

parse_out="$(timeout 20 bash "$TMP/parse_probe.sh" --raw-drain 7 --ledger /dev/null </dev/null 2>&1; echo "rc=$?")"
if grep -Fq "TIMEOUT_RAW_DRAIN=7 RAW_DRAIN_SET=1" <<<"$parse_out" \
    && grep -q '^rc=0$' <<<"$parse_out"; then
  echo "PASS: --raw-drain sets the drain timeout"
  PASS=$((PASS + 1))
else
  echo "FAIL: --raw-drain parse probe (want TIMEOUT_RAW_DRAIN=7 RAW_DRAIN_SET=1, rc=0; got):"
  echo "$parse_out" | sed 's/^/    /'
  FAIL=$((FAIL + 1))
fi
parse_bad="$(timeout 20 bash "$TMP/parse_probe.sh" --raw-drain nope </dev/null 2>&1; echo "rc=$?")"
if grep -Fq -- "requires a non-negative integer" <<<"$parse_bad" && grep -q '^rc=127$' <<<"$parse_bad"; then
  echo "PASS: --raw-drain rejects non-numeric values"
  PASS=$((PASS + 1))
else
  echo "FAIL: --raw-drain accepts non-numeric values (want usage error + rc=127; got):"
  echo "$parse_bad" | sed 's/^/    /'
  FAIL=$((FAIL + 1))
fi

# With the wait disabled, a live holder must not cause any sleeping: the
# rescue proceeds straight to the per-device retry tiers (fail fast).
make_topology
reset_globals
sleep 30 & HOLDER_PID=$!
tier3_flr_rebind() { return 0; }
tier4_remove_rescan() { return 1; }
tier5_module_reload() { return 1; }
TIMEOUT_RAW_DRAIN=0
start=$SECONDS
raw_rescue_drain_reload "$HOLDER_PID" FLR >"$TMP/out" 2>&1
rc=$?
elapsed=$((SECONDS - start))
kill "$HOLDER_PID" 2>/dev/null || true
wait "$HOLDER_PID" 2>/dev/null || true
HOLDER_PID=""
TIMEOUT_RAW_DRAIN=5
check_eq "--raw-drain 0 retries the tiers immediately" 0 "$rc"
check_eq "  tier3 second pass ran" tier3-rawflr "$RAW_TIER"
(( elapsed < 3 )) && { echo "PASS: skip-wait returns fast (${elapsed}s)"; PASS=$((PASS + 1)); } \
  || { echo "FAIL: skip-wait took ${elapsed}s"; FAIL=$((FAIL + 1)); }
check_contains "  disabled-wait message" "client drain wait disabled" "$TMP/out"

# ---------------------------------------------------------------------------
# 7. Sibling residue: SBR succeeds for the GPU core, rebind failure is visible.
# ---------------------------------------------------------------------------
make_topology
reset_globals
make_state
mkdir -p "$SIBLING"
printf '0x10de\n' >"$SIBLING/vendor"
ln -s "$SIBLING" "$SYS/bus/pci/devices/0000:ce:00.1"
ln -s "$SYS/bus/pci/drivers/snd_hda_intel" "$SIBLING/driver"
RAW_SBR_SIBLINGS=1
# Make the sibling rebound write fail: a directory cannot be written as a file.
rm -f "$SYS/bus/pci/drivers/snd_hda_intel/bind"
mkdir "$SYS/bus/pci/drivers/snd_hda_intel/bind"
raw_sbr_deliver >"$TMP/out" 2>&1
check_eq "SBR delivers with a failing sibling rebind" 0 "$?"
check_eq "  sibling rebind failure is recorded" 1 "$SBR_SIBLING_REBIND_FAILED"
raw_rescue_drain_reload() { return 0; }
raw_sbr_rescue >"$TMP/out" 2>&1
check_contains "  sibling residue warning" "SIBLING RESIDUE" "$TMP/out"

# ---------------------------------------------------------------------------
# 8. Multi-card forwarding tripwires: the parent builds child_args from these
# operator flags; dropping them silently re-enabled the default policy in
# children (live 2026-12-09: --raw-sbr-siblings given to the parent, the child
# still refused with "pass --raw-sbr-siblings to allow").
# ---------------------------------------------------------------------------
for line in \
  '(( ! RAW_FLR )) && child_args+=(--no-raw-flr)' \
  '(( ! RAW_SBR )) && child_args+=(--no-raw-sbr)' \
  '(( RAW_SBR_SIBLINGS )) && child_args+=(--raw-sbr-siblings)' \
  '(( RAW_DRAIN_SET )) && child_args+=(--raw-drain "$TIMEOUT_RAW_DRAIN")' \
  '(( ! KILL_HOLDERS )) && child_args+=(--no-kill-holders)'; do
  flag="${line##*child_args+=}"
  flag="${flag//[()]/}"
  if grep -Fq -- "$line" "$SRC"; then
    echo "PASS: parent forwards $flag"
    PASS=$((PASS + 1))
  else
    echo "FAIL: parent forwarding missing: $flag"
    FAIL=$((FAIL + 1))
  fi
done

# ---------------------------------------------------------------------------
# 9. Holder-kill policy: killing is the default, --no-kill-holders opts out.
# ---------------------------------------------------------------------------
check_eq "killing holders is the default" 1 "$KILL_HOLDERS"
parse_kill="$(timeout 20 bash "$TMP/parse_probe.sh" --no-kill-holders </dev/null 2>&1; echo "rc=$?")"
if grep -Fq "KILL_HOLDERS=0" <<<"$parse_kill" && grep -q '^rc=0$' <<<"$parse_kill"; then
  echo "PASS: --no-kill-holders disables killing"
  PASS=$((PASS + 1))
else
  echo "FAIL: --no-kill-holders parse (want KILL_HOLDERS=0, rc=0; got):"
  echo "$parse_kill" | sed 's/^/    /'
  FAIL=$((FAIL + 1))
fi
if grep -Fq "holders are killable NOW" "$SRC" \
    && grep -Fq "holders left alive (--no-kill-holders)" "$SRC"; then
  echo "PASS: D-lock timing warnings present in the entry flow"
  PASS=$((PASS + 1))
else
  echo "FAIL: D-lock timing warnings missing from the entry flow"
  FAIL=$((FAIL + 1))
fi

# ---------------------------------------------------------------------------
# 10. nv-hostengine quiesce: stopped like persistenced, restored by snapshot.
# ---------------------------------------------------------------------------
reset_globals
touch "$FAKE_SVC_STATE/nv-hostengine.active"
quiesce_nv_hostengine >"$TMP/out" 2>&1
check_eq "quiesce stops an active nv-hostengine" 1 "$HOSTENGINE_STOPPED"
if [[ ! -f "$FAKE_SVC_STATE/nv-hostengine.active" ]]; then
  echo "PASS: fake unit state cleared on stop"
  PASS=$((PASS + 1))
else
  echo "FAIL: fake unit state still active after stop"
  FAIL=$((FAIL + 1))
fi
SVC_HOSTENGINE_AT_START=1
restore_services >"$TMP/out" 2>&1
if [[ -f "$FAKE_SVC_STATE/nv-hostengine.active" ]]; then
  echo "PASS: restore_services restarts the snapshot service"
  PASS=$((PASS + 1))
else
  echo "FAIL: restore_services did not restart nv-hostengine"
  FAIL=$((FAIL + 1))
fi
check_contains "  restart logged once" "start nv-hostengine" "$FAKE_SVC_LOG"
restore_services >"$TMP/out" 2>&1
check_eq "idempotent second restore (no new start lines)" 1 \
  "$(grep -c 'start nv-hostengine' "$FAKE_SVC_LOG")"
reset_globals
clear_service_bookkeeping
quiesce_nv_hostengine >/dev/null 2>&1
clear_service_bookkeeping
SVC_HOSTENGINE_AT_START=0
restore_services >"$TMP/out" 2>&1
check_eq "cleared bookkeeping does not restore (multi-card child)" 0 "$HOSTENGINE_STOPPED"

# A stop that blocks past the deadline must not falsely claim success.
reset_globals
touch "$FAKE_SVC_STATE/nv-hostengine.active"
: >"$FAKE_SVC_LOG"
export FAKE_STOP_BLOCK=nv-hostengine
quiesce_nv_hostengine >"$TMP/out" 2>&1
unset FAKE_STOP_BLOCK
check_eq "blocked stop leaves HOSTENGINE_STOPPED unset (deadline)" 0 "$HOSTENGINE_STOPPED"
check_contains "  timeout warning printed" "stop timed out" "$TMP/out"
# The abandoned fake systemctl completes 30s later; do not let it outlive us.
if [[ -f "$FAKE_SVC_STATE/nv-hostengine.active" ]]; then
  rm -f "$FAKE_SVC_STATE/nv-hostengine.active"
fi

echo
echo "linux_oc_recover mock tests: $PASS passed, $FAIL failed"
(( FAIL == 0 ))
