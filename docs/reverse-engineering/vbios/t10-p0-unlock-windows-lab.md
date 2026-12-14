# T10（TU102）Windows P0 上限解锁实验协议

日期：2026-12-10 · 平台：Windows + Tesla T10 16G（TU102，`10de:1e37`，
vBIOS 90.02.41.00.01）· 车道：`nvoc-cli set-vbios-override --mode patch`
（romOverride 通配片段，驱动 init 时原地写入内存 shadow，无 checksum/签名
复检）· 关联：[`../nvapi/mvolt-0.50.13-write-paths.md`](../nvapi/mvolt-0.50.13-write-paths.md)、
[`../../../kb/`](../)（vBIOS 解码）、[`turing-2080ti-vm-lab.md`](turing-2080ti-vm-lab.md)（Linux 侧）。

## 0. 已知结论（读我，基于这张卡的活体解码）

2026-12-10 活体 `get-vbios --verbose`（GPU 256，nvapi）实测：

- **VP 阶梯（Turing+，4 点）**：`0:1065.0 / 1:1590.0 / 2:1065.0 / 3:1395.0 MHz`，
  无逐点电压。
- **profiles（已校准 ×4）**：`0x07(P8) 644/600/584`、`0x0f(P0)
  1588/1512/1468`（`limit_mhz = raw×4` 即 **raw = MHz/4**；T10 实测：P8 raw
  161 → 644 ≈ NVML P8 Core Max 645，P0 raw 397 → 1588 ≈ NVML P0 Core Max
  1590）。旧解码器的 ×2 显示（322/794）是错的，已修。P0 原始字段：
  `limit1 raw=397`、`limit2 raw=378`、`limit3 raw=367`。
- **factory clocks / offsets 全 0**：`clocks[0:0kHz,1:0kHz]`、
  `offsets[0:0kHz,1:0kHz]`。**`--factory-clock`/`--factory-offset` 对这张卡
  是惰性的**（N0 负控制验证），不要把它们当第一手段。
- **功耗**：v3x Turing 电源策略，TGP row2 = `100 / 150 / 150 W`（min/default/
  max），slider enabled；`--power-max-w` 的 cap entry = P+0x2C v30 cap#2。
- **温度墙**：thermal policy #0 class1 = `[87/87/87]°C`。
- **电压墙**：NVVDD REL 曲线 `981.25..1031.25 mV`；ALT 非电压；OV 常量
  `1125 mV`；BOOT 非电压；VMIN 曲线 `706..706 mV`（pinned）。
- **PERF_CF**：8 controllers，2 active policies；controller #5 = kind3
  `target_raw=1200000`（1.2 V VMAX）；#0/#2 policy 活跃。
- **风扇**：无 GPU 驱动风扇（数据中心被动卡）；`--fan-max` 无对象。
- **P0 锁可能的位置**（按概率）：① VP 表的 profile + ladder/P-State 一致性
  （profile 是 limiter，ladder 是 V/F 曲线顶；Windows live `vbios` 镜像
  只暴露**一个 bank/一份表**，full-flash dump 才有两个 bank/两份表；工具
  遍历所有存在的表）；② P0 profile `limit1`（×4 = 1588 ≈
  `get-pstate-freq-range` 的 P0 Core Max 1590）；③ 150 W 功耗 cap；④ 87°C
  温度墙；⑤ REL/OV 电压墙；⑥ 驱动/PerfTable 层（vBIOS 表之外的锁）。
  本协议先判定再写。

Windows 车道语义（`set-vbios-override` 帮助）：

- `--mode patch`：写 `romOverride00...` 通配片段；驱动在**下次 init**把片段
  原地写进内存 vBIOS shadow，**不做 checksum/签名复检**；适用于定位/原始字节
  编辑。`--patch OFFSET=HEX` 的 offset **相对 live image**（RM rebased 提取，
  legacy 起点；full-flash dump 的前缀不在内）。
- `--mode file`：修复**每个 PCIR/NPDS 镜像**的加性 checksum + 写整个
  `vbios` REG_BINARY。T10 的 VP 表在中间 NPDS 镜像里，只修最后一个镜像
  会 code 43（2026-12-10 根因）；`--dry-run --out FILE` 可先落盘预期镜像，
  再用 `diff-vbios` 与 live/注册表 dump 做全量差分。**Turing 上仍按实验性
  对待**——先 patch 车道验证目标，再用 file 车道固化。
- `--auto-apply`：写后做 Device Manager disable/enable，轮询 devnode problem
  code（code 43 = CM_PROB 0x31），失败自动还原**本命令**的 registry 改动
  （旧 `vbios` + 旧 romOverride 链 + 二次 reinit）。
- `--failsafe`：健康 reinit 后打印 press-Y；**T10 无显示输出，不要依赖它**——
  没有人按键时超时会回滚，看起来像"没生效"。本协议统一用 `--auto-apply`。
