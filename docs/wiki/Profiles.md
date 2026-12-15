# Profiles: multi-slot overclock save / load / import / export

[English](#english) | [中文](#中文)

<a id="english"></a>

## English

`nvoc-core`'s `profile` module (surfaced as the `nvoc-cli profile-*` command family and the `pynvoc.profile_*` bridge) captures the live overclocking state into named, versioned JSON slots bound to **one physical GPU**, and replays them back with identity checks, read-back verification and rollback. See [[Safety-and-Recovery]] for the general write-safety model; this page documents the profile-specific guarantees.

### Why identity binding

A stable V/F curve on one card can crash an identical model. Every profile records the GPU's **NVML UUID** (primary key) plus a **hardware fingerprint** (PCI device/subsystem IDs, VBIOS version, model name, P-State roster — the driver version is recorded but never compared). `profile-apply` refuses to run unless both agree; a VBIOS flash or subsystem change requires the explicit `--rebase` re-bind. The PCI bus position is recorded for humans only and never matched (keying on bus position breaks when a card is reseated — the MSI Afterburner failure mode).

### Storage layout

```
<root>/profiles/<uuid-slug>/
    stock.json          # `profile-capture-stock` reference snapshot
    backup-last.json    # pre-apply snapshot, written before every apply
    active              # name of the last successfully applied slot
    <slot-slug>.json    # one named profile per file
```

Default root: `%PROGRAMDATA%\nvoc\profiles` (Windows) / `$XDG_CONFIG_HOME/nvoc/profiles` or `/etc/nvoc/profiles` (Linux) — the same tier as the `nvoc-srv` config. Override per invocation with `--profile-root`. Every write is atomic (temp file + rename); the directory listing is the source of truth (no index file to corrupt).

### Schema (v1)

One JSON document per slot (`schema_version: 1`, `deny_unknown_fields`):

- `gpu` — UUID + fingerprint identity block (see above).
- `domains` — only the captured settings families appear; **an absent domain is never written on apply** (the MSI Afterburner `ProfileContents` mask idea, expressed as omitted fields):
  `clock_offsets` (per-PState per-domain kHz deltas), `public_vftable` (per-point V/F deltas, graphics + memory), `voltage` (boost %, overvolt µV), `volt_rails` (per-rail µV offsets on the private VoltRails/melonVolt plane, keyed by rail bit, with the entry-type guard), `power` (watts and/or percent), `thermal` (sensor limits), `fan` (per-cooler curves); `locked_clocks` / `vfp_locks` are the **never-default-captured** lock families (opt-in via `profile-save --domains`). `vfp_locks` apply IS wired: entries carry their raw mode, so `PstateSelect` pins (PerfLimitId ids 4/5 — `Unknown_4/5` renamed to `PstateSelectLower/Upper` in nvapi-rs) replay exactly as captured; `locked_clocks` remains deferred (explicitly reported in the plan).
- `baseline` — the stock reference values at capture time (used by `profile-diff` and future rebinding).
- `validation` — optional user-recorded stress evidence.

Units are schema-fixed (kHz / µV / W / %); frontends convert for display only. Value types are reused verbatim from the `GpuSettings` snapshot type, so capture ↔ apply round-trips bit-exactly.

### Apply pipeline

`profile-apply NAME` runs a fixed sequence with no unplanned writes:

1. **Identity verdict** — UUID + fingerprint match or refuse (four-tier matrix; driver drift alone only warns and forces verification).
2. **Plan** — each captured domain gets an explicit verdict: `apply`, `skip` (generation gate — e.g. no editable V/F curve on pre-Pascal; reported, never silently dropped) or `deferred` (lock families in v1). `--dry-run` prints the plan and stops.
3. **Backup** — the live `GpuSettings` + fan curves + power bounds are snapshotted into `backup-last.json` before the first write.
4. **Write** — fixed order: pstate offsets → public V/F deltas (reset-first) → voltage → power → thermal → fan.
5. **Verify** — read back and compare (watts with a ±2 W NVML quantization tolerance). Any failed domain triggers rollback from the snapshot unless `--no-rollback`.
6. On full success the slot is recorded in the `active` marker; `profile-restore-last` replays the snapshot at any time.

### Portability

`profile-export [--out FILE] [NAME…]` bundles slots into one portable `*.nvocprofile.json` package (schema-versioned, host/purpose metadata). `profile-import` validates with a rejection ladder (wrong kind → unsupported version → empty → too many → aggregated per-slot errors) and never re-binds slots to a different card; apply-time identity checks still guard the hardware. Name conflicts resolve via `--on-conflict skip|overwrite|rename`.

### Command summary

```bash
nvoc-cli profile-capture-stock              # run at stock: reference snapshot
nvoc-cli profile-save daily [--domains clock-offsets,power] [--note "..."]
nvoc-cli profile-list / profile-show daily / profile-diff daily
nvoc-cli profile-apply daily --dry-run      # print the plan only
nvoc-cli profile-apply daily                # backup -> write -> verify (rollback on failure)
nvoc-cli profile-restore-last               # replay backup-last.json
nvoc-cli profile-rename old new / profile-copy old new / profile-delete old
nvoc-cli profile-export --out daily.nvocprofile.json daily
nvoc-cli profile-import daily.nvocprofile.json --on-conflict rename
```

Same operations from Python via `pynvoc`: `profile_capture_stock`, `profile_save`, `profile_list`, `profile_show`, `profile_diff`, `profile_apply`, `profile_restore_last`, `profile_export`, `profile_import` (all take `gpu`, most take `profile_root`; `profile_apply` exposes `dry_run` / `no_verify` / `no_rollback` / `rebase` / `skip_missing` / `require_success`).

### Boot-time auto-apply (`nvoc-autostart`)

`autostart/` installs a one-shot boot hook that runs `nvoc-cli profile-apply NAME` once per boot. It does **not** need `nvoc-srv` and does not start a daemon.

```sh
# Linux (systemd, default): a 30 s boot timer drives the oneshot,
# plus a 10-minute "healthy" timer
sudo nvoc-autostart install --profile daily
# Linux without systemd: root cron @reboot block, same semantics
sudo nvoc-autostart install --profile daily --scheduler cron
# Windows (elevated): scheduled tasks, SYSTEM at boot by default
nvoc-autostart install --profile daily
nvoc-autostart install --profile daily --trigger logon   # Fast Startup / per-user

# Preview first on either platform: no files written, no task created
nvoc-autostart install --profile daily --dry-run
nvoc-autostart run --profile daily --dry-run
```

Both hosts call a supervisor (`nvoc-autostart run`) that:

1. waits up to `--wait-secs` (default 180) for `nvoc-cli get-gpu-list` to answer, so a driver that has not finished initializing is not mistaken for a missing GPU;
2. spawns `nvoc-cli profile-apply NAME --skip-missing --require-success` **as a child process** — a stale NVML handle can segfault, and the supervisor must survive to record the failure;
3. records the attempt in a state file before spawning, so even a hard crash leaves evidence.

**Multi-GPU.** The boot command never passes `--gpu`. `profile-apply` fans out per GPU and each card resolves `NAME` in its own UUID-keyed directory, so two different cards can hold completely different tunings under the same slot name. `--skip-missing` turns "this card has no such slot" into a logged skip instead of a failure; a run where **no** card has the slot is still an error. A per-GPU failure does not undo the other cards, and `--require-success` makes any rollback exit non-zero.

**Crash-loop guard.** Every `run` increments `boots_since_healthy`; only the delayed `healthy` hook (10 minutes after boot) clears it. If the machine reboots before that marker fires `--max-boots` times (default 3), the next boot skips the apply and logs why. Counters older than 24 hours decay, so occasional quick reboots do not accumulate. Recovery: fix the profile, then `nvoc-autostart reset`.

State and logs: `/var/lib/nvoc/autostart/state.json` + journald (systemd) or `/var/log/nvoc/autostart.log` (cron) on Linux; `%PROGRAMDATA%\nvoc\autostart\state.json` + `%PROGRAMDATA%\nvoc\logs\nvoc-autostart.log` on Windows. Inspect with `nvoc-autostart status`; remove with `nvoc-autostart uninstall`.

**Caveats.**
- Never add `--rebase` to the hook: an identity refusal after a VBIOS flash must stop and wait for a human.
- If `nvoc-srv` also manages fans, save the boot slot without the `fan` domain (`profile-save daily --domains ...`), or the two controllers will fight.
- The `power` domain is captured as a percentage and percentage writes are not read back; prefer a `watts` profile for the boot slot when verification matters.
- Windows Fast Startup turns "shutdown" into hibernate, so a boot trigger does not fire; use `--trigger logon` there.
- An eGPU that is absent at boot is not discovered at all; `--skip-missing` cannot help (needs a device-event hook). Suspend/resume replay is likewise not covered.

### Out of scope (v1)

Voltage-rail and clock-lock appliers and the auto-optimizer `vfp-final.csv` → profile bridge.

<a id="中文"></a>

## 中文

`nvoc-core` 的 `profile` 模块（CLI 命令族 `nvoc-cli profile-*`、Python 桥 `pynvoc.profile_*`）把实时超频状态捕获成**绑定单张物理卡**的具名版本化 JSON 槽位，并在回放时做身份校验、回读验证与回滚。通用写安全模型见 [[Safety-and-Recovery]]。

### 为什么要身份绑定

同一型号的两张卡，一张稳定的 V/F 曲线可能在另一张上直接死机。每个 profile 记录 **NVML UUID**（主键）+ **硬件指纹**（PCI device/subsystem ID、VBIOS 版本、型号、P-State 花名册；驱动版本只记录、永不参与比对）。`profile-apply` 要求两者全部一致，否则拒绝；刷 VBIOS 或换卡后的重绑必须显式 `--rebase`。PCI 总线号仅作记录、绝不参与匹配——按总线位置做键，挪槽即失配（MSI Afterburner 的教训）。

### 存储布局

```
<root>/profiles/<uuid-slug>/
    stock.json          # profile-capture-stock 的出厂参考快照
    backup-last.json    # 每次 apply 前的现场快照
    active              # 最近一次成功应用的槽名
    <slot-slug>.json    # 每槽一文件
```

默认根目录：Windows `%PROGRAMDATA%\nvoc\profiles`；Linux `$XDG_CONFIG_HOME/nvoc/profiles` 或 `/etc/nvoc/profiles`——与 `nvoc-srv` 配置同级。可用 `--profile-root` 覆盖。所有写入均为原子写（临时文件+改名）；目录列表即真相（没有会损坏的索引文件）。

### Schema（v1）

每槽一份 JSON（`schema_version: 1`，`deny_unknown_fields`）：

- `gpu` —— UUID + 指纹身份块。
- `domains` —— 只序列化被捕获的域；**缺席的域在 apply 时绝不触碰**（Afterburner `ProfileContents` 位掩码思想，用"字段缺席"表达）：
  `clock_offsets`（各 PState 各域 kHz 偏移）、`public_vftable`（逐点 V/F 偏移，核心+显存）、`voltage`（boost %、overvolt µV）、`volt_rails`（melonVolt 私有 VoltRails 面的逐 rail µV offset，按 rail bit 键控，含 entry-type 护栏）、`power`（瓦特和/或百分比）、`thermal`（传感器限制）、`fan`（各风扇曲线）；`locked_clocks` / `vfp_locks` 为**默认永不捕获**的锁族（需 `profile-save --domains` 显式点名）。`vfp_locks` 的 apply 已接线：条目携带原始 mode，`PstateSelect` 钉死（PerfLimitId ids 4/5，nvapi-rs 已把 Unknown_4/5 正名为 PstateSelectLower/Upper）原样回放；`locked_clocks` 仍未接线（计划中显式 deferred）。
- `baseline` —— 捕获时刻的出厂参考值（供 `profile-diff` 与后续重绑）。
- `validation` —— 可选的用户压测记录。

单位在 schema 层固定（kHz / µV / W / %），换算只发生在前端展示层。取值类型直接复用 `GpuSettings` 快照类型，捕获 ↔ 应用按位精确往返。

### Apply 管线

`profile-apply NAME` 按固定顺序执行，绝无计划外写入：

1. **身份裁决** —— UUID+指纹全等才放行（四档裁决矩阵；仅驱动版本差异只降级为警告并强制回读验证）。
2. **计划** —— 每个已捕获域给出显式裁决：`apply`、`skip`（代际门——如 pre-Pascal 无可编辑 V/F 曲线；明确上报，绝不静默跳过）或 `deferred`（v1 的锁族）。`--dry-run` 只打印计划。
3. **备份** —— 首次写入前把现场 `GpuSettings`+风扇曲线+功率界快照进 `backup-last.json`。
4. **写入** —— 固定顺序：PState 偏移 → 公共 V/F 偏移（先复位）→ 电压 → 功率 → 温度 → 风扇。
5. **验证** —— 回读比对（瓦特按 NVML 量化粒度留 ±2 W 容差）。任一域失败即从快照回滚，除非 `--no-rollback`。
6. 全部成功后把槽名写入 `active` 标记；`profile-restore-last` 可随时重放快照。

### 可移植性

`profile-export [--out FILE] [NAME…]` 把槽位打包成单个可移植 `*.nvocprofile.json`（带 schema 版本与主机/用途元数据）。`profile-import` 按拒绝阶梯校验（kind 不对 → 版本不支持 → 空 → 超上限 → 逐槽错误聚合），且**绝不**把槽位重绑到别的卡；硬件仍由 apply 期身份检查把关。命名冲突用 `--on-conflict skip|overwrite|rename` 处理。

### 平面覆盖速查（v2 抽样复核后补全）

| 驱动面 | CLI 写入口 | profile 域 | 捕获 | 应用/回滚 |
|---|---|---|---|---|
| PState 时钟偏移 | `set-pstate-clock-offset` 族 | `clock_offsets` | 默认 | ✓ |
| 公共 V/F 表 | `set-public-vftable-*` | `public_vftable` | 默认 | ✓ |
| boost % / overvolt | `set-public-gpc-rail-volt-boost` 等 | `voltage` | 默认 | ✓ |
| **VoltRails/melonVolt** | `set-volt-rail-limit`（按 rail bit） | `volt_rails` | 默认（无平面则缺席） | ✓（缺席卡片判 Unavailable，计失败并回滚） |
| 功率/温度/风扇 | `set-power-limit` 族 | `power`/`thermal`/`fan` | 默认 | ✓ |
| **PerfClientLimits 锁（含 PstateSelect 钉死）** | `set-pstate-lock` / `set-vfp-voltage-lock` | `vfp_locks`（点名） | 点名 | ✓（锁族最后写入；回滚重放快照全 GET） |
| 锁频 min/max | `set-locked-clocks-mhz` | `locked_clocks`（点名） | 无捕获源 | deferred（显式上报） |

### 设计出处

机制对比逆向结论（2026-10，issue #360）：MSI Afterburner 以 `ProfileContents` 位掩码选捕获域、按"含总线号的硬件串"分目录（反面教材）；xOCD 以版本化 JSON 包 + 逐控制项 readback 兼容裁决 + apply→verify→restore 生命周期；两者与 #360 的 UUID 绑定方案共同构成本模块的骨架。

### 开机自动应用（`nvoc-autostart`）

`autostart/` 安装一个每次开机只跑一次的一次性钩子，执行 `nvoc-cli profile-apply NAME`。它**不需要** `nvoc-srv`，也不启动常驻进程。

```sh
# Linux（默认 systemd）：30 秒开机定时器驱动 oneshot，另有 10 分钟后的 healthy 定时器
sudo nvoc-autostart install --profile daily
# 无 systemd 的 Linux：root crontab 的 @reboot 块，语义相同
sudo nvoc-autostart install --profile daily --scheduler cron
# Windows（管理员）：计划任务，默认开机以 SYSTEM 运行
nvoc-autostart install --profile daily
nvoc-autostart install --profile daily --trigger logon   # Fast Startup / 按用户

# 两个平台都可先预览：不写文件、不建任务
nvoc-autostart install --profile daily --dry-run
nvoc-autostart run --profile daily --dry-run
```

两种宿主都调用同一个 supervisor（`nvoc-autostart run`），它负责：

1. 最多等 `--wait-secs`（默认 180 秒）直到 `nvoc-cli get-gpu-list` 有响应，避免把"驱动还没初始化完"误判成"没有 GPU"；
2. 以**子进程**方式执行 `nvoc-cli profile-apply NAME --skip-missing --require-success`——陈旧 NVML 句柄可能直接 segfault，supervisor 必须活下来把失败落盘；
3. 在 spawn 之前就把本次尝试写入状态文件，硬崩溃也会留痕。

**多 GPU。** 开机命令永远不传 `--gpu`。`profile-apply` 逐卡展开，每张卡在自己的 UUID 目录里解析 `NAME`，所以同名槽位在不同卡上可以是完全不同的调校。`--skip-missing` 把"这张卡没有该槽"降级为记录一条跳过而不是失败；但**所有**卡都没有该槽仍然是错误。单卡失败不会回滚其他卡，`--require-success` 让任何回滚以非零退出码结束。

**崩溃循环保护。** 每次 `run` 递增 `boots_since_healthy`，只有开机 10 分钟后的 `healthy` 钩子会清零。如果机器在标记触发前反复重启达到 `--max-boots` 次（默认 3），下一次开机就跳过应用并记录原因。超过 24 小时的计数会衰减，偶发的快速重启不会累积。恢复方式：修好 profile 后执行 `nvoc-autostart reset`。

状态与日志：Linux 为 `/var/lib/nvoc/autostart/state.json` + journald（systemd）或 `/var/log/nvoc/autostart.log`（cron）；Windows 为 `%PROGRAMDATA%\nvoc\autostart\state.json` + `%PROGRAMDATA%\nvoc\logs\nvoc-autostart.log`。用 `nvoc-autostart status` 查看，`nvoc-autostart uninstall` 移除。

**注意事项。**
- 不要给钩子加 `--rebase`：刷 VBIOS 后的身份失配必须停下来等人工处理。
- 如果 `nvoc-srv` 也在管风扇，开机槽位要用 `profile-save daily --domains ...` 排除 `fan`，否则两个控制器会互相打架。
- `power` 域默认捕获为百分比，而百分比写入没有回读校验；需要校验时开机槽位优先用 `watts`。
- Windows 快速启动会把"关机"变成休眠，开机触发器不会触发；这类机器用 `--trigger logon`。
- 开机时不在位的 eGPU 根本不会被枚举，`--skip-missing` 无能为力（需要设备事件钩子）；休眠/恢复后的重放也不在覆盖范围内。

### v1 范围外

电压轨/锁频 applier、auto-optimizer `vfp-final.csv` → profile 桥。
