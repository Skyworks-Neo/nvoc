# NVAPI compatibility audit — reusable executable process

This directory turns the one-off NVAPI compatibility audit into a repeatable,
two-step process that works for any GPU generation:

1. **Step 1 — deterministic native probe runner** (`nvoc-cli nvapi-audit`,
   implemented in `core/src/nvapi_audit.rs` + `core/src/nvapi_audit/` with the
   embedded catalog `core/src/nvapi_audit_catalog.json`): runs a
   hard-whitelisted catalog of read-only `nvoc-cli` probes on one GPU, captures
   identity/health/doctor state, guards every probe with a Linux kernel-log
   Xid scan or Windows Event Log `nvlddmkm` TDR/FECS check, and writes JSON +
   Markdown summary tables.
2. **Step 2 — agentic deep audit workflow** (`nvapi-rs-compat-audit.workflow.js`):
   consumes the runner JSON and runs the 8-family static + struct-version + RE
   + read-only live audit with dual-lens adversarial verification and synthesis.

Nothing in this process executes a mutating CLI command. The determinism of
Step 1 and the safety guardrails in both steps are what make it safe to rerun
on a future GPU/driver. The runner is now a native `nvoc-cli` meta command; no
standalone Python runner or test script lives under `tools/`.

## Files

| File | Purpose |
|---|---|
| `nvapi-rs-compat-audit.workflow.js` | Reusable Workflow script (meta phases `Probe` / `Verify` / `Synthesize`). |
| `README.md` | This usage/safety guide. |

The deterministic engine, catalog and tests live alongside the core crate:
`core/src/nvapi_audit.rs`, `core/src/nvapi_audit/`, and
`core/src/nvapi_audit_catalog.json`.

## Step 1 — deterministic native runner (`nvoc-cli nvapi-audit`)

### Quick start

Build the CLI from the repo root, then run the read-only audit:

```bash
cd /home/dgx/nvoc
cargo build --release -p nvoc-cli

# Full read-only survey on the target GPU
./target/release/nvoc-cli nvapi-audit \
  --gpu 0xF0100 --tag gb10-driver620 --out-dir ./nvapi-compat-audit

# JSON report to stdout (same schema as the written report)
./target/release/nvoc-cli -O json nvapi-audit \
  --gpu 0xF0100 --tag gb10-native --out-dir ./nvapi-compat-audit

# Small read-only self-test (identity/display/VBIOS info family)
./target/release/nvoc-cli nvapi-audit --only-family info --out-dir /tmp/audit-info

# Inspect the static catalogs without touching the GPU
./target/release/nvoc-cli nvapi-audit --list
```

