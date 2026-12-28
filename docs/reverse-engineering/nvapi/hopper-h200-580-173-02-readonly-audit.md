# H200 / GH100 read-only NVAPI audit and adaptation (Linux 580.173.02)

Status: **read-only live audit on an H200 SXM host plus branch adaptation;
card 0 was later recovered by the administrator through a driver
unload/PCI-reset/reload, and the earlier GPU 1-only trial of 57 catalog
read-only probes (2 direct-measure probes excluded) completed with
per-probe health checks**. The earlier documented public NVAPI getters, NVML
queries, `doctor` QI checks, and ignored safe identity test remain valid.
The Linux 580 public-VFP Hopper corruption was then reverse-engineered with
IDA 9.5 and normalized in `nvapi-rs` (see the Hopper public-VFP root-cause
section below). The only RM interaction was the catalog's read-only
`get-rm-info` probe, which uses the documented `nvoc_core::rm::collect(minor)`
collector (opens `/dev/nvidiactl` and `/dev/nvidia<minor>` `O_RDWR` and issues
read-only RM info ioctls for FB_INFO, GR ROP, and GR SM order); no custom/raw
RM write or MEASURE ioctl was issued. No counter MEASURE, FreqsEnum, direct
MEASURE, setter, VBIOS override/payload write, `--force`, or `NVOC_*` opt-in
was used. See the blocked-preflight, GPU 1-only trial, recovery, and
public-VFP sections below.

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

## GPU 1-only read-only probe trial (2026-12-28 20:20 CST)

After the administrator approved a read-only experiment, a recheck still
showed card 0 = `Reset` (host uptime unchanged since 2026-12-15; no reset) and
card 1 = `None` with unchanged ECC counters (`volatile uncorrectable DRAM 3`,
`aggregate 46`). The trial targeted only GPU 1 (`-g 0x3800`); it skipped the
two direct-measure probes (`vfp.get-private-freq-domain-status`,
`vfp.freq-domain-status-domain0`) and all VBIOS/write paths. Every probe ran
with a clean environment and was bracketed by `nvidia-smi` health checks plus
a read-only kernel-log Xid diff (local Docker mount, no GPU access).

- **57/57 selected probes completed** (no timeout, no abort): 48 returned
  rc 0; 9 returned structured/expected errors (`get-vbios` no option-ROM,
  `get-vbios-override` Windows-only, display/EDID/I2C/DRM
  `NoImplementation`, missing `daily` profile).
- **No health or kernel-log change**: final health was still card 0
  `Reset,24,0,0` / card 1 `None,0,3,46`; the three pre-existing card-0 Xid
  lines (43, 62, 154) were unchanged. No direct measure or VBIOS write ran.
- **Identity/ECC**: `get-info` reported `GH100:161`, `GH100GL-A`, 6016-bit
  HBM (`NVML` HBM3, 16896 shader cores, 8 shader pipes), NVML UUID
  `GPU-b58b...`; `get-rm-info` (NVML only resolves the GPU minor number; the
  values come from the documented RM collector's FB_INFO/GR read-only ioctls
  on `/dev/nvidia1`) reported HBM3, 6016-bit, 60 MiB L2. NVAPI `get-status`
  ECC reports zeros while NVML reports the 3
  volatile uncorrectable DRAM errors; this mismatch needs follow-up.
- **Clock/power/thermal**: P0 345..1980 MHz core / 3201 MHz mem; P2
  345..1980 / 2201 MHz. Private Pstates20 stamp 81044 parsed (2 P-states,
  7 clocks); pstate-lock reports missing `host` domain. Public power limit
  range 200..700 W (default 700 W), active ceiling readback 500 W, request
  700 W; 14 thermal channels (`0x3FFF`), GPU ~49.4 C / hotspot 58.75 C /
  memory 47.96 C, limits 87/102/95 C, 0 fans (passive). Voltage rail mask
  `0x3`, P0 current 670/845 mV, walls 1000 mV, VRM range 400..1300 mV.
  VFE tables read completely (20 vars / 347 equations, all four tables);
  no VFE setter was called.
