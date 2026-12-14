#! /bin/bash
# NVOC GPU recovery for Linux — merge of the original unbind+FLR path and the
# nvidia-smi -r / module-reload escalation ladder, hang-proofed.
#
# Expect: this_script [--no-kill-holders] [--force] BDF... | --all-wedged
#         BDF = 0000:ce:00.0 (or the NVML 8-digit form); almost every GPU is
#         00000000:<bus>:00.0, so the bus id alone ("CE") or "ce:00.0" works.
#
# Why not a bare `echo $pci > .../unbind`: the kernel blocks that write until
# EVERY /dev/nvidia* file descriptor is closed. Sensor pollers holding NVML
# handles, nvidia-persistenced, and CUDA apps stuck in D-state keep fds open
# forever, so the writer wedges and even SIGKILL cannot reap it until the
# holders exit. This script therefore:
#   - runs every potentially blocking step as a background writer polled
#     against a deadline, so the script itself can never wedge;
#   - reports /dev/nvidia* holders up front (fuser, fallback lsof) plus any
#     docker containers holding the device (their containerd-shim shows in
#     fuser but not what it serves); by default it SIGKILLs the holders and
#     stops those containers first (kills ALL GPU clients machine-wide;
#     stopped containers are restarted on exit) — a holder is only reapable
#     BEFORE the first reset, after which it D-states under the reset and
#     SIGKILL stops working (--no-kill-holders opts out);
#   - stops nvidia-persistenced AND nv-hostengine (the vGPU host engine holds
#     every node and systemd-respawns faster than PIDs can be killed) before
#     tearing anything down, and restarts them at the end.
#
# "Healthy" means more than nvidia-smi answering: a wedged board can still
# respond to NVML while fields read ERR! (nvidia-smi -q carries more of the
# same). The health probe therefore renders the PLAIN TABLE — the operator's
# own view; it walks power/clocks/fan, which an Xid-62 PMU halt corrupts
# first — greps its literal "ERR!" marker, and repeats the check on the fast
# CSV fields and on -q (which exits 0 even when fields print ERR!). N/A is
# NOT an error here: some server/embedded cards (e.g. PG199 automotive A100)
# legitimately report N/A on sensor fields they lack. Pass --force to skip
# the probe entirely and run the ladder regardless of what nvidia-smi reports.
#
# Ladder (first tier whose post-check passes wins):
#   1. nvidia-smi -r        in-driver reset, per-GPU, cheapest
#   2. GSP-wedge bus reset  the 2026-10-12 live-proven recovery for the
#                           "WPR2 already up" / RmInitAdapter-failed GSP wedge
#                           (RTX PRO 6000, 580.173.02): stop display-manager,
#                           unload the nvidia CLIENT modules (never nvidia
#                           itself), unbind, SECONDARY BUS reset (deeper than
#                           FLR — FLR alone does not clear the GSP WPR2 state),
#                           restore reset_method, rebind, restart the DM
#   3. unbind -> PCI FLR -> rebind
#                           original path; FLR is the step that actually
#                           resets hardware state (PLL/VREG) written bad by OC
#   4. PCI remove + rescan  rescues devices that fell off the bus (Xid 79)
#   5. module stack reload  last resort; affects every GPU on the host
#   6. PCIe slot power      pure-ACPI power cycle of the slot — never touches
#                           the nvidia driver, so it still works when a D-state
#                           writer holds the device lock (recovery-path
#                           self-lock); 6b falls back to an RTD3-class power
#                           cycle via vfio-pci runtime PM (the Linux equivalent
#                           of the Windows-laptop Runtime D3 recovery), and
#                           prints ipmitool guidance when both are unavailable
#   L. raw FLR last resort  only at the give-up point and only when a D-lock is
#                           diagnosed: write the PCIe Function Level Reset bit
#                           straight to config space (setpci does not take
#                           device_lock), wait for the stuck clients to drain,
#                           then force the module reload. The driver is
#                           knowingly desynchronized by the reset; if the
#                           clients do not drain, the reboot verdict stands.
#   L2. raw SBR             after a failed raw FLR: assert Secondary Bus Reset
#                           directly in the upstream bridge's Bridge Control.
#                           This is a bridge downstream secondary-bus reset; it
#                           is NOT a slot power cycle and does not clear GPU
#                           firmware, power-domain or board-level lockups.
#                           Topology-gated: strict mode requires the target to
#                           be the ONLY device on its bus (the bus number is
#                           parsed from the BDF — endpoints have no bus_number
#                           sysfs file) AND the kernel to list "bus" in
#                           reset_method (the probe covers NO_BUS_RESET and
#                           other quirks not visible in sysfs).
#                           --raw-sbr-siblings allows the card's own other
#                           functions, whose drivers are unbound best-effort
#                           (a stuck unbind is skipped, never blocking the
#                           reset). Another slot on the bus is always refused.
#
# Every run prints DIAGNOSIS: <signature codes> (Xid 154 recovery action,
# PMU halt / WPR2 / RmInitAdapter, RC watchdog, non-zero usage count, D-state
# writers) so the verdicts name the fault that actually fired.
#
# Driver-path ops (unbind/reset/rebind/remove while bound) are gated on fd
# holders: with holders alive every such write is a guaranteed D-state wedge
# (the driver waits for its usage count, and the wedged writer holds the
# device lock), so the tiers skip cleanly instead of piling stuck writers.
#
# Every run snapshots the loaded nvidia module set at start and restores that
# exact set on every exit path. The purge only reloads what IT removed, so a
# module unloaded earlier by tier2/tier5 (or whose restore failed) would stay
# missing — nvidia_drm is the classic casualty, and NVML health does not need
# it. A GPU-healthy run that cannot restore the set is reported PARTIAL
# (exit 1), never as a clean recovery.
#
# Exit codes: 0 recovered (or already healthy), 1 still broken, 3 wedged
# below the driver (reboot required), 127 usage.

set -u

TIMEOUT_SYSFS="${TIMEOUT_SYSFS:-15}"
TIMEOUT_RESET="${TIMEOUT_RESET:-90}"
TIMEOUT_MOD="${TIMEOUT_MOD:-30}"
TIMEOUT_PROBE="${TIMEOUT_PROBE:-10}"
# Last-resort raw FLR: how long to wait for the stuck clients to drain after a
# config-space FLR (nvidia's RM waits have long timeouts; 90s covers them).
# Overridable via the environment or the --raw-drain flag; 0 skips the wait.
TIMEOUT_RAW_DRAIN="${TIMEOUT_RAW_DRAIN:-90}"
RAW_DRAIN_SET=0     # --raw-drain seen on the command line (forwarded to children)

# Killing holders is the DEFAULT: a holder is only reapable before the first
# reset lands. Once a reset breaks the GSP under a live client's ioctl, that
# client wedges in D-state and SIGKILL can no longer reap it (live 2026-12-09:
# the pre-reset holders were killable; the next run's -KILL proved circular
# deadlock). --no-kill-holders opts out.
KILL_HOLDERS=1
FORCE=0
SINGLE=0
ALL_WEDGED=0
RAW_FLR=1          # last resort at the give-up point; --no-raw-flr disables
RAW_SBR=1          # deeper last resort (strict: sole device + kernel lists bus)
RAW_SBR_SIBLINGS=0 # allow same-card sibling functions (unbind best-effort, then SBR)
FORCE_RELOAD=0     # set only by the raw rescue to bypass tier5's wedge gate
TIER5_REBUILT=0    # 1 only if nvidia itself was unloaded+reloaded and the GPU is healthy
RAW_TIER=""        # tier label of the path that actually finished the raw rescue
RAW_FLR_STAGE=""   # delivery outcome of the last raw FLR attempt (ledger/debug)
RAW_SBR_STAGE=""   # delivery outcome of the last raw SBR attempt (ledger/debug)
RAW_RESULT=""      # drain/recovery outcome after a raw reset (ledger/debug)
LAST_DEADLINE_PID="" # pid abandoned by the most recent run_deadline timeout
SBR_BRIDGE=""      # upstream bridge BDF, set by sbr_topology_check
SBR_SIBLINGS=()    # same-card functions other than the target
SBR_UNBOUND=()     # "bdf drv" pairs unbound before SBR
SBR_ASSERT_SEEN=0  # bit 6 observed set after the assert attempt
SBR_ASSERT_WRITER_PID="" # timed-out assert writer, if still alive after the grace
SBR_WRITER_ALIVE=0 # the abandoned assert writer survived the grace period
SBR_DEASSERT_UNKNOWN=0 # final bus state could not be proven (writer may still land)
SBR_SIBLING_UNBIND_FAILED=0 # a sibling could not be quiesced before SBR
SBR_SIBLING_REBIND_FAILED=0 # a sibling could not be rebound after SBR
LEDGER_PATH=""
gpu_pci=""
gpu_pci_short=""
DRV_DIR=/sys/bus/pci/drivers/nvidia
PERSISTED_STOPPED=0
DM_STOPPED=0
HOSTENGINE_STOPPED=0
DOCKER_GPU_CONTAINERS=()
DOCKER_STOPPED=()
UNLOADED_CLIENTS=()
ABANDONED_WRITERS=()
DIAG_CODES=()
DIAG_XID154_ACTION=""
DIAG_STUCK_WRITERS=0
HOLDGATE=0
PROBE_CMD=""
PURGE=1
HAD_HOLDERS=0
HOLD_KILL_FAILED=0
POSITIONAL=()
START_SECONDS=$SECONDS
IDX=""
# nvidia module family in dependency (= load) order. MODULES_AT_START is a
# snapshot taken before any recovery action; every finish path restores that
# exact set. The purge only reloads what IT removed, so a module unloaded
# earlier by another path (tier2's unload_client_modules, tier5, an external
# actor, or a restore whose modprobe failed and whose entry was then cleared)
# would stay missing — nvidia_drm is the classic casualty: NVML health passes
# without DRM/KMS, so the script would report a clean recovery over a host
# whose graphics stack never came back.
NVIDIA_MODULES=(nvidia nvidia_modeset nvidia_drm nvidia_uvm nvidia_peermem)
MODULES_AT_START=()
# Multi-card parent: services up at run start. Children may stop them (they
# hold /dev/nvidia* fds) but deliberately do NOT restore anything — services,
# client modules and driver state are GLOBAL, so the parent restores this
# snapshot ONCE after the global purge. DOCKER_AT_START entries are "id name".
SVC_PERSISTENCED_AT_START=0
SVC_DM_AT_START=0
SVC_HOSTENGINE_AT_START=0
DOCKER_AT_START=()