Options (global `-g/--gpu`, `-O/--output`, `--nvapi`, `--nvml` are accepted;
`nvapi-audit` is a meta command like `doctor`/`list` and ignores the backend
choice; `-g/--gpu` restricts the audit to one target GPU as an NVAPI GPU id or
index, while omitting it enumerates the live `get-gpu-list` inventory and
audits every detected GPU sequentially in ascending GPU-id order — one JSON +
Markdown report pair per card (each report carries
`runner.gpu_selector_source=auto-multi` and marks its own row in
`environment.gpu_inventory[].selected`). Multi-GPU runs stop after the first
non-zero per-GPU result, skip the remaining cards, and return that failing
card's exit code):

- `--out-dir DIR` — output directory (default `./nvapi-compat-audit`).
- `--tag TAG` — optional tag included in report filenames.
- `--timeout SECS` — per-probe timeout (default `30`, must be finite and > 0).
- `--only-family FAMILY` — repeatable family filter: `info`, `meta`, `power`,
  `clock`, `vfp`, `thermal-fan`, `voltage`, `perf`.
- `--list` — print the read-only probe catalog and non-executed mutating
  catalog, then exit without touching the GPU.
- `--compare BASELINE_JSON` — diff verdicts/status against a previous report.
- `--no-xid-check` — explicitly disable the Linux kernel-log or Windows Event
  Log fault guard (Linux non-root fallback when logs are unreadable); CLI
  output is still scanned for Xid markers.
- `--skip-identity` — skip `get-info`/`doctor` identity capture and use a
  GPU-selector slug (`nvidia-smi` health check still runs).

**Windows / non-Linux behavior:** Linux uses the kernel-log Xid guard
(`journalctl -k`, `dmesg` fallback). Windows uses the Windows Event Log guard
(backend `windows_event_log`): it queries the `System` log and
`Microsoft-Windows-DriverFrameworks-UserMode/Operational` for event IDs
13/14/153/4101/10110/10111, keeps providers `nvlddmkm` (and `Display` 4101)
to avoid unrelated System-provider ID collisions, classifies FECS/TDR text,
and matches `GPUID:` against the target GPU (resolved canonical NVAPI GPU id
from domain-aware `pci_bus_id`, accepting the driver's hex rendering, decimal
and legacy bus-only 16-bit handles). A 30-second baseline window mirrors the
auto-optimizer instability baseline; any new target-GPU event at baseline or
after a probe aborts the run (`ABORTED_XID`, exit 3). Non-Linux hosts without a
configured Event Log source (e.g. macOS) auto-disable the guard with backend
`disabled (non-linux)` and an explicit report note (CLI stdout/stderr is still
scanned for Xid/PMU/RESET markers). `doctor` is
platform-aware: Linux-only shim interfaces (`0xBF75A81E`, `0x4E0B05ED`,
`0x7B9681DA`) are expected absent and Linux-absent matrix rows are optional on
Windows, giving `compat_ok=true` on a healthy Windows driver despite
`all_resolved=false`. `get-vbios-payload-status` classifies the Linux-only lane
as `UNSUPPORTED` (`linux-only`), and `get-edid` resolves the connected display
id from `get-display-list` dynamically (Linux fallback `0x00010001`).
`nvoc-cli nvapi-audit` spawns itself via `std::env::current_exe()` for each
probe (works for debug and release binaries; recorded as `runner.cli` in the
report). For a single-GPU run, `-O json` prints the raw report JSON document
(not the per-GPU `Execution` envelope), matching the written JSON file; when
the default multi-GPU auto mode audits more than one card it prints a JSON
array of per-GPU report documents. Human output prints the summary line +
artifact paths per audited GPU, with a `[nvapi-compat] gpu:` header line
before each card's block on multi-GPU runs.

Outputs are written to `--out-dir`:

- `nvapi-compat-<gpu-slug>-<tag-if-given>-<timestamp>.json`
- `nvapi-compat-<gpu-slug>-<tag-if-given>-<timestamp>.md`

`<gpu-slug>` is derived from `get-info` name/codename plus the GPU selector
(e.g. `nvidia-gb10-gb20b-0xf0100`). In multi-GPU auto mode each card gets its
own timestamped JSON + Markdown pair (the selector component keeps filenames
distinct), and `--tag` applies to every card's pair.

### Catalog

- **Read-only probes**: 63 probe entries covering all 58 read-only commands from
  the CLI inventory (plus meta `list`), with 4 high-value variants (positional
  domain status, I2C scan, private VFT `--domain sys`, NVML fan-info). Every
  entry has a stable `id`, `family`, `command`, exact `args`, `backend`
  (`nvapi`/`nvml`/`none`), `needs_gpu`, `nvapi_api`, `nvapi_id`, `sanity` hint
  and `notes`. `sanity` and `notes` are **manual audit annotations** from the
  GB10 620.73.04 reference run plus Windows 621.01/621.40 findings (labelled
  via `notes_basis`); they are not automatically derived from live output and
  do not by themselves set verdicts.
- **Mutating catalog**: all 88 mutating commands are listed with family, NVAPI
  API/ID and risk note. They are shown in the report table but are **never
  executed**.

Families: `info`, `meta`, `power`, `clock`, `vfp`, `thermal-fan`, `voltage`,
`perf` (select with repeatable `--only-family`).

Invocation shape per probe is normally:

```text
<cli> -O json --nvapi -g <gpu> <command> <args>
```

The native runner launches the CLI directly (no `timeout` binary is
prepended). `--timeout` (default 30 s) is enforced by the parent process: the
child gets its own process group, is killed as a group on Linux (`killpg`) on
timeout, and partial stdout/stderr from the initial read plus a bounded
post-kill drain (5 s) is retained in the probe record previews and scanned for
Xid / PMU-halt / RESET_REQUIRED markers.

Documented exceptions: NVML-only probes use `--nvml` in place of `--nvapi`;
meta commands (`doctor`, `list`, `diff-vbios`) omit backend/`-g`;
`get-gpu-list` omits `-g`; `diff-vbios` runs on two generated 64-byte temp
fixtures. Workflow live re-probes (Step 2) are separate from the runner and are
instructed to use `timeout 30 <cli> ...` with journal Xid checks.

### Report contents

Markdown contains:

- environment header (GPU/codename/GPU id/arch/driver/kernel/host/CLI/timeout/
  Xid guard/env stripped/health),
- coverage counts by verdict and a per-family verdict breakdown table,
- doctor interface resolution summary (total/resolved/missing, version/load
  error; the full per-entry resolution table with its actual `entry_count` is
  in JSON under `doctor_interfaces.entries`),
- family tables `| Command | NVAPI API / ID | rc | Status | Verdict | Notes |`,
- mutating catalog table (not executed),
- optional baseline diff table (with `--compare`).

JSON contains top-level keys `schema`, `generated_at`, `generated_at_utc`,
`tag`, `run_status`, `abort_reason`, `exit_code`, `gpu_slug`, `runner`,
`environment`, `doctor_interfaces`, `summary`, `probes`,
`mutating_not_executed`, `xid_events`, `compare`, `json_path` and `md_path`.
The schema id remains `nvoc.nvapi-compat-audit/v1` and is compatible with the
workflow's `probeJson` input and existing baseline reports. Each per-probe
record under `probes` includes `rc`, `ok`, `status`, `error`,
`selected_fields`, `elapsed_ms`, `verdict`, `verdict_reason`, `xid_check`,
stdout/stderr previews, `invocation`, `sanity`, `notes` and `notes_basis`.
`mutating_not_executed`, `xid_events` and `compare` are top-level report keys,
not per-probe fields. `runner.script` identifies the native implementation
(`core/src/nvapi_audit.rs`) and `runner.cli` records the resolved binary path.

### Verdict heuristics

`OK`, `UNSUPPORTED`, `ERROR`, `TIMEOUT`, `EMPTY`, `SUSPICIOUS`, `ABORTED_XID`,
`NOT_RUN`. Heuristics are deterministic and generation-agnostic:

- clean capability refusals (`supported:false`, `status_name`
  `NotSupported`/`NoImplementation`, `status_code -104`, an explicit
  `reason`/`last_error`, absent ROM BAR, Windows-only lane, known "not
  implemented"/"not present"/"n/a"/NVML `FailedToLoadSymbol`/`FunctionNotFound`/
  `NotSupported`) -> `UNSUPPORTED`; also command-scoped refusal text such as
  `get-legacy-gpc-rail-overvolt-limit`'s `baseVoltage entry not found` /
  `may not support` -> `UNSUPPORTED`. On GB10/GB20B, `get-legacy-gpc-rail-volt-range`
  returns `{ranges:[], supported:false, reason}` rather than a silent `[]`;
  `get-private-freq-domain-status` (no-arg and positional) returns direct-first
  measurements (`source=direct_measure`) or a structured `supported:false`
  refusal for the architecture-gated counter/FreqsEnum paths (GB10/SoC,
  unverified Hopper/GH100, unknown architectures). NVML `NotSupported`/
  `FunctionNotFound`/symbol-missing on `get-pstate-freq-range`,
  `get-supported-legacy-application-freq`, `get-fan-info --nvml` and
  `get-throttle-reasons` becomes a structured `supported:false` object; a
  successful fanless NVML `count=0` keeps rc0 with a note;
- error codes/messages -> `ERROR` (unless matching unsupported patterns);
- missing profile slot (`profile-show`/`profile-diff` "not found"/"no
  profile") -> `EMPTY`; other empty payloads (`null`/`[]`/`{}`/`""`, including
  a raw stdout of `null` that parses to JSON null rather than a parse failure)
  -> `EMPTY`; malformed JSON, or rc=0 empty/whitespace-only stdout for other
  commands -> `ERROR`; process timeout -> `TIMEOUT`;
- `doctor` verdicts: non-object output or a JSON object with no `entries` (or
  zero entries) -> `ERROR`; `resolved_count == 0` (`0/N` entries resolved) ->
  `UNSUPPORTED`; `OK` requires the platform-aware gate (`compat_ok: true` when
  present, plus non-null `interface_version`, no `load_error`, no
  `expected_missing`, a matched driver baseline (`baseline_status=matched`,
  e.g. Linux 580.173.02 = 543 shared + 4 legacy = 547, 620.73.04 = 592,
  620.70.10 = 592 matrix + 4 required legacy extras = 596; 610 and unmatched
  fail closed with no fake drift), and all expected interfaces
  resolved); legacy `all_resolved: false` alone is informational outside Linux
  because curated Linux-only IDs remain absent. Real
  `expected_missing`/`matrix_drift`, `load_error`, or null `interface_version`
  -> `SUSPICIOUS`;
- silent rc=0 empty output for `get-supported-legacy-application-freq` and
  `get-legacy-gpc-rail-volt-range` -> `SUSPICIOUS` (hides errors); this covers
  JSON `null`/`[]`/`{}`/`""` and zero-byte or whitespace-only stdout (the
  fixed CLI avoids this for the GB10 legacy-range case and NVML
  `NotSupported` cases by emitting the explicit reason object above);
- anomaly rules -> `SUSPICIOUS`: a successful dict response whose fields are
  all null/empty (`get-public-temp-limit` gets its specific
  temperature-limit reason), nested `last_error` on a successful response,
  5001 W / 5001000 / 1001000 / 1001 unbounded sentinels in power/watt field
  context (index/mask/bit fields excluded, so legitimate indices such as VFE
  `equ_control.entries[].index = 1001` are not flagged), `u32::MAX` sentinel,
  implausible `<1 MHz` values, `get-info` arch decoded as `Unknown`, all-zero
  private VFT defaults, supported=true all-zero fan policy, `get-status` rail
  sum exceeding **1.5×** `power_draw_w` at draw >=10 W when the CLI has NOT
  already self-disclosed it via `power_rails_sum_mismatch` +
  `power_rails_sum_note` (low idle draw excluded and annotated in CLI output),
  `power_summary` null, `get-pstate-freq-range` memory 0/0 **when the row
  claims `memory_clock_supported=true`** (explicitly unsupported memory
  domains carry `memory_clock_supported=false` + error and are not flagged),
  scan-returned-count-0 fake-OK only when there is no `probe_errors > 0` /
  `last_probe_error` evidence (a completed all-failed scan is not fake-OK),
  silent positional domain refusal without error/reason, wrong-domain
  `--domain sys` -> `msd`,
  `get-dnotifier` active level with null watts, `get-perf-policies`
  `decrease_reasons.bits=0` while doctor reports `GetPerfDecreaseInfo` QI
  NULL, and `get-thermal-channels` hotspot register decoding poison (17 C /
  below `GPU_AVG`). (`get-volt-rail-info` `vrm_devices.domain_ref` is opaque
  driver metadata, not a `rail_mask` bit, and is not flagged.)

**Heuristic coverage limits:** `sanity` and `notes` in the catalog are prior
manual-audit annotations from the reference GB10 audit, not verdict inputs.
Only the rules above run automatically, so probes whose manual notes say
`Audit SUSPICIOUS`/`WRONG-VALUE` without a deterministic rule (for example
`get-uuid` UUID formatting, `get-throttle-reasons` when the legacy 9-bit
fallback omits Board Limit/Reliability, `get-rated-tdp` field semantics,
`get-pstate-global-freq-offset` silent zero,
`get-temp-limit`/`get-lock-status` semantics, `profile-diff` partial live
comparison when a slot exists) can still show `OK` or `EMPTY`. Treat those
annotations as review leads, inspect `selected_fields`/output previews, use
`--compare` against a baseline, and let the deep workflow verify them; a future
generation regression in a non-heuristic behavior is not guaranteed to change
the automated verdict.

### Baseline diff across GPU generations (`--compare`)

```bash
./target/release/nvoc-cli nvapi-audit \
  --gpu 0xNEWGPU --tag nextgen --out-dir ./nvapi-compat-audit \
  --compare ./nvapi-compat-audit/nvapi-compat-nvidia-gb10-gb20b-0xf0100-gb10-driver620-<ts>.json
```

The diff matches probes by stable `id` and reports verdict changes, status
changes, new probes and missing probes (summary + per-change table in Markdown,
machine-readable under `compare` in JSON). This is the quickest way to see how
a new GPU/driver generation differs from a known baseline before the deep audit.

### Safety model (native runner)

- **Hard whitelist**: only commands present in the embedded read-only catalog
  can launch; `assert_probe_allowed` refuses non-`read-only` modes, commands
  not in the whitelist, mutating-pattern names, and any `--force` argument.
  The CLI parser does not expose `--force` or any mutating opt-in on
  `nvapi-audit`.
- **All `NVOC_*` env stripped from child env**: every environment variable
  beginning with `NVOC_` is removed before spawning, covering dangerous
  write/measurement overrides (`NVOC_ALLOW_COUNTER_MEASURE`,
  `NVOC_GB10_ALLOW_COUNTER_MEASURE`, `NVOC_GB10_DISABLE_DIRECT_MEASURE`,
  `NVOC_ALLOW_VFE_VAR0_WRITE`, `NVOC_GB10_ALLOW_*`, `NVOC_GB10_DISABLE_*`) and
  behavior-changing probe controls (`NVOC_ALLOW_FREQS_ENUM`,
  `NVOC_FREQ_ENUM_SWEEP`, `NVOC_CLK_MASK_SEED`, `NVOC_NVAPI_PATH`,
  `NVOC_NVML_PATH`, `NVOC_LINUX_VBIOS_ROOT`, and any future `NVOC_*`).
  Stripped names are recorded in the report.
- **GPU health check**: `nvidia-smi` and a `--query-gpu` call are checked for
  failure / "requires reset" / "GPU is lost" markers before probing; unhealthy
  GPU aborts with exit code 4.
- **Xid / Windows Event Log guard**: on Linux, kernel log (`journalctl -k -b`,
  `dmesg` fallback) is scanned for `Xid`, `PMU has halted`, `RESET_REQUIRED`;
  on Windows, the Event Log guard queries `nvlddmkm` TDR/FECS events
  (`System` IDs 13/14/153/4101 and `DriverFrameworks-UserMode/Operational` IDs
  10110/10111, provider-filtered, `GPUID:` matched to the target GPU) with a
  30-second baseline window. Both run at baseline, preflight, after every
  probe, and in a final scan (CLI stdout/stderr is also scanned, including
  partial output retained from a timed-out probe's initial timeout and
  post-kill drain). Any hit stops the run immediately: remaining probes are
  `NOT_RUN`, run status becomes `ABORTED_XID`, exit code 3, and
  `runner.xid_guard_summary` records the failing phase/source. If no guard
  backend is readable, the runner fails closed unless `--no-xid-check` is
  passed explicitly (Linux non-root fallback; CLI output is still scanned).
- **No mutating/raw probes**: the runner only invokes catalogued read-only CLI
  commands; it never issues raw NVAPI writes, RM writes, or counter-measure
  paths. `get-private-freq-domain-status` relies on the CLI's existing GB10
  direct-measure guard; never call `0xFB8F61EC` / RM `0x20809018` on GB10/SoC.
- **Identity/doctor**: `get-info`, `doctor`, `nvidia-smi`, `uname`, driver
  version and date are captured first; `doctor` is a QI null-check only.

Exit codes: `0` completed, `2` usage/baseline error, `3` ABORTED_XID,
`4` GPU unhealthy/requires reset, `5` preflight/Xid-guard failure.

## Step 2 — agentic deep audit workflow

The workflow script is parameterized and has no filesystem access of its own;
its agents use the standard tools. Run it through the Workflow tool with:

```js
{
  repo: "/home/dgx/nvoc",
  cli: "/home/dgx/nvoc/target/release/nvoc-cli",
  gpuId: "0xF0100",
  auditDir: "/home/dgx/nvoc-vbios-lab/nvapi-compat-audit-gb10",
  probeJson: "/home/dgx/nvoc-vbios-lab/nvapi-compat-audit-gb10/nvapi-compat-nvidia-gb10-gb20b-0xf0100-gb10-native-<ts>.json",
  gpuDesc: "NVIDIA GB10 (GB20B Grace-Blackwell SoC), aarch64 Linux, KMD/NVAPI 620.73.04"
}
```

`probeJson`, `auditDir`, `repo` and `cli` must be absolute paths; `gpuId` is an
NVAPI GPU id (`0x...`). `probeJson` is the JSON report written by
`nvoc-cli nvapi-audit` (or emitted by `-O json`). `gpuDesc` is free-text
generation context (name, SoC, driver, architecture) used to bias expectations.

### Phases

1. **Probe** — 8 family agents run in parallel (`pipeline`), each reading
   `probeJson`, repo sources (`cli/src/lib.rs`, `core/src/*`,
   `nvapi-rs/src/*`, `nvapi-rs/sys/src/*`), and `docs/reverse-engineering/nvapi/*`
   (plus the GPU crash archive when relevant). Families: `01-info`,
   `02-power`, `03-clock`, `04-vfp`, `05-thermal-fan`, `06-voltage`, `07-perf`,
   `08-interface-matrix` (cross-cutting QI table / struct-version / shim / SoC
   matrix). Each writes `<auditDir>/<NN-family>.md` and returns structured
   findings, commands, struct-version rows and missing-interface rows.
2. **Verify** — every finding is adversarially checked by two independent
   lenses (`CODE_STATIC` and `RUNTIME_LIVE`) via `parallel` inside `pipeline`.
   Agreement (CONFIRMED/REFUTED/PARTIAL/UNVERIFIED) stands; disagreement or a
   missing lens triggers an adjudicator agent with fallback classification.
3. **Synthesize** — one synthesis agent reads all family reports + runner JSON
   and the verified findings digest, writes `<auditDir>/SUMMARY.md` and
   `<auditDir>/SUMMARY.json`, and returns the structured summary (coverage,
   severity/verification counts, family summaries, struct-version matrix,
   missing interfaces, safety summary, adaptation notes, limitations).

The workflow is read-only by construction: prompts forbid mutating commands,
`--force`, and all `NVOC_*` env overrides; any optional live re-probe must use a
catalogued read-only command under `timeout 30` plus journal Xid checks, and is
skipped entirely if the runner report is not `COMPLETED` or healthy. It writes
only reports under `auditDir` (and `/tmp` scratch) and never edits product code
or commits.

## Adapting to a new GPU generation

1. Build the CLI for the target tree: `cargo build --release -p nvoc-cli` (or
   the repo's xtask build command) and confirm `nvoc-cli --version`/`--help`
   and `nvoc-cli nvapi-audit --help`.
2. **Run the native runner first** on the new GPU/driver with a new tag/out-dir
   and compare against the previous generation's baseline:
   ```bash
   ./target/release/nvoc-cli nvapi-audit \
     --gpu 0xNEWGPU --tag newgen-driverXXX --out-dir ./nvapi-compat-audit \
     --compare ./nvapi-compat-audit/<old-generation-report>.json
   ```
   Review:
   - health/Xid status and doctor resolution summary (newly missing or newly
     resolving QI IDs),
   - changed verdicts/status rows and any new probes,
   - `SUSPICIOUS` notes and `selected_fields` for sentinel/unit/plausibility
     changes on the new generation.
3. Run the deep workflow with the new `probeJson` (the JSON path printed by
   `nvoc-cli nvapi-audit`) and a new `auditDir`, passing an accurate `gpuDesc`.
   If a new command family appears, add read-only entries to the embedded
   catalog (`core/src/nvapi_audit_catalog.json`) and mutating entries to the
   mutating section before rerunning; update the catalog tests and RE docs
   under `docs/reverse-engineering/nvapi/` as the workflow uncovers new
   accepted stamps / interfaces.
4. Compare the new `SUMMARY.md`/`SUMMARY.json` against the previous generation's
   summary. For GPU families with a different shim (Windows, x86-64, ARM64,
   non-SoC dGPU), expect the interface-matrix family to re-derive the QI table
   and struct acceptance matrix for that driver; do not assume GB10/GB20B
   guards or gates apply elsewhere.

## Development checks

There are no Python scripts under `tools/`; the runner is native Rust. Check
the CLI and the embedded audit engine with:

```bash
cd /home/dgx/nvoc
cargo fmt -p nvoc-cli -- --check
cargo check -p nvoc-cli
cargo clippy -p nvoc-cli --all-targets -- -D warnings
cargo test -p nvoc-cli --lib
cargo test -p nvoc-core nvapi_audit
# nvapi-rs is a separate workspace (excluded from the root Cargo.toml), so
# nvapi/nvapi-sys tests must use --manifest-path rather than root -p:
cargo test --manifest-path nvapi-rs/Cargo.toml -p nvapi --lib
cargo test --manifest-path nvapi-rs/Cargo.toml -p nvapi-sys --lib
cargo build --release -p nvoc-cli
./target/release/nvoc-cli nvapi-audit --help
./target/release/nvoc-cli nvapi-audit --list
```

The workflow script has no external runtime dependencies; validate it in the
workflow runtime or a JavaScript syntax checker supporting ES modules.