- **VFP anomaly found (then root-caused and repaired)**: `get-private-vftable`
  is coherent (gpc/xbar 127 points each, 450..1240 mV, 210..2100 MHz; mem
  2 bins 2201/3201 MHz, 695/845 mV; fabric relations sys/msd/host), and
  `get-private-freq-domain-info` exposes mask `0x7F` with 7 records (types
  10/2). In contrast, the unpatched `get-public-vftable` returned malformed
  points on H200/580 (129 fixed points, frequencies 608174..4294896518 kHz,
  memory voltage 11.8 V, all default 0), and `get-info.vfp_limits` derived
  inverted ranges from that curve (`Graphics min 608174 / max -70778`).
  The Hopper public-VFP root cause is now RE'd and the frequency plane is
  normalized (below); public voltage/default/memory slots remain unavailable
  on 580 and the private VFP/rail paths stay the full coherent source.

## GPU 0 administrator recovery (2026-12-28 20:32 CST)

The administrator recovered card 0 with a driver unload / PCI function reset /
driver reload sequence. Kernel log (`/var/log/kern.log`, read-only Docker
mount, no GPU devices in the container) recorded `nvidia 0000:16:00.0:
resetting`, an in-reset `Xid 79: GPU has fallen off the bus`, then `reset
done` and nvidia-modeset/DRM reload at `20:32:57..20:33:27 +08:00`. Current
`nvidia-smi` reports:

- both cards `gpu_recovery_action=None`;
- card 0 volatile ECC 0/0 (aggregate SRAM correctable 27), card 1 volatile
  ECC 0/0 with aggregate DRAM uncorrectable 46 still recorded;
- host uptime unchanged since 2026-12-15.

The historical kernel-log lines (Xid 43, 62, 154, and the reset-window
Xid 79) remain in the log, so the full-log Xid baseline is not "clean" and
the non-root formal `nvapi-audit` still fails closed at
`XID_GUARD_UNAVAILABLE`. No `--no-xid-check` was used.

## Hopper / 580 public-VFP root cause and adapter fix (IDA 9.5)

Static reverse engineering of `/usr/lib/x86_64-linux-gnu/libnvidia-api.so.1`
(580.173.02, sha256 `4a199f9b259a1098ab9c01d31c67f882a2531a0fbb9c3595ad3d016c7d131d8c`)
using local IDA 9.5/Hex-Rays pinned the public VFP handlers in the QI table:

- `0x38230` `NvAPI_GPU_ClockClientClkVfPointsGetStatus` (public VFP GetStatus);
- `0x37fa0` `NvAPI_GPU_ClockClientClkVfPointsGetInfo` (mask/point type);
- `0x38830` `NvAPI_GPU_ClockClientClkVfPointsGetControl` (delta table);
- `0x37c80` `NvAPI_GPU_ClockClientClkDomainsGetInfo` (domain ranges/indices).

`sub_38230` accepts status stamps `{0x11C28, 0x21C28, 0x35B0C}` (V3's
`NvVersion::with_struct` ORs version 3 with size `0x15B0C`, producing
`0x35B0C`; a raw `0x15B0C` stamp is rejected `-9`). The internal V3 buffer
has a 104-byte header (version, 32-byte mask, byte-36 default-plane flag) and
255 × 348-byte entries at `+0x68`; entries hold current `{freq@+4, volt@+8}`,
default at `+12/+16`, overclocked at `+52/+56`. The V1/V2 converter
`sub_2A030` copies V3 entry dwords `[0],[13],[14]` into V1's 28-byte
`{clock_type@+0, freq@+4, volt@+8}` entries (header 68 bytes).

GetStatus issues RM command `0x2080902B` under escape 11 (buffer 623128 B,
32-byte caller mask copied into RM header, 24-byte records starting at
`+0x38`):

1. RM record byte 0 maps to internal `clock_type` (0/2/4 → Fixed=1;
   1/3/5/6/7 → Prog=0; other values abort).
