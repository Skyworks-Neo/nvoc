# Turing（RTX 2080 Ti）直通 VM 实验手册

日期：2026-12-06 · 适用：nvoc Linux B′ 车道（自载内核补丁 + GSP vBIOS override
payload）· 关联：[`linux-vbios-runtime-override-eval.md`](linux-vbios-runtime-override-eval.md)
§7–§9、[`../../nvapi/p100-offset-experiment-protocol.md`](../../nvapi/p100-offset-experiment-protocol.md)
的协议格式。

## 0. 已知结论（读我，避免重复踩坑）

1. **Turing 在车道内**。RTX 2080 Ti 的 PCI 设备 ID `0x1E04` / `0x1E07` 在
   `vbios/src/families.rs` 的 615.71.09 产品表里，payload 架构门放行；
   620.70.06 源码树含 `turing/` 架构目录与 TU102 引用，open modules 支持
   Turing。Turing 强制 GSP（open modules 无 legacy RM 模式）。
2. **所有 payload 预检都是 warning，不拦截**（用户裁定：GSP 接受能驱动起来
   就放行；拒收 = 回落 stock = 安全失败）。唯一的硬失败是格式/编码不可表示
   与 modprobe 参数超 1024 字节。
3. **512 KiB 是 GSP 接收端的 warning 基线**（Turing `gsp_tu10x.bin` 静态分析
   + loader Ampere/Ada 容量审计），不是 host 限制：内核侧
   `_kgspVbiosOverridePrepare` 接受 `0x200..=4 MiB`，只要求恰一张 checksum
   合法的 legacy 镜像、PCI ID 匹配、`actualSize == RmLinuxVbiosOverrideSize`。
4. **Turing 没有 EFI relocation 路径**：Turing bank 的形态是 legacy 后直接
   接 E0，`try_relocate` 找不到 legacy 末尾的 EFI 会静默返回 false。超 512 KiB
   的 Turing payload 只会得到 warning，没有进一步 shrink 手段。
5. **Turing 单 bank 参考 250–355 KB**（eval §1/§9.6）。2080 Ti 完整 flash
   dump 约 1 MB；若为双 bank，first-bank 裁切后 `sent` 可能接近 500 KB——
   离 512 KiB 线很近，**必须用 P3 实测，不能外推**。
6. **车道是 RAM-only**：不写 flash。但 `/etc/modprobe.d/nvoc-vbios.conf` 与
   payload 持久化在磁盘上，**普通重启会把 override 重新 stage**；要真正回
   stock 必须 `reset-vbios-payload`、GRUB kill switch 或 `module_blacklist`。
7. **语料参考**（`reverse/VBIOS/`）：
   - `TU102_T10-16G-9002410001-150W-1E37 1370.rom`：1,047,040 B，真实 TU102
     完整 dump；设备 ID `0x1E37` 不在 615.71.09 产品表（family unknown），
     **只能作几何参考，不能当 2080 Ti 的 payload**（PCI ID 硬匹配会拒）。
   - `2070_TU106_90061800EE_219W_...rom`：1,047,040 B，TU106 完整 dump。
   - `1.rom`：328,192 B，TU106（90.06.18.00.EE），对应"Turing ~328 KB"的
     单 bank 量级。
8. **conf 固定形态**（多卡分号拼接，nvoc 全权拥有）：
   ```
   # nvoc vBIOS override - managed by nvoc-cli (set-vbios-payload / reset-vbios-payload)
   options nvidia NVreg_RegistryDwordsPerDevice="pci=<bdf>;RmLinuxVbiosOverride=2;RmLinuxVbiosOverrideSize=<size>" NVreg_RegistryBinaryFilePerDevice="pci=<bdf>;RmLinuxVbiosOverrideImage=nvoc/<bdf>-<sha16>.bin"
   ```