- 回退：`reset-vbios-override` 清 `vbios` + 整条 `romOverride` 链；或导入
  预先导出的 display-class `.reg`；flash 从未被写。

## 1. 目标与成功判据

先定义两个"上限"：

- **驱动上限**：`nvidia-smi --query-gpu=clocks.max.sm`（VFP/VP 表给出的
  max SM clock）。
- **有效上限**：持续 CUDA 负载下的 `clocks.sm` 稳态值；它受功耗/温度/电压
  限制，可能低于驱动上限。

成功判据（任一）：
- 驱动上限上升（vBIOS 表被驱动采纳）；
- 有效上限上升（表 + 功耗/温度/电压共同作用）；
- 在负载下稳定 ≥30 min，无 code 43、无 ECC 错误、温度在卡的舒适区。

**负结果也是结果**：如果所有探针都不动，说明锁在 vBIOS 表之外（驱动/
PerfTable），协议会把它定位并记录，不继续盲写。

## 2. 前置条件（缺一不做）

1. Windows 管理员；T10 在 `nvidia-smi` 可见；驱动已装。
2. 确认驱动模型：
   ```powershell
   nvidia-smi -q | findstr /i "Driver Model"
   ```
   TCC/WDDM 都要确认 display-class registry key 存在（§4.1）。如果工具报
   "no display-class key"，先把卡切到 WDDM（T10 支持）再继续；`--mode patch`
   仍走同一 key。
3. **导出 registry 备份**（在任何写之前）：
   ```powershell
   reg export "HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}" t10-display-class.reg /y
   ```
4. 采集活体镜像 JSON（offset 的唯一合法来源）：
   ```powershell
   .\nvoc-cli.exe get-vbios --verbose -O json > t10-live.json
   ```
5. 无负载、无其他 GPU 工具（mVolt/Afterburner/GPU-Z 关闭）；T10 无显示，
   远程 PowerShell 即可。
6. 散热：T10 是被动散热，确认机箱风道/外部风扇；温度墙提升前先保证气流。

## 3. 禁止事项（明文）

- **不写 flash**：不用 nvflash/任何 EEPROM 操作；本协议只碰 registry。
- **不从 `--mode file` 开始**：Turing 文件车道实验性，先走 `--mode patch`
  片段；文件车道只作为可选的 N2 对照。
- **不盲写 profile**：Turing+ profile 单位未校准；必须先做 +1 raw 校准探针。
- **不一次性改多个变量**：功耗/温度/阶梯/profile/电压分开测；每个独立变量
  测完 `reset-vbios-override` 再下一个（最终组合再合并）。
- **不做整表重写**：2026-11-16 Turing 教训——盲目重写 power/clock 全表会
  code 43；只用定位到字段的补丁/片段。
- **不在有负载时 apply**：disable/enable 会杀会话；先停负载。
- **不跳过 registry 备份**；不假设"重启就回 stock"——registry 值在，每次
  driver init 都会重新应用。
- **不把 full-flash dump 的 offset 用于 `--patch`**：必须用 live JSON 的
  offset。

## 4. 仪器命令（只读，任意多次）

### 4.1 确认 display-class key 与现有 override 值

```powershell
$cls = "HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"
Get-ChildItem $cls | ForEach-Object {
  $p = Join-Path $_.PSPath "vbios"
  if (Test-Path $p) { "vbios in $($_.PSChildName): $((Get-Item $p).Length) bytes" }
}
Get-ChildItem $cls | ForEach-Object {
  Get-ItemProperty $_.PSPath -Name 'romOverride*' -ErrorAction SilentlyContinue
}
```

### 4.2 活体 vBIOS 解码 + offset

```powershell
.\nvoc-cli.exe get-vbios --verbose -O json > t10-live.json
```

解析（PowerShell）：

```powershell
$j = Get-Content .\t10-live.json -Raw | ConvertFrom-Json
$o = $j.results[0].output
$o.points | Format-Table index, frequency_mhz, offset, raw -AutoSize
$o.profiles | Format-Table pstate, id, limit1_mhz, limit2_mhz, limit3_mhz, offset -AutoSize
$o.structural.tables_v3.factory_clocks | ConvertTo-Json -Depth 4
```

要点：
- `points[].offset` / `raw` 是 **live image** 偏移；`--patch` 直接用。
- `profiles[].offset` 是 profile 起点；Turing+ 字段偏移 `[9,15,17,21,39]`
  = limit1/limit2/mem_short/mem_long/limit3（u16 LE）。
- 解码器把 Turing+ profile 显示成 `raw×2`；真实单位待 §5-L4 校准。

### 4.3 时钟/功耗/温度/ECC 基线

```powershell
nvidia-smi -q -d CLOCK,PERFORMANCE,POWER,SUPPORTED_CLOCKS > t10-baseline.txt
nvidia-smi --query-gpu=clocks.sm,clocks.max.sm,power.draw,power.limit,power.default_limit,power.max,temperature.gpu --format=csv,noheader
nvidia-smi -q -d ECC > t10-ecc-before.txt
```

