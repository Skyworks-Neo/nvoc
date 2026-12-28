# H200 / GH100 read-only NVAPI audit and adaptation (Linux 580.173.02)

Status: **read-only live audit on an H200 SXM host plus branch adaptation;
the later formal read-only execution attempt was blocked at preflight by a
live GPU fault on card 0 (Reset Required) and uncorrected DRAM counters on
card 1**. Only the earlier documented public NVAPI getters, NVML queries,
`doctor` QI checks, and the ignored safe identity test were run. No counter
MEASURE, FreqsEnum, direct MEASURE, raw RM ioctl, private handler, setter,
VBIOS override/payload write, `--force`, or `NVOC_*` opt-in was used. See
"Live execution attempt blocked by host GPU fault" and "Blocked pending host
recovery" below.

## Host and hardware

- 2× NVIDIA H200 SXM 141GB, PCI `10de:2335` (GH100 revision `a1`):
  `0000:16:00.0` / `0000:38:00.0`; NVAPI GPU IDs `0x1600` / `0x3800`.
- Driver `580.173.02` (`interface_version="r582_69 (driver 580.173.02)"`,
  tracked Linux baseline `linux-580.173.02`), VBIOS `96.00.cf.00.02`, Linux
  kernel `7.0.0-44-generic`.
- Operator is non-root (uid 30033). Neither card exposes
  `/sys/bus/pci/devices/<BDF>/rom`. Non-root `journalctl -k -b --no-pager -o cat`
  exits 0 with empty stdout and empty stderr; `dmesg` exits 1 with
  `Operation not permitted`; `/dev/kmsg` is root-only. No `NVOC_*` environment
  variable was set.

## Live execution attempt blocked by host GPU fault (2026-12-28 16:58 CST)

Before starting the approved read-only execution (all catalog probes except
the two direct-measure probes; no VBIOS writes), host health checks found:

- Kernel log (`/var/log/kern.log`, read only through the local Docker group's
  read-only bind mount; no container GPU access): earlier `Xid 43` at
  `08:37:03 +08:00` on PCI `0000:16:00` (`pid=2499824`, `name=python`), then
  `Xid 62` at `16:53:52.209 +08:00` on PCI `0000:16:00`
  (`pid=2742986`, `name=nvidia-smi`) followed by
  `Xid 154`: `GPU recovery action changed from 0x0 (None) to 0x1
  (GPU Reset Required)` at `16:53:52.214 +08:00`.
- `nvidia-smi --query-gpu=index,gpu_recovery_action --format=csv,noheader`:
  card 0 = `Reset`, card 1 = `None`.
- `nvidia-smi -q -d ECC`: card 0 volatile SRAM correctable 24 / uncorrectable
  0; card 1 volatile DRAM uncorrectable 3, aggregate 46, remapped rows
  uncorrectable 8. Both cards still enumerate, but card 0 is not
  reset-clean.
- A formal `nvoc-cli nvapi-audit` invocation with the Xid guard enabled was
  attempted and returned exit 5 `XID_GUARD_UNAVAILABLE` before any probe
  because the non-root session cannot read the kernel log (`journalctl`
  empty, `dmesg` EPERM); `--no-xid-check` was not used.

Because card 0 is marked GPU Reset Required and card 1 carries uncorrectable
DRAM error counters, the approved probe battery was stopped before any NVAPI
catalog probe; no direct measure, VBIOS write, reset, or `NVOC_*` opt-in was
attempted. Re-run only after root/host maintenance resets card 0 and both
cards report `gpu_recovery_action=None` with a clean kernel-log baseline.

## Safe live results

### `doctor` (QI-only; no GPU handle)

`nvoc-cli -O json doctor` succeeded (rc 0):

- `interface_version="r582_69 (driver 580.173.02)"`, `platform="linux"`,
  `compat_ok=true`, `load_error=null`.
- `matrix_baseline="linux-580.173.02"`, `baseline_status="matched"`,
  `baseline_expected=baseline_resolved=547` (543 shared matrix rows + 4 legacy
  580-only entries).
- `unexpected_missing=[]`, `unexpected_present=[]`,
  `newer_surface_missing=48`, `degraded_missing=["NvAPI_GPU_GetUUID"]`,
  `legacy_extra_expected=4`.

### NVML-only probes (`--nvml -g 0/1`)

- `get-gpu-list`: GPU 0 `0x1600` PCI bus 22, `NVIDIA H200`,
  `GPU-122f...`; GPU 1 `0x3800` PCI bus 56, `NVIDIA H200`, `GPU-b58b...`.