9. **判据行**（内核补丁打印，`dmesg`/`journalctl -k`）：
   ```
   vbios_override: GPU %04x:%02x:%02x selected: %u bytes from offset 0x%x staged for GSP
   vbios_override: GPU %04x:%02x:%02x rejected override (0x%x); using stock VBIOS
   ```
   GSP 固件侧的拒收是**静默**的（回落 stock），只能靠行为验证（功耗/温度）。

## 1. 判词：这台 VM 能不能当实验机

**能，但先过 P3 几何门。**

| P3 结果（`sent = payload_size - legacy_offset`） | 这台 VM 的定位 |
|---|---|
| `≤ 524,288` | **完整成功路径实验台**：模块补丁 → payload → host Prepare → GSP 接受 → 功耗行为 → 热换 → reset。也是 B′ 车道的首个 Turing 实证 |
| `> 524,288` | **边界实验台**：host 会 stage，GSP 可能静默回落（或硬拒）——这正是 Turing 512 KiB 静态分析的实证。成功路径转 A6000/3090 |

无论哪种，下面这些都能完整验证：锚点补丁器在该内核版本上的命中与编译、
conf/registry 管道、host Prepare 门、GSP 接受/回落、hot/reload/reset、
日志判读、恢复阶梯。

**VM 能验证 / 不能验证**

| 能 | 不能 |
|---|---|
| 模块补丁、`make modules`、`modinfo` 判据 | 宿主/BIOS 的 ROM 特例（裸机差异） |
| conf、`RmLinuxVbiosOverride*` 注册表、Prepare 门 | 其他架构（Ampere/Ada/GB20x）的接收端行为 |
| GSP 接受/回落、nvidia-smi 功耗/温度 | 长期稳定性（>数小时） |
| unbind/bind、rmmod/modprobe、reset | flash 写入路径（本车道不写） |
| 崩溃隔离与快照重建 | GSP 挂死后的宿主级复位（托管 VM 受限） |

## 2. 前置条件（缺一不做）

### 2.1 自建宿主（libvirt/VFIO，推荐）

- IOMMU 开启（`intel_iommu=on iommu=pt` 或 AMD 等价），GPU 在独立 IOMMU
  group（否则 ACS override 或换插槽）。
- 宿主不加载 `nvidia`/`nouveau`；`vfio-pci` 早绑定（initramfs 或
  `driver_override`），`lspci -nnk` 显示 `Kernel driver in use: vfio-pci`。
- 透传整个 GPU 功能组（含 audio function，若同组）。
- libvirt hostdev 片段（**`rom bar='on'`，不要 `romfile=`**）：
  ```xml
  <hostdev mode='subsystem' type='pci' managed='yes'>
    <source>
      <address domain='0x0000' bus='0x01' slot='0x00' function='0x0'/>
    </source>
    <rom bar='on'/>
  </hostdev>
  ```
- **不要**启用 `x-vga`/VGA 仲裁；guest 用 virtio-gpu + 串口/SSH，headless。
- 宿主侧 ROM dump（vfio 绑定下，PCI core 的 `rom` 属性与驱动无关）：
  ```sh
  BDF=0000:01:00.0
  echo 1 | sudo tee /sys/bus/pci/devices/$BDF/rom >/dev/null
  sudo cat /sys/bus/pci/devices/$BDF/rom > tu102-stock-host.rom
  echo 0 | sudo tee /sys/bus/pci/devices/$BDF/rom >/dev/null
  sha256sum tu102-stock-host.rom
  ```
  读失败/全零的后备：解绑 vfio（无驱动）再读；最后才考虑 `nvflash --save`
  （需要卸载驱动；本车道本身不用 nvflash）。

### 2.2 托管/租用 VM（只有 guest root）

- 只能 guest 侧拿 ROM（见 P2）；hypervisor 若把 ROM BAR 屏蔽
  （`rombar=0`/返回空），这台机器**做不了 payload**，除非服务商提供同 SKU、
  同设备 ID 的 dump。
- 没有宿主 FLR/重启权限：卡死要走服务商控制台/工单。
- 先确认能加载自编译内核模块、Secure Boot 可关、`lspci` 看到的是物理卡
  （不是 vGPU/GPU-PV）。