`SUPPORTED_CLOCKS` 的 P0 段最高项是驱动允许的最高 SM clock；`clocks.max.sm`
是当前驱动上限；`-q -d PERFORMANCE` 的 throttle reasons 是限因判据。

### 4.4 负载

任意持续 CUDA 负载（gpu-burn、cuBLAS 循环、nvoc 的 stressor），持续 3–5 min
后记录稳态 `clocks.sm / power.draw / temperature.gpu`。没有稳定负载，后面
所有"有效上限"判断都不成立。

## 5. 实验矩阵

### L0 — 基线（只读）

记录：驱动上限（max.sm）、有效稳态（负载下）、throttle reasons、power、
temp、ECC、driver model、vBIOS 版本。
判据：
- `max.sm ≈ 1590` → P0 profile `limit1`（×4 = 1588）是 range cap → 先 L4
  （`--vp-p0`）；阶梯是 V/F 曲线，改它不会动 `get-pstate-freq-range`。
- `max.sm` 明显低于 1590 → 锁在 profile/PerfTable/驱动层，先 L4；若
  profile 不动，记录锁在 vBIOS 表之外。
- 负载下有效 < 上限且 throttle 含 `sw_power_cap` → 先 L1；
- throttle 含 `hw_thermal_slowdown/sw_thermal_slowdown` → 先 L2；
- 无 throttle 且有效 < 上限 → 电压/时钟稳定性（L6）。

### L1 — 功耗 cap（若 throttle = SW power cap）

```powershell
.\nvoc-cli.exe set-vbios-override --mode patch --power-max-w 160 --auto-apply
nvidia-smi --query-gpu=power.max,power.default_limit,power.limit --format=csv,noheader
```

- 判据：`power.max` 变 160；若 active limit 仍 150，用
  `nvidia-smi -pl 160`（cap 已抬，写允许）把活动限制压上去；负载下
  sustained power 能到 160 且 clock 上升 → 功耗受限成立。每次 +5–10 W，
  观察温度/稳定性；T10 是 150 W 卡，别一步到 200。
- 若 `power.max` 没变：cap entry 定位失败/驱动不读；记录，reset 后走 L3/L4。
- 需要同时抬 `power.default_limit` 时用 `--power-default`（两者必须成对，
  驱动要求 min<=default<=max）：

```powershell
.\nvoc-cli.exe set-vbios-override --mode patch --power-max-w 200 --power-default 200 --auto-apply
```

- 任意 `get-pwr-cur-info` Policies 行（不只 TGP）可以用 index 直接覆写
  min/default/max；功率行用 W、电流行（OCP）用 A，`-` 跳过字段：

```powershell
.\nvoc-cli.exe set-vbios-override --mode patch --power-policy 2:100,200,200 --auto-apply
.\nvoc-cli.exe set-vbios-override --mode patch --power-policy 13:,170,216 --auto-apply
```

### L1b — 通用表行 / profile 写面（特化参数的底层入口）

`set-vbios-override` 的特化参数都保留，下面是同一张表的通用写法：

```powershell
# 任意 Policies 行（功率 W / 电流 A；- 跳过字段）
.
voc-cli.exe set-vbios-override --mode patch --power-policy 2:100,200,200 --auto-apply

# P+0x98 出厂时钟条目的旗标字节（clocks|offsets, index, raw u8）
# T10/P100 stock 全 0（表惰性）；TU106 clocks[1]/offsets[0] = 1
.
voc-cli.exe set-vbios-override --mode patch --factory-flag clocks:1:1 --auto-apply

# 任意 VP profile（id 0x07=P8 … 0x0E=P1, 0x0F=P0）；--vp-p0 是 0x0F 特化
.
voc-cli.exe set-vbios-override --mode patch --vp-profile 7:700,650,600 --auto-apply
.
voc-cli.exe set-vbios-override --mode patch --pascal-profile 14:1800 --auto-apply
```

- `--factory-flag` 只改旗标字节（值域 4B 不动）；flag=1 是否真的启用该条
  目在 T10/P100 上**未实机验证**，先用 `--auto-apply` 看 code 43/频率是否变化。
- `--vp-profile`/`--pascal-profile` 与 `--vp-p0`/`--pascal-p0` 共用编码
  （Turing+ raw = MHz/4；Pascal raw = MHz/2），重复写同一 id 时后写者胜。
- Linux `set-vbios-payload` 已对齐同一组写面（power min/default/policy、
  factory flag、任意 VP profile、`--vp-ladder-max`、`--vf-offset-range`）；
  payload 是整镜像，offset 语义与 Windows 片段车道不同。

### L2 — 温度墙（若 throttle = thermal）

```powershell
.\nvoc-cli.exe set-vbios-override --mode patch --thermal-temps 0:92,92,92 --auto-apply
```