- `get-throttle-reasons`: 11-bit source
  `nvmlDeviceGetCurrentClocksEventReasons`, active mask `0x1` (GPU Idle),
  unknown mask 0; violation counters for power/idle/application/base clocks
  non-zero, thermal/sync-boost/board-limit/reliability zero.
- `get-pstate-freq-range`: P0 core 345..1980 MHz, memory 3201 MHz; P2 core
  345..1980 MHz, memory 2201 MHz; both supported with no error.
- `get-fan-info`: fan count 0 (fanless/passive) rc 0 with note.
- `get-supported-legacy-application-freq`: graphics 345..1980 MHz in 15 MHz
  steps; memory 3201/2201 MHz.
- `get-autoboost-status` and `get-autoboost-support app-clocks`:
  `supported:false` (NVML `NotSupported`).
- `get-public-power-limit`:
  `{"min_watt":200.0,"current_watt":700.0,"max_watt":700.0,"source":"nvml"}`
  (query-level only; the enforced limit was not separately probed).

### Public NVAPI getters (`--nvapi -g 0/1`)

- `get-legacy-temp-sensor` rc 0: `GpuInternal` current 51 °C, min 0, max 127.
- `get-legacy-gpc-rail-overvolt-limit` rc 0: `supported:false` (P0 core
  baseVoltage entry not found in Pstates20).
- `get-legacy-gpc-rail-volt-range` rc 0: `ranges:[]`, `supported:false`
  (Pstates20 baseVoltage has no Core/GPC entries).
- `get-display-list` rc 1: `NvAPI_GPU_GetConnectedDisplayIds` returns
  `-3 NoImplementation`.
- `get-framerate-limit` rc 1: `NvAPI_DRS_CreateSession` returns `-3`.
- `get-vbios-override` rc 1: Windows-only lane (Linux path rejected cleanly).
- `get-vbios -g 0` rc 1 after the ordering fix:
  `get-vbios: sysfs rom read for 0000:16:00.0: linux vbios: 0000:16:00.0 exposes
  no option-ROM sysfs attribute ... (NVML VBIOS version: 96.00.CF.00.02)`.
  The error is returned before any VBIOS metadata getter is attempted.

### Safe identity probe (public getters only)

`cargo test -p nvoc-core --test hopper_h200_identity_live -- --ignored --nocapture`
ran `core/tests/hopper_h200_identity_live.rs` and printed the same result for
both GPUs:

```text
short_name    = Ok("GH100GL-A")
full_name     = Ok("NVIDIA H200")
vbios         = Ok("96.00.cf.00.02")
uuid          = Err(NvAPI_GPU_GetUUID, NoImplementation)
architecture  = Ok("GH100:161")
ram_bus_width = Ok(6016)
bus_id        = Ok(22) / Ok(56)
bus_slot_id   = Ok(0)
GetArchInfo rc=0 version=0x20010
  raw={architecture: ArchitectureId(GH100, 384), implementation: ID(0), revision: 161}
```

This confirms live that raw architecture ID `0x180` (384), implementation
`0`, and chip revision `0xA1` (161) map to `Architecture::GH100(GH100)` and
render as `GH100:161`. The HBM3e bus-width value is `6016`, still `>= 2048`,
so the existing HBM gate classifies it as HBM; the presumed `÷4` MEM divisor
remains **unverified** until an approved direct-MEASURE comparison against
NVML memory clock is recorded.

## Static audit findings that shaped this pass

The static workflow over `core/src/nvapi_audit_catalog.json` and the CLI
classified 63 probes as 19 strictly safe / 0 gated-safe / 44 risky-avoid.
Key hazards found before running anything else:

- `nvapi-audit` preflight calls `get-gpu-list --nvapi` (even with `-g`,
  `--skip-identity`, or `--only-family meta`), which runs full `QueryGpuInfo`
  on every card rather than a narrow getter.
- On Linux 580, `get-info` enters `QueryNvapiComputeCaps`; absent
  `total_sm_count`/`total_tpc_count` previously triggered
  `core::rm::collect` (open `/dev/nvidiactl` `O_RDWR` + RM ioctl).
- `XidGuard::initialize` accepted `journalctl` rc 0 even with empty stdout,
  which misclassifies the non-root empty journal output as a clean baseline.
- Linux `get-vbios` ran private/unwrapped VBIOS metadata getters
  (`GetVbiosSecurityInfo` / `OemInfo` / `MxmVersion` / `StatusString`) before
  checking whether a sysfs ROM exists.
