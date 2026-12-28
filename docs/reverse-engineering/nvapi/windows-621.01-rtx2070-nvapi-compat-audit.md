# Windows 621.01 / RTX 2070 (TU106-A) NVAPI compatibility audit

Read-only Windows-side companion to
[`gb10-gb20b-620.73.04-nvapi-compat-audit.md`](gb10-gb20b-620.73.04-nvapi-compat-audit.md)
and the newer
[`windows-621.40-rtx4060-laptop-nvapi-compat-audit.md`](windows-621.40-rtx4060-laptop-nvapi-compat-audit.md),
which re-evaluates the 621.01 wrapper-count claims below against the current
tree. It records the native `nvapi-audit` run, the `nvapi64_impl.dll` 621.01
handler/idlib evidence, the QI delta against R610.74, and the remediation
landed on branch `fix/pwr-cur-limit-index` on 2026-12-15.

## Scope and environment

- Host/GPU: Windows x86_64, NVIDIA GeForce RTX 2070, TU106-A, GPU selector
  `0x0100`, VBIOS `90.06.18.00.ee`, driver `621.01`,
  `NVidia Complete Version 1.10`.
- Target binary for static analysis: `reverse/nvapi64-62101/nvapi64_impl.dll`
  (idalib session, `nvapi_QueryInterface` @ `0x180109490`). No mutating
  command, `--force`, registry/VBIOS-override change, `NVOC_*` override, or
  `C:\ProgramData\nvoc` write was performed; every live check was a read-only
  CLI GET or `nvapi-audit`.
- Audit reports and triage are historical local, uncommitted artifacts —
  these paths are **not present in the current checkout** (regenerate from
  the committed evidence tables if needed):
  - baseline:
    `reverse/nvapi-compat-audit-win621/nvapi-compat-nvidia-geforce-rtx-2070-tu106-a-0x0100-win621-rtx2070-20261215-151145.json`
  - post-fix (identical counts to the earlier `postfix2` run):
    `reverse/nvapi-compat-audit-win621/nvapi-compat-nvidia-geforce-rtx-2070-tu106-a-0x0100-win621-verified-20261215-161851.json`
  - QI diff and handler triage (historical local): `reverse/audit-win621/qi_diff.json`,
    `reverse/audit-win621/A_matrix_triage.md`.
- Committed QI evidence inputs: `docs/reverse-engineering/nvapi/evidence/query-interface-table-r610-74.txt`
  and `docs/reverse-engineering/nvapi/evidence/query-interface-table-win621.40-rtx4060l.txt`.

## Audit result (baseline -> post-fix)

All runs were `READ-ONLY` (`62/62` probes executed, `88` mutating commands
catalogued and never executed), `xid_events: 0`, and nvidia-smi health stayed
normal before/after (idle ~39-41 C, P0/P5/P8, no reset markers).

| Verdict | Baseline | Post-fix (`verified`) |
|---|---:|---:|
| OK | 35 | 47 |
| UNSUPPORTED | 12 | 12 |
| ERROR | 7 | 1 |
| EMPTY | 2 | 2 |
| SUSPICIOUS | 6 | 0 |
| TIMEOUT / ABORTED_XID / NOT_RUN | 0 | 0 |

The remaining `ERROR` is `info.get-i2c`: on this Turing part `NvAPI_I2CReadEx`
returns generic `NVAPI_ERROR (-1)` for the default read, which the CLI keeps
as an error rather than guessing NACK vs unsupported. `EMPTY` entries are the
absent `daily` profile slots. `get-vbios-payload-status` is now truthfully
`UNSUPPORTED` (`linux-only`) on Windows, and `get-fan-curve` is `UNSUPPORTED`
because Turing exposes only the legacy `0x10038` policy-id/enable-flag table
(no temperature/RPM curve points).

`doctor` is platform-aware: Windows reports `compat_ok: true`,
`matrix_drift: false`, `all_expected_resolved: true`, 89/90 curated entries
resolved (the unresolved entry is Linux-only
`NvAPI_SYS_GetDriverAndBranchVersionEx 0xBF75A81E`), and the full 688-row
matrix resolves 683 rows on Windows with `0x4E0B05ED`/`0x7B9681DA` also
classified as Linux-only shim IDs. The legacy `all_resolved:false` is
informational when curated Linux-only entries are included.

## Confirmed Windows 621.01 findings and fixes