### 2.3 Guest

- Ubuntu 24.04 LTS 或同级（内核与驱动 620.70.06 兼容；装
  `linux-headers-$(uname -r)`、`build-essential`）。
- **Secure Boot 关闭**（OVMF/BIOS），或给自编译 `nvidia.ko` 做 MOK 签名；
  本车道没有签名工具链。
- Rust 工具链（guest 内 `cargo build --release -p nvoc-cli`），或从构建机
  拷入同版本二进制。
- 磁盘 ≥ 15 GB（驱动 + 源码树 + 构建产物）。

### 2.4 驱动与源码（版本必须精确一致）

- 用户态 + 内核模块：`NVIDIA-Linux-x86_64-620.70.06.run -m=kernel-open`
  （open modules；Turing 强制 GSP）。
- 判据：
  ```sh
  nvidia-smi
  dmesg | grep -i gsp
  cat /proc/driver/nvidia/params | grep -i EnableGpuFirmware   # 期望 1
  ls /lib/firmware/nvidia/620.70.06/gsp_tu10x.bin              # Turing GSP 固件
  modinfo -F license nvidia                                    # Dual MIT/GPL = open
  ```
- 源码树：与已装版本**完全一致**的 tag：
  ```sh
  git clone --depth 1 --branch 620.70.06 \
    https://github.com/NVIDIA/open-gpu-kernel-modules.git ~/ogm-620.70.06
  grep NVIDIA_VERSION ~/ogm-620.70.06/version.mk
  ```
- 锚点矩阵：615.71.09 / 615.78.08 / 620.70.06 / 620.73.04 已逐点验证；
  锚点缺失会 fail closed 报不支持的驱动版本。

## 3. 禁止事项（明文）

- **不写 flash**：不用 nvflash 写、不做任何 EEPROM/SPI 操作；本车道只改
  RAM 里的 vBIOS。
- **不用 `romfile=`** 顶替 guest 看到的 ROM；不要启用 `x-vga`。
- **不在干净的源码树上跑 `build-vbios-module --dry-run`**：它仍会打补丁并
  创建 `.nvoc-vbios-orig/`（dry-run 只跳过 make/install/reload）。要预演就
  用副本。
- **不把 `--payload` 和 patch 参数混用**：预构建分支优先，patch 参数会被
  静默忽略。
- **不假设重启即 stock**：conf 还在就会重新 stage。
- **不用别的卡/别的设备 ID 的 ROM** 当 2080 Ti 的 payload（PCI ID 硬匹配）。
- **不在二手卡上跳过基线**：先 dump、先记录 flash 里的原始 vBIOS（可能是
  矿卡 BIOS）。
- **不在未确认 GSP 活跃的情况下继续**：P1 不过就停。

## 4. 仪器命令（全程只读，任意多次）

```sh
# 设备与直通
lspci -nnk -s $BDF
lspci -vv -s $BDF | grep -i -A2 rom

# 驱动/模块
cat /proc/driver/nvidia/version
modinfo -F filename nvidia
modinfo -F vbios_override_per_gpu nvidia
cat /proc/driver/nvidia/params | grep -E 'EnableGpuFirmware|Registry'

# GPU 信息
cat /proc/driver/nvidia/gpus/$BDF/information
nvidia-smi -q -d POWER,TEMPERATURE,CLOCK,PERFORMANCE
nvidia-smi --query-gpu=power.min_limit,power.max_limit,power.limit,power.default_limit \
  --format=csv,noheader

# override 日志（每次写后必看）
journalctl -k -b --no-pager | grep -E 'vbios_override|rejected override'
dmesg | grep -E 'vbios_override|rejected override'

# 状态对账
nvoc-cli get-vbios-payload-status            # 需要驱动已加载
```

## 5. 实验矩阵

### P0 — 直通确认（只读）