- 判据：thermal policy #0 三格变 92；负载下温度不再撞 87 且 clock 上升。
  被动散热卡先把风道做好；没有气流时提墙只会更热。
- 92/95 逐步；不要超过卡的长期舒适区。

### L3 — VP 阶梯校准 + 解锁

阶梯是 **V/F 曲线顶**，不是 `get-pstate-freq-range` 的 P0 Core Max 来源。
实测 `--vp-ladder-max 1710` 后 live decode 的阶梯点变为 1710，但 P0 Core Max
仍是 1590——range 还受 L4 的 P0 profile / P-State 表约束。**Windows live
`vbios` 镜像是一个 bank（一份 VP 表）；完整 flash dump 有两个 bank（两份
表），工具遍历所有存在的表**。2026-12-10 的 `--mode file` code 43 实测根因
是每镜像 checksum 修复只修了最后一个镜像（见 L4b），不是表数。

```powershell
# 先 +10 MHz 校准（1590 -> 1600）
.\nvoc-cli.exe set-vbios-override --mode patch --vp-ladder-max 1600 --auto-apply
```

工具行为：在 live image 里定位**所有** VP 表（live 一份；full dump 两份），
每份找频率 == 当前最大值的**全部**条目，按 Turing+ 编码重写——bits[13:0] 与
bits[27:14] 两份 14 位 MHz 副本，
bits[28:31] 保留。**bit15 属于高副本的 bit1，不是独立旗标**：早期手算
掩码 `raw & 0x8000_8000` 会把高副本写成 +2（1590→1600 得 `0x01908640`，
正确是 `0x01900640`）。参数化实现用 `raw & 0xF000_0000` 修正，并有 T10
真实 ROM 回归测试。

手动审计（可选）：新 raw = `(old_raw & 0xF000_0000) | mhz | (mhz << 14)`；
T10 1590→1600 = `0x01900640`（LE `40069001`）。

判据：
- 多个点并列最高时参数会逐个重写（所有 max 条目）。
- 判据：`get-vbios --verbose` 的阶梯点变成目标（参数生效）；`get-pstate-freq-range`
  的 P0 Core Max **不动是预期的**（range 在 L4）。若意外跟随，记录（阶梯也
  参与 range）。
- 14 位域 1..=16383 MHz；0 拒绝（终止符）。

### L4 — P0 profile 上限（×4；先抬 ladder）

P0 Core Max 1590 = P0 profile `limit1 raw 397 ×4 = 1588`（NVML 取整 1590）；
P8 645 = `raw 161 ×4 = 644`。单位已用 NVML 交叉校准，不再需要 +1 探针。
参数写 P0 profile 的 limit1/limit2/limit3（offset+9/+15/+39），
**raw = MHz / 4**（显示 = raw×4），并且写所有存在的 VP 表（live 一份；
full dump 两份）；单值 = 三档同值：

```powershell
# profile 必须 <= 每份表的 ladder 顶点；先抬 ladder，再写 profile
.\nvoc-cli.exe set-vbios-override --mode patch --vp-ladder-max 1710 --vp-p0 1700,1650,1600 --auto-apply
# 或单值：--vp-p0 1700（三档同值，平掉梯度）
```

判据：
- `get-pstate-freq-range` 的 P0 Core Max 从 1590 上升（limit1 控制 max）→
  成功；负载有效 clock 跟随。
- 先 1700/1650/1600 或单值 1700；limit2/limit3 是中间/下限档，保留梯度更稳。
- **profile 必须 <= 每份表的 ladder 顶点**：先 `--vp-ladder-max` 再
  `--vp-p0`。2026-12-10 两次 code 43 的已证原因是：旧编码 `MHz × 4`
  （1700→raw 6800）与 file 车道的每镜像 checksum 只修最后一个（L4b）；
  "profile 单独写"本身不是已证原因，可用 L4b 的 dry-run/diff 先验证。
- 若组合后 P0 Core Max 完全不动：range 不是 profile 控制（PerfTable/驱动层），
  停止盲写并记录；reset。
- 参数会同时写三档；只想抬 max 就给 `1700,1650,1600`（limit1 最高）。

注意：`limit1` 是 max，`limit3` 是下限档；`--vp-p0`（raw = MHz/4）与
Pascal 的 `--pascal-p0`（raw = MHz/2）是两条编码，不要混用。
2026-12-10 修正：旧实现把编码写成 `MHz × 4`（1700 → raw 6800，解码
27200 MHz），驱动直接 code 43；现在改为 `MHz / 4`（1700 → raw 425）。
工具遍历镜像里所有存在的 VP 表（live 一份；full dump 两份）。

### L4b — `--mode file` 全量差分 debug（code 43 取证）

`--mode patch` 能用而同值 `--mode file` code 43 时，不要再猜编码；按下面
四步把"工具预期镜像 / live 镜像 / 注册表实际值"逐字节对齐：