2. RM record dword 1 is copied verbatim to `point.freq_kHz` and dword 2 to
   `point.voltage_uV`; both are also copied into the overclocked pair.
3. Byte 52 is the default-plane flag (`v5+36`); on this H200 driver it is 0,
   so the default pair is forced to 0.
4. `sub_29B50` then scales both the overclocked frequency (`entry+52`) and
   default frequency (`entry+12`) by the public-clock-info percentage
   (`value * pct / 100`, pct=100 observed) using **signed 32-bit integer**
   arithmetic.

Live H200 findings (GPU 1, read-only probe):

- RM returns frequencies as **U16.16 MHz**, not u32 kHz. Examples:
  210 MHz = `0x00D20000` (13,762,560), 345 MHz = `0x01590000`,
  2100 MHz = `0x08340000` (137,625,600). All 129 masked current-frequency
  fields are exact integer-MHz Q16.16 values, while the shim interprets them
  as kHz.
- Because `sub_29B50` multiplies by 100 in signed 32-bit, every raw value
  above ~327.68 MHz overflows: 345 MHz yields `0xFEC9A3D8` and 2100 MHz
  yields `0x0085EB85` in `point_overclocked.freq_kHz` (indices 0..9 ≤300 MHz
  happen to survive; 10..126 are corrupted). The signed-overflow formula was
  matched against all 129 live entries (129/129). The intact current field is
  `point.freq_kHz` (entry dword 1); V1 fallback copies the corrupted
  overclocked pair (`entry[13]`/`[14]`) into V1 freq/volt and therefore cannot
  recover the curve.
- After Q16.16 conversion the 127 graphics frequencies match the private VFP
  GPC segment point-for-point (127/127 live compared). Public
  `point.voltage_uV` is 0 for every graphics point and the default plane is
  absent.
- Public memory slots 127/128 (ClkDomainsGetInfo reports Memory clockType 4,
  vfpIndex 127..128) return `freq=0x00D20000` (210 MHz, same as graphics
  minimum) and `volt=0x00B400C3` (11,796,675 µV ≈ 11.8 V): malformed records,
  not usable memory bins. They are **kept and emitted as-is** for inspection
  (no filtering): decoded frequency 210000 kHz and raw voltage 11796675 µV.
  The coherent memory bins remain in the private VFP path (2201/3201 MHz,
  695/845 mV).

Adapter fix (`nvapi-rs/src/clock.rs`, `VfpCurve::from_raw_v3`):
table-level detection of the Q16.16 signature (all masked nonzero current
frequencies are exact integer-MHz Q16.16 and the max raw value exceeds the
plausible kHz ceiling), conversion to kHz, and clearing the corrupted
overclocked plane when it is not a plausible Q16.16 value so `configured()`
uses current. Driver-reported point records are not filtered; H200 memory
slots 127/128 remain present with their raw voltage field (`0x00B400C3`)
preserved. Normal kHz tables are untouched. Added unit tests for the Hopper
fixture and the non-Q16.16 path.

Live verification after the fix (GPU 1, clean env, read-only):

- `get-public-vftable`: 129 points = 127 `graphics` Fixed points
  (frequency 210000..2100000 kHz = 210..2100 MHz, delta 0, voltage 0,
  default 0 — driver-provided voltage/default plane is absent) + 2 `memory`
  Fixed points (indices 127/128, frequency 210000 kHz, voltage 11796675 µV,
  delta 0, default 0, kept raw for inspection).
- `get-info.vfp_limits` (pre-F6 live observation): `Graphics`
  `210000..2100000` kHz and `Memory` `210000..210000` kHz, both
  `derived_from_vfp=true` (Memory span reflected the raw 127/128 placeholder
  values, not real HBM bins). After the F6 fix below, malformed memory slots
  are excluded from derivation, so post-F6 `Memory` is `0..0` with
  `suspect=true` while the raw 127/128 points remain in `get-public-vftable`.
- `nvidia-smi` after the run: both cards `gpu_recovery_action=None`,
  volatile ECC unchanged. No write/direct-measure path was invoked.