- `check_gpu_health` only scanned plain `nvidia-smi` text and its 9-column
  query; the live card 0 `GPU Recovery Action: Reset` state was not part of
  the query, so a reset-required GPU could look healthy when the kernel-log
  guard was disabled.

## Adaptation changes

1. `core/src/gpu_type.rs`: added `H200`/`H20`/`GH200` to the server-name
   tokens (in addition to the existing Hopper token and GH100-arch fallbacks)
   and extended the Hopper classification test with H200 SXM/NVL and
   `GH100GL-A`.
2. `tui/nvoc_tui/controllers/dashboard.py`: added `H200`/`H800`/`H20`/`GH200`
   HBM codename/name tokens so the second volt rail is labelled `MEM`; added
   TUI tests including the live `GH100GL-A` short name.
3. `vbios/src/families.rs`: split Hopper devices (`0x230E`..`0x2348`,
   including H200 `0x2335` and H200 NVL `0x233B`) into
   `Family::ExcludedHopper` (`bios_version_prefix = Some("96.")`,
   `in_scope = false`). `architecture(0x2335, ["96.00.cf.00.02"])` now reports
   the Hopper family, H200 product, out-of-scope, and consistent 96.x prefix.
   `vbios/src/payload.rs` emits a Hopper/data-center-specific exclusion note
   instead of the Pascal/no-GSP message; `cli/src/lib.rs` reports
   `excluded-architecture` for excluded PCI families whose 3x tables are not
   parsed (falling back to `pre-vliw-legacy` only for unknown/legacy cases).
4. `core/src/operation.rs`: gated the `QueryNvapiComputeCaps` RM fallback off
   for `GH100`/`GH100Raw`/`Unknown` and unreadable ArchInfo (fail closed), so
   an H200 `get-info` will not open `/dev/nvidiactl` via `core::rm`; Turing,
   Ada, Blackwell and GB10 behavior is unchanged. Added a pure unit test.
5. `core/src/nvapi_audit/process.rs`: `XidGuard::initialize` now requires a
   non-empty kernel-log payload for both `journalctl` and `dmesg`; empty
   rc-0 stdout falls through to the next backend and ultimately fails closed
   with the guard-unavailable error. Added tests for fallback and failure.
6. `cli/src/execute.rs`: Linux `exec_get_vbios` reads the sysfs ROM first and
   returns the clean no-ROM/no-option-ROM error before issuing VBIOS
   metadata getters. Windows ordering is unchanged.
7. `nvapi-rs` comments record the confirmed live H200 GH100 raw identity,
   revision, VBIOS and 6016-bit bus width; the presumed `÷4` HBM decode stays
   marked unverified.
8. `core/src/nvapi_audit/process.rs`: `check_gpu_health` now requests
   `gpu_recovery_action` in its main `nvidia-smi --query-gpu` call (with a
   legacy 9-field query fallback when an older `nvidia-smi` rejects the
   field), treats any value other than `None`/`N/A` as unhealthy, and reports
   `gpu_recovery_action=<value>` in `unhealthy_match`/reason. Added tests for
   `Reset` detection and legacy fallback.

## Blocked pending host recovery

1. Card 0 (`0000:16:00.0`) is marked `GPU Recovery Action: Reset` after
   Xid 62/154; a privileged reset or host maintenance is required before any
   further GPU probing. Card 1 (`0000:38:00.0`) also has volatile/aggregate
   uncorrectable DRAM ECC counters. Do not run probes until both cards report
   `gpu_recovery_action=None` and the kernel log baseline is clean.
2. Full `get-info` / `clock` / `vfp` / thermal / ECC / private-handler probes
   remain unexecuted; run only after a healthy baseline and with an active Xid
   guard.
3. Direct one-call MEASURE (`0x527FC458`, RM `0x20809006`) was explicitly
   excluded from the approved execution scope; counter MEASURE
   (`0xFB8F61EC`) and FreqsEnum (`0x40BDDB36`) remain blocked and must stay
   unset (no `NVOC_*` opt-ins).
4. Formal `nvoc-cli nvapi-audit` requires a working Xid guard: root or a user
   with kernel journal read permission. Non-root on this host fails closed as
   intended; do not pass `--no-xid-check`.
5. VBIOS override/payload and all power/clock/voltage/VBIOS write paths are
   forbidden; none was attempted, and H200 exposes no sysfs ROM BAR on this
   host.
