# H100 / GH100 first-live `nvapi-audit` adaptation (Linux 580.173.02)

Status: static/offline preparation for the first H100 hardware run; **no live
GPU/NVAPI/NVML probe was executed while preparing this record**. The existing
H100 report `nvapi-compat-audit/nvapi-compat-gpu-0xf0100-20261218-153335.*`
remains the record of the initial (selector-blocked) run; that report file is
not present in this checkout. See
[`hopper-h200-580-173-02-readonly-audit.md`](hopper-h200-580-173-02-readonly-audit.md)
for the later H200 SXM read-only audit that confirmed the GH100 raw identity
(id `0x180`, implementation `0`, revision `0xA1`) on the same driver family.

## Host and driver surface

- Two H100 GPUs: PCI `0000:98:00.0` / `0000:d8:00.0`, NVAPI GPU IDs `0x9800` /
  `0xD800`, driver 580.173.02.
- Local `libnvidia-api.so.1` QI table statically parsed (file offset `0xAD280`,
  547 × 16-byte `{u64 fnptr, u32 id, u32 pad}` entries):
  - 543 rows shared with the 620.73.04-derived 688-row matrix
    (191 Wrapped + 352 Unwrapped);
  - 49 620-matrix shim rows absent from 580: 48 Unwrapped + `NvAPI_GPU_GetUUID`
    (`0xDC95673D`, Wrapped);
  - 4 legacy `NvAPI_Unnamed_*` all-zero-pad entries not in the 620 matrix:
    `0x49D79D13`, `0x5F46AFE7`, `0x6D15CC29`, `0x9D95ACBF`;
  - the 96 LinuxAbsent matrix rows remain expected absent.
- The 580 baseline is therefore `linux-580.173.02`, `baseline_expected=547`
  (543 + 4), `degraded_missing=["NvAPI_GPU_GetUUID"]`,
  `newer_surface_missing=48`, and `legacy_extra=4/4`. The build branch
  (`r582_69`) is not used to infer the driver major.

## GH100 architecture and identity

- `0x180` is modeled as `NV_GPU_ARCHITECTURE_GH100` /
  `Architecture::GH100` + `GH100Raw` as a **hypothesis** filling the slot
  between GA100 `0x170` and AD100 `0x190`. Public NVIDIA `nvapi.h` has no
  GH100 enum (only GA100/AD100/GB200), so this table entry is not
  header-verified. Live H100 `GetArchInfo` raw id/implementation/revision
  remains to be confirmed by the ignored read-only test
  `nvapi-rs/tests/hopper_h100_identity_live.rs` (which pairs NVML by PCI/UUID,
  not enumeration index).
- `gpu_type` falls back to `ServerHopper` on GH100 arch or H100/H200/H800/H20/
  GH200 tokens when the Linux short name/codename is empty; `supports_xbar_offset`
  and GUI/TUI arch hints include Hopper.

## Safety gates

- Counter-based `MEASURE_FREQ` (`0xFB8F61EC`, RM `0x20809018`, V1/V2 detail and
  batch fallback) is blocked on GB10, unverified Hopper/GH100 and unknown/
  unreadable architectures unless explicitly opted in
  (`NVOC_ALLOW_COUNTER_MEASURE` / GB10 legacy env; the audit strips all
  `NVOC_*`).
- `get-private-freq-domain-status` is direct-first on both positional and
  no-arg paths using the safe direct path (`0x527FC458`, RM `0x20809006`);
  blocked counter paths return `supported:false` with an architecture reason.
- FreqsEnum selector sweeps (`0x40BDDB36`, RM `0x2080901a`, selectors 0..=9)
  are gated fail-closed in `nvapi-rs` on GB10/SoC, Hopper/GH100, unknown and
  unreadable arch (explicit opt-in `NVOC_ALLOW_FREQS_ENUM=1` /
  `NVOC_FREQ_ENUM_SWEEP=<max>`); the 580 shim handler does not validate
  selectors.
- No write, `--force`, VBIOS payload/override, or counter call is run by the
  read-only audit.

## Other first-live adapters

- Audit GPU selector preflight: omitted `-g` enumerates the live inventory and
  audits every card sequentially in ascending GPU-id order (one report pair
  per card, `gpu_selector_source=auto-multi`, selected inventory row bound to
  the card); a failing card stops the batch and supplies the exit code.
  Explicit index/id maps to canonical `0x9800`/`0xD800` and binds
  PCI/UUID/name to the selected device.
- No-ROM-BAR sysfs error is platform-neutral (`no option-ROM` preserved for
  UNSUPPORTED classification).
- NVML queries preserve root status: `num_fans` fanless `0` is a success with
  a note; `NotSupported`/`FunctionNotFound`/missing symbol become structured
  `supported:false`; P-State rows expose `core_clock_supported` /
  `memory_clock_supported` and per-domain errors; legacy application clocks
  distinguish unsupported from a genuine empty list; throttle reasons prefer
  `nvmlDeviceGetCurrentClocksEventReasons` (11 bits incl. Board Limit `0x200`
  / Reliability `0x400`) and fall back to the legacy 9-bit API with preserved
  violation-status errors.

## Verification still requiring explicit approval (read-only only)

1. `info` family with explicit `-g 0x9800`: confirm raw arch/implementation/
   revision, short/full name, RAM type/bus width/foundry, `get-info` output.
2. `clock`/`info.get-throttle-reasons`/`get-pstate-freq-range`/fan commands:
   confirm NVML memory pstate support and throttle event mask vs `nvidia-smi`.
3. `vfp` family: confirm direct measured values and FreqsEnum gate refusal;
   do not enable the counter fallback or FreqsEnum opt-ins
   (`NVOC_FREQ_ENUM_SWEEP`, `NVOC_ALLOW_FREQS_ENUM`).
4. Compare direct MEM readings vs NVML memory clock once approved, to verify
   the presumed HBM3 `mem_scale_divisor` (÷4) and VFP sparse-record layout
   assumptions before any change to those tables. Trust the measured comparison
   over this document/table: if direct MEM÷4 disagrees with NVML `clocks.mem`
   (or `get-info`/AllClocks M(4)), record both raw values and update the
   divisor table rather than forcing the presumed ÷4.