| Area | Evidence / Windows-621 behavior | Fix landed |
|---|---|---|
| ThermChannel status (`0x65FE3AAD`) | V5/V3 seed ordering and status errors (`-1`) made `get-status` fail and all temperatures null in baseline. | V5/V3 seed caller `channel_mask` first then `FULL_MASK` (`0xFFFF`), continue on all errors, echo-stamp validation; V2/V1 use caller mask verbatim; `hi::status` falls back to `thermal_settings` with a warning only for absent-feature statuses (`NotSupported`/`NoImplementation`/`NvidiaDeviceNotFound`/`IncompatibleStructVersion`/`DataNotFound`/`ArgumentRange`; the version ladder reports the last two after exhausting every stamp), while unexpected faults (generic `-1`, permission/transport) still propagate. Live `get-status` returns 39-41 C core/sensors; `get-thermal-channels` OK. |
| `GetBarInfo` (`0xE4B701E3`, escape `0x0700004D`) | 621.01 handler `sub_18018E7E0` requires dword0 `0x20148` (V2) or `0x10088` (V1); V2 is 328 B = 8 B header + 8 x 40 B records (`size_mib +4`, `base u64 +8`, `size_bytes u64 +16`). V1 also uses the 40 B stride (328 B allocation; naive 136 B overflows if count >3). R465 is unstamped 136 B/16 B records and ignores the version dword. | `bar_info()` probes legacy 136 B first (R465 compatibility), then V2 `0x20148` then V1 `0x10088` 328 B with echo checks; the legacy probe uses a full 328 B backing allocation (viewed as 136 B only after success) and the ladder retries on `INCOMPATIBLE_STRUCT_VERSION` / `NOT_SUPPORTED` / `NO_IMPLEMENTATION`; live Windows 621 returns 4 BARs matching lspci (`16/256/32 MiB` + I/O). |
| `GetVbiosImage` (`0xFC13EE11`) | Active `romOverride` fragments alter live bytes without fixing the ROM additive checksum; strict validation rejected the read (`ERROR`, cap 1,024,000, len 328,192). | Live read is structurally strict (chain/PCIR/NPDS/identity/truncation) but checksum-lenient: returns bytes with `checksums_ok=false` + warning; `SetVbiosOverride` / `SetVbiosDirectPatch` intentionally consume these live bytes as-is because dynamic registry VBIOS patches also cannot pass the additive checksum. The exported `validate_vbios_image_bytes()` remains strict for offline images. `QueryVbiosImage` now returns a detailed readout (`VbiosImageReadout`) and CLI surfaces `checksums_ok`, caps, `driver_capped`, `warnings`. Live `get-vbios` OK with warning. |
| Fan policy / curve (`0x52B76D12`/`0xE543C540`/`0x1003C`) | `get-perf-policies` and legacy fan policy failed because V2 control returned `-104` while legacy V1 `0x10038` works; `get-fan-curve` hid unsupported as empty. | `fan_policy_info` falls back to legacy V1 on `-9/-104/-3`; `fan_curves_detailed()` reports `supported/layout/reason/legacy_policy_ids` and probes legacy V1 metadata (`layout="legacy_v1"` on Turing, policy IDs `[1,2]`); CLI/pynvoc/profile consumers updated. `get-perf-policies` and `get-legacy-fan-policy` OK. |
| `get-fan-info` policy join | Private cooler index is 0-based while public `FanCoolerId` is 1-based; Cooler1 lost its policy and Cooler2 inherited it. | `fan_cooler_id_for_private_index()` maps `0->Cooler1`, `1->Cooler2`; live `get-fan-info` reports `control_policy: 8` for both coolers. Tests added. |
| `get-pstate-lock` | Default domains `[0,1,2,3]` aborted the whole read when domain 1 (host) was absent on Turing. | Multi-domain read records `missing_domains` and still returns `supported:true` with graphics/memory/video rows; explicit single-domain unsupported keeps `supported:false` + reason. Live returns P0/P2/P3/P5/P8 with `missing_domains:[host]`. |
| TopRels (`0xE826E4F0`/`0xCBFF71D0`) | Empty relation table made zero-seeded GetControl fake-succeed `raw=0` (`ratio 0.0`). | `top_rels_control_seeded()` short-circuits count/mask 0 as `NotSupported`; sys `resolve_ratio_offset()` rejects raw 0; CLI reports empty table and skips control. Live output is `supported:false` with explanatory note and no fake ratio. |
| VFE EquInfo/EquControl (`0x8D49471C`/`0x4C75C9FE`) | 621.01 handlers `sub_1802B5E90` / `sub_1802B5440` accept EquInfo `{83996,209092,221508,885828}` and EquControl `{85016,209092,221508,352580,1410116}` with per-stamp geometry; old global `ENTRIES=1136/STRIDE=172` decoded float payload as `type_raw`. | Per-tier geometry in `vfe_tiers`: EquInfo `83996(32B mask/base100/stride72/255)`, `209092(128/196/76/1024)`, `221508(256/324/76/2048)`, `885828(1024/1092/76/8192)`; EquControl `85016(32/100/76/255)`, `209092(128/196/76/1024)`, `221508(256/324/76/2048)`, `352580(256/324/172/2048)`, `1410116(1024/1092/172/8192)`. Capacity-correct pairing including `209092` info with `209092`/`221508` control fallback; `parse_vfe_equ_info/control` use normalized type `@+0` and payload `@+44`; 32B tiers reject mask bits >=255 (handler loops `0..254`). Live `get-vfe-tables` OK: EquInfo 885828 / 120 mask bits / 120 entries, EquControl 1410116 / 120/120, VarInfo 3118440 / 19/19, VarControl 68300 / 6 entries; `partial:false`. The same geometry also re-probed OK on GB10 (EquInfo 885828 1399/1399 ↔ EquControl 1410116 1399/1399, 0 type mismatches). |
| `VoltVoltDevicesGetInfo` (`0xA38ACF9D`) | 621.01 handler `sub_1801D1040` is a plain equality gate on `0x10F48`; `0x7A118` is rejected `-9` (internal buffer 499,992 B). dword23 is driver-private domain/rail ref, not a VoltRails rail bit. | `VoltDevice` fields are `domain_ref`/`type_code` (plus `device_type`, `domain`); removed `rail_index_valid` and `rail_mask` cross-check; CLI outputs `domain_ref`/`type_code`; audit sanity rule removed. Live RTX 2070: `domain_ref` 4/18, `type_code` 0, IDs `0x1ff01`/`0x4ff01`. |
| `PowerChannels` / `PowerMonitor` | Zeroed/uninstantiated PO policies row was misclassified as unbounded sentinel/writable; PowerMonitor probe order let V1 shadow V5. | `PowerChannelPolicy::is_zeroed()` + `is_unbounded_sentinel()`/`accepts_write_raw()` zero-row semantics and CLI refusal/`write_rule: zeroed_uninstantiated_row`; PowerMonitor ladder V4 -> V3 -> V1_2728 -> V1_404 (V5 0x5C428 excluded: layout unverified, mask@+0x2C per RE notes). Live `get-pwr-cur-info` OK with positional `control.values`; zeroed row classified. |
| `ClkDomains` | Without response validation, helper reads could accept a zeroed buffer as a control table. Note: the 621.40 handler copies records but does not write version/mask back, so the 621.01-era "echo" check compares caller-prefilled fields. | V2 (`0x261A4`) and V1 (`0x10964`) discovery paths check the caller-prefill invariant (`magic` + `mask == seed`); acceptance rests on status 0 plus structural record checks (documented as a prefill invariant in 621.40 audit). Read paths live OK. |
| Profile legacy snapshot | `profile-list` failed entirely when existing `C:\ProgramData\nvoc` `stock.json` predated `ClockLockEntry.mode/select_pstate`. | `ClockLockEntry` custom `Deserialize` infers legacy `ManualVoltage`/`ManualFrequency` from `lock_value`/`select_pstate`; store/CLI list snapshots non-fatally with status/warnings. Live `profile-list` OK without touching ProgramData. |
| Audit harness / doctor | Linux 688 matrix falsely reported two Linux-only QI IDs as unexplained missing; Windows Xid guard handling; EDID used hardcoded `0x00010001`; I2C scan false-OK; `get-status` self-disclosed rail caveat double-flagged; `get-status` stale fallback error stamped on ECC. | Platform-aware doctor (`LINUX_ONLY_INTERFACE_IDS`: `0xBF75A81E`, `0x4E0B05ED`, `0x7B9681DA`, `LinuxAbsent` optional on Windows); doctor/audit `compat_ok`; dynamic EDID id from display list; Linux-only payload classification; Windows Xid guard auto-disable note at the time, superseded by the Event Log `nvlddmkm` TDR/FECS guard in the 621.40 audit; sanity exemptions for self-disclosed rail mismatch, probed I2C scans (`probe_errors>0`), display/`*_raw`/raw control.values; `get-status` clears shared ledger before output annotation. Post-fix audit has 0 SUSPICIOUS. |