Remaining public-API limitation: 580's public VFP GetStatus does not expose
voltage/default for graphics and returns malformed memory slots on
H200/GH100; use `get-private-vftable` for the complete voltage/frequency
table. No public V1 fallback is usable for this signature.

## get-status ECC all-zero mismatch: IDA root cause and NVML fallback

`get-status` reported ECC errors all zero while `nvidia-smi -q -d ECC` /
NVML reported aggregate counters (post-recovery: GPU 0 aggregate SRAM
correctable 27; GPU 1 aggregate DRAM uncorrectable 46; volatile 0/0 on both).
IDA 9.5 of the 580 shim QI table and handlers found:

- `NvAPI_GPU_GetECCStatusInfo` `0xca1ddaf3` -> handler `0x106e0`
  (RM command 138, 20-byte buffer) works: live `supported=true`,
  `configurationOptions=Deferred(1)`, `isEnabled=true`.
- `NvAPI_GPU_GetECCConfigurationInfo` `0x77a796f3` -> handler `0x104e0`
  (RM command 141) works: live `isEnabled=3` (enabled + factory default).
- Legacy `NvAPI_GPU_GetECCErrorInfo` `0xc71f85a6` is **not present** in the
  580 QI table (`LinuxAbsent` in `core/src/doctor_matrix.rs`), so
  `nvapi-rs::PhysicalGpu::ecc_errors()` returns NoImplementation (-3);
  `hi::Gpu::status()` passed that failure through
  `allowable_result_fallback(..., Default)` and serialized fallback zeros
  as if they were measured readings.
- `NvAPI_GPU_GetECCErrorInfoEx` `0xea724b87` -> handler `0x105c0`
  (3-arg ABI `(hPhysicalGpu, selector <= 1, NV_GPU_ECC_ERROR_INFO*)`,
  stamp `0x10028`) calls RM command 139 and copies two 16-byte blocks
  (current and aggregate) at +8/+24. On H200 both selectors 0 and 1 return
  status 0 but all-zero 32-byte counter payloads (confirmed with sentinel
  payloads overwritten with zeros). `ResetECCErrorInfo` / `SetECCConfiguration`
  are also QI-absent.
- No other ECC error-counter API exists in the 580 shim QI table, so NVAPI
  cannot supply live ECC error counts on this H200/580 path.

Fix (`core/src/operation.rs` `QueryGpuStatus`, `core/src/nvml.rs`):
on Linux, when NVAPI ECC counters are unavailable or all zero, fill
`status.ecc.errors` from NVML `nvmlDeviceGetTotalEccErrors`
(corrected -> `single_bit_errors`, uncorrected -> `double_bit_errors`,
volatile -> `current`, aggregate -> `aggregate`; all four queries must
answer). Verified live read-only after the fix:

- GPU 0 (`0x1600`): aggregate `singleBitErrors=27`, `doubleBitErrors=0`;
  current 0/0.
- GPU 1 (`0x3800`): aggregate `doubleBitErrors=46`, `singleBitErrors=0`;
  current 0/0.
- Matches `nvidia-smi -q -d ECC` exactly; `enabled=true`, `supported=true`
  unchanged.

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
   tokens (in addition to the existing Hopper token and GH100-arch fallbacks),
   matched with exact alphanumeric-boundary tokens so e.g. `H2000`/`GH2000`
   do not mark a non-Hopper codename as server, and extended the Hopper
   classification test with H200 SXM/NVL and `GH100GL-A`.
2. `tui/nvoc_tui/controllers/dashboard.py`: added `H200`/`H800`/`H20`/`GH200`
   HBM codename/name tokens so the second volt rail is labelled `MEM`; added
   TUI tests including the live `GH100GL-A` short name.
