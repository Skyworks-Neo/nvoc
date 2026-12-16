# Windows 621.40 / RTX 4060 Laptop (AD107-B) NVAPI compatibility audit

Read-only Windows-side companion to
[`windows-621.01-rtx2070-nvapi-compat-audit.md`](windows-621.01-rtx2070-nvapi-compat-audit.md)
and [`gb10-gb20b-620.73.04-nvapi-compat-audit.md`](gb10-gb20b-620.73.04-nvapi-compat-audit.md).
It records the static `nvapi64_impl.dll` 621.40 handler/QI audit, the native
`nvapi-audit` runs for the RTX 4060 Laptop (AD107-B, GPU `0x0100`), the
621.40 QI delta against R610.74/621.01, the V3 counter-measure TDR removal,
and the remediation landed on branch `fix/pwr-cur-limit-index` on 2026-12-15,
including the cross-platform Windows Event Log Xid/TDR/FECS guard added after
the audit.

## Scope and environment

- **Static target:** `reverse/nvapi64-62140/nvapi64_impl.dll` (local,
  gitignored; image base `0x180000000`, SHA-256
  `c499aaf3e08e98e055aad31785834d3de57281ee73ddeecc40335dd086c17582`,
  5,683,888 bytes). `nvapi_QueryInterface` table VA `0x180503000`, 2,350
  entries / 2,348 unique IIDs (two duplicate identical entries), 2,095 unique
  handlers, terminator `0x18050C2E0`.
- **Live host:** Windows x86_64, NVIDIA GeForce RTX 4060 Laptop GPU, AD107-B,
  VBIOS `95.07.16.40.f7`, GPU selector `0x0100`.
  - Baseline (21:09) and intermediate post-fix (22:05) runs: driver **621.40**.
  - Final verification run (22:45): the host driver had changed to
    **621.47** (`nvidia-smi` observed; the 621.47 binary was not statically
    audited). Behavior for all 62 audit probes matched except the documented
    621.47 `power.get-power-command` unset value handled below.
- **Safety posture:** every live probe was a read-only CLI GET / `nvapi-audit`;
  no mutating command, `--force`, registry/VBIOS-override clear/write,
  `C:\ProgramData\nvoc` profile write, or `NVOC_*` override was performed.
  Every live run stripped `NVOC_ALLOW_VF_WRITE_PROBE`/`NVOC_ALLOW_PWR_CMD_WRITE`;
  `nvapi-audit` additionally strips all `NVOC_*` from child processes. All 88
  mutating commands remained catalogued and unexecuted.
- **TDR incident and V3 exclusion:** during V3 counter-measure probing on this
  host, repeated `0xFB8F61EC` V3 calls (stamp `0x30178`) triggered GPU TDRs
  after a failed V3 call poisoned the rest of the in-process measurement
  family. Windows System Event Log confirms the Windows V3 failures also
  reached the GSP: Event ID 14 on `\Device\Video8` carries the GSP dump
  `32575b7c 000060d8 00000000 202f33f0 202f3460 202f34d2 202e6a4a 202e75b4`
  at the same timestamp as Event ID 153 `UCodeReset TDR occurred on
  GPUID:100` (e.g. 2026-12-15 22:22:26, 22:22:39, 22:22:41, 22:22:43,
  22:22:46, 22:22:50; the `\Device\VideoN` index shifted as the GPU reset).
  This is the same counter-measure V3 → RM `0x20809018` path that halts the
  GSP PMU on GB10 Linux, so Windows V3 death is a GSP-level failure too, with
  the Windows-only `-1`/`-104` poisoning and TDR reset sequence as its
  observable API/OS symptoms. All V3 runtime call paths were then removed; the
  final live audit contains **no V3 call**. A single isolated V3 repro is
  deferred until explicit user authorization and was not run for this report.
- **Local reports (gitignored, uncommitted):**
  - `reverse/nvapi-compat-audit-win621-4060l/nvapi-compat-nvidia-geforce-rtx-4060-laptop-gpu-ad107-b-0x0100-win621-rtx4060l-20261215-210912.{json,md}`
    (621.40 baseline)
  - `reverse/nvapi-compat-audit-win621-4060l/nvapi-compat-nvidia-geforce-rtx-4060-laptop-gpu-ad107-b-0x0100-win62140-postfix-20261215-220520.{json,md}`
    (621.40 intermediate)
  - `reverse/nvapi-compat-audit-win621-4060l/nvapi-compat-nvidia-geforce-rtx-4060-laptop-gpu-ad107-b-0x0100-win62147-postfix-final-20261215-224545.{json,md}`
    (621.47 final)
  - `reverse/nvapi-compat-audit-win621-4060l/nvapi-compat-nvidia-geforce-rtx-4060-laptop-gpu-ad107-b-0x0100-win62147-eventlog-guard-20261215-225433.{json,md}`
    (621.47 final with Windows Event Log guard active: `windows_event_log`
    backend, baseline clean, all 62 probes checked, 46 OK / 13 UNSUPPORTED /
    1 ERROR / 2 EMPTY / 0 SUSPICIOUS / 0 Xid events)
  - Phase-A family reports: `reverse/audit-win62140-4060l/01-info.md` through
    `08-interface-matrix.md`; `doctor-win62147.json`.