## 621.01 QueryInterface delta vs R610.74

Re-evaluated against the current tree's wrapper declarations and QI evidence
tables (the historical local `reverse/audit-win621/qi_diff.json` and
`A_matrix_triage.md` files are not present in this checkout):

- 621.01 unique QI IDs: **2352** (`nvapi_QueryInterface` table walk), versus
  **22 added** and **5 removed** vs R610.74.
- `missing_from_nvid`: 0. All 22 added IDs are registered in
  `nvapi-rs/sys/src/nvid.rs` as `NvAPI_Unnamed_*`; 5 have raw wrappers (the
  five Linux-new IDs `0x15D9BFB9`, `0x311BEE83`, `0x9268BFF6`, `0x92FF0307`,
  `0xC3282B80`) and 17 are registry-only.
- Removed 5 are D3D12 shading-rate APIs (registered, wrapper-less, absent
  from 621.01).
- `absent_from_qi`: 105 registered IDs (32 Unknown, 28 OGL Nsight, 15 other
  named, 10 SYS/Power/RmConfig, 6 GPU, 5 DISP, 5 D3D12 shading-rate,
  4 DRS/DIAG). Re-checking the same 105 IDs with the current wrapper
  definition (a `nvapi-rs` wrapper declaration, including raw/unwrapped
  wrappers) yields **3 wrapped / 102 registry-only**, not the earlier
  `6 wrapped / 99 registry-only`: the wrapped set is
  `0xAD9A2E6D` (`ClientPowerPoliciesSetInfoPrivate`),
  `0xBF75A81E` (`SYS_GetDriverAndBranchVersionEx`), and
  `0xC03C31E8` (`ClientMemoryInfoPrivate`). Adding the 4 Unnamed IDs removed
  by 621.40 gives 109 registered-absent IDs = **3 wrapped / 106
  registry-only** for 621.40. The Linux-only IDs (`0xBF75A81E`, `0x4E0B05ED`,
  `0x7B9681DA`) are in this set (one curated + two matrix-only rows).