3. `vbios/src/families.rs`: Hopper devices (`0x230E`..`0x2348`, including
   H200 `0x2335` and H200 NVL `0x233B`) are classified as `Family::Hopper`
   (`bios_version_prefix = Some("96.")`), and data-center Blackwell
   (`0x2901`/`0x2909`/`0x2941`/`0x3182`/`0x31C2`/`0x31C3`, DRIVE `0x29BB`) as
   `Family::BlackwellGb20x`; the upstream vix SCOPE exclusion was removed at
   user direction, so **all known families are `in_scope`**. The earlier
   `ExcludedHopper`/`Excluded` split (`in_scope = false`, `excluded-hopper`,
   payload exclusion note, `excluded-architecture` status) was superseded:
   `architecture(0x2335, ["96.00.cf.00.02"])` reports `hopper`, in scope, and
   consistent 96.x prefix; `vbios/src/payload.rs` only warns for unknown
   PCI IDs / Pascal and older; non-3x/non-Blackwell structural output reports
   `pre-vliw-legacy`. The M4 chip-scope whitelist in `core/src/module_patch.rs`
   was also removed so Hopper/GH100 is accepted by the patched module (later
   stages / GSP rejection still fail closed to stock).
4. `core/src/operation.rs`: gated the `QueryNvapiComputeCaps` RM fallback off
   for `GH100`/`GH100Raw`/`Unknown` and unreadable ArchInfo (fail closed), so
   an H200 `get-info` will not open `/dev/nvidiactl` via `core::rm`; Turing,
   Ada, Blackwell and GB10 behavior is unchanged. Added a pure unit test.
5. `core/src/nvapi_audit/process.rs`: `XidGuard::initialize` now requires a
   non-empty kernel-log payload for both `journalctl` and `dmesg` and rejects
   no-entries placeholders such as `-- No entries --` (case-insensitive,
   bracket/whitespace tolerant); empty or placeholder rc-0 stdout falls
   through to the next backend and ultimately fails closed with the
   guard-unavailable error. Added tests for fallback, placeholder rejection,
   and failure.
6. `cli/src/execute.rs`: Linux `exec_get_vbios` reads the sysfs ROM first and
   returns the clean no-ROM/no-option-ROM error before issuing VBIOS
   metadata getters. Windows ordering is unchanged.
7. `nvapi-rs` comments record the confirmed live H200 GH100 raw identity,
   revision, VBIOS and 6016-bit bus width; the presumed `÷4` HBM decode stays
   marked unverified.
8. `core/src/nvapi_audit/process.rs`: `check_gpu_health` now requests
   `gpu_recovery_action` in its main `nvidia-smi --query-gpu` call. The legacy
   9-field query fallback runs only when stderr indicates the field/query is
   unsupported (e.g. `gpu_recovery_action` / `not a valid field` / `Invalid
   query` / `unknown field`); timeouts and other failures keep the primary
   query failure and diagnostics. When the primary query succeeds the recovery
   field must be present and non-empty (missing/empty fails closed as
   unavailable), benign values `None`/`N/A`/`Not Supported` are matched
   case-insensitively and bracket-insensitively, and any other value is
   unhealthy. `unhealthy_match`/reason include GPU identity
   (`uuid`/`pci_bus_id`), e.g.
   `gpu_recovery_action=Reset (uuid=..., pci_bus_id=...)`. The check is
   host-global (no `-g` filter), so a reset-required GPU fails health even
   when probes target another GPU. Added tests for `Reset`, missing/empty
   fields, non-field failures and timeouts (no fallback), legacy fallback, and
   benign bracketed values.
9. `nvapi-rs/src/clock.rs`: `VfpCurve::from_raw_v3` detects the Hopper/580
   public-VFP U16.16-MHz frequency signature, converts it to kHz, and clears
   implausible overclocked values (signed-overflow corruption). Driver point
   records are kept as-is, including H200 memory slots 127/128 with their raw
   11.8 V voltage field for inspection. Unit tests cover the live H200 shape
   and confirm normal kHz tables are unchanged.
10. `core/src/nvml.rs` + `core/src/operation.rs`: Linux `QueryGpuStatus` fills
    `ecc.errors` from NVML `nvmlDeviceGetTotalEccErrors` when NVAPI ECC
    counters are unavailable/all-zero (Linux 580 legacy GetECCErrorInfo is
    QI-absent; GetECCErrorInfoEx returns zeros on H200). GPU 0/1 aggregate
    counters now match NVML (27 SRAM correctable / 46 DRAM uncorrectable).