usage() {
  echo "Usage: sudo $0 [flags] BDF... | --all-wedged" 1>&2
  echo "  BDF like 0000:ce:00.0 — or just the PCI bus id (CE, D6), since almost every GPU" 1>&2
  echo "  is 00000000:<bus>:00.0. --all-wedged auto-detects. Every run does one GPU-side" 1>&2
  echo "  reset per card, then ONE driver-state purge for the whole incident." 1>&2
  echo "  --kill-holders  (default ON) SIGKILL holders of each target GPU's device node and stop docker GPU containers (restarted on exit)" 1>&2
  echo "  --no-kill-holders   do NOT kill holders: they will likely wedge in D-state under the first reset and become unkillable — only for scripted dry runs" 1>&2
  echo "  --all-wedged    auto-detect wedged cards (full health gate per card: table + fast fields + -q; plus PCI-bound-but-NVML-invisible)" 1>&2
  echo "  --force         skip the health probe, run the ladder regardless" 1>&2
  echo "  --probe-cmd CMD extra health gate: run CMD deadline-guarded after NVML checks — plug your own RM/NVAPI query" 1>&2
  echo "  --no-purge      skip the post-recovery driver-state purge (default ON: full module reload when no fd remains — the only driver-side residue cleaner)" 1>&2
  echo "  --no-raw-flr    disable the last-resort config-space FLR at the give-up point (D-lock + every driver path exhausted)" 1>&2
  echo "  --no-raw-sbr    disable the deeper raw SBR after a failed raw FLR (strict mode: sole device on the bus + kernel lists 'bus'; same-card siblings need --raw-sbr-siblings)" 1>&2
  echo "  --raw-sbr-siblings  allow raw SBR when the bus carries this card's other functions (audio/USB); their drivers are unbound best-effort, a stuck unbind is skipped (surprise reset accepted)" 1>&2
  echo "  --raw-drain SEC cap the post-raw-reset client drain wait (default 90; 0 = skip the wait, retry the per-device tiers immediately and fail fast if holders persist)" 1>&2
  echo "  --ledger PATH   append one JSON line per card (diagnosis/tier/result) for OC-scan fault datasets" 1>&2
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -k|--kill-holders) KILL_HOLDERS=1 ;;
    --no-kill-holders) KILL_HOLDERS=0 ;;
    -f|--force) FORCE=1 ;;
    --no-purge) PURGE=0 ;;
    --no-raw-flr) RAW_FLR=0 ;;
    --raw-sbr-siblings) RAW_SBR=1; RAW_SBR_SIBLINGS=1 ;;
    --no-raw-sbr) RAW_SBR=0; RAW_SBR_SIBLINGS=0 ;;
    --single) SINGLE=1 ;;            # internal: one-card child invocation
    -a|--all-wedged) ALL_WEDGED=1 ;;
    -p|--probe-cmd)
      if [[ $# -lt 2 ]]; then
        echo "--probe-cmd requires a COMMAND argument" 1>&2
        usage
        exit 127
      fi
      PROBE_CMD="$2"
      shift
      ;;
    -l|--ledger)
      if [[ $# -lt 2 ]]; then
        echo "--ledger requires a PATH argument" 1>&2
        usage
        exit 127
      fi
      LEDGER_PATH="$2"
      shift
      ;;
    --raw-drain)
      if [[ $# -lt 2 || ! "$2" =~ ^[0-9]+$ ]]; then
        echo "--raw-drain requires a non-negative integer (seconds; 0 skips the wait)" 1>&2
        usage
        exit 127
      fi
      TIMEOUT_RAW_DRAIN="$2"
      RAW_DRAIN_SET=1
      shift
      ;;
    -h|--help) usage; exit 0 ;;
    -*) echo "Unknown option: $1" 1>&2; usage; exit 127 ;;
    *) POSITIONAL+=("$1") ;;
  esac
  shift
done

[[ "$(id -u)" == "0" ]] || { echo "Run with sudo" 1>&2; exit 127; }
# Single recovery agent: two uncoordinated writers on the same sysfs files are
# a zombie-writer amplifier (live 2026-11-21: the scan harness's own auto-
# recovery raced this script — D6 writers grew 12 -> 16 and it even issued a
# remove on the healthy CE). Serialize nvoc invocations; child invocations
# (--single) skip the lock because the parent already holds it for the family.
if (( ! SINGLE )) && command -v flock >/dev/null 2>&1; then
  if exec 9>/run/lock/nvoc-recover.lock 2>/dev/null; then
    if ! flock -w "$TIMEOUT_MOD" 9 2>/dev/null; then
      echo "another nvoc recovery holds /run/lock/nvoc-recover.lock — refusing to race it" 1>&2
      exit 127
    fi
  else
    # Lock file unavailable (no /run/lock on this distro): run anyway rather
    # than misreporting a lock race that never happened.
    echo "warning: cannot open /run/lock/nvoc-recover.lock — running unserialized" 1>&2
  fi
fi
# Snapshot the nvidia module set BEFORE anything is torn down (the parent
# snapshots once for the whole incident; each child also snapshots its own
# start, which is all its own restore needs).
if command -v lsmod >/dev/null 2>&1; then
  for _m in "${NVIDIA_MODULES[@]}"; do
    lsmod | grep -q "^${_m} " && MODULES_AT_START+=("$_m")
  done
fi
# (target-BDF validation lives below the function definitions: the multi-card
# parent block needs the helpers, and single-card mode takes its BDF from
# POSITIONAL now)

# Shared poll loop for run_deadline / run_deadline_out.
_run_deadline_poll() { # $1 = sec, $2 = pid, $3 = desc; command status or 124
  local sec="$1" pid="$2" desc="$3" waited=0
  LAST_DEADLINE_PID=""
  while kill -0 "$pid" 2>/dev/null && (( waited < sec )); do
    sleep 1
    waited=$((waited + 1))
  done
  if kill -0 "$pid" 2>/dev/null; then
    [[ -n "$desc" ]] && echo "  !! deadline hit — writer abandoned" 1>&2
    # The kernel operation is NOT cancelled (D-state writers cannot be killed):
    # it may complete late or keep holding the device lock. Tracked so verdicts
    # can report lingering writers and the ladder can avoid piling more.
    ABANDONED_WRITERS+=("${desc:-[unnamed writer]} (pid $pid)")
    LAST_DEADLINE_PID="$pid"
    return 124
  fi
  wait "$pid"
}

# run_deadline SEC [DESC] -- cmd...
# Runs cmd in the background and polls with 1s granularity. On deadline the
# writer is abandoned (it stays in D-state until the kernel unblocks it; that
# is harmless) and 124 is returned, so the script keeps control.
run_deadline() {
  local sec="$1" desc="${2:-}"; shift 2
  [[ "${1:-}" == "--" ]] && shift
  [[ -n "$desc" ]] && echo "  >> $desc (deadline ${sec}s)" 1>&2
  "$@" &
  _run_deadline_poll "$sec" "$!" "$desc"
}

# run_deadline_out SEC FILE [DESC] -- cmd...
# Like run_deadline, but the command's stdout/stderr are redirected into FILE.
# EVERY capture site must use this instead of out="$(run_deadline ...)": the
# abandoned background writer inherits the command-substitution pipe, and the
# $( ) read blocks on EOF until that writer dies — the deadline protects
# nothing in exactly the NVML-lockup state the guard exists for (proven with
# a hang fixture: out="$(f)" took the full child runtime while f had already
# returned 124).
run_deadline_out() {
  local sec="$1" file="$2" desc="${3:-}"; shift 3
  [[ "${1:-}" == "--" ]] && shift
  [[ -n "$desc" ]] && echo "  >> $desc (deadline ${sec}s)" 1>&2
  "$@" >"$file" 2>/dev/null &
  _run_deadline_poll "$sec" "$!" "$desc"
}

# capture_output SEC VARNAME LABEL -- cmd...
# Runs cmd through run_deadline_out into VARNAME (dynamic-scope assignment in
# the caller's shell) and returns cmd's rc (124 = abandoned on deadline).
# NEVER use out="$(run_deadline ...)": the abandoned background writer
# inherits the command-substitution pipe, so $( ) blocks on EOF until that
# writer dies — the deadline would protect nothing in exactly the NVML-lockup
# state it exists for. The VARNAME form (instead of printing to stdout) also
# keeps ABANDONED_WRITERS tracking in the caller's shell instead of a
# throw-away command-substitution subshell.
capture_output() {
  local sec="$1" var="$2" label="$3"; shift 3
  [[ "${1:-}" == "--" ]] && shift
  local f rc
  f="$(mktemp)" || return 1
  run_deadline_out "$sec" "$f" "$label" -- "$@"
  rc=$?
  printf -v "$var" '%s' "$(cat "$f")"
  rm -f "$f"
  return "$rc"
}

norm_pci() { # 0000:01:00.0 / 00000000:1:00.0 -> 0:1:00.0
  local d b df
  IFS=: read -r d b df <<<"${1,,}" || return 1
  printf '%d:%d:%s\n' "$((16#${d:-0}))" "$((16#${b:-0}))" "$df"
}

canon_bdf() { # 00000000:CE:00.0 / 0000:ce:00.0 -> 0000:ce:00.0
  # NVML's pci.bus_id carries an 8-hex-digit domain while sysfs (and this
  # script's target validation) use 4 — normalize before printing targets,
  # otherwise `--all-wedged` emits "00000000:d6:00.0", fails validation, and
  # exits 127 on the very cards it just detected.
  local d b df
  IFS=: read -r d b df <<<"${1,,}" || return 1
  [[ "$d" =~ ^[0-9a-f]{1,8}$ && "$b" =~ ^[0-9a-f]{1,2}$ \
    && "$df" =~ ^[0-9a-f]{1,2}\.[0-9a-f]$ ]] || return 1
  printf '%04x:%02x:%s\n' "$((16#$d))" "$((16#$b))" "$df"
}

# Operator-friendly target specs: almost every GPU sits at
# 00000000:<bus>:00.0, so accept the bus id alone ("CE") or bus:dev.fn
# ("ce:00.0") and resolve it against sysfs (works in NVML-blind states too).
resolve_target() { # $1 = full BDF | bus id (ce) | bus:dev.fn (ce:00.0)
  local t="${1,,}" bus d bdf cls matches=()
  if [[ "$t" =~ ^[0-9a-f]{1,2}$ ]]; then
    bus="$(printf '%02x' "$((16#$t))")"
    for d in /sys/bus/pci/devices/*:"$bus":*; do
      [[ -d "$d" ]] || continue
      [[ "$(cat "$d/vendor" 2>/dev/null || true)" == "0x10de" ]] || continue
      cls="$(cat "$d/class" 2>/dev/null || true)"
      case "$cls" in 0x0300*|0x0302*) ;; *) continue ;; esac
      bdf="$(canon_bdf "${d##*/}" 2>/dev/null || true)"
      [[ -n "$bdf" ]] && matches+=("$bdf")
    done
    if (( ${#matches[@]} == 1 )); then
      echo "${matches[0]}"
      return 0
    elif (( ${#matches[@]} > 1 )); then
      echo "bus $bus has several NVIDIA display devices: ${matches[*]} — pass the full BDF" 1>&2
      return 1
    fi
    echo "no NVIDIA display device on PCI bus $bus — pass the full BDF" 1>&2
    return 1
  fi
  if [[ "$t" =~ ^[0-9a-f]{1,2}:[0-9a-f]{1,2}\.[0-9a-f]$ ]]; then
    t="0000:$t"
  fi
  canon_bdf "$t"
}

bdf_to_index() { # $1 = BDF; prints its NVML index; empty/fail when invisible
  local want tmp rc idx bus
  want="$(norm_pci "$1")" || return 1
  tmp="$(mktemp)"
  run_deadline "$TIMEOUT_PROBE" "" -- \
    nvidia-smi --query-gpu=index,pci.bus_id --format=csv,noheader >"$tmp" 2>/dev/null
  rc=$?
  if (( rc == 0 )); then
    while IFS=, read -r idx bus; do
      idx="${idx//[[:space:]]/}"
      bus="${bus//[[:space:]]/}"
      if [[ -n "$idx" && "$(norm_pci "$bus" 2>/dev/null)" == "$want" ]]; then
        rm -f "$tmp"
        echo "$idx"
        return 0
      fi
    done <"$tmp"
  fi
  rm -f "$tmp"
  return 1
}

pci_to_index() { # best effort; empty output when NVML cannot see $gpu_pci
  bdf_to_index "$gpu_pci"
}

# The plain table is exactly what the operator sees, and it walks fields the
# fast CSV probe never asks for (power, clocks, fan, pstate). Xid 62 (PMU
# halted) leads with "ERR!" there while name/temp/util/memory still read
# clean — the live "nvidia-smi shows ERR! but the script says the card
# responds to NVML" misjudgement. Match nvidia-smi's literal error marker
# only: "N/A" is a legitimate absence on boards that lack the sensor.
smi_table_clean() { # $1 = NVML index; 0 = table rendered with no error marker
  local out rc
  [[ -n "${1:-}" ]] || return 1
  capture_output "$TIMEOUT_PROBE" out "nvidia-smi -i $1 (table health)" -- \
    nvidia-smi -i "$1"
  rc=$?
  (( rc == 0 )) || return 1
  [[ "$out" =~ [^[:space:]] ]] || return 1
  [[ "$out" != *"ERR!"* && "$out" != *"Unknown Error"* ]] || return 1
  return 0
}

# NOTE: no CUDA smoke gate here — live 2026-11-21, CUDA workloads ran fine on
# incompletely-recovered boards, so compute success does not discriminate the
# rs-residue class; the discriminator is --probe-cmd (a deep query).
nvml_healthy() { # $1 = NVML index (REQUIRED); probes are deadline-guarded too
  local idx="${1:-}" out rc
  # An empty index must never fall back to an all-GPU query: a healthy
  # sibling would answer for the wedged target and bless it.
  [[ -n "$idx" ]] || return 1
  # stage 0: the plain table — the operator's own view. This is what catches
  # ERR! in the fields the CSV probe does not ask for (see smi_table_clean).
  smi_table_clean "$idx" || return 1
  # stage 1: structured fast fields. N/A is deliberately accepted: some
  # server/embedded boards (e.g. PG199 automotive A100) report it normally.
  out=""
  capture_output "$TIMEOUT_PROBE" out "nvidia-smi -i $idx (sensor fields)" -- \
    nvidia-smi -i "$idx" \
    --query-gpu=name,temperature.gpu,utilization.gpu,memory.used \
    --format=csv,noheader
  rc=$?
  if (( rc != 0 )); then return 1; fi
  # The four fields above are numeric on a working board (or legitimately
  # N/A on boards lacking the sensor), so matching these markers never hits
  # a real error.
  if [[ ! "$out" =~ [^[:space:]] ]] || [[ "${out,,}" == *err* ]] \
    || [[ "$out" == *"Unknown Error"* ]]; then
    return 1
  fi
  # stage 2: deep sweep — `nvidia-smi -q` walks every NVML subsystem; a card
  # with post-recovery residue answers the fast fields but deadlocks in deeper
  # query classes (live 2026-11-21: script-recovered boards locked up in some
  # query paths). Hang/timeout here = unhealthy, so the ladder escalates
  # instead of blessing a half-alive board. nvidia-smi -q exits 0 even when
  # individual fields print ERR!, so reject the literal marker in the output
  # too (the old "no ERR grep" worry was case-insensitive matching against
  # legitimate "Errors" section names; the exact "ERR!" marker is precise).
  out=""
  capture_output "$TIMEOUT_PROBE" out "nvidia-smi -i $idx -q (deep sweep)" -- \
    nvidia-smi -i "$idx" -q
  rc=$?
  if (( rc != 0 )); then return 1; fi
  [[ "$out" != *"ERR!"* ]] || return 1
  return 0
}

gpu_healthy() { # NVML health + (opt-in) custom deep probe — the CUDA path is
  # deliberately NOT gated here: live 2026-11-21, CUDA workloads ran fine on
  # incompletely-recovered boards, so compute success does not discriminate
  # the rs-residue class; the discriminator is --probe-cmd (a deep query).

  nvml_healthy "$1" || return 1
  [[ -n "$PROBE_CMD" ]] || return 0
  local prc=0
  run_deadline "$TIMEOUT_PROBE" "custom probe" -- \
    bash -c "$PROBE_CMD" >/dev/null 2>&1 || prc=$?
  if (( prc != 0 )); then
    echo "  (custom probe failed: exit $prc — $PROBE_CMD)"
    return 1
  fi
  echo "  custom probe: OK — $PROBE_CMD"
  return 0
}

gpu_minor_for_bdf() { # prints this GPU's /dev/nvidiaN minor; empty when unknown
  local info="/proc/driver/nvidia/gpus/$gpu_pci/information"
  [[ -r "$info" ]] || return 0
  awk '/^(Device )?Minor:/ {print $NF; exit}' "$info" 2>/dev/null
}

list_holders() {
  if command -v fuser >/dev/null 2>&1; then
    fuser -v "$@" 2>&1 || true
  elif command -v lsof >/dev/null 2>&1; then
    lsof "$@" 2>/dev/null || true
  else
    echo "  (neither fuser nor lsof installed — cannot list holders)"
  fi
}

report_holders() {
  echo "=== GPU clients ==="
  if ! ls /dev/nvidia* >/dev/null 2>&1; then
    echo "  (no /dev/nvidia* device nodes present)"
    return 0
  fi
  local minor n other=()
  minor="$(gpu_minor_for_bdf)"
  if [[ -n "$minor" && -e "/dev/nvidia$minor" ]]; then
    echo "--- THIS GPU (/dev/nvidia$minor) holders ---"
    list_holders "/dev/nvidia$minor"
    for n in /dev/nvidia*; do
      [[ "$n" == "/dev/nvidia$minor" ]] && continue
      other+=("$n")
    done
    if (( ${#other[@]} > 0 )); then
      echo "--- shared nodes + other GPUs ---"
      list_holders "${other[@]}"
    fi
  else
    # minor unresolvable (driver blind) — legacy flat listing
    list_holders /dev/nvidia*
  fi
}

# fd holders on this GPU's device node pin the driver's usage count: the first
# device-lock-taking sysfs write (unbind / reset-of-bound-device / remove)
# wedges in D-state, and the wedged writer holds the device lock for
# everything behind it (live 2026-11-21: one wedged unbind turned tiers 2-5
# into three abandoned writers). Gate driver-path ops on this instead of
# wedging into it; --kill-holders turns the skip into a scoped kill.
gpu_node_holders() { # prints holder pids (one per line); empty when none
  local minor
  minor="$(gpu_minor_for_bdf)"
  [[ -n "$minor" && -e "/dev/nvidia$minor" ]] || return 0
  if command -v fuser >/dev/null 2>&1; then
    fuser "/dev/nvidia$minor" 2>/dev/null | tr ' ' '\n' | sed '/^$/d'
  elif command -v lsof >/dev/null 2>&1; then
    lsof -t "/dev/nvidia$minor" 2>/dev/null
  fi
  return 0
}

holders_gate() { # $1 = op description; exit 0 = proceed, 1 = holders pin the path
  local pids
  pids="$(gpu_node_holders)"
  [[ -n "$pids" ]] || return 0
  if (( KILL_HOLDERS )); then
    local minor
    minor="$(gpu_minor_for_bdf)"
    echo "  killing holders of /dev/nvidia$minor: $(echo "$pids" | tr '\n' ' ')"
    fuser -k -KILL "/dev/nvidia$minor" 2>/dev/null || true
    sleep 3
    pids="$(gpu_node_holders)"
    [[ -n "$pids" ]] || return 0
    if holder_dstate; then
      echo "  holders survived -KILL: stuck in D-state ioctls on this GPU (circular deadlock —"
      echo "  SIGKILL cannot reap them); no software sequence can proceed past this"
    else
      echo "  holders survived -KILL — $1 would wedge"
    fi
    HOLD_KILL_FAILED=1
    HOLDGATE=1
    return 1
  fi
  echo "  $1 skipped: fd holders pin this GPU's usage count (pids: $(echo "$pids" | tr '\n' ' '))"
  echo "  --no-kill-holders is set — a reset under these holders is likely to wedge them in"
  echo "  D-state permanently; rerun without --no-kill-holders to kill them first"
  HOLDGATE=1
  return 1
}

# A holder stuck in D-state cannot be reaped by SIGKILL: the signal stays
# pending until the ioctl returns — which needs the GPU reset — which needs
# the fd closed. Circular deadlock. Detect it so verdicts stop advising a
# kill that provably cannot work (live 2026-11-21: partner python pinned
# everything while stuck in an ioctl on the wedged board).
holder_dstate() { # exit 0 = at least one holder is in D-state
  local p pid st
  p="$(gpu_node_holders)"
  [[ -n "$p" ]] || return 1
  for pid in $p; do
    st="$(ps -o stat= -p "$pid" 2>/dev/null | tr -d ' ')"
    [[ "$st" == D* ]] && return 0
  done
  return 1
}

quiesce_persistenced() {
  if systemctl is-active --quiet nvidia-persistenced 2>/dev/null; then
    echo "Stopping nvidia-persistenced (permanent fd holder; restarted at the end)"
    systemctl stop nvidia-persistenced 2>/dev/null && PERSISTED_STOPPED=1 || true
  fi
}

# nv-hostengine (vGPU host engine) holds every /dev/nvidia* node open and is
# systemd-managed with respawn: killing its PIDs just frees the slot for the
# next instance, which immediately re-opens the nodes and wedges in D-state
# again on the still-broken GPU (live 2026-12-09: kill churn 3221 -> 500155 ->
# ... -> 500658, every new instance deadlocked; the killable pre-reset window
# was wasted). Stop the SERVICE instead, like persistenced; restored at
# finish. A wedged main PID can make `systemctl stop` block forever, so it
# runs under a deadline; a timeout still usually lands the stop late, which
# is enough to end the respawn churn.
quiesce_nv_hostengine() {
  systemctl is-active --quiet nv-hostengine 2>/dev/null || return 0
  echo "Stopping nv-hostengine (vGPU host engine; killing it would just respawn — restarted at the end)"
  if run_deadline "$TIMEOUT_SYSFS" "systemctl stop nv-hostengine" -- \
      systemctl stop nv-hostengine 2>/dev/null; then
    HOSTENGINE_STOPPED=1
  else
    echo "  nv-hostengine stop timed out (main PID likely D-state) — the late stop may still end the respawn churn"
    systemctl is-active --quiet nv-hostengine 2>/dev/null || HOSTENGINE_STOPPED=1
  fi
  return 0
}

# The display manager holds /dev/nvidia* fds through its session (a stopped
# gdm still leaves the seat session's clients alive — live 2026-10-12: -r
# kept answering "In use by another client" AFTER gdm died until the client
# modules were unloaded). Tier 2 stops it outright; restored at finish.
# Stopping it kills the console graphical session — SSH sessions survive.
quiesce_display_manager() {
  if systemctl is-active --quiet display-manager 2>/dev/null; then
    echo "Stopping display-manager (graphical console session dies; restarted at the end)"
    systemctl stop display-manager 2>/dev/null && DM_STOPPED=1 || true
  fi
}

# A multi-card child stops services (persistenced / docker GPU containers /
# display-manager) because they hold /dev/nvidia* fds, but it must NOT bring
# them back: they are host-global and the parent restores the run-start
# snapshot once, after the global driver purge. Clearing the local bookkeeping
# makes the abort-safety EXIT trap a no-op on a normal child exit while still
# restoring on an abnormal one (SIGTERM/Ctrl-C).
clear_service_bookkeeping() {
  PERSISTED_STOPPED=0
  DM_STOPPED=0
  HOSTENGINE_STOPPED=0
  DOCKER_STOPPED=()
  return 0
}

# Restore services to their run-start shape: everything that was up at start
# (parent snapshot, covers what children stopped) plus anything THIS process
# stopped (direct single-card runs, and the parent's own pre-purge quiesce).
# Idempotent: already-running containers/services are skipped.
restore_services() {
  local entry id ids=() seen=" "
  if (( SVC_PERSISTENCED_AT_START || PERSISTED_STOPPED )) \
      && ! systemctl is-active --quiet nvidia-persistenced 2>/dev/null; then
    echo "Restarting nvidia-persistenced"
    systemctl start nvidia-persistenced 2>/dev/null || true
  fi
  PERSISTED_STOPPED=0
  if (( ${#DOCKER_AT_START[@]} )); then
    for entry in "${DOCKER_AT_START[@]}"; do ids+=("${entry%% *}"); done
  fi
  if (( ${#DOCKER_STOPPED[@]} )); then
    ids+=("${DOCKER_STOPPED[@]}")
  fi
  DOCKER_STOPPED=()
  if (( ${#ids[@]} )); then
    local to_start=()
    for id in "${ids[@]}"; do
      [[ -n "$id" && "$seen" != *" $id "* ]] || continue
      seen+="$id "
      [[ "$(docker inspect -f '{{.State.Running}}' "$id" 2>/dev/null)" == "true" ]] && continue
      to_start+=("$id")
    done
    if (( ${#to_start[@]} )); then
      echo "Restarting stopped docker containers"
      for id in "${to_start[@]}"; do
        docker start "$id" >/dev/null 2>&1 || echo "  docker start $id failed (start it manually)"
      done
    fi
  fi
  if (( SVC_DM_AT_START || DM_STOPPED )) \
      && ! systemctl is-active --quiet display-manager 2>/dev/null; then
    echo "Restarting display-manager"
    systemctl start display-manager 2>/dev/null || true
  fi
  DM_STOPPED=0
  if (( SVC_HOSTENGINE_AT_START || HOSTENGINE_STOPPED )) \
      && ! systemctl is-active --quiet nv-hostengine 2>/dev/null; then
    echo "Restarting nv-hostengine"
    systemctl start nv-hostengine 2>/dev/null || true
  fi
  HOSTENGINE_STOPPED=0
  return 0
}

restore_client_modules() {
  (( ${#UNLOADED_CLIENTS[@]} > 0 )) || return 0
  echo "Restoring client modules we unloaded: ${UNLOADED_CLIENTS[*]}"
  local m r found
  # dependency order: modeset -> drm -> uvm -> peermem
  for m in nvidia_modeset nvidia_drm nvidia_uvm nvidia_peermem; do
    found=0
    for r in "${UNLOADED_CLIENTS[@]}"; do
      [[ "$r" == "$m" ]] && found=1
    done
    (( found )) || continue
    if ! run_deadline "$TIMEOUT_MOD" "modprobe $m" -- modprobe "$m"; then
      echo "  restore $m failed (load it manually)"
    fi
  done
  UNLOADED_CLIENTS=()
  return 0
}

# Finish-path clincher: bring the nvidia module set back to its run-start
# shape. purge_driver_state only reloads what IT removed; nvidia_drm can be
# missing because tier2's unload_client_modules/tier5 removed it earlier and a
# restore failed (restore_client_modules clears its list even on failure) —
# and the NVML health gate passes without DRM/KMS, so the script would bless a
# host whose graphics stack never came back. Only modules present at start are
# reloaded (never invent modules the host did not have).
#   $1 = --no-nvidia on failed/wedged exits: re-probing a card that is still
#        wedged would take the same lock, so leave nvidia alone and say so.
restore_module_set() {
  (( ${#MODULES_AT_START[@]} )) || return 0
  local skip_nvidia=0 m r want missing=()
  [[ "${1:-}" == "--no-nvidia" ]] && skip_nvidia=1
  for m in "${MODULES_AT_START[@]}"; do
    lsmod | grep -q "^${m} " || missing+=("$m")
  done
  (( ${#missing[@]} )) || return 0
  echo "Restoring nvidia module set from run start: ${missing[*]}"
  for m in "${NVIDIA_MODULES[@]}"; do   # dependency (= load) order
    want=0
    for r in "${missing[@]}"; do [[ "$r" == "$m" ]] && want=1; done
    (( want )) || continue
    if [[ "$m" == "nvidia" ]]; then
      if (( skip_nvidia )); then
        echo "  not reloading nvidia: a card is still wedged (reboot required)"
        continue
      fi
    elif ! lsmod | grep -q "^nvidia "; then
      echo "  not reloading $m: nvidia is down (load nvidia first; reboot if it wedges)"
      continue
    fi
    if ! run_deadline "$TIMEOUT_MOD" "modprobe $m" -- modprobe "$m"; then
      echo "  restore $m failed (load it manually)"
    fi
  done
  missing=()
  for m in "${MODULES_AT_START[@]}"; do
    lsmod | grep -q "^${m} " || missing+=("$m")
  done
  if (( ${#missing[@]} )); then
    echo "  module set still incomplete: ${missing[*]}"
    return 1
  fi
  return 0
}

# Docker GPU containers hold /dev/nvidia* through containerd-shim — fuser
# shows the shim pid but not what it serves. Detect them up front; --kill-
# holders stops them (restarted at the end), without it they are reported
# so the operator knows why an unbind can block.
find_docker_gpu_containers() {
  DOCKER_GPU_CONTAINERS=()   # discovery: safe to call once at start and again pre-purge
  command -v docker >/dev/null 2>&1 || return 0
  docker info >/dev/null 2>&1 || return 0
  local id info
  for id in $(docker ps -q 2>/dev/null); do
    info="$(docker inspect -f \
      '{{json .HostConfig.DeviceRequests}} {{json .HostConfig.Devices}}' "$id" 2>/dev/null)" || continue
    [[ "$info" == *nvidia* ]] || continue
    DOCKER_GPU_CONTAINERS+=("$id $(docker inspect -f '{{.Name}}' "$id" 2>/dev/null || true)")
  done
  if (( ${#DOCKER_GPU_CONTAINERS[@]} )); then
    echo "Docker GPU containers running:"
    local entry
    for entry in "${DOCKER_GPU_CONTAINERS[@]}"; do
      echo "  ${entry/ /  }"
    done
  fi
}

quiesce_docker_containers() {
  (( ${#DOCKER_GPU_CONTAINERS[@]} )) || return 0
  if (( KILL_HOLDERS )); then
    local id
    for id in "${DOCKER_GPU_CONTAINERS[@]}"; do
      id="${id%% *}"
      if run_deadline 30 "docker stop ${id::12}" -- docker stop -t 10 "$id"; then
        DOCKER_STOPPED+=("$id")
      fi
    done
  else
    echo "Docker GPU containers are holding the device — rerun without --no-kill-holders to stop them"
  fi
}

tier1_nvml_reset() {
  echo "=== Tier 1: nvidia-smi -r (in-driver reset) ==="
  if [[ -z "$IDX" ]]; then
    echo "  skipped: GPU has no NVML index"
    return 1
  fi
  if ! run_deadline "$TIMEOUT_RESET" "nvidia-smi -i $IDX -r" -- nvidia-smi -i "$IDX" -r; then
    echo "  -r failed/refused (usually: GPU still in use)"
    return 1
  fi
  sleep 2
  if gpu_healthy "$IDX"; then return 0; fi
  echo "  -r ran but GPU still not healthy"
  return 1
}

# ---- fault-signature diagnosis -------------------------------------------------
# One refresh scans the kernel log + /proc once and fills DIAG_*; verdicts then
# name the signatures that ACTUALLY fired instead of a canned guess (live
# 2026-11-21: the wedged verdict claimed "RC watchdog + non-zero usage count"
# while the real blocker was a D-state writer, and the card needed only FLR).
#
# GSP-firmware wedge signatures (live 2026-10-12 RTX PRO 6000 / 580.173.02;
# 2026-11-21 RTX 3090 Xid 62 + 154):
#   NVRM: _kgspBootGspRm: unexpected WPR2 already up, cannot proceed
#   NVRM: GPU<N> _kgspRpcGspEventPmuHalted: Received signal from GSP that PMU has halted.
#   NVRM: Xid (PCI:<bdf>): 154, GPU recovery action changed ... to 0x1 (PF FLR)
#   NVRM: RmInitAdapter: Cannot initialize GSP firmware RM / RmInitAdapter failed
#   nvidia <bdf>: AMD-Vi: Event logged [IO_PAGE_FAULT ...]  (5 s flood)
# The driver is ALIVE in this wedge (nvidia-smi answers for the OTHER GPUs);
# nvidia-smi -r refuses forever ("In use by another client" — the driver itself
# is the client holding a half-initialized GPU). RECOVERABLE: stop the DM,
# unload the CLIENT modules (nvidia stays — unloading it would take every
# healthy GPU down too), unbind, reset (SBR for the WPR2 class; the Xid 154
# "PF FLR" class recovers with plain FLR), rebind.
diag_has() { [[ " ${DIAG_CODES[*]} " == *" $1 "* ]]; }
diag_add() { diag_has "$1" || DIAG_CODES+=("$1"); return 0; }

refresh_diagnosis() {
  local log stuck x154 re
  # shellcheck disable=SC2154  # re is assigned right below
  re='to (0x[0-9a-fA-F]+) \(([^)]+)\)'
  DIAG_CODES=()
  DIAG_XID154_ACTION=""
  DIAG_STUCK_WRITERS=0
  log="$(dmesg 2>/dev/null || true)"

  if grep -q "WPR2 already up" <<<"$log"; then diag_add "GPU_GSP_WPR2_STUCK"; fi
  if grep -q "_kgspRpcGspEventPmuHalted" <<<"$log" \
      || grep -Eq "Xid \(PCI:${gpu_pci_short}\): 62," <<<"$log"; then
    diag_add "GPU_PMU_HALT"
  fi
  if grep -q "RmInitAdapter.*failed" <<<"$log"; then diag_add "GPU_GSP_RMINIT_FAIL"; fi
  if diag_has "GPU_GSP_WPR2_STUCK" || diag_has "GPU_PMU_HALT" \
      || diag_has "GPU_GSP_RMINIT_FAIL"; then
    diag_add "GPU_GSP_WEDGE"
  fi

  # Xid 154: the GPU's own recovery-action demand — deliver exactly that reset
  # class (0x1 PF FLR recovered the 2026-11-21 3090; the WPR2 class needs SBR).
  x154="$(grep -E "Xid \(PCI:${gpu_pci_short}\): 154," <<<"$log" | tail -n 1 || true)"
  if [[ -n "$x154" && "$x154" =~ $re ]]; then
    DIAG_XID154_ACTION="${BASH_REMATCH[1]} (${BASH_REMATCH[2]})"
    diag_add "GPU_RESET_REQUESTED_BY_DRIVER"
  fi

  if grep -qi "RC watchdog: GPU is probably locked" <<<"$log"; then
    diag_add "GPU_RC_WATCHDOG_LOCK"
  fi
  if grep -qiE "non-zero usage count.*${gpu_pci}" <<<"$log"; then
    diag_add "PCI_DEVICE_USAGE_PINNED"
  fi
  # Driver-side resource-server corruption from a serviced wedge: clients that
  # survived the wedge reference the pre-reset epoch and deadlock deep query
  # paths later (live 2026-11-21: boards that passed nvidia-smi afterwards
  # locked the whole stack — both GPUs plus nvidia-smi itself — on the first
  # deep query, with rs_client/rs_server asserts in the log).
  if grep -Eq "nvAssertFailedNoLog.*(rs_client|rs_server)\.c" <<<"$log"; then
    diag_add "HOST_RS_RESIDUE"
  fi
  # IOMMU page-fault flood pinned to this BDF (5 s cadence in the live log)
  if dmesg -T 2>/dev/null | grep "IO_PAGE_FAULT" | grep -q "$gpu_pci"; then
    diag_add "IOMMU_PAGE_FAULT"
  fi

  # D-state sysfs writers pinned to this BDF (recovery-path self-lock);
  # kill -9 cannot clear D-state, and each timed-out retry leaves one more.
  # Require a sysfs path in the cmdline so unrelated D-state processes that
  # merely mention the BDF are not counted.
  stuck="$(ps -eo stat=,cmd= 2>/dev/null | grep -E '^[D]' \
    | grep -F "$gpu_pci" | grep -c '/sys/bus/pci' || true)"
  DIAG_STUCK_WRITERS="$stuck"
  if (( stuck > 0 )); then diag_add "HOST_DRIVER_DRAIN_STUCK"; fi
  return 0
}

print_diagnosis() {
  local codes="none" w
  (( ${#DIAG_CODES[@]} > 0 )) && codes="${DIAG_CODES[*]}"
  echo "DIAGNOSIS: $codes (kernel-log signatures accumulated since boot)"
  [[ -n "$DIAG_XID154_ACTION" ]] \
    && echo "  driver-requested recovery action (Xid 154): $DIAG_XID154_ACTION"
  (( DIAG_STUCK_WRITERS > 0 )) \
    && echo "  D-state sysfs writers on $gpu_pci: $DIAG_STUCK_WRITERS"
  if (( ${#ABANDONED_WRITERS[@]} > 0 )); then
    echo "  writers abandoned on deadline: ${#ABANDONED_WRITERS[@]} (may complete late or pin the device)"
    for w in "${ABANDONED_WRITERS[@]}"; do echo "    $w"; done
  fi
  return 0
}

# Recovery-path self-lock (2026-11-21 postmortem, refined live the same day):
# a sysfs writer stuck in D-state inside the nvidia driver holds the DEVICE
# lock — and the lock survives the device becoming unbound, because the
# binding state does not matter to the lock. Tiers 2-5 and 6b all take that
# lock, so retrying them only piles on more stuck writers. Fires on ANY stuck
# writers for this BDF, including ones inherited from earlier runs (live: 7
# inherited writers made an unbound-device reset wedge 5 more).
stuck_writer_selflock() {
  refresh_diagnosis
  diag_has "HOST_DRIVER_DRAIN_STUCK" || return 1
  echo "  self-lock: $DIAG_STUCK_WRITERS D-state sysfs writer(s) pinned to $gpu_pci — they"
  echo "  hold the device lock (bound or not); tiers 2-5 and 6b would all wedge behind them."
  echo "  Fix the holders (--kill-holders) or wait for the writers to drain; Tier 6a slot"
  echo "  power / IPMI power cycle remain the only bypasses."
  return 0
}

unload_client_modules() {
  # peermem -> uvm -> drm -> modeset: reverse of the dependency stack.
  # nvidia itself is deliberately NOT in this list (GPU 0 keeps running).
  # rmmod, never `modprobe -r`: kmod's -r also removes now-unused dependencies,
  # and with drm/modeset gone plus no open fds, dropping nvidia_uvm cascades
  # nvidia itself — every GPU unbinds, the driver dir vanishes, and the next
  # unbind hits ENOENT (live 2026-11-21, dual RTX 3090: /proc/modules showed
  # refcount 1 held by nvidia_uvm alone while the healthy GPU stayed bound —
  # bound devices hold no module reference, so nothing else blocks the cascade).
  local m
  for m in nvidia_peermem nvidia_uvm nvidia_drm nvidia_modeset; do
    lsmod | grep -q "^${m} " || continue
    if run_deadline "$TIMEOUT_MOD" "rmmod $m" -- rmmod "$m"; then
      echo "  unloaded $m"
      UNLOADED_CLIENTS+=("$m")
    else
      echo "  unload $m failed (client fds still open — rerun without --no-kill-holders)"
    fi
  done
}

tier2_gsp_bus_reset() {
  echo "=== Tier 2: GSP-wedge reset (RESET FIRST -> unload clients -> unbind -> rebind) ==="
  # RESET FIRST: the sysfs reset goes through the PCI layer and never touches
  # the driver's usage count, so it is the ONLY operation that can fire while
  # fd holders are alive. A successful reset reboots the GSP; the stuck
  # clients' ioctls error out and drain, which frees the usage count and
  # un-wedges the unbind/rebind afterwards. The 2026-11-21 unbind-first order
  # wedged the writer inside nvidia's channel teardown and starved the reset
  # behind the same device lock — three abandoned writers for nothing.
  quiesce_display_manager
  quiesce_nv_hostengine
  quiesce_docker_containers
  unload_client_modules
  # Prefer the SECONDARY BUS reset: the live proof reset a board whose FLR
  # class GSP state (WPR2) survived; "bus" clears it. reset_method holds the
  # SUPPORTED list when read; restore the kernel default afterwards. A list
  # without "bus" is fine for the Xid 154 "recovery action PF FLR" wedge
  # class — plain FLR recovered it (live 2026-11-21 RTX 3090, supported: flr).
  local rm_supported reset_kind="bus" rrc=0
  rm_supported="$(cat "/sys/bus/pci/devices/$gpu_pci/reset_method" 2>/dev/null || true)"
  if [[ "$rm_supported" == *bus* ]]; then
    echo "  reset_method: bus (supported: ${rm_supported//$'\n'/ })"
    echo "bus" > "/sys/bus/pci/devices/$gpu_pci/reset_method" 2>/dev/null || true
  else
    reset_kind="device default (${rm_supported:-unknown})"
    echo "  reset_method: $reset_kind"
  fi
  run_deadline "$TIMEOUT_SYSFS" "PCI reset" -- \
    bash -c "echo 1 > '/sys/bus/pci/devices/$gpu_pci/reset'" || rrc=$?
  echo "default" > "/sys/bus/pci/devices/$gpu_pci/reset_method" 2>/dev/null || true
  if (( rrc == 124 )); then
    # A stuck sysfs writer holds the device lock — the self-lock class. The
    # ladder-level guard should normally have caught this; treat the race the
    # same way: nothing below can take the lock, so skip the rest.
    echo "  reset wedged — a stuck writer holds the device lock (self-lock race)"
    HOLDGATE=1
    return 1
  elif (( rrc != 0 )); then
    echo "  reset failed ($rrc) — attempting unbind/rebind anyway"
  else
    echo "  reset issued (method: $reset_kind) — waiting for GSP boot and client drain"
  fi
  sleep 5
  # Unbind/rebind AFTER the reset: with the GSP rebooted, the stuck clients
  # have drained and the usage count is free. If holders somehow persist,
  # keep the device bound — the driver re-initializes the adapter on next
  # access after an external reset, so the health check still means something.
  local bound=0
  [[ "$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null)" == */drivers/nvidia ]] && bound=1
  if (( bound )); then
    if holders_gate "tier 2 unbind (post-reset)"; then
      local rc=0
      run_deadline "$TIMEOUT_SYSFS" "unbind $gpu_pci" -- \
        bash -c "echo '$gpu_pci' > '$DRV_DIR/unbind'" || rc=$?
      if (( rc == 124 )); then
        echo "  unbind wedged — keeping the device bound (in-place recovery after the reset)"
        IDX="$(pci_to_index || true)"
        if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then return 0; fi
        echo "  reset applied but GPU not healthy (device still bound)"
        return 1
      elif (( rc != 0 )); then
        echo "  unbind failed ($rc) — attempting health check with the device as-is"
        IDX="$(pci_to_index || true)"
        if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then return 0; fi
        echo "  reset applied but GPU not healthy"
        return 1
      fi
      echo "  unbound"
    else
      echo "  (holders alive — relying on the reset's in-place driver recovery)"
      IDX="$(pci_to_index || true)"
      if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then return 0; fi
      echo "  reset applied but GPU not healthy (holders persist)"
      return 1
    fi
  fi
  if [[ ! -d "$DRV_DIR" ]]; then
    echo "  nvidia driver dir missing — reloading nvidia"
    run_deadline "$TIMEOUT_MOD" "modprobe nvidia" -- modprobe nvidia || true
  fi
  if [[ "$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null)" != */drivers/nvidia && -d "$DRV_DIR" ]]; then
    run_deadline "$TIMEOUT_SYSFS" "rebind $gpu_pci" -- \
      bash -c "echo '$gpu_pci' > '$DRV_DIR/bind'" || true
    sleep 2
  fi
  echo "  waiting for RmInitAdapter (GSP boot takes seconds)"
  sleep 5
  IDX="$(pci_to_index || true)"
  if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then return 0; fi
  echo "  reset applied but GPU not healthy"
  return 1
}

tier3_flr_rebind() {
  echo "=== Tier 3: unbind -> PCI FLR -> rebind ==="
  local bound=0
  if [[ "$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null)" == */drivers/nvidia ]]; then
    bound=1
  else
    # Unbound devices need no unbind. Xid 154 "recovery action 0x1 (PF FLR)"
    # is the GSP asking for exactly this reset class (live 2026-11-21, RTX
    # 3090 PMU-halt wedge) — skipping on unbound would skip the sanctioned fix.
    echo "  device not bound to nvidia — FLR needs no bind, continuing"
  fi
  if (( bound )); then
    local rc=0
    if ! holders_gate "tier 3 unbind"; then
      return 1
    fi
    run_deadline "$TIMEOUT_SYSFS" "unbind $gpu_pci" -- \
      bash -c "echo '$gpu_pci' > '$DRV_DIR/unbind'" || rc=$?
    if (( rc == 124 )); then
      echo "  unbind wedged — skipping this tier's FLR (same device lock)"
      return 1
    elif (( rc != 0 )); then
      echo "  unbind did not complete ($rc) — proceeding to the FLR anyway"
    else
      echo "  unbound"
    fi
  fi
  sleep 2
  if run_deadline "$TIMEOUT_SYSFS" "PCI FLR reset" -- \
      bash -c "echo 1 > '/sys/bus/pci/devices/$gpu_pci/reset'"; then
    echo "  FLR issued"
  else
    echo "  FLR failed/unsupported — attempting rebind anyway"
  fi
  sleep 2
  if [[ ! -d "$DRV_DIR" ]]; then
    echo "  nvidia driver dir missing — reloading nvidia"
    run_deadline "$TIMEOUT_MOD" "modprobe nvidia" -- modprobe nvidia || true
  fi
  if [[ "$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null)" != */drivers/nvidia && -d "$DRV_DIR" ]]; then
    if ! run_deadline "$TIMEOUT_SYSFS" "rebind $gpu_pci" -- \
        bash -c "echo '$gpu_pci' > '$DRV_DIR/bind'"; then
      echo "  rebind failed"
      return 1
    fi
  fi
  sleep 2
  IDX="$(pci_to_index || true)"
  if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then return 0; fi
  echo "  bound but not healthy"
  return 1
}

# GPU wedged BELOW the driver: a D-state writer inside the driver's
# remove/probe path, or the RC-watchdog + usage-count pair — the driver
# cannot tear down a GPU that stopped answering, so no unload or PCI trick
# through the driver can clear it. Only a host reboot (or Tier 6 slot power,
# which bypasses the driver) re-initializes the stack from scratch.
gpu_wedged_below_driver() {
  refresh_diagnosis
  diag_has "HOST_DRIVER_DRAIN_STUCK" && return 0
  if diag_has "GPU_RC_WATCHDOG_LOCK" && diag_has "PCI_DEVICE_USAGE_PINNED"; then
    return 0
  fi
  return 1
}

finish_wedged() { # $1 = tier label for the ledger
  local tier="${1:-final}"
  echo
  echo "=== Final state ==="
  echo "Recent NVRM/Xid lines:"
  dmesg 2>/dev/null | grep -Ei 'NVRM|Xid' | tail -n 15 || true
  refresh_diagnosis
  print_diagnosis
  report_holders
  if [[ -n "${NVOC_CHILD_WORK_FILE:-}" ]]; then
    # Multi-card child: leave services/modules exactly as quiesced — the
    # parent restores the run-start snapshot once, after the global purge.
    clear_service_bookkeeping
  else
    restore_client_modules
    # Never re-probe a card that is still wedged; restore only what is safe.
    restore_module_set --no-nvidia || true
    restore_services
  fi
  ledger_append "wedged" "$tier"
  echo "RECOVERY: IMPOSSIBLE FROM THE HOST —"
  if diag_has "HOST_DRIVER_DRAIN_STUCK"; then
    echo "  $gpu_pci has $DIAG_STUCK_WRITERS sysfs writer(s) stuck in D-state inside the driver's"
    echo "  remove/probe/reset path — they hold the device lock; every further write wedges."
    if holder_dstate || (( HOLD_KILL_FAILED )); then
      # holder_dstate is a single ps sample and the client can oscillate
      # between D and S; a proven kill failure is the stronger evidence
      # (live 2026-11-21: the verdict flipped between runs on sampling alone)
      echo "  CIRCULAR DEADLOCK: fd holders survived -KILL (stuck in D-state ioctls on this"
      echo "  GPU — SIGKILL is pending forever), the fds pin the usage count, the count pins"
      echo "  every reset, and the reset is what would let the ioctls finish."
      echo "  NO HOST-SIDE SOFTWARE SEQUENCE CAN BREAK THIS CYCLE."
    else
      echo "  Kill the fd holders (killing is the default; --no-kill-holders disables it) and"
      echo "  rerun — once the holders exit, even Tier 1 (-r) alone may finish the recovery;"
      echo "  if writers persist with no holders, reboot."
    fi
  elif diag_has "GPU_RC_WATCHDOG_LOCK" && diag_has "PCI_DEVICE_USAGE_PINNED"; then
    echo "  $gpu_pci is wedged below the driver (RC watchdog hard lock + non-zero usage count"
    echo "  pinning the PCI device). Every tier above is structurally unable to touch it: the"
    echo "  driver cannot release or unload over a GPU that stopped answering."
  else
    echo "  $gpu_pci is wedged below the driver (signatures: ${DIAG_CODES[*]:-unknown})."
  fi
  echo "  HOST REBOOT REQUIRED — and if still wedged after a warm reboot, power-cycle:"
  echo "    locally:   ipmitool chassis power cycle                            (session dies with the host)"
  echo "    headless:  ipmitool -I lanplus -H <bmc> -U <user> -P <pass> chassis power cycle"
  exit 3
}

tier4_remove_rescan() {
  local allow_verdict="${1:-}"
  echo "=== Tier 4: PCI remove + rescan ==="
  # removing a BOUND device goes through the driver's remove path (device
  # lock + usage count) — gated like the other driver-path ops; removing an
  # already-unbound device is lock-free and proceeds even with stale holders
  if [[ "$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null)" == */drivers/nvidia ]] \
      && ! holders_gate "tier 4 remove (bound device)"; then
    return 1
  fi
  local remove_ok=0
  # The kernel parses this write with kstrtoul and requires exactly "1" — the
  # old BDF write returned -EINVAL on every attempt, so remove never ran and
  # the wedged-below-driver "non-zero usage count" signature could never fire.
  if run_deadline "$TIMEOUT_SYSFS" "remove $gpu_pci" -- \
      bash -c "echo 1 > '/sys/bus/pci/devices/$gpu_pci/remove'"; then
    remove_ok=1
  fi
  if (( ! remove_ok )) && [[ "$allow_verdict" != "--no-verdict" ]] && gpu_wedged_below_driver; then
    finish_wedged "tier4-remove"
  fi
  sleep 1
  run_deadline "$TIMEOUT_SYSFS" "PCI rescan" -- \
    bash -c "echo 1 > '/sys/bus/pci/rescan'" || true
  sleep 3
  if [[ ! -e "/sys/bus/pci/devices/$gpu_pci" ]]; then
    echo "  device did not reappear"
    return 1
  fi
  if [[ "$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null)" != */drivers/nvidia && -d "$DRV_DIR" ]]; then
    run_deadline "$TIMEOUT_SYSFS" "bind $gpu_pci" -- \
      bash -c "echo '$gpu_pci' > '$DRV_DIR/bind'" || true
    sleep 2
  fi
  IDX="$(pci_to_index || true)"
  if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then return 0; fi
  echo "  device back but not healthy"
  return 1
}

tier5_module_reload() {
  echo "=== Tier 5: full nvidia module reload (hits every GPU on the host) ==="
  TIER5_REBUILT=0
  if (( ! FORCE_RELOAD )) && gpu_wedged_below_driver; then
    echo "  skipped: modules are pinned by the wedged GPU (unload provably fails)"
    return 2
  fi
  local -a removed=()
  local m r nvidia_unloaded=0
  # rmmod, not `modprobe -r`: same cascade hazard as unload_client_modules —
  # removing uvm first would cascade nvidia away and shuffle the removal set.
  for m in nvidia_peermem nvidia_uvm nvidia_drm nvidia_modeset nvidia; do
    lsmod | grep -q "^${m} " || continue
    if run_deadline "$TIMEOUT_MOD" "rmmod $m" -- rmmod "$m"; then
      removed+=("$m")
      UNLOADED_CLIENTS+=("$m")
      [[ "$m" == "nvidia" ]] && nvidia_unloaded=1
    else
      echo "  unload $m failed (still in use)"
    fi
  done
  sleep 2
  if (( ${#removed[@]} == 0 )); then
    echo "  nothing could be unloaded"
    return 1
  fi
  if (( ! nvidia_unloaded )); then
    echo "  reload skipped: nvidia is still in use (other GPUs' clients or a stuck writer) — the module stack was not rebuilt"
  fi
  # modprobe pulls dependencies itself, so loading nvidia covers the stack
  for m in nvidia nvidia_modeset nvidia_drm nvidia_uvm nvidia_peermem; do
    for r in "${removed[@]}"; do
      if [[ "$r" == "$m" ]]; then
        run_deadline "$TIMEOUT_MOD" "modprobe $m" -- modprobe "$m" \
          || echo "  reload $m failed"
        break
      fi
    done
  done
  sleep 3
  # modprobe nvidia_uvm pulls nvidia back as a dependency, but if only nvidia
  # itself was unloaded nothing else re-registers the PCI driver — ensure the
  # driver dir exists before judging health.
  if [[ ! -d "$DRV_DIR" ]]; then
    run_deadline "$TIMEOUT_MOD" "modprobe nvidia" -- modprobe nvidia || true
  fi
  IDX="$(pci_to_index || true)"
  if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then
    # A healthy GPU after a failed nvidia unload is NOT a rebuilt stack: the
    # caller must not label it tier5/tier5-raw* (those skip the global purge).
    (( nvidia_unloaded )) && TIER5_REBUILT=1
    return 0
  fi
  if (( nvidia_unloaded )); then
    echo "  modules reloaded but GPU not healthy"
  else
    echo "  GPU not healthy and the module stack was not rebuilt (nvidia in use)"
  fi
  return 1
}

# Tier 6: slot power cycle — pure ACPI path that never touches the nvidia
# driver, so it still works when every sysfs write blocks on the driver's
# device lock (the recovery-path self-lock case). Skips gracefully when the
# platform does not expose slot power control.
tier6_slot_power() {
  echo "=== Tier 6: PCIe slot power cycle (ACPI — bypasses the nvidia driver entirely) ==="
  local slot="" d addr
  for d in /sys/bus/pci/slots/*/; do
    [[ -d "$d" ]] || continue
    addr="$(cat "${d}address" 2>/dev/null || true)"
    if [[ "$addr" == "$gpu_pci_short" || "$addr" == "$gpu_pci" ]] && [[ -w "${d}power" ]]; then
      slot="${d%/}"
      break
    fi
  done
  if [[ -z "$slot" ]]; then
    echo "  skipped: no ACPI slot with writable power for $gpu_pci (/sys/bus/pci/slots)"
    return 1
  fi
  echo "  slot: $slot — cutting power (hardware state is lost, driver lock chains break)"
  if ! run_deadline 15 "slot power off" -- bash -c "echo 0 > '$slot/power'"; then
    echo "  power-off write failed/blocked"
    return 1
  fi
  sleep 2
  run_deadline 15 "slot power on" -- bash -c "echo 1 > '$slot/power'" || true
  sleep 2
  run_deadline "$TIMEOUT_SYSFS" "PCI rescan" -- bash -c "echo 1 > '/sys/bus/pci/rescan'" || true
  sleep 3
  if [[ ! -e "/sys/bus/pci/devices/$gpu_pci" ]]; then
    echo "  device did not reappear after slot power cycle"
    return 1
  fi
  if [[ "$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null)" != */drivers/nvidia && -d "$DRV_DIR" ]]; then
    run_deadline "$TIMEOUT_SYSFS" "bind $gpu_pci" -- \
      bash -c "echo '$gpu_pci' > '$DRV_DIR/bind'" || true
    sleep 2
  fi
  IDX="$(pci_to_index || true)"
  if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then return 0; fi
  echo "  device back but not healthy"
  return 1
}

# Tier 6b: RTD3-class power cycle — the Linux equivalent of the Windows-laptop
# "Runtime D3" recovery (D3cold cuts the rails; everything outside the
# always-on/AON domain dies, which is exactly what clears wedge state that
# FLR/SBR cannot reach). Two routes, tried in order:
#   6b-1  the nvidia driver's own runtime PM (NVreg_DynamicPowerManagement,
#         /proc/driver/nvidia/params): idle + power/control=auto ->
#         runtime_status=suspended -> D3cold via the platform's ACPI _PR3.
#         No unbind needed. NOTE: the same cycle wipes volatile unlock state
#         (nv-uefi-unlocker issue #9 — D3cold is what kills the unlock after
#         handoff) — re-apply the unlock afterwards.
#   6b-2  vfio-pci runtime PM (kernel >= 5.19): release the device from
#         nvidia first, then let vfio-pci park it. Works even when the nvidia
#         suspend path refuses; still needs the driver to release the device,
#         so the self-lock class remains Tier 6a / IPMI territory.
# Without ACPI _PR3 (most desktops/servers) both routes stop at D3hot — the
# D3hot -> D0 transition is still one more internal reset vector.
tier6b_rtd3() {
  echo "=== Tier 6b: RTD3-class power cycle ==="
  [[ -e "/sys/bus/pci/devices/$gpu_pci" ]] || { echo "  device absent from the bus"; return 1; }
  refresh_diagnosis
  if diag_has "HOST_DRIVER_DRAIN_STUCK"; then
    echo "  skipped: $DIAG_STUCK_WRITERS D-state writer(s) hold the device lock (self-lock)"
    return 1
  fi
  if tier6b_nvidia_rtd3; then return 0; fi
  echo "  nvidia runtime-PM route unavailable or refused — trying vfio-pci"
  tier6b_vfio_rtd3
}

tier6b_nvidia_rtd3() {
  local pctl="/sys/bus/pci/devices/$gpu_pci/power"
  [[ -w "$pctl/control" ]] || { echo "  6b-1 skipped: no power/control on $gpu_pci"; return 1; }
  if [[ "$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null)" != */drivers/nvidia ]]; then
    echo "  6b-1 skipped: device not bound to nvidia (runtime suspend is a driver path)"
    return 1
  fi
  if ! holders_gate "tier 6b-1 (nvidia runtime suspend)"; then return 1; fi
  local dpm val
  dpm="$(grep -E '^DynamicPowerManagement:' /proc/driver/nvidia/params 2>/dev/null | head -n1 || true)"
  val="${dpm##*: }"
  if [[ -z "$val" ]]; then
    echo "  6b-1 skipped: /proc/driver/nvidia/params absent (driver not loaded)"
    return 1
  fi
  echo "  DPM: $dpm"
  if [[ "$val" == "0x00" || "$val" == "0x0" || "$val" == "0" ]]; then
    echo "  6b-1 skipped: NVreg_DynamicPowerManagement=$val (RTD3 disabled — see disable-rtd3.sh)"
    return 1
  fi
  # deadline-guarded writes: a wedged suspend path can hang the writer, and a
  # writer stuck in "suspending" holds the runtime-PM lock for the resume too
  run_deadline 10 "power/control -> auto" -- bash -c "echo auto > '$pctl/control'" 2>/dev/null || true
  local waited=0 suspended=0
  while (( waited < 25 )); do
    if [[ "$(cat "$pctl/runtime_status" 2>/dev/null)" == "suspended" ]]; then
      suspended=1
      break
    fi
    sleep 1
    waited=$((waited + 1))
  done
  if (( ! suspended )); then
    echo "  device did not auto-suspend in 25s (runtime_status: $(cat "$pctl/runtime_status" 2>/dev/null || echo '?'))"
    run_deadline 10 "power/control -> on" -- bash -c "echo on > '$pctl/control'" 2>/dev/null || true
    return 1
  fi
  # Do NOT poke config space to distinguish D3cold from D3hot: any config
  # access on a runtime-suspended PCI device auto-resumes it (kernel
  # pm_runtime_get_sync in the config reader) and defeats the cycle.
  echo "  runtime-suspended after ${waited}s — D3cold (rails cut) if ACPI _PR3 backs the device, else D3hot"
  run_deadline 10 "power/control -> on" -- bash -c "echo on > '$pctl/control'" 2>/dev/null || true
  local w2=0
  while (( w2 < 15 )); do
    [[ "$(cat "$pctl/runtime_status" 2>/dev/null)" == "active" ]] && break
    sleep 1
    w2=$((w2 + 1))
  done
  sleep 3   # adapter re-init + GSP boot
  IDX="$(pci_to_index || true)"
  if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then return 0; fi
  echo "  resumed but not healthy"
  return 1
}

tier6b_vfio_rtd3() {
  if [[ "$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null)" == */drivers/nvidia ]]; then
    if ! holders_gate "tier 6b-2 unbind"; then return 1; fi
    local rc=0
    run_deadline "$TIMEOUT_SYSFS" "unbind $gpu_pci" -- \
      bash -c "echo '$gpu_pci' > '$DRV_DIR/unbind'" || rc=$?
    if (( rc != 0 )); then
      echo "  unbind did not complete ($rc) — RTD3 route needs the driver to release the device"
      return 1
    fi
    echo "  unbound"
  fi
  if ! run_deadline "$TIMEOUT_MOD" "modprobe vfio_pci" -- modprobe vfio_pci; then
    echo "  skipped: vfio_pci unavailable on this kernel"
    return 1
  fi
  local cur
  cur="$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null || true)"
  if [[ -n "$cur" ]]; then
    echo "  releasing current driver ($(basename "$cur"))"
    run_deadline "$TIMEOUT_SYSFS" "unbind from $(basename "$cur")" -- \
      bash -c "echo '$gpu_pci' > '$cur/unbind'" || true
  fi
  if ! run_deadline "$TIMEOUT_SYSFS" "bind $gpu_pci to vfio-pci" -- \
      bash -c "echo '$gpu_pci' > '/sys/bus/pci/drivers/vfio-pci/bind'"; then
    echo "  vfio-pci bind refused"
    return 1
  fi
  local pctl="/sys/bus/pci/devices/$gpu_pci/power"
  run_deadline 10 "power/control -> auto" -- bash -c "echo auto > '$pctl/control'" 2>/dev/null || true
  local waited=0 suspended=0
  while (( waited < 25 )); do
    if [[ "$(cat "$pctl/runtime_status" 2>/dev/null)" == "suspended" ]]; then
      suspended=1
      break
    fi
    sleep 1
    waited=$((waited + 1))
  done
  if (( suspended )); then
    echo "  runtime-suspended after ${waited}s — D3cold when ACPI _PR3 backs the device, else D3hot"
  else
    echo "  device did not auto-suspend (runtime_status: $(cat "$pctl/runtime_status" 2>/dev/null || echo '?')) — cycling anyway"
  fi
  run_deadline 10 "power/control -> on" -- bash -c "echo on > '$pctl/control'" 2>/dev/null || true
  sleep 2
  run_deadline "$TIMEOUT_SYSFS" "unbind $gpu_pci from vfio-pci" -- \
    bash -c "echo '$gpu_pci' > '/sys/bus/pci/drivers/vfio-pci/unbind'" || true
  sleep 1
  run_deadline "$TIMEOUT_SYSFS" "PCI rescan" -- bash -c "echo 1 > '/sys/bus/pci/rescan'" || true
  sleep 3
  if [[ ! -e "/sys/bus/pci/devices/$gpu_pci" ]]; then
    echo "  device did not reappear after RTD3 cycle"
    return 1
  fi
  if [[ "$(readlink "/sys/bus/pci/devices/$gpu_pci/driver" 2>/dev/null)" != */drivers/nvidia && -d "$DRV_DIR" ]]; then
    run_deadline "$TIMEOUT_SYSFS" "bind $gpu_pci" -- \
      bash -c "echo '$gpu_pci' > '$DRV_DIR/bind'" || true
    sleep 2
  fi
  IDX="$(pci_to_index || true)"
  if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then return 0; fi
  echo "  device back but not healthy"
  return 1
}

# ---- last resort: raw FLR behind the device lock -----------------------------
# When a D-state sysfs writer holds the PCI device lock, every kernel reset
# path (sysfs reset, unbind, remove) queues behind it. The one action userspace
# can still take is to write the PCIe Function Level Reset bit directly through
# config space: pci_user_write_config_* does not take device_lock. The driver is
# left desynchronized by design and MUST be reloaded afterwards — the point is
# only to give a client stuck in an ioctl the chance to return with an error,
# release its /dev/nvidiaN fd and let the forced module reload proceed.
# Attempted at exactly one place: the give-up point, after the ladder, slot
# power and RTD3 have all failed, and only when a D-lock is diagnosed. Worst
# case remains the existing reboot verdict.
dlock_detected() {
  refresh_diagnosis
  diag_has "HOST_DRIVER_DRAIN_STUCK" && return 0
  (( HOLD_KILL_FAILED )) && return 0
  [[ -n "$(gpu_node_holders)" ]] && holder_dstate && return 0
  return 1
}

raw_flr_deliver() { # 0 = FLR bit cleared within the timeout
  local devcap="" devsta="" orig="" newhex rc waited=0 mode
  RAW_FLR_STAGE=""
  command -v setpci >/dev/null 2>&1 || {
    RAW_FLR_STAGE="no-setpci"
    echo "  raw FLR: setpci not installed (pciutils) — cannot bypass the lock"
    return 1
  }
  [[ -e "/sys/bus/pci/devices/$gpu_pci" ]] || {
    RAW_FLR_STAGE="no-device"
    echo "  raw FLR: device is not on the bus"
    return 1
  }
  # Respect the kernel's quirk/reset-method verdict when readable.
  mode="$(cat "/sys/bus/pci/devices/$gpu_pci/reset_method" 2>/dev/null || true)"
  if [[ -n "$mode" && "$mode" != *flr* ]]; then
    RAW_FLR_STAGE="reset-method"
    echo "  raw FLR: kernel does not list 'flr' for this device (supported: ${mode//$'\n'/ }) — skipped"
    return 1
  fi
  capture_output "$TIMEOUT_SYSFS" devcap "setpci read DEVCAP" -- \
    setpci -s "$gpu_pci" CAP_EXP+4.l
  rc=$?
  if (( rc != 0 )) || [[ ! "$devcap" =~ ^[0-9a-fA-F]{1,8}$ ]] \
      || [[ "${devcap,,}" == "ffffffff" ]]; then
    RAW_FLR_STAGE="devcap-read"
    echo "  raw FLR: cannot read PCIe Device Capabilities"
    return 1
  fi
  if (( (16#$devcap & 0x10000000) == 0 )); then
    RAW_FLR_STAGE="no-cap"
    echo "  raw FLR: device does not advertise Function Level Reset — skipped"
    return 1
  fi
  # Best effort: wait up to 2s for Transactions Pending to clear (the spec
  # wants that before FLR; this path only runs because the kernel's own reset
  # is lock-blocked, so proceeding anyway is the point).
  capture_output "$TIMEOUT_SYSFS" devsta "setpci read DEVSTA" -- \
    setpci -s "$gpu_pci" CAP_EXP+a.w
  while [[ "$devsta" =~ ^[0-9a-fA-F]+$ ]] && (( (16#$devsta & 0x20) != 0 )) \
      && (( waited < 2 )); do
    sleep 1
    waited=$((waited + 1))
    capture_output "$TIMEOUT_SYSFS" devsta "setpci read DEVSTA" -- \
      setpci -s "$gpu_pci" CAP_EXP+a.w
  done
  if [[ "$devsta" =~ ^[0-9a-fA-F]+$ ]] && (( (16#$devsta & 0x20) != 0 )); then
    echo "  raw FLR: Transactions Pending still set after 2s — proceeding anyway (DMA/P2P traffic may be lost)" 1>&2
  fi
  capture_output "$TIMEOUT_SYSFS" orig "setpci read DEVCTL" -- \
    setpci -s "$gpu_pci" CAP_EXP+8.w
  rc=$?
  if (( rc != 0 )) || [[ ! "$orig" =~ ^[0-9a-fA-F]{1,4}$ ]] \
      || [[ "${orig,,}" == "ffff" ]]; then
    RAW_FLR_STAGE="devctl-read"
    echo "  raw FLR: cannot read PCIe Device Control"
    return 1
  fi
  newhex="$(printf '%x' "$((16#$orig | 0x8000))")"
  echo "  raw FLR: writing Initiate FLR (bypasses device_lock — the PCI core is not told)"
  if ! run_deadline "$TIMEOUT_SYSFS" "setpci FLR initiate" -- \
      setpci -s "$gpu_pci" "CAP_EXP+8.w=$newhex"; then
    RAW_FLR_STAGE="write-failed"
    echo "  raw FLR: config-space write failed/timed out (pci_cfg_access_lock held?) — the write may still land; restoring Device Control"
    # If the abandoned writer lands later, bit 15 would otherwise stay set
    # until the next FLR. Self-clearing in practice, but restore anyway.
    run_deadline "$TIMEOUT_SYSFS" "setpci restore DEVCTL" -- \
      setpci -s "$gpu_pci" "CAP_EXP+8.w=$(printf '%x' "$((16#$orig))")" || true
    return 1
  fi
  sleep 1
  waited=0
  while (( waited < 5 )); do
    capture_output "$TIMEOUT_SYSFS" devsta "setpci poll FLR" -- \
      setpci -s "$gpu_pci" CAP_EXP+8.w
    if [[ "$devsta" =~ ^[0-9a-fA-F]+$ ]] && (( (16#$devsta & 0x8000) == 0 )); then
      RAW_FLR_STAGE="delivered"
      echo "  raw FLR: completed (FLR bit cleared)"
      run_deadline "$TIMEOUT_SYSFS" "setpci restore DEVCTL" -- \
        setpci -s "$gpu_pci" "CAP_EXP+8.w=$(printf '%x' "$((16#$orig))")" || true
      return 0
    fi
    sleep 1
    waited=$((waited + 1))
  done
  RAW_FLR_STAGE="no-complete"
  echo "  raw FLR: FLR bit did not clear within 5s (write accepted, completion not seen)"
  run_deadline "$TIMEOUT_SYSFS" "setpci restore DEVCTL" -- \
    setpci -s "$gpu_pci" "CAP_EXP+8.w=$(printf '%x' "$((16#$orig))")" || true
  return 1
}

# Common tail of both raw-reset rescues: wait for the stuck clients to drain,
# then finish the job. The raw reset frees the device lock but does not rebuild
# driver state, so retry the least-invasive paths first:
#   1. tier 3 (targeted unbind/bind) — no global module operation;
#   2. tier 4 (remove/rescan) — no rmmod, re-enumerates one device;
#   3. full module-stack reload — host-global, fails on a busy multi-GPU node.
# Live 2026-12-05: the raw FLR completed and drained, but the global reload
# could not unload nvidia (three other GPUs in use), while tier 4 had been
# skipped by HOLDGATE earlier; the next run recovered through tier 4. Retrying
# the per-device tiers here, with the lock known free, closes that gap.
# $1 = holder pids captured before the reset, $2 = reset label.
raw_rescue_drain_reload() {
  local pids="$1" label="$2" pid alive=0 waiting=0
  [[ -n "$pids" ]] && echo "  clients pinning the node before the reset: $pids"
  if (( TIMEOUT_RAW_DRAIN == 0 )); then
    echo "  client drain wait disabled (--raw-drain 0) — retrying the per-device tiers immediately"
  else
    echo "  waiting up to ${TIMEOUT_RAW_DRAIN}s for the stuck clients to drain (fd / usage count; --raw-drain SEC to adjust)"
  fi
  while (( waiting < TIMEOUT_RAW_DRAIN )); do
    alive=0
    for pid in $pids; do
      kill -0 "$pid" 2>/dev/null && alive=1
    done
    [[ -n "$(gpu_node_holders)" ]] && alive=1
    refresh_diagnosis >/dev/null 2>&1
    (( DIAG_STUCK_WRITERS > 0 )) && alive=1
    if (( ! alive )); then
      echo "  clients drained after ${waiting}s; device lock free"
      break
    fi
    (( waiting % 15 == 0 )) \
      && echo "  ... still waiting (${waiting}s): holders=${pids:-none} stuck_writers=$DIAG_STUCK_WRITERS"
    sleep 5
    waiting=$((waiting + 5))
  done
  if (( alive )); then
    RAW_RESULT="stuck"
    echo "  clients did not drain within ${TIMEOUT_RAW_DRAIN}s — the raw ${label} did not unblock the ioctl"
    echo "  (--raw-drain SECONDS shortens this wait; 0 skips it — the retry tiers then fail fast instead)"
    return 1
  fi
  RAW_TIER=""
  echo "  retrying the per-device tiers the D-lock had skipped (no global module operation)"
  if tier3_flr_rebind; then
    RAW_TIER="tier3-raw${label,,}"
    RAW_RESULT="tier3"
    echo "  recovered via $RAW_TIER (targeted rebind, no global module rebuild)"
    return 0
  fi
  if tier4_remove_rescan --no-verdict; then
    RAW_TIER="tier4-raw${label,,}"
    RAW_RESULT="tier4"
    echo "  recovered via $RAW_TIER (remove/rescan, no global module rebuild)"
    return 0
  fi
  echo "  per-device retries did not restore the GPU — trying the full module-stack reload"
  FORCE_RELOAD=1
  if tier5_module_reload; then
    FORCE_RELOAD=0
    if (( TIER5_REBUILT )); then
      RAW_TIER="tier5-raw${label,,}"
      RAW_RESULT="reload"
    else
      # GPU healthy but nvidia was never unloaded: the stack was NOT rebuilt.
      # The -unrebuilt label is deliberately absent from the purge-skip lists,
      # so the parent still attempts the one global purge (or the single-card
      # finish path does) and the residue risk stays visible.
      RAW_TIER="tier5-raw${label,,}-unrebuilt"
      RAW_RESULT="reset-only"
    fi
    return 0
  fi
  FORCE_RELOAD=0
  RAW_RESULT="reload-failed"
  echo "  forced reload after the raw ${label} did not restore the GPU"
  return 1
}

raw_flr_rescue() { # last resort: deliver FLR, wait for drain, rebuild the device
  local pids
  echo "=== Last resort: raw FLR + driver rebuild (device-lock bypass) ==="
  RAW_TIER=""
  RAW_RESULT=""
  pids="$(gpu_node_holders | tr '\n' ' ')"
  raw_flr_deliver || return 1
  raw_rescue_drain_reload "$pids" "FLR"
}

# ---- deeper last resort: raw SBR ----------------------------------------------
# SBR triggers a bridge downstream secondary-bus reset. That is not a slot
# power cycle and does not clear GPU-internal firmware, power-domain or
# board-level state; it only reaches states a function-level FLR cannot.
# It is gated by topology and the kernel's own reset policy, never by hope:
#   A (default): the target is the ONLY device on its bus. The bus number is
#      parsed from the BDF (endpoints have no bus_number sysfs attribute) and
#      compared with the upstream bridge's secondary_bus_number. The kernel
#      must also list "bus" in reset_method: that probe covers NO_BUS_RESET
#      and other quirks that are not visible in sysfs, so sole-device topology
#      alone is not enough to override the kernel's policy.
#   B (--raw-sbr-siblings): the bus carries this card's own other functions
#      (audio/USB). The kernel refuses that by design; we accept the override
#      because those functions are out of scope. Their drivers are unbound
#      best-effort BEFORE the reset (so they are not surprise-reset), but a
#      stuck unbind NEVER blocks the SBR — it is skipped and the reset proceeds;
#      the end goal is the GPU core function, everything is re-probed after.
# A different slot on the bus (another card, NVMe, switch endpoint) is always
# refused: that is the line the kernel itself draws.
sbr_topology_check() {
  local syspath parent bridge secbus tbus tbus_hex slot d bdf rm
  SBR_BRIDGE=""
  SBR_SIBLINGS=()
  syspath="$(readlink -f "/sys/bus/pci/devices/$gpu_pci" 2>/dev/null)" || return 1
  parent="$(dirname "$syspath")"
  if [[ ! -r "$parent/secondary_bus_number" ]]; then
    echo "  raw SBR: no upstream bridge (target on the root bus?) — skipped"
    return 1
  fi
  bridge="${parent##*/}"
  [[ "$bridge" =~ ^[0-9a-f]{4}:[0-9a-f]{2}:[0-9a-f]{2}\.[0-9a-f]$ ]] || {
    echo "  raw SBR: upstream '$bridge' is not a PCI bridge — skipped"
    return 1
  }
  secbus="$(cat "$parent/secondary_bus_number" 2>/dev/null || true)"
  # Parse the bus id from the BDF itself: /sys/bus/pci/devices/<bdf> has no
  # bus_number file for endpoints (only bridges expose secondary/subordinate
  # bus numbers). This is the bug that made raw SBR unreachable on real
  # hardware (live 2026-12-05: bridge 82 vs target bus "").
  tbus_hex="${gpu_pci#*:}"
  tbus_hex="${tbus_hex%%:*}"
  if [[ ! "$tbus_hex" =~ ^[0-9a-fA-F]{2}$ ]] || [[ ! "$secbus" =~ ^[0-9]+$ ]]; then
    echo "  raw SBR: cannot derive the target bus (BDF '$gpu_pci', bridge secondary '$secbus') — skipped"
    return 1
  fi
  tbus=$((16#$tbus_hex))
  if (( 10#$secbus != tbus )); then
    echo "  raw SBR: bridge secondary bus ($secbus) != target bus $tbus (from BDF) — skipped"
    return 1
  fi
  slot="${gpu_pci%.*}"
  for d in "$parent"/*/; do
    [[ -e "$d/vendor" ]] || continue
    bdf="${d%/}"
    bdf="${bdf##*/}"
    if [[ "${bdf%.*}" != "$slot" ]]; then
      echo "  raw SBR: bus $secbus also carries another slot ($bdf) — refusing (kernel's own line)"
      return 1
    fi
    [[ "$bdf" == "$gpu_pci" ]] || SBR_SIBLINGS+=("$bdf")
  done
  if (( ${#SBR_SIBLINGS[@]} == 0 )); then
    rm="$(cat "/sys/bus/pci/devices/$gpu_pci/reset_method" 2>/dev/null || true)"
    if [[ -z "$rm" || " ${rm//$'\n'/ } " != *" bus "* ]]; then
      echo "  raw SBR: kernel does not list 'bus' in reset_method (${rm:-unreadable}) — strict mode refused (kernel policy/quirk; same-card siblings use --raw-sbr-siblings)"
      return 1
    fi
    echo "  raw SBR: strict topology OK (bridge $bridge, bus $tbus, only $gpu_pci; reset_method: ${rm//$'\n'/ })"
  else
    if (( ! RAW_SBR_SIBLINGS )); then
      echo "  raw SBR: same-card siblings present (${SBR_SIBLINGS[*]}) — pass --raw-sbr-siblings to allow"
      return 1
    fi
    echo "  raw SBR: same-card topology OK (bridge $bridge, bus $tbus; siblings: ${SBR_SIBLINGS[*]})"
  fi
  SBR_BRIDGE="$bridge"
  return 0
}

# Best-effort quiesce of the card's other functions. A stuck unbind is logged
# and skipped on purpose: it must not block the one reset that can still reach
# the GPU. Those functions then take a surprise reset; that is accepted here.
sbr_quiesce_siblings() {
  local bdf drv rc
  SBR_UNBOUND=()
  SBR_SIBLING_UNBIND_FAILED=0
  SBR_SIBLING_REBIND_FAILED=0
  (( ${#SBR_SIBLINGS[@]} )) || return 0
  echo "  raw SBR: quiescing same-card sibling functions (best effort)"
  for bdf in "${SBR_SIBLINGS[@]}"; do
    drv="$(basename "$(readlink "/sys/bus/pci/devices/$bdf/driver" 2>/dev/null)" 2>/dev/null || true)"
    if [[ -z "$drv" ]]; then
      echo "    $bdf: no driver — nothing to unbind"
      continue
    fi
    rc=0
    run_deadline "$TIMEOUT_SYSFS" "unbind sibling $bdf ($drv)" -- \
      bash -c "echo '$bdf' > '/sys/bus/pci/drivers/$drv/unbind'" || rc=$?
    if (( rc == 0 )); then
      echo "    $bdf: unbound from $drv (will rebind after SBR)"
      SBR_UNBOUND+=("$bdf $drv")
    else
      SBR_SIBLING_UNBIND_FAILED=1
      echo "    $bdf: unbind from $drv failed/timeout (rc=$rc) — continuing anyway (surprise reset accepted)"
    fi
  done
  return 0
}

sbr_restore_siblings() {
  local entry bdf drv rc fail=0
  (( ${#SBR_UNBOUND[@]} )) || return 0
  for entry in "${SBR_UNBOUND[@]}"; do
    bdf="${entry%% *}"
    drv="${entry#* }"
    rc=0
    run_deadline "$TIMEOUT_SYSFS" "rebind sibling $bdf ($drv)" -- \
      bash -c "echo '$bdf' > '/sys/bus/pci/drivers/$drv/bind'" || rc=$?
    if (( rc == 0 )); then
      echo "    $bdf: rebound to $drv"
    else
      SBR_SIBLING_REBIND_FAILED=1
      echo "    $bdf: rebind to $drv failed (rc=$rc) — load it manually if that function is needed"
      fail=1
    fi
  done
  SBR_UNBOUND=()
  return "$fail"
}

# Clear Secondary Bus Reset on $SBR_BRIDGE and prove the final state. Fresh-read
# RMW: only bit 6 is touched, and every write is verified by reading back. This
# must run after ANY assert attempt, including a timed-out one — run_deadline
# does not cancel the underlying config write, so the assert may still land.
#
# If the assert writer survived the grace period (SBR_WRITER_ALIVE), one
# bit6==0 read is NOT proof: the writer can set bit 6 later, after this script
# exits. In that case keep observing; if it is still alive at the end, report
# reset-state-unknown instead of pretending deassert is safe.
# $1 = last known Bridge Control value (fallback when the read fails).
sbr_deassert_best_effort() {
  local fallback="${1:-0}" cur="" v tries=0
  SBR_DEASSERT_UNKNOWN=0
  while (( tries < 5 )); do
    tries=$((tries + 1))
    capture_output "$TIMEOUT_SYSFS" cur "setpci read BRIDGE_CONTROL (verify)" -- \
      setpci -s "$SBR_BRIDGE" 3e.w
    if [[ "$cur" =~ ^[0-9a-fA-F]{1,4}$ ]]; then
      if (( (16#$cur & 0x40) == 0 )); then
        if (( SBR_WRITER_ALIVE )) && kill -0 "$SBR_ASSERT_WRITER_PID" 2>/dev/null; then
          echo "  raw SBR: bit 6 reads clear but the abandoned assert writer (pid $SBR_ASSERT_WRITER_PID) is still alive — waiting for it to settle"
          sleep 1
          continue
        fi
        (( tries > 1 )) && echo "  raw SBR: Secondary Bus Reset cleared (verified, attempt $tries)"
        return 0
      fi
      SBR_ASSERT_SEEN=1
      v="$(printf '%x' "$((16#$cur & ~0x40))")"
    else
      v="$(printf '%x' "$((16#$fallback & ~0x40))")"
    fi
    run_deadline "$TIMEOUT_SYSFS" "setpci SBR deassert" -- \
      setpci -s "$SBR_BRIDGE" "3e.w=$v" || true
    sleep 1
  done
  if (( SBR_WRITER_ALIVE )) && kill -0 "$SBR_ASSERT_WRITER_PID" 2>/dev/null; then
    SBR_DEASSERT_UNKNOWN=1
    echo "  raw SBR: WARNING — abandoned assert writer (pid $SBR_ASSERT_WRITER_PID) is still alive; the final bus state is UNKNOWN and SBR may land after this script exits. Reboot or verify the bridge manually."
    return 1
  fi
  # The writer is gone: one final read is the final state.
  capture_output "$TIMEOUT_SYSFS" cur "setpci read BRIDGE_CONTROL (final)" -- \
    setpci -s "$SBR_BRIDGE" 3e.w
  if [[ "$cur" =~ ^[0-9a-fA-F]{1,4}$ ]] && (( (16#$cur & 0x40) == 0 )); then
    echo "  raw SBR: Secondary Bus Reset cleared (verified after the retry loop)"
    return 0
  fi
  if [[ "$cur" =~ ^[0-9a-fA-F]{1,4}$ ]]; then
    echo "  raw SBR: WARNING — Secondary Bus Reset is still asserted on $SBR_BRIDGE (bit 6 could not be cleared; slot held in reset; reboot required)"
  else
    echo "  raw SBR: WARNING — could not read Bridge Control to verify deassert; the final bus state is UNKNOWN (reboot or verify manually)"
  fi
  return 1
}

raw_sbr_deliver() { # 0 = SBR delivered and the target came back on the bus
  local orig newhex v rc waited=0 assert_rc=0 pid grace=0
  RAW_SBR_STAGE=""
  SBR_ASSERT_SEEN=0
  SBR_ASSERT_WRITER_PID=""
  SBR_WRITER_ALIVE=0
  SBR_DEASSERT_UNKNOWN=0
  SBR_SIBLING_UNBIND_FAILED=0
  SBR_SIBLING_REBIND_FAILED=0
  command -v setpci >/dev/null 2>&1 || {
    RAW_SBR_STAGE="no-setpci"
    echo "  raw SBR: setpci not installed (pciutils)"
    return 1
  }
  [[ -e "/sys/bus/pci/devices/$gpu_pci" ]] || {
    RAW_SBR_STAGE="no-device"
    echo "  raw SBR: device is not on the bus"
    return 1
  }
  sbr_topology_check || {
    RAW_SBR_STAGE="topology"
    return 1
  }
  sbr_quiesce_siblings
  capture_output "$TIMEOUT_SYSFS" orig "setpci read BRIDGE_CONTROL" -- \
    setpci -s "$SBR_BRIDGE" 3e.w
  rc=$?
  if (( rc != 0 )) || [[ ! "$orig" =~ ^[0-9a-fA-F]{1,4}$ ]] \
      || [[ "${orig,,}" == "ffff" ]]; then
    RAW_SBR_STAGE="bridge-read"
    echo "  raw SBR: cannot read the upstream bridge's Bridge Control"
    sbr_restore_siblings || true
    return 1
  fi
  newhex="$(printf '%x' "$((16#$orig | 0x40))")"   # bit 6 = Secondary Bus Reset
  echo "  raw SBR: asserting Secondary Bus Reset on $SBR_BRIDGE (bridge downstream bus reset; bypasses device_lock)"
  run_deadline "$TIMEOUT_SYSFS" "setpci SBR assert" -- \
    setpci -s "$SBR_BRIDGE" "3e.w=$newhex" || assert_rc=$?
  if (( assert_rc != 0 )); then
    RAW_SBR_STAGE="assert-failed"
    echo "  raw SBR: config-space write failed/timed out (pci_cfg_access_lock held?) — forcing deassert anyway (the write may still land)"
    # Give the abandoned assert writer a bounded grace period. It may be
    # waiting on pci_cfg_access_lock; once it lands, our deassert can clear it.
    pid="${LAST_DEADLINE_PID:-}"
    if [[ "$pid" =~ ^[0-9]+$ ]] && kill -0 "$pid" 2>/dev/null; then
      echo "  raw SBR: waiting up to 5s for the abandoned assert writer (pid $pid)"
      while (( grace < 5 )) && kill -0 "$pid" 2>/dev/null; do
        sleep 1
        grace=$((grace + 1))
      done
      if kill -0 "$pid" 2>/dev/null; then
        # A shell deadline is not a cancellation: the kernel-side write can
        # still land later. Do not let a transient bit6==0 read masquerade as
        # a safe final state. (Killing is futile for a D-state writer and
        # would only hide the unknown-state case for a killable one.)
        SBR_WRITER_ALIVE=1
        SBR_ASSERT_WRITER_PID="$pid"
        echo "  raw SBR: abandoned assert writer (pid $pid) survived the grace — final bus state not yet determined"
      fi
    fi
  else
    sleep 1   # spec minimum Trst is 1ms (kernel sleeps 2ms); 1s gives margin
  fi
  # Safety-critical: clear bit 6 and VERIFY it, on every path after the assert
  # attempt. A bus left in reset is worse than the failure we came from.
  if ! sbr_deassert_best_effort "$orig"; then
    if (( SBR_DEASSERT_UNKNOWN )); then
      RAW_SBR_STAGE="reset-state-unknown"
    else
      RAW_SBR_STAGE="deassert-failed"
    fi
    sbr_restore_siblings || true
    return 1
  fi
  if (( ! SBR_ASSERT_SEEN )); then
    # The write may have returned 0 while the bridge never latched bit 6 (or
    # the assert never happened). A readable Vendor ID alone proves nothing:
    # the GPU was online before the attempt.
    RAW_SBR_STAGE="assert-not-seen"
    echo "  raw SBR: bit 6 was never observed set (assert rc=$assert_rc) — not treating this as a delivered SBR"
    sbr_restore_siblings || true
    return 1
  fi
  if (( assert_rc != 0 )); then
    sbr_restore_siblings || true
    echo "  raw SBR: the abandoned assert did land and was cleared — treating the reset as delivered"
  fi
  # The kernel waits 100ms + a speed-dependent window and then polls the
  # target for presence; do the same with the vendor ID.
  echo "  raw SBR: waiting for the target to reappear on the bus"
  while (( waited < 10 )); do
    capture_output "$TIMEOUT_SYSFS" v "setpci read VID" -- \
      setpci -s "$gpu_pci" 0.w
    if [[ "$v" =~ ^[0-9a-fA-F]{1,4}$ ]] && [[ "${v,,}" != "ffff" ]]; then
      echo "  raw SBR: target responded after ${waited}s (vendor 0x${v,,})"
      break
    fi
    sleep 1
    waited=$((waited + 1))
  done
  if (( waited >= 10 )); then
    RAW_SBR_STAGE="no-return"
    echo "  raw SBR: target did not come back within 10s"
    sbr_restore_siblings || true
    return 1
  fi
  RAW_SBR_STAGE="delivered"
  sbr_restore_siblings || true
  return 0
}

raw_sbr_rescue() {
  local pids drc
  echo "=== Deeper last resort: raw SBR + driver rebuild (topology-gated) ==="
  RAW_TIER=""
  RAW_RESULT=""
  pids="$(gpu_node_holders | tr '\n' ' ')"
  raw_sbr_deliver; drc=$?
  if (( SBR_SIBLING_UNBIND_FAILED || SBR_SIBLING_REBIND_FAILED )); then
    # The GPU core is the recovery target (user policy); audio/USB are out of
    # scope, but the residue must be visible and recorded in the ledger.
    echo "  raw SBR: SIBLING RESIDUE — unbind_failed=$SBR_SIBLING_UNBIND_FAILED rebind_failed=$SBR_SIBLING_REBIND_FAILED (audio/USB may need a manual rebind or reboot)"
  fi
  (( drc == 0 )) || return 1
  raw_rescue_drain_reload "$pids" "SBR"
}

# One JSON line per run for the OC-scan fault -> recovery-level dataset.
ledger_append() { # $1 result, $2 tier
  [[ -n "$LEDGER_PATH" ]] || return 0
  local codes="-"
  (( ${#DIAG_CODES[@]} > 0 )) && codes="${DIAG_CODES[*]}"
  printf '{"ts":"%s","bdf":"%s","result":"%s","tier":"%s","diagnosis":"%s","xid154_action":"%s","stuck_writers":%d,"abandoned_writers":%d,"had_holders":%d,"raw_flr":"%s","raw_sbr":"%s","raw_result":"%s","sbr_sibling_residue":%d,"duration_s":%d}\n' \
    "$(date -Is 2>/dev/null || date +%Y-%m-%dT%H:%M:%S)" \
    "$gpu_pci" "$1" "$2" "$codes" \
    "${DIAG_XID154_ACTION:--}" "$DIAG_STUCK_WRITERS" \
    "${#ABANDONED_WRITERS[@]}" "$HAD_HOLDERS" \
    "${RAW_FLR_STAGE:--}" "${RAW_SBR_STAGE:--}" "${RAW_RESULT:--}" \
    "$(( SBR_SIBLING_UNBIND_FAILED || SBR_SIBLING_REBIND_FAILED ))" \
    "$(( SECONDS - START_SECONDS ))" \
    >>"$LEDGER_PATH" 2>/dev/null \
    || echo "  (ledger write to $LEDGER_PATH failed)"
  return 0
}

# Clean-recovery contract, clause 2: the GPU side rebuilds via FLR/SBR/RTD3,
# but the driver's client/resource-server state has exactly ONE rebuild path —
# a full module-stack reload with every fd closed. Skip it and the board
# passes nvidia-smi while carrying residue that detonates the whole stack on
# the first deep query (live 2026-11-21: two "recovered" 3090s, one NVAPI
# read, both cards plus nvidia-smi hard-locked). Purge is default-ON and
# skips itself (with an explicit PARTIAL marking) when any nvidia node is
# still held — rmmod would fail and other GPUs' clients must not be murdered
# as a side effect.
purge_driver_state() { # exit 0 = purge ran (or nothing needed rebuild)
  local m removed=() held=0 n
  for n in /dev/nvidia[0-9]* /dev/nvidiactl /dev/nvidia-uvm /dev/nvidia-modeset; do
    [[ -e "$n" ]] || continue
    if command -v fuser >/dev/null 2>&1 && fuser "$n" >/dev/null 2>&1; then
      echo "  purge skipped: $n still held (pids: $(fuser "$n" 2>/dev/null | tr -s ' '))"
      held=1
    fi
  done
  (( held )) && return 1
  echo "Purging driver-side residue: full module stack reload (rs/client state rebuilt)"
  for m in nvidia_peermem nvidia_uvm nvidia_drm nvidia_modeset nvidia; do
    if lsmod | grep -q "^${m} "; then
      if run_deadline "$TIMEOUT_MOD" "rmmod $m" -- rmmod "$m"; then
        removed+=("$m")
        # If the purge fails halfway (nvidia cannot be unloaded), the callers'
        # restore_client_modules puts the client modules back instead of
        # leaving every GPU without uvm/drm/modeset.
        UNLOADED_CLIENTS+=("$m")
      fi
    fi
  done
  if [[ " ${removed[*]} " != *" nvidia "* ]]; then
    echo "  purge skipped: nvidia itself could not be unloaded (nothing to rebuild)"
    return 1
  fi
  run_deadline "$TIMEOUT_MOD" "modprobe nvidia" -- modprobe nvidia \
    || { echo "  reload failed — residue may remain"; return 1; }
  for m in nvidia_modeset nvidia_drm nvidia_uvm nvidia_peermem; do
    if [[ " ${removed[*]} " == *" $m "* ]]; then
      if ! run_deadline "$TIMEOUT_MOD" "modprobe $m" -- modprobe "$m"; then
        echo "  reload $m failed (finish-path restore will retry)"
      fi
    fi
  done
  sleep 5
  # The core driver state is rebuilt (nvidia was reloaded), but a client
  # module that stays down is a functional hole — nvidia_drm = no DRM/KMS,
  # nvidia_uvm = no CUDA — that the NVML-only post-purge check cannot see.
  # Report it here; the finish paths retry from MODULES_AT_START and downgrade
  # the verdict if it is still missing.
  local missing=()
  for m in "${removed[@]}"; do
    [[ "$m" == "nvidia" ]] && continue
    lsmod | grep -q "^${m} " || missing+=("$m")
  done
  (( ${#missing[@]} )) && echo "  reload incomplete: ${missing[*]} (retried by the finish-path restore)"
  return 0
}

finish_ok() { # $1 = tier label for the ledger
  local tier="${1:-unknown}" purged=0 result="success"
  # Parent orchestration marker: this child actually ran recovery work (the
  # already-healthy short-circuit never reaches finish_ok), and which tier won
  # — an all-tier5 incident already reloaded the module stack, so the parent
  # can skip its global purge.
  if [[ -n "${NVOC_CHILD_WORK_FILE:-}" ]]; then
    echo "$gpu_pci $tier" >>"$NVOC_CHILD_WORK_FILE" 2>/dev/null || true
  fi
  echo
  echo "=== Final state ==="
  refresh_diagnosis
  print_diagnosis
  run_deadline "$TIMEOUT_PROBE" "nvidia-smi (final snapshot)" -- nvidia-smi || true
  if (( PURGE )) && [[ "$tier" != "tier5" ]] \
      && [[ "$tier" != "tier5-rawflr" ]] && [[ "$tier" != "tier5-rawsbr" ]]; then
    if purge_driver_state; then
      purged=1
      restore_client_modules
      IDX="$(pci_to_index || true)"
      if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then
        echo "  post-purge health: OK — driver-side state rebuilt (clean recovery)"
      else
        echo "  post-purge health: FAILED — the board did not survive a driver rebuild:"
        echo "  this 'recovery' was fake (card-side residue that FLR-class resets cannot reach)."
        echo "  Rerun the ladder, power-cycle via IPMI, or reboot."
        result="post-purge-failed"
      fi
    else
      echo "  purge did not run (see the reason above) — driver-side residue may persist."
      echo "  Treat this as PARTIAL: re-verify with a real client (--probe-cmd) before work."
      result="success-residue-risk"
    fi
  fi
  if (( HAD_HOLDERS )) && (( ! purged )); then
    echo "RESIDUE WARNING: this GPU had live clients through the wedge/recovery — the driver's"
    echo "  client/resource-server state may still reference the pre-wedge epoch (live 2026-11-21:"
    echo "  boards that passed nvidia-smi afterwards deadlocked the whole stack on the first"
    echo "  deep query). Re-verify with a real client (--probe-cmd) before work."
  fi
  if [[ -n "${NVOC_CHILD_WORK_FILE:-}" ]]; then
    # Multi-card child: services, client modules and driver state are all
    # HOST-GLOBAL. Do not restore any of them here — the parent restores the
    # run-start snapshot ONCE, after the global purge. Clearing the local
    # bookkeeping keeps the abort-safety EXIT trap out of the way on a normal
    # child exit (on SIGTERM the trap still restores).
    clear_service_bookkeeping
  else
    restore_client_modules
    # The driver stack must end in its run-start shape, not just "NVML works":
    # a missing nvidia_drm means no DRM/KMS while nvidia-smi is green.
    if ! restore_module_set; then
      [[ "$result" == "success" ]] && result="module-restore-incomplete"
    fi
    restore_services
  fi
  ledger_append "$result" "$tier"
  if [[ "$result" == "post-purge-failed" ]]; then
    echo "RECOVERY: INVALID — post-purge re-verification failed; the GPU-side fix did not hold."
    exit 1
  fi
  if [[ "$result" == "module-restore-incomplete" ]]; then
    echo "RECOVERY: PARTIAL — the GPU is healthy, but the nvidia module set is not back to its"
    echo "  pre-run shape (see the missing modules above). Load them manually or reboot."
    exit 1
  fi
  if [[ "$result" == "success-residue-risk" ]]; then
    echo "RECOVERY: SUCCESS (RESIDUE RISK — the driver-state purge did not run)"
    echo "  Re-verify with a real client (--probe-cmd) before work; a deep query can hit"
    echo "  pre-wedge residue that NVML alone cannot see."
    exit 0
  fi
  echo "RECOVERY: SUCCESS"
  exit 0
}

finish_fail() {
  echo
  echo "=== Final state ==="
  echo "Recent NVRM/Xid lines:"
  dmesg 2>/dev/null | grep -Ei 'NVRM|Xid' | tail -n 15 || true
  refresh_diagnosis
  print_diagnosis
  report_holders
  if [[ -n "${NVOC_CHILD_WORK_FILE:-}" ]]; then
    # Multi-card child: leave services/modules as quiesced; the parent
    # restores once after the global purge.
    clear_service_bookkeeping
  else
    restore_client_modules
    # Never re-probe a card that is still wedged; restore only what is safe.
    restore_module_set --no-nvidia || true
    restore_services
  fi
  if [[ -n "$(gpu_node_holders)" ]] && { holder_dstate || (( HOLD_KILL_FAILED )); }; then
    echo "RECOVERY: CIRCULAR DEADLOCK — fd holders survived -KILL (stuck in D-state ioctls on"
    echo "  this GPU); their fds pin every reset path."
    echo "  HOST REBOOT / IPMI POWER CYCLE REQUIRED."
    ledger_append "circular-deadlock" "ladder-exhausted"
  elif [[ -n "$(gpu_node_holders)" ]]; then
    echo "RECOVERY: BLOCKED BY FD HOLDERS — rerun without --no-kill-holders (killing is the"
    echo "  default); once the holders exit, even Tier 1 (-r) alone may finish the recovery."
    ledger_append "blocked-by-holders" "ladder-exhausted"
  else
    echo "RECOVERY: FAILED — remaining option is a host reboot."
    ledger_append "failed" "ladder-exhausted"
  fi
  run_deadline "$TIMEOUT_PROBE" "nvidia-smi (final snapshot)" -- nvidia-smi || true
  exit 1
}

# Abort safety: if the operator Ctrl-Cs or the run is terminated mid-recovery,
# never leave nvidia-persistenced / stopped GPU containers / the display
# manager down. The restore helpers clear their own bookkeeping, so this is a
# no-op after a normal finish path (which already restored everything).
trap 'restore_services' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# ---- multi-card orchestration (parent mode) ------------------------------------
# The clean-recovery contract makes the driver-side purge a GLOBAL operation
# (one full module reload rebuilds every card's rs/client state), so N wedged
# cards should not pay N purges. Parent mode: one GPU-side reset per card
# (this same script re-invoked per BDF with --single), then exactly ONE purge,
# then per-card re-verification. Exit code = worst child verdict.

detect_wedged_bdfs() { # prints candidate wedged BDFs, one per line
  # Every nvidia-smi call here is deadline-guarded: in a driver-side lockup
  # (the residue detonation) NVML itself hangs, and an unguarded call wedges
  # the detector before it ever finds anything (live 2026-11-21).
  local smi idx bus d link bdf vend cls want
  local -A clean_bdf=()
  local -a found=()
  smi=""
  capture_output "$TIMEOUT_PROBE" smi "nvidia-smi bus list" -- \
    nvidia-smi --query-gpu=pci.bus_id --format=csv,noheader
  if [[ -z "$smi" ]]; then
    echo "  (nvidia-smi blind or hung — sweeping sysfs for NVIDIA-class cards instead)" 1>&2
  fi
  idx=0
  if [[ -n "$smi" ]]; then
    while IFS= read -r bus; do
      bus="${bus//[[:space:]]/}"
      [[ -z "$bus" ]] && continue
      # Full health gate per card (plain table + fast fields + -q), not just
      # "does a CSV field say ERR": a card that renders the table but deadlocks
      # in the deep -q sweep is exactly the residue class --all-wedged must
      # catch. A query that times out fails the gate (rc 124) too.
      if nvml_healthy "$idx"; then
        want="$(norm_pci "$bus" 2>/dev/null || true)"
        [[ -n "$want" ]] && clean_bdf["$want"]=1
      else
        found+=("$(canon_bdf "$bus" 2>/dev/null || echo "${bus,,}")")
      fi
      idx=$((idx + 1))
    done <<<"$smi"
  fi
  # sysfs sweep — catches what nvidia-smi cannot report:
  #   bound to nvidia but NVML-blind  -> the whole stack is sick, flag it
  #   driver loaded, 10de VGA unbound -> failed probe-time init wedge
  for d in /sys/bus/pci/devices/*; do
    [[ -r "$d/vendor" ]] || continue
    vend="$(cat "$d/vendor" 2>/dev/null || true)"
    [[ "$vend" == "0x10de" ]] || continue
    cls="$(cat "$d/class" 2>/dev/null || true)"
    case "$cls" in 0x0300*|0x0302*) ;; *) continue ;; esac
    bdf="${d##*/}"
    link="$(readlink "$d/driver" 2>/dev/null || true)"
    if [[ "$link" == *drivers/nvidia ]]; then
      # "NVML lists it" is NOT "it answered clean": the old skip matched the
      # bus-id list only, so a card with ERR! in the table (but clean CSV
      # fields) was never flagged. Skip only cards verified clean above.
      want="$(norm_pci "$bdf" 2>/dev/null || true)"
      if [[ -n "$smi" && -n "$want" && -n "${clean_bdf[$want]:-}" ]]; then
        continue
      fi
      found+=("${bdf,,}")   # NVML blind/hung, or ERR: candidate
    elif [[ -z "$link" && -d "$DRV_DIR" ]]; then
      found+=("${bdf,,}")   # driver loaded, function unclaimed: failed probe
    fi
  done
  (( ${#found[@]} )) || return 0
  printf '%s\n' "${found[@]}" | sort -u
  return 0
}

if (( ! SINGLE )); then
  declare -a targets=()
  if (( ${#POSITIONAL[@]} > 0 )); then
    targets=("${POSITIONAL[@]}")
  elif (( ALL_WEDGED )); then
    mapfile -t targets < <(detect_wedged_bdfs)
  else
    echo "no BDF given — pass one or more BDFs, or --all-wedged to auto-detect" 1>&2
    usage
    exit 127
  fi
  if (( ${#targets[@]} == 0 )); then
    echo "no wedged GPUs detected — nothing to recover"
    exit 0
  fi
  t="" rc=0 worst=0 tt=""
  for i in "${!targets[@]}"; do
    # Accept 0000:ce:00.0, 00000000:ce:00.0, ce:00.0, or just ce (bus id).
    tt="$(resolve_target "${targets[$i]}" || true)"
    if [[ -z "$tt" ]]; then
      echo "Bad or unresolvable PCI target: ${targets[$i]} (use 0000:ce:00.0, ce, or ce:00.0)" 1>&2
      exit 127
    fi
    [[ "$tt" != "${targets[$i],,}" ]] && echo "  target ${targets[$i]} -> $tt"
    targets[$i]="$tt"
  done
  # The NVML probe and the sysfs sweep can name the same card; canonicalize
  # first, then dedupe (8-digit NVML domain vs 4-digit sysfs domain).
  mapfile -t targets < <(printf '%s\n' "${targets[@]}" | sort -u)
  # Snapshot the host-global services BEFORE any child runs. Children stop
  # them as needed (they hold /dev/nvidia* fds) but never restore; the parent
  # brings exactly this snapshot back, once, after the global purge.
  systemctl is-active --quiet nvidia-persistenced 2>/dev/null && SVC_PERSISTENCED_AT_START=1
  systemctl is-active --quiet display-manager 2>/dev/null && SVC_DM_AT_START=1
  systemctl is-active --quiet nv-hostengine 2>/dev/null && SVC_HOSTENGINE_AT_START=1
  find_docker_gpu_containers
  if (( ${#DOCKER_GPU_CONTAINERS[@]} )); then
    DOCKER_AT_START=("${DOCKER_GPU_CONTAINERS[@]}")
  fi
  echo "=== NVOC GPU recovery — multi-card mode: ${#targets[@]} target(s): ${targets[*]} ==="
  child_args=(--single)
  (( ! KILL_HOLDERS )) && child_args+=(--no-kill-holders)
  (( FORCE )) && child_args+=(--force)
  # Children NEVER purge. The module-stack rebuild is GLOBAL — one reload
  # rebinds every card — so a per-child purge multiplies stack rebuilds and,
  # worse, rmmods nvidia while sibling targets are still wedged (a teardown
  # hang, exactly the zombie class this script exists to avoid). The old
  # `(( PURGE )) || child_args+=(--no-purge)` was inverted: it passed
  # --no-purge only when the parent purge was OFF, so N cards paid N child
  # purges PLUS the parent one (2 cards = 3 full stack rebuilds in practice).
  child_args+=(--no-purge)
  [[ -n "$PROBE_CMD" ]] && child_args+=(--probe-cmd "$PROBE_CMD")
  [[ -n "$LEDGER_PATH" ]] && child_args+=(--ledger "$LEDGER_PATH")
  # The raw-rescue policy flags are per-run operator choices: without this
  # forwarding, `--raw-sbr-siblings` etc. were silently dropped in multi-card
  # mode (live 2026-12-09: the child still refused with "pass
  # --raw-sbr-siblings to allow" although the parent had been given it).
  (( ! RAW_FLR )) && child_args+=(--no-raw-flr)
  (( ! RAW_SBR )) && child_args+=(--no-raw-sbr)
  (( RAW_SBR_SIBLINGS )) && child_args+=(--raw-sbr-siblings)
  (( RAW_DRAIN_SET )) && child_args+=(--raw-drain "$TIMEOUT_RAW_DRAIN")
  # Children mark this file when they actually ran recovery work (the
  # already-healthy short-circuit does not): explicitly-passed healthy cards
  # must not trigger a gratuitous global module reload.
  CHILD_WORK_FILE="$(mktemp)"
  export NVOC_CHILD_WORK_FILE="$CHILD_WORK_FILE"
  for t in "${targets[@]}"; do
    echo
    echo "########## card $t ##########"
    # invoke via bash explicitly: the script is routinely run without +x
    # (as `bash ./linux_oc_recover.sh`), so a bare "$0" exec fails EACCES
    # (live 2026-11-21)
    bash "$0" "${child_args[@]}" "$t"
    rc=$?
    (( rc > worst )) && worst=$rc
  done
  unset NVOC_CHILD_WORK_FILE
  did_work=0
  purge_needed=0
  while IFS=' ' read -r mb mt; do
    [[ -n "$mb" ]] || continue
    did_work=1
    [[ "$mt" == "tier5" || "$mt" == "tier5-rawflr" || "$mt" == "tier5-rawsbr" ]] || purge_needed=1
  done <"$CHILD_WORK_FILE"
  rm -f "$CHILD_WORK_FILE"
  purge_done=0
  residue_risk=0
  if (( PURGE )) && (( worst == 0 )) && (( did_work )); then
    if (( purge_needed )); then
      echo
      echo "########## global driver-state purge (once for the whole incident) ##########"
      # Children stop service holders as needed but never restart them, so
      # usually they are still down here. A card that recovered at tier1 never
      # stopped them, though — quiesce now so the purge's holder gate cannot
      # skip the ONE global rebuild. restore_services (after the module
      # restore, at the very end) brings back the run-start snapshot.
      quiesce_display_manager
      quiesce_nv_hostengine
      find_docker_gpu_containers
      quiesce_docker_containers
      quiesce_persistenced
      sleep 2
      if purge_driver_state; then
        purge_done=1
        sleep 3
      else
        echo "  purge did not run (see the reason above) — child verdicts stand; residue risk is in the ledger"
        residue_risk=1
        # A half-finished purge may have unloaded client modules before nvidia
        # refused: put them back so the other GPUs keep uvm/drm/modeset.
        restore_client_modules
      fi
    else
      echo
      echo "########## global driver-state purge skipped — tier5 already rebuilt the stack ##########"
    fi
    # Re-verify every card whenever the driver stack was rebuilt — by the purge
    # now, or by a tier5 child's reload. This is the post-rebuild check the
    # clean-recovery contract requires; it is also why an already-healthy card
    # is re-checked after a sibling's reload rebound it.
    if (( purge_done )) || (( ! purge_needed )); then
      for t in "${targets[@]}"; do
        # Full health gate per card (plain table + fast fields + -q + custom
        # probe): the rebuild is the last driver epoch, so this is the only
        # place the residue class can be caught after it.
        IDX="$(bdf_to_index "$t" || true)"
        if [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then
          echo "  $t: healthy after rebuild — clean recovery"
        else
          echo "  $t: NOT healthy after rebuild — the GPU-side fix did not hold (card-side residue);"
          echo "    power-cycle via IPMI or reboot."
          (( worst < 1 )) && worst=1
        fi
      done
    fi
  elif (( PURGE )) && (( worst == 0 )); then
    echo
    echo "########## global driver-state purge skipped ##########"
    echo "  every target was already healthy — nothing touched the driver, no residue to rebuild."
  elif (( PURGE )); then
    echo
    echo "########## global driver-state purge skipped ##########"
    echo "  at least one card did not recover (worst exit $worst) — rmmod would wedge in its"
    echo "  teardown path; the reboot/IPMI power cycle required for it clears the residue too."
  fi
  # Every exit path leaves the module stack in its run-start shape (see
  # restore_module_set). On a failed/wedged card nvidia itself is NOT re-probed
  # — it would take the same wedge; a reboot is the remedy. A healthy run that
  # cannot restore a module (classic: nvidia_drm after a tier2/tier5 unload) is
  # PARTIAL, not clean.
  if (( worst != 0 )); then
    restore_module_set --no-nvidia || true
  elif ! restore_module_set; then
    echo "RECOVERY: PARTIAL — the GPU(s) are healthy, but the nvidia module set is not back"
    echo "  to its pre-run shape (see the missing modules above). Load them manually or reboot."
    worst=1
  fi
  if (( residue_risk )) && (( worst == 0 )); then
    # The child verdicts are "success" (GPU side), but the ONE host-global
    # driver-state rebuild did not run because nvidia stayed loaded. Do not let
    # a bare RECOVERY: SUCCESS hide the detonation risk (live 2026-11-21: an
    # NVAPI read deadlocked the whole stack after a superficially clean run).
    echo
    echo "RECOVERY: SUCCESS (RESIDUE RISK — host driver state was not rebuilt)"
    echo "  nvidia stayed loaded (other GPUs or a stuck client still use it), so the"
    echo "  client/resource-server residue was not cleared. Re-verify with a real client"
    echo "  (--probe-cmd) before returning this node to service."
    for t in "${targets[@]}"; do
      gpu_pci="$t"
      ledger_append "success-residue-risk" "parent-purge-skipped"
    done
    gpu_pci=""
  fi
  # Global services last, once: the children never restarted them; this is the
  # run-start snapshot (plus anything the parent stopped for its own purge).
  restore_services
  exit "$worst"
fi

# ===== single-card mode =====
if (( ${#POSITIONAL[@]} != 1 )); then
  echo "single-card mode takes exactly one BDF (multi-card: pass several BDFs or --all-wedged)" 1>&2
  usage
  exit 127
fi
gpu_pci="${POSITIONAL[0]}"
gpu_pci="${gpu_pci,,}"
if [[ ! "$gpu_pci" =~ ^[0-9a-f]{4}:[0-9a-f]{2}:[0-9a-f]{2}\.[0-9a-f]$ ]]; then
  echo "Bad PCI address: $gpu_pci (expected like 0000:01:00.0)" 1>&2
  exit 127
fi
[[ -e "/sys/bus/pci/devices/$gpu_pci" ]] || {
  echo "No such PCI device: $gpu_pci" 1>&2
  exit 127
}
# Xid lines print PCI:<domain:bus:device> without the function, e.g.
# "Xid (PCI:0000:ce:00): 154" — keep the short form for kernel-log matching.
gpu_pci_short="${gpu_pci%.*}"

echo "=== NVOC GPU recovery: $gpu_pci ==="

# Read-only probe first: do not touch a system whose GPU is already fine.
# --force skips this gate entirely and runs the ladder no matter what
# nvidia-smi reports.
IDX="$(pci_to_index || true)"
if (( FORCE )); then
  echo "--force: ignoring health probe, running the recovery ladder regardless"
  if [[ -n "$IDX" ]]; then
    FORCE_FIELDS=""
    capture_output "$TIMEOUT_PROBE" FORCE_FIELDS "nvidia-smi -i $IDX (force probe)" -- \
      nvidia-smi -i "$IDX" \
      --query-gpu=name,temperature.gpu,utilization.gpu,memory.used \
      --format=csv,noheader || true
    echo "probe said: index $IDX, fields: ${FORCE_FIELDS:-<probe failed>}"
  fi
elif [[ -n "$IDX" ]] && gpu_healthy "$IDX"; then
  echo "GPU already responds to NVML (index $IDX) — nothing to recover."
  run_deadline "$TIMEOUT_PROBE" "nvidia-smi -i $IDX (snapshot)" -- \
    nvidia-smi -i "$IDX" || true
  ledger_append "already_healthy" "probe"
  exit 0
fi

report_holders
find_docker_gpu_containers
quiesce_nv_hostengine
if [[ -n "$(gpu_node_holders)" ]] && ! holder_dstate; then
  # The killable window is BEFORE the first reset: a reset that lands under a
  # live client's ioctl wedges that client in D-state, and SIGKILL stops
  # working (live 2026-12-09: the killable pre-reset holders of run 1 were
  # unkillable-D by run 2).
  echo "holders are killable NOW — killing them before the first reset; afterwards they"
  echo "  D-state under the reset and SIGKILL can no longer reap them (circular deadlock)"
fi
if (( KILL_HOLDERS )) && ls /dev/nvidia* >/dev/null 2>&1; then
  minor="$(gpu_minor_for_bdf)"
  if [[ -n "$minor" && -e "/dev/nvidia$minor" ]]; then
    echo "Killing processes holding THIS GPU's node (/dev/nvidia$minor) — other GPUs' clients untouched"
    fuser -k -KILL "/dev/nvidia$minor" 2>/dev/null || true
  else
    echo "Killing all processes holding /dev/nvidia* (could not resolve this GPU's minor)"
    fuser -k -KILL /dev/nvidia* 2>/dev/null || true
  fi
  sleep 3
  if [[ -n "$(gpu_node_holders)" ]]; then
    echo "  !! holders survived -KILL (D-state clients cannot be reaped — circular deadlock; see verdict)"
    echo "     if a service keeps respawning them (e.g. nv-hostengine), stop the SERVICE, not the PIDs"
    HOLD_KILL_FAILED=1
  fi
fi
if (( ! KILL_HOLDERS )) && [[ -n "$(gpu_node_holders)" ]]; then
  echo "holders left alive (--no-kill-holders): a reset under these holders is likely to wedge"
  echo "  them in D-state permanently — killing them now is the only software way out"
fi
quiesce_persistenced
if [[ -d "$DRV_DIR" ]]; then
  IDX="$(pci_to_index || true)"
  echo "NVML index: ${IDX:-<unresolvable — GPU invisible to nvidia-smi>}"
else
  IDX=""
  echo "NVML index: <nvidia driver not loaded — NVML blind (module absent)>"
fi
# holders that SURVIVED the quiesce/kill are the residue risk: their client
# state crosses the wedge epoch and can deadlock deep queries post-recovery
[[ -n "$(gpu_node_holders)" ]] && HAD_HOLDERS=1
refresh_diagnosis
print_diagnosis
if diag_has "GPU_GSP_WEDGE"; then
  echo "GSP-firmware wedge signature present — tier 2 is the proven path"
fi

if tier1_nvml_reset; then finish_ok "tier1"; fi
SELFLOCK=0
if stuck_writer_selflock; then SELFLOCK=1; fi
if (( ! SELFLOCK )); then
  if tier2_gsp_bus_reset; then finish_ok "tier2"; fi
  if (( HOLDGATE )); then
    echo "  tiers 3-5 skipped: fd holders pin the driver path (see above)"
  else
    if tier3_flr_rebind; then finish_ok "tier3"; fi
    if tier4_remove_rescan; then finish_ok "tier4"; fi
    if tier5_module_reload; then
      if (( TIER5_REBUILT )); then finish_ok "tier5"; else finish_ok "tier5-unrebuilt"; fi
    fi
  fi
fi
if tier6_slot_power; then finish_ok "tier6"; fi
if tier6b_rtd3; then finish_ok "tier6b"; fi
# Give-up point. If a D-lock is diagnosed (stuck sysfs writers, or a client
# that survived -KILL in D-state) and every driver path including slot power /
# RTD3 has failed, try the one reset that does not queue on device_lock: a raw
# FLR written straight to config space. It only helps if the stuck clients
# then drain; the desynchronized driver is reloaded unconditionally. Failure
# falls through to the unchanged reboot verdict.
if dlock_detected; then
  if (( RAW_FLR )) && raw_flr_rescue; then finish_ok "${RAW_TIER:-tier5-rawflr}"; fi
  # FLR resets function state only. If it failed (delivery, drain or reload),
  # go one level deeper: a topology-gated SBR (bridge downstream secondary-bus
  # reset; not a slot power cycle). Strict mode requires the target to be alone
  # on its bus AND the kernel to list "bus"; --raw-sbr-siblings is the explicit
  # override for the card's own other functions (unbind is best-effort and a
  # stuck one never blocks the reset).
  if (( RAW_SBR )) && raw_sbr_rescue; then finish_ok "${RAW_TIER:-tier5-rawsbr}"; fi
fi
if gpu_wedged_below_driver; then finish_wedged "ladder-end"; fi
finish_fail