- Handler triage (idalib on `nvapi64_impl.dll`):
  - `0x9268BFF6` is a read-shaped power-monitor query sibling of
    `NvAPI_GPU_PwrPmumonPwrChannelsGetSamples` (`0x16D63EE2`), sharing helper
    chain `sub_1802C70C0/2C7100/2C7150/399920`, RM `0x2080A636`, stamp
    `0x2B8088`, up to 50 output records. Layout/semantics undecoded -> deferred.
  - `0x01E8617E`, `0xEA344918`, `0x0B7EBD7C`, `0x4759895A` form an NGX
    shared-memory/session family using the same
    `Global\{52813408-3561-4705-820a-2b3b78be92ba}` GUID as
    `NvAPI_NGX_SetNGXOverrideState` (`0xB60FCB4E`); deferred.
  - `0xBB363543` is a no-argument `-104` stub on 621.01; no wrapper.
  - The five new raw-wrapped IDs are not promoted to typed read APIs from
    Linux-620 static candidates alone; `0x15D9BFB9` is control-shaped and
    `0x311BEE83`/`0x92FF0307`/`0x9268BFF6`/`0xC3282B80` remain GET-shaped
    but undecoded -> deferred.
  - Full handler/thunk table (all 22 added, 5 removed, 105 absent) was in
    the historical local `reverse/audit-win621/A_matrix_triage.md` (not
    present in this checkout); the committed 621.40 QI table is
    `docs/reverse-engineering/nvapi/evidence/query-interface-table-win621.40-rtx4060l.txt`.

## Acceptance probes (post-fix live read-only)

- `doctor -g 0x0100 -O json`: exit 0, `compat_ok:true`,
  `matrix_drift:false`, 89/90 resolved.
- `get-status`: OK, core sensors 39-41 C, pstate/clocks populated,
  `ecc.supported:false` with note and no stale `last_error`, self-disclosed
  `power_rails_sum_mismatch` + note (the three `Measured` rails
  `InputMisc0`/`InputFbvddQ`/`OutputNvvdd` overlap at idle; not silently
  summed).