```sh
lspci -nnk -s $BDF
```
判据：`10de:1e04` 或 `10de:1e07`；guest 内 `Kernel driver in use: nvidia`
（装驱动后）。不是 vGPU/GPU-PV。
失败：换宿主机/VFIO 配置，停止。

### P1 — 驱动 + GSP（只读）

按 §2.4 安装与检查。判据：`nvidia-smi` 正常、GSP 固件加载、`EnableGpuFirmware=1`、
`gsp_tu10x.bin` 在位。
失败：版本/内核不兼容；换 guest 内核或驱动版本，停止。

### P2 — ROM 获取 + 对账

guest（**装驱动前**，无驱动占用）：
```sh
BDF=<BDF>
echo 1 | sudo tee /sys/bus/pci/devices/$BDF/rom >/dev/null
sudo cat /sys/bus/pci/devices/$BDF/rom > /root/tu102-stock.rom
echo 0 | sudo tee /sys/bus/pci/devices/$BDF/rom >/dev/null
sha256sum /root/tu102-stock.rom
```
- 与宿主 dump（2.1）SHA 对齐；不一致 → guest 看到的不是物理 ROM（romfile/
  hypervisor 替换），**以宿主 dump 为准**，并在台账里记录。
- 装驱动后再读一次验证通道（需要 NVML）：
  ```sh
  sudo nvoc-cli get-vbios --out /root/tu102-live.rom
  sha256sum /root/tu102-live.rom
  ```
  读回为空 = 被另一个 reader 占用；用 P2 的预驱动 dump。
- 判据：文件以 `55 AA` 开头、size > 0、PCIR 里的设备 ID 与本卡一致。
失败：托管 VM 且无法获得同设备 ID 的 dump → 本机实验无法进行。

### P3 — 几何门（核心判决，只读）

```sh
STOCK=$(nvidia-smi --query-gpu=power.max_limit --format=csv,noheader,nounits | head -1)
echo "stock max = $STOCK W"
sudo nvoc-cli set-vbios-payload --image /root/tu102-stock.rom \
  --power-max-w $((STOCK-30)) --mode none --dry-run -O json | tee /root/p3.json
```
看 JSON/notes：
- `legacy_offset`、`legacy_length`、`payload_size`、`cut_at`、`tail_trimmed`、
  `checksum_repaired`、`notes`（含 512 KiB / relocation / family warning）。
- 计算 `sent = payload_size - legacy_offset`。
- 判据：`sent ≤ 524288` → 走 E 系列；`> 524288` → 走 N0 边界实验。

### E0 — 基线

```sh
nvidia-smi -q -d POWER,TEMPERATURE,CLOCK > /root/e0-smi.txt
# 短负载（任意持续 CUDA 负载；gpu-burn 最方便）
gpu-burn 60 &
nvidia-smi dmon -s pucvmet -d 1 -c 20 > /root/e0-dmon.txt
```
记录：stock max/default、负载下的 sustained power/温度/时钟。

### E1 — 模块补丁 + 编译 + 安装

```sh
sudo nvoc-cli build-vbios-module --source ~/ogm-620.70.06 \
  --jobs $(nproc) --install --reload
modinfo -F filename nvidia                 # 期望 updates/vbios-override/...
modinfo -F vbios_override_per_gpu nvidia   # 期望 1
nvidia-smi                                  # 驱动正常
```
判据：marker == 1；安装后 `modinfo` 指向 `updates/`；GSP 仍活跃。
失败：锚点不匹配（版本不对）、编译缺内核头、marker 缺失（补丁没进构建）→
停止，不要继续写 conf。

### E2 — 暂存（files only）

```sh
TARGET=$((STOCK-30))
sudo nvoc-cli set-vbios-payload --image /root/tu102-stock.rom \
  --power-max-w $TARGET --mode none
sudo nvoc-cli get-vbios-payload-status
```
判据：conf 有一条本卡条目；conf size == payload 文件 size；payload SHA 与
文件名一致；`patched_module: present`；无 "conf size != payload" note。