- **Committed evidence:** `docs/reverse-engineering/nvapi/evidence/query-interface-table-win621.40-rtx4060l.txt`.

## Audit result (baseline → final)

All runs: `62/62` probes executed, `88` mutating commands never executed,
`xid_events: 0`, nvidia-smi health normal before/after, `doctor` 90 curated
entries / 89 resolved, `compat_ok:true`, `matrix_drift:false`, matrix
`683/688` resolved (`589/589` Windows shims; 96 `linux_absent`, 94 resolved).

| Verdict | 621.40 baseline | 621.40 intermediate | 621.47 final |
|---|---:|---:|---:|
| OK | 43 | 45 | 46 |
| UNSUPPORTED | 12 | 14 | 13 |
| ERROR | 2 | 1 | 1 |
| EMPTY | 3 | 2 | 2 |
| SUSPICIOUS | 2 | 0 | 0 |
| TIMEOUT / ABORTED_XID / NOT_RUN | 0 | 0 | 0 |

The guard-active rerun on 621.47 (`windows_event_log` backend, no
`--no-xid-check`) produced the same verdict counts with all 62 probes guarded
and `xid_events: 0`.

The only remaining `ERROR` is `info.get-i2c`: on this Windows driver
`NvAPI_I2CReadEx` returns generic `NVAPI_ERROR (-1)`. The DLL worker collapses
RM `-19` (NACK-like) and unmapped defaults to generic `-1`, so the CLI reports
a failed read rather than claiming a NACK or "no device". `EMPTY` entries are
the absent `daily` profile slots (`profile-show`, `profile-diff`).
`get-vbios-payload-status` is truthfully `UNSUPPORTED` (`linux-only`) on
Windows.

The final `nvapi-audit` compare against the 621.40 baseline reports four
verdict-level changes (`info.get-display-list` EMPTY→OK, `info.get-edid`
ERROR→UNSUPPORTED, `power.get-dnotifier` SUSPICIOUS→OK,
`power.get-pwr-cur-info` SUSPICIOUS→OK). Several more commands changed output
without changing verdict (notably `get-private-freq-domain-status`, see
below).

## Confirmed Windows 621.40 findings and fixes