```powershell
# 0) 写前取证（只读；code 43 也安全——只走 SetupDi + 注册表）
.\nvoc-cli.exe get-vbios-override --dump-dir dbg\before

# 1) 干跑：生成 file 模式将写入的完整镜像（不碰注册表）
.\nvoc-cli.exe set-vbios-override --mode file --vp-ladder-max 1610 --dry-run --out dbg\expected.rom

# 2) live 镜像（驱动当前看到的字节）
.\nvoc-cli.exe get-vbios --out dbg\live.rom

# 3) 全量差分：size/SHA256 + 每段差异 + 每个 PCIR/NPDS 镜像的 checksum
.\nvoc-cli.exe diff-vbios dbg\live.rom dbg\expected.rom

# 4) 真正写入；--dump-dir 在 --auto-apply 回退**之前**抓取坏镜像
.\nvoc-cli.exe set-vbios-override --mode file --vp-ladder-max 1610 --dump-dir dbg\after --auto-apply

# 5) 实际写入值 vs 工具预期（目录名是 PCI 地址，如 00-00-0）
.\nvoc-cli.exe diff-vbios dbg\expected.rom dbg\after\00-00-0\vbios.bin
```

> live 镜像是**单 bank**：`surface_patches` 应只有 1 条 `vp-ladder` +
> 3 条 `vp-p0`（不是 6 条）。full-flash dump 才有 2 个 bank/6 条；看到
> 1/3 不是漏写。

判读：
- `diff-vbios` 的 `Left/Right image chain` 每行必须 `checksum ok`；出现
  `checksum BAD` 就是整镜像车道被驱动拒收的直接原因（patch 车道在驱动
  校验**之后**应用片段，所以同一字节 patch 能过）。
- 差异只应落在 `surface_patches` 报告的 offset + 所在镜像的校验字节；若
  出现其它偏移，说明基线不是 live 镜像（例如拿 full-flash dump 当 live）。
- `Session\vbios` 是驱动输出面，正常时等于 live；`vbiosSource`
  `00`=override 生效、`07`=flash。reset 只清 `vbios`/`romOverride` 输入面。

2026-12-10 的实测根因：T10 的 VP ladder/profile 位于**中间** NPDS 数据镜像
（live offset `0x2AC00..0x4B400`），而旧的"修首个 legacy 镜像 checksum"
按 `55 AA` 后 `+2` 的 u16 当长度——真实头是 `55 AA 74 EB`，长度溢出到
文件尾，只修了**最后一个**镜像。`--vp-ladder-max 1610` 后：
- 镜像 #3（0x2AC00..0x4B400）checksum 变坏（`0x50` 未更新）；
- 末尾镜像 #4 的校验字节被错误改成 `0xEA`（stock `0x03`）。
`--mode file` 因此 code 43；`--mode patch` 同 offset 可用。修复后
`repair_image_checksums` 遍历链上每个 PCIR/NPDS 镜像各自修校验：同一
1610 patch 只改 `0x2AE63/0x2AE65` 两个阶梯字节 + 镜像 #3 校验字节
`0x4B3FF: 0x50→0x37`，五个镜像全部 `checksum ok`。

### L4c — `BIT_C[2]` CLK_DOMAIN 全局 V/F offset 门（不是 P0 上限）

L3/L4 是**绝对频率**（阶梯 + profile）；这一节是另一条轴：ROM 里存的是
运行时 offset 的**允许范围**，不是频率本身。T10 的原厂值是 `[0,0]`，
所以 NVAPI/Afterburner 的 V/F offset 车道读回 min=max=0、写不进去。

机制（GV100 Tuner Studio v0.4 `vbios_patcher.py` 静态逆向确认）：

| 项 | 值 |
|---|---|
| 表 | `BIT_C[2]` = Clock Domain 3.0（`c_ptrs[2]`） |
| 条目 | `CLK_DOMAIN[0]`，entry+0 必须是 `0x01`（GPCCLK MASTER） |
| 字段 | `entry+3` = `freqDeltaMin`，`entry+5` = `freqDeltaMax`，signed **i16 MHz** |
| stock → 工具预设 | `[0,0]` → `[-500,+500]` |
| 运行时 | `NvAPI_GPU_SetPstates20 (0x0F4DAE6B)`，单个 GPC delta（kHz） |
| 不包含 | P0 ceiling；GV100 工具的 P0 是另一张 `BIT_P[0]` P-State 5.0 字段 |

T10 实测字节（full-flash / live = full − `0x4600`）：

| 对象 | full-flash | live |
|---|---:|---:|
| `BIT C` token | `0x4863` | `0x263` |
| `C+8` 指针（slot 2） | `0x486B` → `0xBAA0` | `0x26B` → `0x74A0` |
| 表头 | `35 09 0b 0a 03 e8 03 00 00`（v0x35，10×11B） | 同 |
| GPC row 0 | `0xBAA9` | `0x74A9` |
| `freqDeltaMin/Max` | `0xBAAC/0xBAAE` = `00 00 / 00 00` | `0x74AC/0x74AE` |