### E3 — 应用（reload + auto-apply）

```sh
sudo nvoc-cli set-vbios-payload --image /root/tu102-stock.rom \
  --power-max-w $TARGET --mode reload --yes --auto-apply
journalctl -k -b --no-pager | grep -E 'vbios_override|rejected override' | tail -20
```
判据：
- `selected: ... staged for GSP` 出现；
- 没有 `rejected override`（有 = host Prepare 门失败：校验和/PCI ID/多 legacy/
  size 不匹配）；
- driver 起来（auto-apply 轮询成功；失败会回滚本次 conf+payload）。
处置：rejected → 看 P3 notes 与 conf size；driver 不回 → 走第 7 节恢复阶梯。

### E4 — 效果验证（行为是唯一硬判据）

```sh
nvidia-smi --query-gpu=power.min_limit,power.max_limit,power.limit,power.default_limit \
  --format=csv
```
- `power.max_limit`（Max Power Limit 来源）应变为 `$TARGET`；default 可能被 clamp。
- 若 default 没动：`sudo nvidia-smi -pl $TARGET`（max 已降，写允许）把活动
  限制压下去；VM 里若写被拒，以 `power.max_limit` 报告为接受判据。
- 负载验证：
  ```sh
  gpu-burn 120 &
  nvidia-smi dmon -s pucvmet -d 1 -c 30 | tee /root/e4-dmon.txt
  ```
  判据：sustained power 封顶在 `$TARGET` 附近（而不是 stock max）→ GSP 真
  接受了 override。若日志说 selected 但行为仍是 stock → GSP 侧拒收/回落，
  记入台账（这正是 N0 的信号形态）。

### E5 — 热换（同字节数）

```sh
stat -c '%n %s' /lib/firmware/nvidia/nvoc/*.bin     # 记下 size
sudo nvoc-cli set-vbios-payload --image /root/tu102-hot.rom \
  --power-max-w $((STOCK-20)) --mode hot --yes --auto-apply
```
判据：`hot apply: unbind ... → bind ...`；新 payload 的 size 与旧一致（size
变了必须 `--mode reload`，因为 `RmLinuxVbiosOverrideSize` 是模块参数）；
新值在 `power.max_limit`/负载行为上可见。
注意：热换会杀该卡上的会话；确保没有跑负载。

### E6 — 回退

```sh
sudo nvoc-cli reset-vbios-payload --mode reload
nvidia-smi --query-gpu=power.max_limit --format=csv,noheader   # 回 stock
journalctl -k -b --no-pager | grep vbios_override | tail -5
```
判据：conf 删除、payload 删除、stock 值回来、日志无新 selected 行。

### E7 — 稳定性

override 生效下 30–60 min 持续负载；每 5 min 记录 power/temp/clock；结束查
`dmesg | grep -i xid`、`journalctl -k -b | grep -i 'NVRM\\|Xid'`。无 Xid、
温度在卡的安全范围、功耗封顶稳定 → 通过。

### N0 — 超 512 KiB 边界实验（P3 命中 `> 524288` 时必做）

按 E2–E3 原样应用超限 payload。观察三种可能，全部记录：
1. **host 拒绝**（`rejected override`）：说明 Prepare 的 4 MiB 内还有别的门
   （或 payload 形状问题），不是 512 KiB 的锅；
2. **host 接受 + GSP 静默回落**（selected 行 + 功耗仍是 stock + driver 正常）：
   Turing 512 KiB 上限的实证；
3. **host 接受 + GSP init 失败**（driver 不回）：说明 Turing 是硬拒而非回落；
   auto-apply 会回滚，或走恢复阶梯。
这一节的结果直接回填 eval §9.5 的"Turing 512 KiB"结论。

### N1 — checksum 坏镜像（host 拒绝路径）