| Area / command | Evidence (handler VAs, stamps, live behavior) | Fix landed |
|---|---|---|
| `vfp.get-private-freq-domain-status` + **V3 removal** | Direct handler `0x1802230B0` requires exact stamp `0x1000C`, maps `a2[1]` via `0x18017C820`, sets RM `0x20809006` (escape `0x07000049`), writes kHz at `+8`; no arch gate. Counter handler `0x180222560` accepts V1 `0x10020`, V2 `0x20020`, V3 `0x30178` and uses RM `0x20809018`. On 621.40 Counter V3 returns `NVAPI_ERROR (-1)` for domain entries ≥3 and poisons subsequent same-process measurement calls with `-104`; repeated V3 threads correlate with live TDRs. | No-arg path now measures **direct first** (`QueryNvapiClkDomainFreqDirect`) for every mapped domain; a non-empty direct result skips the counter batch and returns `supported:true`, `source:"direct_measure"` with all 7 domains (Gpc/Xbar/M/Sys/Hub/Disp/Host). The V3 batch (`0x30178`) was removed from `nvapi-rs` runtime entirely (`clk_domain_freqs_batch` = direct first, then per-domain V1/V2 only for non-GB10 domains direct could not read); sys V3 struct/constants/tests removed and counter docs warn. Remaining all-skipped/empty result is explained `supported:false` + reason. |
| V3 counter handler root cause (static, 621.40) | Decompile of `0x180222560`: accepts V3 stamp with no architecture gate; unconditionally passes header `a2[1]` through `0x18017C820` to write a single RM domain-mask bit; copies `count` (u8 at API `+11`) entries with **no bounds check** against the 0x178-byte caller struct; forwards raw per-entry domain bytes to the internal 32-byte entry array and calls RM `0x20809018` (escape `0x07000109`). Live Windows evidence: Event ID 14 `\Device\Video8` GSP dump `32575b7c 000060d8 00000000 202f33f0 202f3460 202f34d2 202e6a4a 202e75b4` paired with Event ID 153 `UCodeReset TDR occurred on GPUID:100`; pre-Ada T10 V3 stalled RM and marked the GPU lost. | Runtime V3 call eliminated (see above). Any future single V3 repro requires explicit authorization and isolated health checks; no V3 call exists in the product path. |
| `power.get-pwr-cur-info` | OCP summary rendered sentinel `5001000` as `default_A/max_A=5001.0` and `default_mA=5001000` → audit SUSPICIOUS. | `power_ocp_summary_row` reuses sentinel classification: `*_raw` retained, `*_A`/`*_mA` null for unbounded sentinel, plus `is_unbounded_sentinel`, `unbounded`, `display`. Live `msvdd_ocp` is now null/raw-sentinel; audit OK. |
| `power.get-dnotifier` | Active D1 Unlimited legitimately reports `watts:null`; sanity rule flagged any active null watts as SUSPICIOUS. | Sanity now treats D1 Unlimited null watts as valid semantics (only active D2–D5 null watts flag). Live audit OK. |
| `info.get-display-list` / `info.get-edid` | Mixed laptop with no NVIDIA-connected display: display list succeeded empty; EDID probe still hardcoded `0x00010001` and got `NVAPI_INVALID_ARGUMENT (-5)` → ERROR. | Display enumeration is stateful (`Connected` / `SuccessfullyEmpty` / `UnsupportedOrError`); `SuccessfullyEmpty` skips EDID probing with status `no-nvidia-display` and clean UNSUPPORTED reason instead of a bogus fallback probe. Linux fallback preserved. |
| `power.get-power-command` (621.47) | Live 621.47 returns `value=4294967295` with `unset:true` for an unset lease cell (0xFFFFFFFF xOCD sentinel); sanity flagged u32::MAX in output. | Sanity exempts `value:u32::MAX` when top-level `unset:true` documents it; added unit test and catalog note. 621.47 final audit OK. |
| `meta.doctor` | Doctor matrix summary existed internally but was dropped from JSON projection. | `matrix_summary` is preserved in doctor/audit output (688 total / 683 resolved / 589 shim / 192 wrapped / 400 unwrapped / 96 linux_absent / 94 resolved). |
| `info.get-vbios` | VBIOS image handler `0x1801A9B50` accepts V2 only at exact 1,024,000 B (escape `0x0700003E`); security block `0x1801AA9D0` accepts structured V1 `0x1000C` / V2 `0x21010` / V3 `0x31014` and V2/V3 expose RM slot-1 `escDataOEMInfo`; status string handler `0x18010BB30` returns `"Unexpected value "` sentinel. | Requested cap starts at the exact 1,024,000 cap (`driver_capped` indicates host-side extension/fallback); CLI adds `security_flags`, `security_decoded` (layout_version/date/mode/status, V2/V3 second date + `esc_data_oem_info` + V3 trailing words), `oem_info`, `mxm_version`, `status_string`, `status_string_raw`, `status_string_note`, `status_string_known_sentinel`. Catalog/tests updated. |
| `perf.get-boost-locks` | PerfClientLimits GetStatus handler `0x18028DBC0` yields 7 entries (id 0..6); schema lacked `supported`/raw status. | `BoostLockProbe` returns decoded entries (`supported:true`) or raw `status_code`/`status_name`; CLI/catalog/tests updated. Live 621.47: `supported:true`, 7 entries. |
| `perf.get-framerate-limit` | DRS 621.40 GetSetting `0x1803C6060` blacklists legacy setting `0x10834FEE` (table 1 index 96 flag 1) → `-160 NVAPI_SETTING_NOT_FOUND`; allowed replacement `0x1057EB71` (index 94 flag 0) unproved/unused. | `FramerateLimitProbe` preserves raw `status_code`/`status_name`; CLI emits `-160/SettingNotFound` with explanatory note; legacy `supported` computation remains status-based. Pynvoc output updated. |
| `voltage.get-lock-status` | CLI kept only display `id` 1..7, hiding raw PerfClientLimits enum 0..6. | Added `perf_limit_id` 0..6 while retaining `id` 1..7. Catalog fields/sanity updated. |
| `clock.get-private-legacy-pstates20-freq-domain-info` | Pstates20 write path does not echo version/mask/stamp; checks are caller-prefill invariants, not driver echoes. | CLI replaces `stamp_echo_verified` with `stamp_tier_known` + `stamp_note` honest wording; source comments/docs corrected. |
| `clock.get-subdomain-freq-ratio` / TopRels | Windows 621.40 Ada returns 11 relation records with GetInfo payloads 0 and GetControl dwords 0 (not an empty table and no ratio carrier); Ava/Ampere live `-1`, Pascal/Turing `-103`. | TopRels availability gate requires a ratio carrier (`payload > 1`); CLI note distinguishes empty table / no carrier / no read; docs corrected. Live output explains no carrier and no fake 0.0 ratio. |
| `info.get-i2c` | I2C worker `0x18017D7E0` accepts stamps `{0x10030,0x20038,0x30040}`, collapses RM `-19`/unmapped defaults to generic `-1`; public `I2CRead -104` triggers Ex fallback. | Driver V3 stamp corrected to `0x30040`/64 B; scan wording now says generic NVAPI error, NACK not distinguishable, not proof of no device. Remains ERROR by design. |
| `thermal-fan.get-fan-curve` / legacy policy / temp limit | Probe gate `0x200DC` then conditional `0x2004C` only on `-9/-3`; legacy V2 all-zero block on EC-managed mobile; V1 temp-limit ladder `0x1034C` and policy_id 0 `Unspecified`. | Probe gate wording corrected (Windows 621.47 emits only `0x200DC` + legacy `0x10038`); mobile EC wording; `ThermalPolicyId::Unspecified=0` and V3 decode test added. |
| `voltage.get-legacy-gpc-rail-volt-range` / overvolt | Pstates20 baseVoltage exposes no Core/GPC range entries on this GPU; old reason blamed GB10 only. | Platform-neutral reason "legacy GPC rail voltage-range table is not exposed by this driver"; legacy rail/boost docs note `0x10028/40B` handlers `0x1801CB810`/`0x1801CC330`. |
| VFP/VFE/rated-TDP/escapes static corrections | 621.40 public VFP stamps `{0x11C28,0x21C28,0x35B0C}` (GetStatus), `{0x12420,0x22420}` (Get/SetControl, `-9` on `0x12421/0x22421`); VFP RM `0x2080902B/2C`, Set shadow `0x2080902A`+SET `0x2080D02D`, escape `0x07000049`. VFE handlers `0x1802B5110/4640/6810/6550/5A90/78F0`, VarInfo 5 stamps incl. `0x15F424`, VarControl 3 stamps incl. `0x3ABBC`/43,964 B, VarSet RM `0x2080E0B4`, escape `0x070001C6`; VarSet elevation gate unverified. Rated-TDP slot order `+16,+32,+20,+28,+24` → `[mode_0,mode_4,mode_1,mode_3,mode_2]`. BarInfo escape `0x0700004D`; VBIOS image escape `0x0700003E`; I2C V3 64 B. | Source/catalog/test docs updated with handler VAs, exact stamps, RM commands, and acceptance criteria; rated-TDP test fixture corrected; typo `0x40BDDDB36`→`0x40BDDB36`; ClkDomains V2/V1 checks renamed to caller-prefill invariants (handler does not echo version/mask). |
| Audit/scripts/tooling | Catalog notes provenance mixed GB10/Windows; stale probe counts; `i2c` scan phrasing implied NACK; `nvapi_audit` meta catalog snapshot. | Catalog updated to 62 probes / 90 doctor entries / 688 matrix rows with mixed manual annotation basis; later 63 probes with `power.get-power-rails`; `tools/README.md` provenance updated; tests updated (`meta.doctor` matrix_summary, `get-vbios` fields, headers). |
| Audit harness / Windows Event Log guard | Windows previously auto-disabled the Linux kernel-log Xid guard (`disabled (non-linux)`), so probe-induced TDRs (observed in Event Viewer as `nvlddmkm` EventID 153/14 at 22:25–22:27) were not detected. Querying `System` by EventID alone also matches unrelated providers (observed Wininit ID 14, Kernel-Boot ID 153). | Cross-platform guard added: Linux `journalctl -k`/`dmesg` behavior unchanged; Windows queries `System` + `DriverFrameworks-UserMode/Operational` event IDs 13/14/153/4101/10110/10111, filters providers `nvlddmkm` (and `Display` 4101), classifies FECS/TDR, matches `GPUID:` hex/decimal against target GPU (`pci_bus * 256`), and uses a 30-second baseline mirroring auto-optimizer criteria. Any new target-GPU event aborts as `ABORTED_XID` (exit 3). Tests cover parser/provider false positives, GPUID matching, fake-source baseline/probe aborts, and Linux path preservation. |