11. `core/src/nvapi.rs`: Hopper (`ServerHopper`) public-VFP default inference
    now uses the private V/F table stock defaults (`freq_default_mhz`, like
    Turing) and fails closed when the private table or a point row is
    unavailable, instead of fabricating `default = current − delta`; added
    synthetic Hopper unit tests.

## Host recovery status and remaining blockers

1. Card 0 (`0000:16:00.0`) was recovered by the administrator's
   unload/PCI-reset/reload; both cards now report `gpu_recovery_action=None`.
   Card 1 (`0000:38:00.0`) still carries aggregate uncorrectable DRAM ECC
   counter 46 (volatile 0). The kernel log still contains the historical Xid
   43/62/154 lines plus the reset-window Xid 79, so the full-log Xid baseline
   is not clean.
2. GPU 1-only read-only trial completed 57 catalog probes (above). The
   public-VFP repair was verified read-only on GPU 1 after card 0 recovery;
   the two direct-measure probes remain excluded.
3. Direct one-call MEASURE (`0x527FC458`, RM `0x20809006`) was explicitly
   excluded from the approved execution scope; counter MEASURE
   (`0xFB8F61EC`) and FreqsEnum (`0x40BDDB36`) remain blocked and must stay
   unset (no `NVOC_*` opt-ins).
4. Formal `nvoc-cli nvapi-audit` still requires a working Xid guard: non-root
   on this host cannot read the kernel log and fails closed as intended
   (`XID_GUARD_UNAVAILABLE`); do not pass `--no-xid-check`.
5. VBIOS override/payload and all power/clock/voltage/VBIOS write paths are
   forbidden; none was attempted, and H200 exposes no sysfs ROM BAR on this
   host.

## Linux 580.173.02 static review fixes (static IDA/Capstone + unit tests only)

The three static review passes over `libnvidia-api.so.1` (580.173.02:
semantics, struct/stamp/ABI, and QI/API surface) produced follow-up fixes
implemented in this branch. **Status: static analysis and unit tests only; no
new live GPU, NVAPI, NVML, RM-ioctl, or `nvoc-cli` probe was run to re-verify
these changes on H200.** Existing artifacts above remain the only live
evidence, and their observations motivated the fixes. No forbidden path
(direct measure `0x527FC458`/RM `0x20809006`, counter measure
`0xFB8F61EC`/RM `0x20809018`, FreqsEnum `0x40BDDB36`, setters, VBIOS writes,
`--force`, `--no-xid-check`, `NVOC_*` opt-ins) was added or invoked.

Parent-repo (`cli`/`core`) fixes:

- **Power rails duplicate-name overwrite (F1)**: `summarize_power_rails`
  (and the `pynvoc` compact status map) now pre-counts emitted readings by `rail_name` and confidence-adjusted key.
  Repeated names (H200 descriptors: `InputNvvdd` bits 1/8, `InputSram` bits
  2/9, `OutputNvvdd` bits 17/19/20) are deterministically keyed for every
  occurrence as `Name[bitN]` from `channel_bit`, falling back to `Name[ordN]`
  when `channel_bit` is absent (confidence suffix kept after the tag). Unique
  names keep their existing keys, `power_rails_detail` is unchanged,
  `power_rails_sum_w` still sums only the driver-declared total channel, and
  the confidence legend documents `duplicate_names`. Unit tests cover the
  H200-like duplicate set and ordinal/collision fallbacks.
- **Thermal channel range plausibility gate (F5)**: `get-thermal-channels`
  emits `range_c` only when raw Q8 min/max satisfy `min >= -50 C` (-12800),
  `max <= 200 C` (51200), and `max > min` (same thresholds as the nvapi-rs
  `SensorDesc` range gate). Otherwise `range_c` is omitted and the raw bounds
  are preserved in `range_raw_q8` with `range_plausible: false` / `range_note`
  (H200 ch6 `[-256,255] C` sentinel rejected; `-41..149` and `0..127`
  accepted). The human formatter handles absent/null ranges and renders the
  rejected raw bounds; unit tests cover the helper and formatter.