```powershell
# 干跑 + 全量差分：应只差 GPC 的 4 个值字节 + 所在镜像的 1 个校验字节
.\nvoc-cli.exe set-vbios-override --mode file --vf-offset-range=-300,300 --dry-run --out dbg\gate.rom
.\nvoc-cli.exe diff-vbios dbg\live.rom dbg\gate.rom

# 写入（两条车道都支持；生效在下一次驱动 init）
.\nvoc-cli.exe set-vbios-override --mode patch --vf-offset-range=-300,300 --auto-apply
# 门开之后，运行时 offset 仍要单独写：
.\nvoc-cli.exe set-pstate-global-freq-offset 150 --domain gpc
```

判读：
- 这个 patch **不会**把 P0 Core Max 从 1590 抬起来；它只让 driver 接受
  offset。P0 上限仍要 L3/L4 的阶梯/profile（或驱动层 PerfTable）。
- GV100 的 README 数据正好是“先抬 cap，再叠 V/F offset”：1912/+0 →
  85.57 TFLOPS；2010/+225 → 94.70 TFLOPS（2002 MHz @ 1.0625 V，同 ~338 W）。
- `--vf-domain` 只对 `range_stored` 的 master 行可写；其它行 fail closed。
- 当前实现覆盖 3x（Turing/Ampere/Ada v0x35/v0x40）与 Pascal GP100/P100
  （v0x10，只暴露 domain 0=GPC）；GB20x 明确报错。

**P100/GP100 旁证（同一门存在，writer 已支持）**：`283732.rom`
（TechPowerUp P100 **32 GB**，GP100 `10de:15fa`，PH402 SKU，140 W，
BIOS `86.00.3b.00.05`）的 `BIT C` token 在文件 `0xC93`（image-relative
`0x293`），slot 2 = `0x76BF` → 表 `0x80BF`，头 `10 07 09 0a`（v0x10，
header 7，entry 9，count 10），entry[0] = `01 04 04 00 00 00 00 00 11`，
`freqDeltaMin/Max` 在 `0x80C9/0x80CB` = `00 00 / 00 00`。这与 GV100 工具
校验的签名（`ver==0x10`、`esz>=9`、entry0==1）逐字节一致；Pascal 的差异
只是表头 7B/行 9B，`--vf-offset-range` 已按 v0x10 走同一字段（domain 0）。
`get-vbios --verbose` 现在会打印 `clock-domain gate:` 行。注意该 dump 末尾
`0x35C00..0x41A00` 的 0x70 镜像不是整镜像加性校验（真正的二级校验在
`0x3DDFF`，与 GV100 `88.00.4F.00.09` 的 `0x3DDFF` 相同），所以 Pascal
写入只修包含 gate 的 legacy 镜像，不盲改链尾末字节。

### L5 — 组合目标（稳定爬升）

在 L1–L4 的结论上，选一条组合：
- 功耗受限为主：`--power-max-w` + 阶梯/profile 目标；
- 温度受限为主：`--thermal-temps` + 阶梯/profile；
- 纯表锁：阶梯 + profile（+ 必要电压）。

每步只加一个 25–50 MHz 档，跑 10–30 min 负载；记录 clock/power/temp/ECC。
稳定后再加下一档；不稳定回退 25–50 MHz 或进入 L6。

### L6 — 电压支撑（若 clock 稳定但上不去）

T10 的电压墙：REL 曲线 max 1031.25 mV，OV 常量 1125 mV，VMIN 706 mV。
只有在 L5 显示"无 throttle 但 clock 封顶/不稳"时才动电压：

```powershell
.\nvoc-cli.exe set-vbios-override --mode patch --volt-rel-mv 1050 --auto-apply
# 需要更高时（谨慎）：--volt-ov-mv 1150
```

- 每次 +10–20 mV；REL 先动，OV 是最后一道墙；不要超过卡的 VRM/散热能力。
- `--perf-cf-target 5:1200000`（stock 1.2 V）是可选旁路；先确认它是否真的
  是当前限因，别和电压墙重复。
- 电压上升会让功耗/温度同步上升；L1/L2 的余量要留着。

### L6b — 电压轨：V100 Studio 没逆向，melonVolt slot3 才是杠杆

先纠正一条结论：V100 Studio 的作者只从 vix 拿到了与我们相同的
`BIT_C[2]` 4 字节子集，**没有逆向电压轨**；它的 README 把 VRel 当“不可
突破的墙”，实际做法是**同压提频**，不是加压。它的 V/F 控制器只有：

- 7316B `SetPstates20` 请求，头 `<IIIII>` = `(72852, 0, 1, 1, 0)`，
  `numVoltages=0`；
- 唯一写入 `+28` 的 `<IIIi>` = `(0, type_id, 0, delta_mhz*1000)`；
- `0x465F9BCF` 只读 VDDC；没有 SetVoltage / VOLT_RAIL / VFE 写路径。