## Adversarial review follow-ups (2026-12-15)

Post-merge review of the 621.40 remediation found and fixed four follow-up
defects plus one catalog coverage gap (unit/regression tests added; `cargo fmt`,
workspace + `nvapi-rs` clippy, and workspace tests pass on Windows):

- **Python mobile fallback domain mapping:** `normalize_status` passed
  ClkDomains GET_CONTROL record bits directly into
  `QueryNvapiClkDomainFreqsBatch`; on mobile GPUs (`extended_domain[]` all
  zero) record bits 2/3/4/7/9 were interpreted as MEASURE_FREQ indices
  2/3/4/6/5, mis-requesting Pclk/Hotclk and mislabeling values. The
  record→measure translation now lives in shared
  `nvoc_core::clk_domain_record_bit_to_measure_domain` and is used by both
  CLI and Python.
- **Windows Event Log guard fail-closed:** `EvtNext` failures other than
  `ERROR_NO_MORE_ITEMS` now return `None` (preflight/scan failure) instead of
  returning a partially scanned event list as if clean.
- **Windows Event Log multi-GPU target binding:** the guard previously
  refined the target from the first `nvidia-smi` row unconditionally, so an
  NVML index selector such as `-g 1` or a second-GPU id guarded GPU 0.
  Target resolution now maps indices `< 256` to the matching health row and
  matches GPU ids against PCI bus ids; an unmappable selector matches all
  GPUs (fail-closed) instead of silently guarding GPU 0.