```sh
cp /lib/firmware/nvidia/nvoc/<file>.bin /root/bad.bin
# 在 legacy 镜像内翻一个字节（不要动 PCIR 头/PCI ID）
python3 - <<'PY'
p='/root/bad.bin'
b=bytearray(open(p,'rb').read())
b[0x120] ^= 0xFF          # 示例偏移；按实际 legacy_offset 调整
open(p,'wb').write(b)
PY
sudo nvoc-cli set-vbios-payload --payload /root/bad.bin --mode reload --yes
journalctl -k -b --no-pager | grep -E 'rejected override|vbios_override' | tail
```
判据：`rejected override (0x...)`，driver 正常，stock 生效。恢复：重跑 E2/E3
或 reset。

### N2 — kill switch（GRUB）

```sh
# /etc/default/grub 的 GRUB_CMDLINE_LINUX_DEFAULT 里加：
#   nvidia.NVreg_RegistryDwords=RmLinuxVbiosOverrideDisable=1
sudo update-grub && sudo reboot
```
判据：driver 正常、无 override（功耗 stock）、日志无 selected。验证后移除该
参数。

### N3 — payload 缺失

```sh
sudo rm /lib/firmware/nvidia/nvoc/<file>.bin
sudo nvoc-cli reset-vbios-payload --mode reload   # 或手动 rmmod/modprobe
```
判据：`request_firmware` 失败 → stock；driver 正常。恢复：重新 E2/E3。

### N4 — auto-apply 回滚（可选，高风险）

只有在你**能物理断电**的宿主上做。构造一个能过 host Prepare、但会让 GSP init
失败的镜像（例如 devinit 段错位），开 `--auto-apply` 应用。判据：设备目录超时
→ 自动还原本次 conf/payload → 二次 reinit 回 stock。**默认不做**；它验证的
是第三级失败路径，普通实验不需要。

### 跨版本（615）

用 615.71.09 的 userspace + 同 tag 源码树，重复 P1 → E1 → E4。锚点矩阵已覆盖
615.71.09/615.78.08/620.70.06/620.73.04；这一步验证的是 VM 内端到端，而不是
锚点本身。

## 6. 512 KiB 判决矩阵

| P3 实测 | 预期 | 后续 |
|---|---|---|
| `sent ≤ 524,288` | host selected，GSP 接受，功耗行为可见 | 完成 E0–E7；这就是首个 Turing 成功路径 |
| `sent > 524,288` | host selected，GSP 静默回落（或硬拒） | 记录 N0 结果；成功路径转 A6000/3090（GA102 relocation 后 453–458 KB） |
| 无 legacy / checksum 坏 / PCI ID 不匹配 | host rejected | 修 dump/补丁管线；不是 512 KiB 问题 |

## 7. 恢复阶梯（按序）

| 级别 | 动作 | 说明 |
|---|---|---|
| L0 | `nvoc-cli reset-vbios-payload --mode reload` | driver 还活着时的首选；删 conf+payload 并重载 |
| L1 | GRUB `nvidia.NVreg_RegistryDwords=RmLinuxVbiosOverrideDisable=1` | 绕过 conf，带 stock 启动；`_kgspVbiosOverridePrepare` 首检 |
| L2 | GRUB `module_blacklist=nvidia,nvidia_drm,nvidia_modeset` | 进系统删 `/etc/modprobe.d/nvoc-vbios.conf` 与 payload，再移除黑名单 |
| L3 | 删文件后重启 | **conf 不删，重启会重新 stage**；删了才是真 stock |
| L4 | 销毁/重建 VM | guest 重启不重置 GPU 硬件状态 |
| L5 | 宿主 FLR / 重启 | GSP 挂死、guest 起不来时；托管 VM 走服务商 |
| L6 | 断电 | flash 从未写；但 conf 在的话下次加载还会 stage |

**不要**把"重启"当回退手段——只有 L0/L1/L2/L3 能让会话回 stock。

## 8. 数据台账模板