- **PowerControl class wording and sentinel units (F7)**: `get-power-control`
  class notes are generation-neutral (class 1 = Turing/pre-Blackwell
  descriptors; class 2 = 32-channel mVolt INFO-probe/class-2 descriptor set
  observed on Blackwell and Hopper/580). Writable identity `{0,23}` rows keep
  mW/mA units; mirror rows matched to a non-current unbounded-sentinel policy
  emit `unit: "raw"` / `unit_kind: "raw"` instead of labeling the same
  `5001000` sentinel mW vs mA across policy subtypes. Unit tests cover the
  unit selector and class wording.
- **PerfPolicies timer annotation (F8)**: `get-perf-policies` keeps raw
  `timer_ns` / `policy_timers_ns` and adds `timer_ns_kind: "unix_epoch"`,
  `policy_timers_ns_kind: "boot_uptime"`, and `timer_note` (observed on Linux
  580 H200: wall-clock epoch ns vs host uptime ns).
- **Empty `voltage_table` success marker (F10)**: `get-status` adds
  `voltage_table_note` when `voltage_table` is present with empty `entries`,
  clarifying that legacy `GetVoltages` success/empty is not proof of no
  voltage domains. Legacy fields/types are unchanged.
- **Audit metadata**: `core/src/nvapi_audit_catalog.json` sanity/notes/fields
  and the captured probe-shape fixture were updated for the fixes above
  (duplicate rail key disambiguation, thermal range gate, PerfPolicies timer
  kinds/note, `voltage_table_note`, class-2 wording, sentinel raw units).

`nvapi-rs` static/ABI review fixes (parallel submodule work, not re-verified
live here):

- **Private VFP mask seeds (Finding A)**: seed the full 256-byte mask per bank
  (bank 0 at `+4`, bank 1 at `+0xF4304` for status) instead of truncating to
  128 B; control seeds 256 B per bank at `+4` / `+0x212304`.
- **VoltRails bit indexing (Finding C)**: V1/V2 84-byte rail entries are
  indexed by mask bit (`base = STRIDE * bit`), not compact set-bit count.
- **PerfPstatesGetInfoPrivate V4 bit indexing (Finding D)**: 580 `0x432D0`
  slots use `slot = bit` for the frequency table, with the GB10 indexed layout
  kept separate.
- **ClientPStateLimitStatus stamp (Finding E)**: default struct stamp is
  `0x10088` (matching the 580 exact gate) instead of `0x100A4`.
- **Raw wrapper V1 defaults (D2/F6/F7)**: PerfPerfLimitsGet* and
  ThermalPmumonThermChannelsGetSamples raw wrappers default to the 580-accepted
  V1 stamps (`0x18FA4` / `0x33D34` / `0x14EF8` / `0x135B8`) rather than
  rejected V2/V3 defaults.
- **VFE var payload (Finding B)**: large-tier `PerfVfeVarGetInfo` no longer
  reads payload dwords from `296+4k`; small/large tier payload offsets are
  documented/marked for the 580 layout.
- **RamType 11/12/13 (F2)**: add the missing NVAPI enum slots 11/12/13
  (`HBM1`, `HBM2`, `SDDR4`) matching 580 handler `0xD670` so those driver
  values are representable instead of silently falling back to `Unknown`; RM
  HBM3 `0x14` still maps to default 0 in the 580 shim, so bus width remains
  the HBM signal.
- **Thermal target/range (F4/F5)**: non-primary thermal channels derive their
  target from descriptor `ch_type` rather than always `Gpu`, and `SensorDesc`
  ranges apply the same `[-50..200] C` / `max > min` plausibility gate.
- **VFP limits malformed memory slots (F6)**: malformed public-VFP memory
  slots (H200 127/128 placeholder records) are marked suspect and excluded
  from derived `vfp_limits.Memory` rather than presenting the 210 MHz
  placeholder span as a valid limit.