- **CLI VBIOS helper doc/cfg placement:** restored the
  `validate_vbios_image_adapter_identity` doc comment and non-Windows
  `dead_code` allow to the correct function.
- **Audit catalog coverage for `get-power-rails`:** the new read-only command
  was missing from the curated audit catalog. Added `power.get-power-rails` as
  the 63rd probe (59 unique commands, family `power`), and refreshed catalog
  metadata counts (63 probes / 59 commands; CLI inventory 147 commands / 10
  groups), CLI help, `tools/README.md`, and catalog tests. Read-only 621.47
  verification with the Windows Event Log guard active: 63/63 probes, OK 47 /
  UNSUPPORTED 13 / ERROR 1 / EMPTY 2 / SUSPICIOUS 0 / Xid 0, mutating 88 never
  executed; `power.get-power-rails` verdict OK (`supported:true`, draw 2.003 W,
  limit 55 W, 9 detail rows, low-draw note at idle).

## Output / top-level command changes (baseline → final)

| Top-level command | Change |
|---|---|
| `nvapi-audit -g 0x0100 --compare <baseline>` | 62/62, `SUSPICIOUS 2→0`, `ERROR 2→1`, `EMPTY 3→2`, `OK 43→46` (621.47 final); Xid 0; no mutate. Windows Event Log guard active (`windows_event_log` backend) with clean baseline/probe/final scans. Follow-up 63-probe catalog adds `power.get-power-rails`: 63/63, `OK 47`, same verdicts otherwise. |
| `get-power-rails` | New read-only detail view split from `get-status`: per-rail watts with confidence markers (`Measured` plain / `Inferred` `~` / `Ambiguous` `?`), contributing sum vs NVML board draw, 9-row detail with raw offsets/confidence, legend, and low-draw/mismatch notes; f64 watts. Live 621.47: `supported:true`, `power_draw_w:2.003`, `power_limit_w:55.0`, `power_rails_sum_w:5.88`, idle low-draw note, verdict OK. |
| `get-display-list` | Verdict EMPTY→OK; still returns empty list on mixed laptop but explains success/no NVIDIA display. |
| `get-edid` | Verdict ERROR→UNSUPPORTED; status `NVAPI_INVALID_ARGUMENT(-5)`→`no-nvidia-display`; no bogus `0x00010001` probe. |
| `get-dnotifier` | Verdict SUSPICIOUS→OK; D1 Unlimited null watts accepted without changing data shape. |
| `get-pwr-cur-info` | Verdict SUSPICIOUS→OK; OCP sentinel row now `default_A:null`, `default_mA:null`, `default_raw:5001000`, `unbounded:true`, explanatory `display`. |
| `get-private-freq-domain-status` (no arg) | **Major output change:** baseline `freqs:[]` + all 7 domains in `skipped_unreadable` (bare OK); final `supported:true`, `source:"direct_measure"`, 7 frequencies (Gpc/Xbar/M/Sys/Hub/Disp/Host ~210/826/404/780/452/675/827 MHz at idle), `skipped_unreadable:[]`, 9 `freq_ranges` entries on 621.47; no V3 call. |
| `get-power-command` | 621.40 baseline value `100000`; 621.47 returns `value:4294967295`, `unset:true`; sanity now treats documented unset sentinel as OK (verdict OK). |
| `get-power-ceiling` / `get-perf-policies` / `get-thermal-channels` / `get-public-temp-limit` / `get-status` / `get-legacy-temp-sensor` | Verdicts unchanged; observed values differ because the live host driver changed 621.40→621.47 and idle loads changed (e.g. `power-ceiling` requested/ceiling null vs 100 W on 621.47; temp limit policy 2 still 87/75; `get-status` all_clocks dynamic). Not code regressions. |
| `get-vbios` | Adds `security_flags`, `security_decoded` (V1/V2/V3; V2/V3 add second date, RM slot-1 `esc_data_oem_info`, V3 `subcmd11_low16`/`aux_24_word`), `oem_info`, `mxm_version`, `status_string`, `status_string_raw`, `status_string_note`, `status_string_known_sentinel`; exact 1,024,000 request ordering (`driver_capped:false` on 621.47 final). |
| `get-boost-locks` | Adds `supported:true` + entries on success, `status_code`/`status_name` on refusal (baseline had `supported:null` effectively). |
| `get-framerate-limit` | Adds raw `status_code:-160`, `status_name:"SettingNotFound"` and note; `fps` remains null. |
| `get-lock-status` | Adds `perf_limit_id` 0..6 to each of 7 entries (`id` 1..7 retained). |
| `get-fan-curve` | Refusal reason now lists `0x200DC` + legacy `0x10038` only on Windows (no `0x2004C` probe because status is `-104`, not `-9/-3`). |
| `get-legacy-gpc-rail-volt-range` | Platform-neutral reason (no GB10-only wording). |
| `get-subdomain-freq-ratio` | TopRels note now says relation records exist with zero payload/live values — no ratio carrier; no fake ratio. |
| `doctor` / `meta.doctor` | Adds `matrix_summary` block; still `compat_ok:true`, `matrix_drift:false`, 90/89 curated. |
| `get-private-legacy-pstates20-freq-domain-info` | Output wording switches `stamp_echo_verified` → `stamp_tier_known` + `stamp_note` (caller-prefill invariant, not driver echo). |