| 字段 | 示例 |
|---|---|
| 日期/宿主形态 | 2026-12-07 / 自建 libvirt |
| guest 内核 | 6.8.0-xx |
| 驱动 / 源码 tag | 620.70.06 / 620.70.06 |
| module sha256 / marker | `...` / 1 |
| ROM sha256 / size | `...` / 1,048,576 |
| legacy_offset / legacy_length | `0x9200` / `...` |
| payload_size / sent | `...` / `...`（`sent = size - offset`） |
| cut_at / tail_trimmed / checksum_repaired | `0x...` / `...` / false |
| patch 参数 | `--power-max-w 220` |
| mode / auto-apply | reload / on |
| 日志判据 | `selected: ...`，无 rejected |
| nvidia-smi 前/后 | max 250 → 220 W |
| 负载结果 | sustained 219 W，无 Xid |
| 结论 / 恢复级别 | accepted /— |

## 9. 与 A6000/3090/PRO 6000 计划的衔接

- 同样的四命令、同样的判据；差异只在 P3 几何：
  - GA102（A6000/3090）：relocation 后 453–458 KB，`sent ≤ 512 KiB`，直接成功
    路径；
  - GB202（PRO 6000 Blackwell）：接收端远大于 512 KiB，无需 relocation；
  - Ada：普遍超 3–6%，带 warning 直发，用同样 N0 形态实证。
- 本 VM 先把"机械流程"跑通（补丁器/conf/Prepare/hot/reset/恢复），这些在
  Ampere/Ada 上完全复用；唯一不能复用结论的是 512 KiB 的边界值。
- 如果 2080 Ti P3 命中 `> 512 KiB`，不要在这台机器上继续调 payload——把 N0
  结果回填 eval，转 A6000/3090。

## 10. 坑与已知问题

1. **`build-vbios-module --dry-run` 会改源树**（补丁在 dry-run 分支之前执行，
   只跳过 make/install/reload）。预演用副本。
2. **`--payload` + patch 参数**：预构建分支优先，patch 参数被静默忽略。
3. **`--image` 单独使用**：没有 patch 参数、没有 `--payload` 时报
   `nothing to do`；至少给一个 patch 选项（本手册用 `--power-max-w`）。
4. **`get-vbios-payload-status` 需要驱动已加载**；driver 起不来时先走 L1/L2。
5. **auto-apply 只检查 `/proc/driver/nvidia/gpus/<bdf>` 存在性**，不检查
   nvidia-smi 健康；成功后仍要 E4。
6. **GSP 侧拒收是静默的**；`selected` 只证明 host 接受，不证明 GSP 接受。
7. **热换同字节数**：size 变了必须 reload（模块参数）。
8. **`--factory-clock`/`--factory-offset` 的单位**是 MHz（本轮已修复 Linux
   解析；修复前会把 MHz 当 kHz，差 1000×）。
9. **二手卡**：先确认 flash 里不是矿卡/魔改 BIOS；以实测 dump 为基线。
10. **Secure Boot**：自编译模块未签名；关 SB 或 MOK，否则模块加载失败。
11. **托管 VM**：ROM 可见性、模块加载权限、恢复权限都要在 P0/P2 先确认。

## 11. 2026-12-27 本机完整 VBIOS 校验记录

本机 PCI ROM BAR / `pci-sysfs` 只能读出 131,584 B（0x20200），恰好覆盖
legacy 0xEC00 + EFI 0x11600 两张镜像，缺少后续 NPDS/E0 数据镜像（所以
`get-vbios --verbose` 报 "no VP table"、payload 构建报 `power_p2:
unsupported power budget version`）。同 SKU/同 VBIOS 版本的 1 MiB 完整
programmer dump 可补齐：

- 来源：`http://10.0.88.188:23333/OS-tool/超频工具/NVIDIA!/VBIOS/NVIDIA.RTX2080Ti.11264.180829.rom`
- 大小 1,047,040 B（0xFFA00），SHA256
  `ae4831d80ceaf29e8d941fb8ad1562c7bc646853653579e09b879e6299c46fbb`