- `get-thermal-channels`: OK, temperatures present.
- `get-vbios`: OK, `checksums_ok:false`, `warnings:[live VBIOS image
  checksum mismatch ...]`, size 328,192, cap 1,024,000, driver_capped true.
- `get-info`: OK, BarInfo 4 BARs; `compute_caps.total_tpc_count=0` and
  `total_sm_count:null` (driver `-104` not-supported) are documented driver
  quirks.
- `get-fan-info`: OK, 2 coolers, `control_policy:8`.
- `get-fan-curve`: supported false, `layout:"legacy_v1"`,
  `legacy_policy_ids:[1,2]`.
- `get-pstate-lock`: supported true, P0/P2/P3/P5/P8, missing domain `host`.
- `get-subdomain-freq-ratio`: no populated relations, control unsupported
  with note; no `0.0` fake ratio.
- `get-vfe-tables`: OK, 885828↔1410116 (120/120 bits/entries), VarInfo
  3118440, VarControl 68300, partial false.
- `get-volt-rail-info`: OK, `domain_ref` 4/18, `type_code` 0.
- `nvapi-audit --gpu 0x0100 --no-xid-check --compare baseline`: exit 0,
  62/62, OK 47 / UNSUPPORTED 12 / ERROR 1 / EMPTY 2 / SUSPICIOUS 0 / Xid 0.

## Deferred / out of scope

- No GPU write, `--force`, VBIOS override clear/write, registry write,
  ProgramData profile edit, or driver restart was executed; write-path
  compatibility (VFE Set, VBIOS override lanes, TopRels SET, etc.) remains
  unverified on this host by safety policy.
- `get-i2c` generic `NVAPI_ERROR (-1)` remains an ERROR on Turing; adding a
  Windows-specific status guess was intentionally avoided.
- ClkDomains echo validation is applied to the read/discovery paths; write
  snapshot/verify paths were left unchanged to avoid an unverified write-path
  behavior change (static follow-up).
- V2 static verification found and the working tree now fixes: `get-vbios
  --verbose` warning merge (no longer clobbers detail warnings), audit catalog
  field lists/sanity for changed probes, `judge_doctor` contradiction checks
  against `compat_ok=true`, `get-pstate-lock` all-error propagation,
  `*_note` descriptive-key sentinel exemption, display fallback ignoring
  explicitly disconnected entries, sparse cooler-mask ordinal mapping, and
  Python parity for VBIOS curve warnings/doctor platform/profile listing.
- `fan_curves_detailed` now degrades a generic legacy `0x10038` failure to
  `supported:false`, `layout:"none"` and embeds the underlying `0x200DC`,
  `0x2004C`, and legacy `0x10038` driver errors in `reason` (owned string,
  preserved for library/Python callers as well as the CLI ledger); on GB10
  the fanless path reports `-104` and `get-fan-info` returns 0 coolers. No
  fanless Windows host was available to exercise that fallback.
- `SetVbiosOverride` / `SetVbiosDirectPatch` take `vbios_image_detailed()`'s
  bytes without re-checking `checksums_ok`; this is intentional because
  live images modified by dynamic registry VBIOS patches also fail the
  additive checksum. Windows writes were still deliberately not exercised;
  write-path compatibility remains unverified on this host.
- The 22 added / 5 removed / 105 absent IDs are triaged but no additional
  typed wrappers were promoted without Windows layout evidence; the
  historical triage notes lived in the local, non-checkout file
  `reverse/audit-win621/A_matrix_triage.md`. The 621.40 audit repeats the
  triage on a newer QI table (see companion report).

## Reproduction (read-only)

```bash
cargo build --release -p nvoc-cli
./target/release/nvoc-cli doctor -g 0x0100 -O json
./target/release/nvoc-cli nvapi-audit \
  -g 0x0100 --tag win621-postfix2 --out-dir reverse/nvapi-compat-audit-win621 \
  --no-xid-check --compare reverse/nvapi-compat-audit-win621/<baseline>.json
./target/release/nvoc-cli get-status -g 0x0100 -O json
./target/release/nvoc-cli get-vfe-tables -g 0x0100 --nvapi -O json
./target/release/nvoc-cli get-volt-rail-info -g 0x0100 --nvapi -O json
nvidia-smi --query-gpu=name,temperature.gpu,pstate,power.draw --format=csv,noheader
```