## 621.40 QueryInterface delta vs R610.74 / 621.01

Committed full table: `docs/reverse-engineering/nvapi/evidence/query-interface-table-win621.40-rtx4060l.txt`.

- 621.40 table: 2,350 entries, 2,348 unique IIDs, 2,095 unique handlers,
  264 shared-stub IIDs (largest group 218 at `0x18011E210`), duplicate
  identical entries `0xCCFFFC10` and `0xD3B24D2D`.
- Delta: **+22 / −9 vs R610.74**; **+22 / −5 vs 621.01** (621.01 had 2,352
  unique IDs; 4 unnamed IDs removed by 621.40, 9 removed relative to 610.74).
- `missing_from_nvid`: 0. All added IDs are registered in
  `nvapi-rs/sys/src/nvid.rs` as `NvAPI_Unnamed_*`; no new typed wrappers were
  promoted without Windows layout proof.
- Absent registered IDs: **109 = 3 wrapped + 106 registry-only**. Wrapped
  absent: `0xAD9A2E6D` (`ClientPowerPoliciesSetInfoPrivate`), `0xC03C31E8`
  (`ClientMemoryInfoPrivate`), `0xBF75A81E` (`SYS_GetDriverAndBranchVersionEx`).
  Linux-only: `0xBF75A81E` (curated) plus matrix-only `0x4E0B05ED`/`0x7B9681DA`.
- Remaining new/unwrapped IDs are read/write unknown-layout or NGX/session
  surfaces; triage is recorded in Phase-A reports and deferred without
  opaque bulk wrappers.

## First-batch reverse-engineering promotions (2026-12-16)

Implemented from the deep-dive report first batch; all checks below are
offline/static unit tests, with live read-only verification left to a separate
authorized probe run.

- **P1 PCIe (read-only):** `NvAPI_GPU_GetPCIEInfo` (`0xE3795199`, V4
  `0x400B4` / V3 `0x300B0` / V2 `0x200A4` / V1 `0x10064`) and
  `NvAPI_GPU_GetPCIELtrInfo` (`0xD662113A`, `0x10010`) are exposed via
  `get-info` as `pcie_info` / `pcie_ltr` (capability/config); live
  `NvAPI_GPU_GetPCIELinkSwitchErrorInfo` (`0xA96BDDF9`, `0x1000C`) is exposed
  via `get-status` as `pcie_link_switch_error_info`. Helpers zero-init each
  wire tier, reject stamp echo changes / out-of-range widths (>0x3f) and flags
  (>3), preserve `gen_* == 0xFFFFFFFF` as the documented unknown sentinel, and
  mark V3/V4 zero trailers as possibly unavailable (failed trailing escape
  still returns OK). Audit sanity validates record counts (4 V1 / 5 V2..V4),
  stamp/version pairing, width/flags ranges, LTR bits 3..7, and link-switch
  numeric fields.
- **P2 P-State ABI corrections (raw-only):** `NvAPI_GPU_GetPerfFstate`
  (`0xC68C3E8D`) now declares 4 args `(h, *mut u32 out0, *mut u32 out1,
  *mut u32 out2)` (no stamp, escape `0x07000142`, RM `0x2080A015`);
  `NvAPI_GPU_GetPstatesEx` (`0x3B0D30DF`) adds the third `flags: u32` argument
  and `NV_GPU_PSTATES_EX_V1` (`0x12494`, 0x2494 B) parameter typing;
  `GetPstatesInfo` documents its 2-arg V1/V2 trampoline (accepts
  `0x11890/0x22494/0x32494`, rejects `0x12494`) and `GetPstateLimitsInfo`
  documents `0x10088` (0x88 B, 64 entries). No typed helper/CLI surface.