- 容器：NVGI v3 双 bank（secondary_base 0x7A000，两 bank 逐字节相同，
  0 diffs），尾部 RFFS v1/RFRD v2 + JFFS InfoROM @0xFA000
- 身份：NVGI `xve_sub_vendor=0x10de` / `xve_subsystem_id=0x12a4`，PCIR
  `10de:1e07`，VBIOS 版本 `90.02.0B.00.0E` —— 与本机 `nvidia-smi`
  （`90.02.0B.00.0E`，subsystem `10de:12a4`）一致
- **本地字节级锚点**：候选文件偏移 `0x28600..0x48800` 的 131,584 B 与本机
  sysfs dump 完全逐字节相同（SHA256
  `2024e943c7168cc234400e463813ad5e19d4656400cd3edb65e911bca4eebe80`），
  因此候选不是"另一张 2080 Ti 的近似 ROM"，其 legacy+EFI 与本机现卡一致
- **完整性**：第一 bank 镜像链 legacy(0x28600,0xEC00) → EFI(0x37200,0x11600)
  → E0 NPDS(0x48800,0xC200) → E0 NPDS(0x54A00,0x22E00) →
  0x70 NPDS(0x77800,0x1C00)；链上每个镜像 additive checksum 均 0；
  `get-vbios --verbose` 无 warnings，`dual_bank.identical=true`
- **NPDS 数据交叉验证**：候选 P2 功率预算 min/default/max =
  100/260/320 W，与本机 `nvidia-smi` 当前值完全一致；memory 7000 MHz
  与实卡一致
- **payload 预演**：`set-vbios-payload --image <candidate> --power-max-w 320
  --dry-run` 通过（first-bank cut 0xA2600，tail trimmed 168,448 B，
  payload 496,640 B = 0x79400，SHA256 前缀 1466816dd35ae256），不再触发
  missing-NPDS/`power_p2` 报错；仍为 dry-run，未写固件/conf、未卸载驱动
- 结论：在当前驱动不卸载的前提下，这是本机可用的完整 VBIOS 基线。
- **2026-12-27 非破坏性预置（未 reload）**：
  - 源码工作副本 `/home/dolphin/ogm-620.70.10-vbios`（从
    `/usr/src/nvidia-620.70.10` 复制）已应用 10 处补丁（4 个文件），
    `make modules` 产出 5 个 `.ko`；`nvidia.ko` 41 MB，SHA256
    `005ecb2beedfceb0a240199296d3dab560b9f3c9fb1adbccc0c276538a545300`，
    vermagic `6.12.122+deb13-cloud-amd64 SMP preempt mod_unload modversions`，
    `modinfo -F vbios_override_per_gpu` = 1。
  - 5 个模块已装到 `/usr/lib/modules/6.12.122+deb13-cloud-amd64/updates/vbios-override/`
    并 `depmod -a`；未执行 `--reload` / rmmod / modprobe。当前运行中的
    nvidia 仍是 stock（`/sys/module/nvidia/srcversion` =
    `B34D2F0D7F516B8BB1728C1`；磁盘 patched = `ED2DBF0E96D1BC92B5399E9`），
    且 1 个进程 `llama-server` PID 1577 占用 GPU（~1802 MiB）。
  - 已用 `set-vbios-payload --image <候选> --power-max-w 320 --mode none`
    预置 payload/conf（**stock 等价、无字节改动**）：payload
    `/lib/firmware/nvidia/nvoc/0000:01:00.0-1466816dd35ae256.bin`（496,640 B，
    SHA256 `1466816dd35ae256...` = 候选 `[0:0x79400]`），conf
    `/etc/modprobe.d/nvoc-vbios.conf`（在下次 nvidia 加载时生效）。
  - `get-vbios-payload-status` 现在会提示 installed srcversion 与 loaded
    不同、需要 reload；kernel log 尚无 `vbios_override` 行。真正上卡仍待
    用户批准后 reload / hot-apply（见
    `linux-vbios-runtime-override-eval.md`）。