所以电压轨这条线不要参考它。T10 的实测是：不抬 min-hold 时 VDDC 跟随
V/F 曲线（2040 MHz 那条曲线点约 843 mV）；`slot 3` 把 VMIN/min-hold 的
**地板**抬到 1.15 V 后，VDDC 被地板顶住，曲线点不再决定电压——这才是
“可以往死里推”的原因。

T10 电压面：

| 项 | 值 |
|---|---:|
| REL 曲线墙（`voltage_walls`） | `981.25..1031.25 mV` |
| OV 常量 | `1125 mV` |
| VMIN 默认 | `706 mV` |
| `slot 3` min-hold | 可写到 `1150 mV`（实测生效） |

`slot 3` 语义（`set-volt-rail-limit`）：

```powershell
.\nvoc-cli.exe get-volt-rail-info          # 取 rail_bit（单 NVVDD 通常是 0）
.\nvoc-cli.exe set-volt-rail-limit 0 1150 --slot 3
# 读回 status values[5] / min_hold_mV 应为 1150
```

- slot 0 = 工作电压 µV offset；slot 1 = VBIOS max wall；slot 2 = VRM max
  wall；slot 3 = **VMIN/min-hold 地板**。1/2 是天花板，当前曲线点低于
  它们时无感；3 是地板，所以能压过曲线。
- 1.15 V 已高于 stock OV 常量 1125 mV 和 REL 墙 1031 mV，属于明确越过
  VBIOS 安全墙；VRM/连接器/散热余量要自己盯。
- slot3 是运行时状态，重启/驱动重载后回到 0；要持久化就写进 nvoc 的
  profile/autostart，或试 VBIOS 的 `--volt-vmin-mv`（VMIN 在 T10 是
  pinned，可能 fail closed，先 dry-run）。

推频率的顺序（每次只加一档）：

1. 地板先固定：`slot 3 = 1150`，读回确认。
2. 抬上限：`--vp-ladder-max 2200`（先 2100/2200，别一步到顶），必要时
   `--vp-p0 2200,2100,2000`。
3. 功耗墙：T10 stock 150 W，1.15 V + 2200 MHz 满载一定超；`--power-max-w`
   从 180/200 W 逐档加，盯 `get-perf-policies` 的 Pwr bit、输入功耗、
   VRM 温度。连接器/VRM 的物理上限比芯片先到。
4. 温度：`--thermal-temps`/`--fan-max` 只作为散热余量，不要把它当成
   电压/功耗墙的替代。
5. 运行时再加 V/F offset（gate 已开）：
   `set-pstate-global-freq-offset 100 --domain gpc`，或 public VFP range。
6. 每档记录：`clocks.sm`、VDDC、board power、temp、PerfCap、ECC；不稳定
   先退 25–50 MHz，不要先加电压。

只有 `get-perf-policies` 明确报 voltage limit 时，才需要继续动 REL/OV：
`get-vfe-tables` 找 REL/OV var → `set-vfe-var <index> <dword> <value>`。
若只是 Pwr/Therm，加压只会让限因更早出现。

### N0 — factory-clock 负控制（这张卡特有）

```powershell
.\nvoc-cli.exe set-vbios-override --mode patch --factory-clock 0:1600 --auto-apply
```

本卡 `factory clocks` 全 0，预期：无任何时钟变化（表是惰性的）。如果反而
有变化，说明驱动读了 P+0x98 表，L3/L4 的结论要重排。无论结果都记录。

### N1 — no-op 参数

`--vp-ladder-max <当前 max>`（T10 = 1590）→ 工具写回的 raw 应与原值一致
（`0x018d8636`）；驱动行为应完全不变。验证参数/片段链（`romOverride`）能写、
能 apply、能 reset，不引入副作用。

### N2 — code 43 / 回滚演练（可选，必须有备份）

用一条明显越界的片段（例如把阶梯 raw 写成 `0x3FFF`）触发 code 43，验证
`--auto-apply` 回滚 + 手动 `reg import` 恢复。**只在有 registry 备份、且
卡无显示依赖时做**；这也是 T10 headless 环境的最佳恢复演练。

## 6. 决策树

```
L0 基线
├─ throttle = SW power cap      → L1 功耗，再 L3/L4
├─ throttle = thermal           → L2 温度，再 L3/L4
├─ max.sm ≈ 阶梯顶(1590)        → L3 阶梯校准/解锁
├─ max.sm < 阶梯顶              → L4 profile 校准（×2/×4）；若 0 位移 → 锁在
│                                 PerfTable/驱动层，停止盲写并记录
└─ 无 throttle 且有效 < max.sm   → L6 电压，或负载不足（先换负载）
```

每一层只回答一个问题；不要在没判定限因前同时改功耗+阶梯+profile+电压。

## 7. 恢复阶梯