- **P3 VBIOS OEM/MXM (read-only):** typed helpers for
  `NvAPI_GPU_GetVbiosOemInfo` (`0xBCA92AD5`, stamp `0x100C4`, 196 B,
  `slot0/slot2/slot3`) and `NvAPI_GPU_GetVbiosMxmVersion` (`0xE1D5DABA`, raw
  `*mut u32`, no stamp; `0` does not prove non-MXM) feed best-effort
  `oem_info` and `mxm_version` fields in live `get-vbios` output (null on
  unavailable). `NvAPI_GPU_GetVbiosSecurityInfo` now has V2 (`0x21010`,
  0x1010 B) and V3 (`0x31014`, 0x1014 B) typed wrappers plus a
  V3->V2->V1 best-effort helper; V2/V3 expose the second handler-local date,
  RM block slot-1 `escDataOEMInfo`, and V3 trailing words via
  `security_decoded`. `GetVbiosProjectInfo` and `GetVbiosInfoROM` remain held.
- **P4 Blackwell private power/voltage (read-only):** typed helpers for
  `VoltVoltPoliciesGetInfo` (`0x00D57B3B`, stamp `0x1114C`, 4428 B) and
  `VoltVoltPoliciesGetStatus` (`0x8D877B8F`, V1 `0x11248` / V2 `0x21B48` /
  V3 `0x35248`, V3 canonical decode with V1/V2 down-conversion) with client
  rail fallback selection. `GetControl`/`DevicesGetControl` stay raw-only;
  `PowerDeviceGetInfo`/`PowerDeviceGetStatus`/`PowerPolicyGetStatus` docs and
  audit metadata now carry the accepted stamps and footprints. No new CLI
  probe.
- **Canonical layout:** the temporary safe-helper staging module
  `nvapi-rs/src/unwrapped.rs` was removed; promoted raw bindings live in
  `sys::gpu::{mod,pstate,power}` / `sys::sysgeneral` and safe types/helpers in
  `nvapi-rs::{gpu,power,info}`. The 400-row `UNWRAPPED_APIS` audit inventory
  remains in `nvapi-rs/sys/src/unwrapped.rs` with updated metadata.

## Adversarial audit follow-ups (2026-12-16)

Post-pull adversarial review of `e50c1cc1` + `nvapi-rs b9bed3c`, cross-checked
against the local Windows 621.01 IDB (`reverse/nvapi64-62101/nvapi64_impl.dll.i64`,
handlers resolved through the static QI `{handler_ptr, id}` table) and the
official `nvapi.h`, found and fixed:

- **GSync public alias regression / native layout correction:** restored
  `NV_GSYNC_DISPLAY` to the documented V1 16-byte field-decoded layout and
  `NV_GSYNC_CONTROL_PARAMS` to the documented field-exposed legacy V2 72-byte
  layout (both aliases had been repointed to opaque native tiers). 621.01
  `GetTopology` (`0x1803B6510`) accepts display stamps `0x10010`/`0x20060` via
  converters `0x1803B11A0`/`0x1803B1060`; V2's first four fields mirror V1.
  621.01 `GetControlParameters` (`0x1803B5850`) accepts exact native
  `0x10048`/`0x20050` and legacy low-16 `0x40`/`0x48`; converters
  `0x1803B1770`/`0x1803B1C60` show the native V1 72-byte buffer is the first
  72 bytes of native V2, with multiply/divide fields only in native V2 at
  `+0x48`/`+0x4C` (not `+0x40`/`+0x44`). Native structs remain explicit
  opt-ins.
- **Pstates20Private V1→V2 retry stale-tail fix:** `restamp_pstates20_private_extended`
  now truncates to the exact V2 layout and clears `[0x3C94..0x3D98)` before
  restamping, even when the caller supplied a longer base-stamped buffer.
  Previously accepted extra bytes in that range would become active extended
  entries on the `-9` retry. Added a regression test for oversized and
  mid-sized base inputs.
- **Pstates20Private block-layout bounds:** corrected the 968-byte pstate
  block description to 8-byte header + 16 × 44-byte clock slots + 8 × 32-byte
  voltage entries (the `22` is the block stride in 44-byte units, not the clock
  count). The read-only parser and delta locator now cap pstate/clock counts at
  16 and bound each slot inside its 968-byte block, preventing malformed
  headers from reading or writing voltage/next-pstate bytes; added parity test.