| 级别 | 动作 | 说明 |
|---|---|---|
| R0 | `--auto-apply` 自动回滚 | code 43 时还原本命令的 `vbios` + romOverride 链 |
| R1 | `.\nvoc-cli.exe reset-vbios-override` | 清 `vbios` + 整条 romOverride 链；下次 init 生效 |
| R2 | `reg import t10-display-class.reg` + 重启 | 工具不可用/需要整体还原时 |
| R3 | Device Manager disable/enable；`pnputil /restart-device` | 让 registry 重新生效 |
| R4 | 重启 / Safe Mode | registry 值持久化；**重启不会自动回 stock**，必须先 R1/R2 |
| R5 | 断电 | flash 从未写；但 registry 值在就下次还会应用 |

T10 无显示输出，code 43 不会黑屏，但 GPU 不可用；远程 PowerShell 仍可执行
R1/R2。**没有任何路径会砖卡**——只要不动 flash。

## 8. 数据台账

| 字段 | 示例 |
|---|---|
| 日期 / 驱动 / 模型 | 2026-12-10 / 6xx.xx / TCC |
| vBIOS | 90.02.41.00.01 · 10de:1e37 |
| live image sha256 / size | `...` / `...` |
| 阶梯点 | idx1 1590 MHz @0x... raw 0x018d8636 |
| P0 profile | offset 0x...，limit1 raw 397（显示 794） |
| 基线 | max.sm ... / 有效 ... / power 150 W / temp ... |
| 步骤 | L1 160 W / L3 1600 / L4 1600 / L6 1050 mV |
| 每步 patch | mode/offset/hex、auto-apply 结果 |
| nvidia-smi 前/后 | max.sm / 有效 / power / temp / throttle |
| ECC | 0 / 0 |
| 结论 | 限因 / 是否稳定 / 回退级别 |

## 9. 与 Linux B′ 车道的关系

- T10 是 Turing，在 Linux B′ 的 payload 车道内（Turing 单 bank ~250–355 KB，
  `sent` 预计 ≤512 KiB）。Linux 侧的 `set-vbios-payload` 有命名补丁集
  （power/thermal/factory clock/offset/…），但**没有原始 `--patch` 片段
  入口**；阶梯已参数化 `--vp-ladder-max`，P0 profile 已参数化 `--vp-p0`（Windows 车道）。
- 如果 T10 的 P0 解锁在 Windows 上成立，同一组字段/编码可以搬到 Linux payload
  （payload 内 offset 与 live image offset 的换算按各自的 rebased 起点），
  作为未来 Linux raw-patch 选项的第一个用例。
- 反过来，Linux 的 512 KiB/payload 结论不影响 Windows：Windows 非 GSP 模式
  没有 GSP 接收端限制。

## 10. 坑

1. **Turing+ profile 单位已校准**：显示 `limit_mhz = raw×4`（T10：P8 raw
   161→644≈NVML 645，P0 raw 397→1588≈NVML 1590）；旧解码器的 ×2 会显示
   一半。`--vp-p0` 输入 MHz，编码 **raw = MHz/4**（旧实现的 `MHz×4` 会
   code 43）；`--pascal-p0` 编码 **raw = MHz/2**，别混。
2. **factory clocks 全 0**：`--factory-clock/--factory-offset` 在这张卡上
   是负控制，不是解锁手段；`--factory-flag clocks:1:1` 可显式改旗标，但是
   否激活该条目未实机验证（先 `--auto-apply`）。
3. **T10 headless**：`--failsafe` 的 Y 提示不可依赖；统一 `--auto-apply`。
4. **TCC/WDDM**：先确认 display-class key；TCC 下工具可能找不到 key，切
   WDDM 或按工具提示处理。
5. **`--patch` offset 是 live-image 相对**：不要用 full-flash dump 的 offset；
   每次驱动/BIOS 变化后重新 `get-vbios -O json`。
6. **片段是原始字节**：hex 是 LE；阶梯的两份 14 位副本都要写（bit15 属于
   高副本，不是旗标；副本外 bits[28:31] 保留）；写错会 code 43（可回滚）。
7. **registry 持久化**：重启不会回 stock；R1/R2 才是回退。
8. **无 GPU 风扇**：温度墙提升前先解决风道；被动卡靠外部气流。
9. **功耗/电压/温度是共变量**：单变量测完 reset，最终组合再合并；否则
   无法归因。
10. **ECC**：Tesla T10 有 ECC；每轮 stress 后查 correctable/uncorrectable，
    有错就回退。
11. **二手/矿卡**：先确认 flash 里的 vBIOS 不是已被改过的；活体解码是唯一
    基线。
12. **file 车道 checksum 是"每镜像"的**：T10 的 VP 表在中间 NPDS 镜像，
    只修最后一个镜像/整段末字节会 code 43。用 `--dry-run --out` +
    `diff-vbios` 看 `Left/Right image chain` 是否全 `checksum ok`；
    `--dump-dir` 在 auto-apply 回退前留下坏镜像取证。