- **VoltPolicies status header default (corrected during follow-up review):**
  `NV_GPU_VOLT_POLICIES_STATUS_HEADER::default()` stays at stamp 0 rather than
  stamping V3 (`0x35248`). The header type is only 72 B while the handler sizes
  output from the stamp (V1 `0x1248` / V2 `0x1B48` / V3 `0x5248` bytes), so an
  accepted default on a header-only buffer would be overrun when entries are
  written. Raw callers must pass a full
  `NV_GPU_VOLT_POLICIES_STATUS_V1/V2/V3::default()` buffer (the safe helper
  already does).
- **Wire-layout verification / comment fixes:** 621.01 `GetPCIELtrInfo`
  (`0x1801A0060`) writes wire offsets flags `+4`, `value_a` `+6`, `scale_a`
  `+8`, `value_b` `+10`, `scale_b` `+12` (corrected the decoded-field comments
  that were off by two bytes). 621.01 `GetVbiosSecurityInfo` (`0x1801AA950`)
  confirms accepted stamps `0x1000C`/`0x21010`/`0x31014`, V2 second date
  `+0x0C` and string `+0x10`, V3 second date `+0x0A`, string `+0x0E`, and
  trailing words `+0x100E`/`+0x1010`.
- **Wrapper/metadata/catalog consistency:** updated five stale `UNWRAPPED_APIS`
  rows (`GetPstateLimitsInfo`, `GetPstates`, `GetPstatesInfo`,
  `PerfVfTablesGetInfo`, `SYS_GetDriverAndBranchVersionEx`), corrected the
  split-module count comment (334, not 360), typed single-tier raw `Fn` aliases
  (`PCIELtrInfo`, `PCIELinkSwitchErrorInfo`, `VbiosMxmVersion` `*mut u32`,
  `VbiosOemInfo`) while keeping multi-tier `*mut c_void` entries documented,
  added `oem_info`/`mxm_version`/`status_string_raw`/`status_string_note` to the
  `get-vbios` catalog/docs field lists, refreshed the catalog sanity prose for
  V2/V3 security decoding, and fixed the misplaced `OperationKind` doc comment.

## Deferred / out of scope

- **V3 single isolated test:** intentionally not run in this report; explicit
  user authorization is required before any one-shot V3 reproduction. No V3
  runtime path remains in the product code (`nvapi-rs` batch wrapper, sys
  struct/constants, core gate, CLI path).
- Write paths not executed: no mutating command, `--force`, registry/VBIOS
  override, ProgramData profile edit, VFE Set, TopRels SET, or driver restart.
  All write-path docs remain static/unverified warnings.
- Deferred reverse-engineering follow-ups: legacy rail overvolt/range write
  lanes (VOLT-01/02/03/07), thermal policy follow-ups (THERMAL-06), perf
  policy/arbiter/autoboost family F-03..F-10, framerate replacement
  `0x1057EB71` (unproved), and new 621.40/621.47 IDs without Windows layout
  evidence.
- Live verification caveat: final 62-probe run and the follow-up 63-probe run
  executed on driver **621.47** after the host driver changed during the
  session; static handler VAs/stamps in this document are from the local
  **621.40** DLL. Driver-updated 621.47 binaries are not committed.
- `info.get-i2c` generic `-1` is not converted to a guessed NACK/unsupported
  status; it remains an honest ERROR.
- 621.47 `power.get-power-command` returned `value=u32::MAX, unset:true` on
  this run; 621.40 baseline returned `100000`. Both are preserved; only the
  documented sentinel classification was adjusted.

## Acceptance probes (read-only, `NVOC_*` stripped)

```bash
cargo build --release -p nvoc-cli
./target/release/nvoc-cli doctor --nvapi -O json
./target/release/nvoc-cli nvapi-audit -g 0x0100 \
  --tag win62147-postfix-final \
  --out-dir reverse/nvapi-compat-audit-win621-4060l \
  --compare <baseline.json>
./target/release/nvoc-cli -O json --nvapi -g 0x0100 get-private-freq-domain-status
./target/release/nvoc-cli -O json --nvapi -g 0x0100 get-pwr-cur-info
./target/release/nvoc-cli -O json --nvapi -g 0x0100 get-dnotifier
./target/release/nvoc-cli -O json --nvapi -g 0x0100 get-display-list
./target/release/nvoc-cli -O json --nvapi -g 0x0100 get-edid
./target/release/nvoc-cli -O json --nvapi -g 0x0100 get-boost-locks
./target/release/nvoc-cli -O json --nvapi -g 0x0100 get-framerate-limit
./target/release/nvoc-cli -O json --nvapi -g 0x0100 get-lock-status
./target/release/nvoc-cli -O json --nvapi -g 0x0100 get-vbios
./target/release/nvoc-cli -O json --nvapi -g 0x0100 get-power-command
# Do NOT run a V3 batch probe without explicit authorization; the product has no V3 path.
# On Windows the Event Log guard is active by default (backend `windows_event_log`);
# `--no-xid-check` remains an explicit opt-out.
```
