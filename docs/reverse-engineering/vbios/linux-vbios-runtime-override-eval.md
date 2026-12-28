# Linux 侧 vbios runtime override 可行性评估

日期：2026-11-16 · 结论：**可行，且有已发布、已实测的参考实现**
（2026-11-29 二次考察勘误见 §6：stock 615+ 自带二进制 registry 车道；不重启换
镜像有源码级路径，但 B′ 现行 CLI 受“模块参数装载期固定 + 内容寻址文件名”
限制，改变 payload 内容需 reload，见 §7）

## 1. 生态地图（本轮考察定案）

| 仓库 | 角色 | 平台 | 关键事实 |
|---|---|---|---|
| vix editor（reverse/vix-editor/） | **纯编辑器**（Python/GTK4，nvidia-vbios-editor 0.1.45） | Linux 第一发布目标 | **不含任何加载车道代码**（全仓无 SetupDi/winreg-vbios/romOverride；唯一 winreg = GUI 主题检测）。patch 输出为 loader payload 文件 |
| nvidia-linux-vbios-vix-loader（Panchovix，已克隆 reverse/nvidia-linux-vbios-vix-loader/） | **Linux 加载器** | Fedora 43 实测；RHEL/Debian/Arch 实验性 | patch open-gpu-kernel-modules 注入 GSP；per-boot 生效 |
| nvidia-windows-vbios-vix-loader（Panchovix） | Windows 加载器（= 我们已复刻的注册表 `vbios` REG_BINARY 车道） | Windows | Linux 无对应 devreg 车道 |
| LACT（reverse/LACT-master/） | 对照组 | Linux | NVIDIA 走 NVML + 私有 NVAPI（dlopen libnvidia-api.so.1，QI ID 表）+ RM ioctl（NVOS21/64/NVOS54，`/dev/nvidiactl`）；vbios 只有版本字符串（rom dump NVIDIA 未实现） |

vix 的 payload 表示法（编辑器→加载器的接口）：
`turing-e0-end-v1`（裁 type-0x70 NPDS 尾图 + last-image 标志 + checksum）、
`ada-relocated-v2`、`ampere-relocated-v1`（**GA10x 与 AD10x 共用 GSP 固件，
override 接收器上限 legacy image 起 512 KiB——丢弃 EFI 图**，源码注释
`rom/ampere_relocated.py:2-5`）。Turing 单 bank ~250-355 KB 天然适配。

## 2. Linux 加载机制全解（patches/615-vbios-override-per-gpu.patch，源码已核实）

GSP-RM 固件有**原生 vbios override 接收面**——patch 只是喂数：

- 改动面：`src/nvidia/src/kernel/gpu/gsp/kernel_gsp.c`
  （`kgspAllocBootArgsCommon` 末尾 `_kgspVbiosOverridePrepare`、销毁
  `_kgspVbiosOverrideFree`）、`registry.c`、`kernel-open/nvidia/nv.c`、
  `g_kernel_gsp_nvoc.h`（KernelGsp 增 `pVbiosOverrideDescriptor`/
  `vbiosOverrideSize`）；新增 `vbios_override_image.h`（纯解析器
  `kgspVbiosOverrideFindLegacy`：0x200 步进扫 0x55AA → PCIR 结构 →
  PCI ID 匹配 → image length + checksum==0 → **恰一 legacy image**，
  否则回退 stock）
- registry keys（payload C 头 `_payload.py:69-73` 实证）：
  `RmLinuxVbiosOverride`（mode，**必须 = 2**）、`RmLinuxVbiosOverrideSize`
  （0x200..**4 MiB**）、`RmLinuxVbiosOverrideImage`（经
  RegistryBinaryFilePerDevice 在 Linux probe 期把文件读进 registry
  binary——RM 锁内不 request_firmware）、`RmLinuxVbiosOverrideDisable`
- 替换点：`pGspArgs->vbiosOverrideArgs.pa/size`（sysmem 描述符物理地址）
  → GSP 固件 boot args 原生消费
- 生命周期：payload 路径 `/var/lib/nvidia-vbios/roms/gpuN.bin` + 配置
  `/etc/nvidia-vbios/lifecycle.json`（PCI bdf→文件）→ initramfs 打包 →
  专用启动项（原启动项保留 fallback）→ DNF/apt/pacman hook + systemd
  timer 在内核/驱动更新后自动重建
- 限制：GSP-only（专有内核模块不支持）；Secure Boot 关闭或 MOK 自签；
  R615+/620.70.06 open modules；Ada 笔记本镜像基本超限不可用；
  驱动大版本可能移除 override 接收器（每次驱动更新后 `nvidia-smi -q -d
  POWER` 复核）。作者实测列表含 **RTX 5060 Ti**、5090/5080/5070Ti/5070、
  RTX PRO 6000 Blackwell、RTX 2000 Ada；Turing 支持（候选 sent ≤ 512 KiB
  时不触发 relocation；链里仍可能含 EFI 图，超限时按几何形态决定是否丢弃）

## 3. 可行性判决

**可行**。三个层次的通道现状：

1. **镜像注入（per-boot）——现成**：上述 kernel patch 车道。Windows 三车道
   （vix 注册表整镜像 / mVolt romOverride 片段 / NVAPI 运行时 CONTROL）
   中前两条依赖 Windows devreg；Linux 的对应物 = stock
   `NVreg_RegistryBinaryFilePerDevice` 二进制 registry 车道 + GSP boot-args
   注入（§6 勘误 1/2——此前"无二进制 blob 等价物"的说法有误）。
2. **运行时设置面（mid-session）——部分现成**：LACT 证明 Linux 用户态可达
   NVML + 私有 NVAPI（libnvidia-api.so.1 的 QueryInterface）+ RM ioctl
   （NVOS54）。nvoc 已有 `get-rm-info`（/dev/nvidiactl NVOS54 汇总）。
   mVolt CONTROL 车道（0x8B3E7343/0xAFFC2279）背后的 RM 命令号可从
   nvapi64_impl / libnvidia-api 挖出后在 Linux 直发——**phase-2 研究方向**
   （OCP/TGP 运行时写不重刷、不重启）。
3. **内核内存 patch（Windows kmd lane 等价）——不推荐**：`/proc/kcore`
   扫描+patch 技术上可行（root 即可，无 kmod），但表在 RmInitAdapter 消费，
   patch 后需 re-init 才生效且 re-init 会重新从 HW 拷贝——时序不利，劣于
   boot-args 车道。

## 4. nvoc 集成路线

- **B′（2026-11-29 二次考察后的推荐，依据 §6）**：nvoc 自带那 199 行 patch，
  自己打 patch + 编核心 `nvidia.ko`（patch 只碰 nvidia.ko 内的文件），不依赖
  loader 工具。运行时只需要三样东西：打过 patch 的 `nvidia.ko`、payload 文件
  （`/lib/firmware/nvidia/<x>/<bdf>.bin`）、`/etc/modprobe.d/*.conf`（mode=2 /
  Size / Image 路径，按 `pci=DDDD:BB:DD.F` 作用域）。生效 = `rmmod`+`modprobe`
  或单卡 unbind/bind。可跳过的全是 loader 的产品化层：`nvbios system install`
  （装 Python 工具 + 内核/驱动更新钩子 + systemd 定时器）、initramfs/独立启动项
  /GRUB·BLS·UKI 适配、Secure Boot 签名与 MOK（SB 关时 `system.py:521` `sign()`
  直接返回）、回滚事务、GUI、发行版 DKMS 补丁适配、参数 1024→4094 B 扩容
  （stock 每参数 1024 B，十几张卡以内够用）。约束：patch 后的 nvidia.ko 必须
  与已装用户态同版本源码构建；内核更新后需重编；若该机 nvidia 从 initramfs
  早期装载，rootfs 的 modprobe.d 早期不可见——重建 initramfs 或改用
  `rmmod`/`modprobe`。
- **A（依赖第三方 loader）**：nvoc 的 `set-vbios-override`（power cap/OCP/电压墙
  双代 patch 生成器已实装）输出 .rom → vix `normalize --representation`
  （Turing 通常 sent ≤ 512 KiB 无需 / Ada `ada-relocated-v2` / Ampere
  `ampere-relocated-v1`；Turing 候选链本身也可能含 EFI，不是天然无 EFI）
  → loader payload（`nvbios system prepare/install/enroll/reconcile`）。
  nvoc 侧新增文档 + 校验（payload SHA、bdf 对应）即可，不碰内核。
- **B（自研车道）**：以该 repo `patches/*.patch` 为底，把 vbios_override
  patch 移植进我们自己的 open-gpu-kernel-modules 构建流（xtask），省掉
  第三方生命周期工具的依赖。
- **C（phase-2，真 mid-session）**：CONTROL 车道 RM 命令号挖掘 →
  NVOS54 直发（跨代 runtime OCP/TGP 写，Windows/Linux 同源）。

## 5. 交付物

- 本评估文档
- `reverse/nvidia-linux-vbios-vix-loader/` 克隆（untracked，含 patches/
  原文与 `_payload.py` C 头，源码级参考）
- Windows 侧对照：mVolt OCP CONTROL 车道全解见
  [mvolt-ocp-control-lane.md](../nvapi/mvolt-ocp-control-lane.md)

## 6. 二次考察勘误（2026-11-29，对照 stock 620.70.06 源码）

行号均指 reverse/open-gpu-kernel-modules（620.70.06）与 loader 的
patches/615-vbios-override-per-gpu.patch。

**勘误 1——"Linux 无二进制 blob 等价物"是错的。** stock 615+ 开源模块自带
`NVreg_RegistryBinaryFilePerDevice`（nv-reg.h:258；os-registry.c:307
`nv_parse_per_device_binary_option_string`）：
`options nvidia NVreg_RegistryBinaryFilePerDevice="pci=DDDD:BB:DD.F;<key=相对路径>;…"`，
probe 期对**正在 probe 的那张卡**用 `request_firmware("nvidia/<相对路径>")` 把
文件读进该卡的 registry binary 键（nv-pci.c:1489）。loader 的
`per-device-binary-loader-backport.patch` 只是把它 backport 到 595。另外
per-GPU procfs 二进制写（`/proc/driver/nvidia/gpus/<bdf>/registry`，
nv-procfs.c:400/1469）仍在，仅打 deprecation 警告。

**勘误 2——override 接收面是 NVIDIA 自家的半成品，patch 只是补胶水。**
`GSP_ARGUMENTS_CACHED`（NV_ABI_STABLE）原生带 `vbiosOverrideArgs{pa,size}`
（gsp_init_args.h:108）；生成头里 `gpuReadVbiosOverrideRegkeys()` 是
`return NV_ERR_NOT_SUPPORTED;` 的空桩（g_gpu_nvoc.h:6562，实现未随开源树
发布）。GSP 固件消费端 + OS 层二进制 registry 加载端都是 stock 的，开源树
唯一缺的是 `kgspAllocBootArgsCommon` 末尾那 ~100 行（把 registry 镜像搬进
sysmem memdesc 并填 `pGspArgs->vbiosOverrideArgs`；整份 patch 199 行含注释）。
这就是"其实不难"的根据。

**勘误 3——"只能 per-boot、非 mid-session"要分两层。**

- **镜像本身**：boot args 在 `kgspConstructEngine` 分配、`kgspDestructEngine`
  释放（kernel_gsp.c:5883/7151），即每次 GPU attach 重做；payload 文件在
  probe 期重读。所以**不重启换镜像** = 覆盖 payload 文件（**字节数必须不变**，
  `RmLinuxVbiosOverrideSize` 是模块参数）→ `echo <bdf> >
  /sys/bus/pci/drivers/nvidia/unbind`（`nv_pci_remove` 在 usage_count≠0 时
  自旋等待归零，不硬拆）→ `echo <bdf> > …/bind`。约束：该卡无进程占用
  （停 miner/CUDA、`nvidia-smi -pm 0`、显示不在这张卡上）；新 payload 被拒
  则 GSP 回落 stock；重启后回到 initramfs 里 enroll 的那份。loader 工具没
  暴露这条——它的 initramfs/独立启动项路线是为首装（模块参数只能装载期给）
  + 黑屏兜底。**硬件未验**：615/620 GSP 下 unbind→bind 重附着待一跑。
  （B′ CLI 用内容寻址文件名，改变 payload 内容会换文件名/可能换 size，且
  loaded 模块参数不会随 conf 更新；因此 `--mode hot` 预检不匹配会拒绝，
  见 §7 热换语义修正。）
- **运行参数**：仍走 RM control（§4.C），与镜像无关。
- **Pascal 不在车内的任何一层**：无 GSP 即无 override 车道，只能真刷。

## 7. B′ 实装手册（2026-11-29 第二十三轮，已实装）

nvoc 现在自带 B′ 车道四命令（`cli/src/linux_vbios_lane.rs` 仅 Linux 编译，
run_invocation 短路；Windows CLI 只保留 Linux-only 拒绝桩；Linux 上
`NVOC_LINUX_VBIOS_ROOT` 可指向假机树 dry-run 预演）：

| 命令 | 作用 |
|---|---|
| `build-vbios-module --source <tree> [--jobs N] [--install] [--reload] [--dry-run]` | 锚点补丁器（core/module_patch.rs，615/620 双锚点 fail-closed）→ `make modules` → `modinfo -F vbios_override_per_gpu nvidia.ko`==1 校验 → 装 `/usr/lib/modules/$(uname -r)/updates/vbios-override/` + `depmod -a` → 重载；`--dry-run` 只打印计划与 `already_patched`，不碰源树 |
| `set-vbios-payload [--device BDF] [--image dump.rom] [--payload prebuilt.bin] [--mode hot\|reload\|none] [--yes] [--auto-apply] [--dry-run]` | dump（缺省 sysfs ROM）→ 同 set-vbios-override 的补丁集（--power-max-w/--volt-*-mv/--thermal-temps/--factory-clock/--factory-offset/--fan-max/--perf-cf-target/--perf-cf-policy/--pascal-ladder）→ payload 构建（**数值安全 clamp 一律不做**——全部预检降级为 warning：PCI ID 不符/族越界/超 512 KiB/多镜像都放行，GSP 拒收 = 回落 stock = 安全失败；`--payload` 字节原样直通只对账）→ `/lib/firmware/nvidia/nvoc/<bdf>-<sha16>.bin` + `/etc/modprobe.d/nvoc-vbios.conf` → 应用；`--mode hot` 先校验 loaded 参数/conf/文件尺寸，不匹配则拒绝；`--mode reload` 预检占用者与 patched marker/version/vermagic |
| `get-vbios-payload-status` | 只读对账：模块补丁判据（MODULE_INFO）/installed-vs-loaded srcversion/loaded 参数 vs conf/conf/payload SHA/kernel log `vbios_override` 行/nvidia-smi 功耗墙 |
| `reset-vbios-payload [--device BDF] [--mode …] [--yes] [--dry-run]` | 先预检（foreign conf 拒绝、reload 占用者/模块、hot 占用者）→ 快照并删 conf + payload → reload/hot → stock 回落；apply 失败自动还原快照。hot reset 删除文件后 unbind/bind 即回落 stock，但 loaded 模块参数仍需下一次 reload 清除 |

**实装判决**（对照 §2/§6 的假设，全部源码级落实）：
- Linux **无 offset-fragment（romOverrideNN）车道**——GSP 解析器
  （`kgspVbiosOverrideFindLegacy` 移植进 core/vbios/payload.rs）要求恰一
  完整 legacy 镜像；"fragment"退化为离线补丁出全镜像，结果等价。
- payload 构建器 `vbios/payload.rs`：first-bank 裁切（≥2 legacy 候选 → 裁到
  第二张起点）+ 尾部 FF 修剪 + checksum 兜底修复 + 族门**警告化**（Pascal/
  未知 PCI ID 仅 warning 放行，不拒绝，GSP 拒收时回落 stock）。**真 fixture
  判决：TU106（1.rom，328 KB）直接可出 payload；GB206 全 dump 裁切后仍
  1.08 MB 超 512 KiB**——GB20x/Ampere/Ada 超限时按几何尝试 vix normalize
  语义的 EFI 丢弃/裁尾（`try_relocate`；几何不符则 warning 原样放行，GSP
  拒收即回落）。
- 199 行 615 patch **不能对 620 直接 git apply**（锚点漂移 1200+ 行）——
  补丁器是锚点插入式（EOL 自适应 CRLF/LF、逐点幂等、首改备份
  `.nvoc-vbios-orig/`），锚点对本地 stock 620.70.06 克隆逐行核实，
  集成测试真锚全命中。
- **热换语义（H2 修正）**：payload 确实在 probe 期经
  `RegistryBinaryFilePerDevice` 重读，但 `NVreg_RegistryDwordsPerDevice` /
  `NVreg_RegistryBinaryFilePerDevice` 只在**模块加载时**读取；文件名为内容
  寻址 `<bdf>-<sha16>.bin`，内容变则文件名变，size 也可能变。因此
  `--mode hot` 现在先比对 loaded 模块参数与计划 conf、并检查目标 payload
  文件存在且尺寸等于 conf 记录的 size；不匹配直接拒绝并提示改用
  `--mode reload`。只有 loaded 参数已指向同一文件+同一尺寸时才可能 hot
  生效；改变 payload 内容请用 reload。hot 仍前置 `/proc/*/fd` 扫
  `/dev/nvidia*` 占用者（`--yes` 强行）。
- **失败表现与自动回退（2026-11-29 第二十四轮补齐）**：Linux 无 code 43。
  失败三级：① host 拒收（芯片白名单/size/解析/PCI ID/checksum）→ patch 的
  `done:` 块 `_kgspVbiosOverrideFree` +
  `"rejected override at %s (0x%x); using stock VBIOS"`（另见 `selected`
  判据行；两者均经 `portDbgPrintf`，release build 也可见）日志，boot args
  照常返回 NV_OK——驱动带 stock vBIOS 正常起来（开机期自动回落，源码
  保证）；② GSP 固件拒收 → 预期静默回落 stock；③ 镜像收下但 GSP init 崩
  → 卡从 `/proc/driver/nvidia/gpus` 消失 + nvidia-smi "No devices found"
  （显示黑屏、SSH 可用）。`--auto-apply` 现在以**新增日志行**
  （selected/rejected）与 nvidia-smi 探活共同判定设备恢复；apply 出错或
  探活失败会回滚本次 conf/payload（快照全部旧 payload + 旧 conf + 二次
  reinit）。人工阶梯：`reset-vbios-payload --mode reload`；GRUB `e` 加
  `nvidia.NVreg_RegistryDwords=RmLinuxVbiosOverrideDisable=1`（kill
  switch，patch 首检，驱动照常加载）或
  `module_blacklist=nvidia,…`；断电永远回 flash stock（无 flash 写入）。
  **注意**：只移除 patched modules 但留下 `/etc/modprobe.d/nvoc-vbios.conf`
  不是 stock——stock 模块同样有 `RegistryBinaryFilePerDevice`，仍会加载
  `RmLinuxVbiosOverrideImage` 并注册 `RmLinuxVbiosOverride*`（只是不消费）；
  回 stock 必须同时删除 conf + payload（或使用 kill switch/blacklist）。
- modprobe 参数限 stock 1024 B/参数（约 4-6 卡；4094 扩容 patch 不在 B′）；
  写入前会同时检查 conf 中两个 quoted 参数长度并原子替换文件。
- Windows 端到端预演已过：假机树 dry-run + 实写（payload 328192 B SHA
  `ef3e5da9…`、conf 语法、unbind/bind 文件、PCI ID 不符被拒）。

**用户机流程**（Turing 卡，Pascal 不适用）：

```sh
# 0) 前置：open 内核模块 615.x/620.x、kernel headers、gcc、同版本
#    open-gpu-kernel-modules 源码树
# 1) 补丁 + 编译 + 安装 + 重载
sudo nvoc-cli build-vbios-module --source ~/src/open-gpu-kernel-modules-620.70.06 \
  --install --reload
modinfo nvidia | grep vbios_override_per_gpu     # 判据：1
# 2) 首次写（先 conf-only，重启或 reload 生效）
sudo nvoc-cli set-vbios-payload --image dump.rom --power-max-w 175 --mode none
sudo nvoc-cli get-vbios-payload-status
# 3) 应用（改变 payload 用 reload；占用卡先停负载/占用者）
sudo nvoc-cli set-vbios-payload --image dump.rom --power-max-w 180 --mode reload --yes
sudo journalctl -k -b | grep vbios_override; nvidia-smi -q -d POWER
# 4) 回退（--mode hot 仅在 loaded 参数/文件名/size 已匹配时通过 preflight）
sudo nvoc-cli reset-vbios-payload --mode reload
```

坑：内核更新后重跑 build-vbios-module（loader 的钩子干的就是这件事，
B′ 按需手跑）；nvidia 从 initramfs 早期装载时 rootfs 的 modprobe.d
早期不可见 → 重建 initramfs 或走 reload；reload/hot 显示卡会杀会话；
删除 patched modules 时别忘同时清 conf/payload 才能回 stock。

## 8. 驱动版本覆盖考古（2026-11-29 第二十四轮，`>=615` 判决 = 真实硬界）

对 open-gpu-kernel-modules 官方 tag 做三标记扫描（A = `RegistryBinaryFilePerDevice`
host 加载端；B = `vbiosOverrideArgs` NV_ABI_STABLE boot-args 字段；C =
`gpuReadVbiosOverrideRegkeys()` 空桩——三者同轮出现的版本即 NVIDIA 落地该
半成品的版本）：

| 驱动 | A | B | C | 判决 |
|---|---|---|---|---|
| 515.105.01 | 0 | 0 | 0 | 无 |
| 520.61.07 | 0 | 0 | 0 | 无 |
| 575.64.05 | 0 | 0 | 0 | 无 |
| **580.196.11** | 0 | 0 | 0 | **无（服务器卡环境不在车内）** |
| 595.45.04 | 0 | 0 | 0 | 无（loader 的 per-device backport 与本车道无关） |
| 610.57.04 | 0 | 0 | 0 | 无 |
| 615.78.08 | 3 | 1 | 1 | **全有（原 patch 基线 615.71.09 同代）** |
| 620.70.06 | 3 | 1 | 1 | 全有（已实装验证） |

- **判决：`>=615` 是真实硬界，且是双重的**——host 侧缺 `vbiosOverrideArgs`
  意味着 patch 的 boot-args 填充没有目标字段；更根本的是 `GSP_ARGUMENTS_CACHED`
  为 NV_ABI_STABLE，580 及更早的 gsp 固件读取的 boot-args 布局里没有该字段，
  **固件消费端不存在**——除非逆向改 gsp .bin（另一量级的工程），580 服务器卡
  在 Linux 上无 vBIOS override 车道。615 = NVIDIA 落地该半成品的版本。
- 525–570 段未逐版采样（网络受限），按 610 全零与 615 全有推断 ≤610 皆无；
  不影响判决。

## 9. 卡级 512 KiB 实测表 + relocation 车道 + Windows 版本覆盖（2026-11-29 第二十五轮）

### 9.1 relocation 变换（已实装，payload.rs `try_relocate`）

GSP 表寻址走逻辑视图（legacy 后跟连续 E0 数据镜像，EFI 跳过）。stock bank
里 EFI 横在 legacy 与首张 E0 之间 → 丢 EFI + 把 E0 拼到 legacy 之后 =
逻辑视图 bias=0 不变、镜像内零字节改动、无指针移动（vix
ampere/ada-relocated 同款语义；vix 的 Ada 版是 SHA 钉死的预审表，nvoc 的
是通用几何变换，未审卡也能走）。宽松几何路径（legacy 结束处至多一张 EFI →
连续 E0 run），形状不符不动 + warning，不拦截。

### 9.2 真镜像实测（`target_card_payload_survey`，主仓 reverse/VBIOS 档案）

| 卡 | 代际 | dump | legacy@ | 发送字节（变换后） | 判决 |
|---|---|---|---|---|---|
| 3090 GA102 371W | Ampere GA102 | 976 KB | 0x9200 | **453,120 ✓** | ≤512 KiB，直接可测 |
| CAH3090 / Asus_3090 | Ampere | 976 KB | 0x9200 | 456-458 KB ✓ | 同上（**A6000 = GA102 同几何**） |
| RTX 6000 Ada 48G | Ada AD102 | 2 MB | 0x9400 | 543,744（超 3.7%） | warning 直发，实测固件真实上限 |
| 4090 / 4090D AD102 | Ada | 2 MB | 0x9400 | 528-545 KB（超 0.8-4%） | 同上 |
| 4070S AD104 | Ada | 2 MB | 0x9400 | 545,280（超 6.5%） | 同上 |
| 5060Ti GB206 | Blackwell | 1.9 MB | 0x35400 | 1,107,968（不 reloc） | **GB20x 无 EFI-E0 连续形态**，接收端已知接受 >512 KiB（loader 实测 Blackwell 从不 relocation） |
| 5080/5090 GB202/203 | Blackwell | 1.9 MB | 0x38000 | ~1.1 MB | 同上（**PRO 6000 Blackwell = GB202 同核，现状即可测**） |

判决：**A6000 / 3090 relocation 后全数可测；PRO 6000 Blackwell 现状即可
（GB20x 接收端大得多）；Ada 全代超限 3-6%——GSP 拒则回落 stock，上限
实证探测即可**（vix 对未审 Ada 卡本身也是拒绝出 payload，nvoc 已超出其
能力）。

### 9.3 Windows registry 车道版本覆盖（nvlddmkm.sys 字符串考古）

消费值名 `vbios000` + `vbios` + `vbiosSource` + `romOverride`（GSP 逻辑
视图三件套 + fragment 车道）：

| 驱动 | vbios000 | vbiosSource | romOverride | 来源 |
|---|---|---|---|---|
| 528.49 (2023-02) | ✓ | ✓ | ✓ | 官方包解包实测 |
| 546.33 (2023-12) | ✓ | ✓ | ✓ | 官方包解包实测 |
| 591.86 | ✓ | ✓ | ✓ | 本地 |
| 621.01 | ✓ | ✓ | ✓（+RmIgnoreHulkErrors） | 本地 |

- **Windows registry 车道下限 ≤528.49**——vix 文档的 "616.56+" 是
  实测过的已知好下限，不是机制下限；字符串证据把消费面往前推了四代。
  解包工具链：NVIDIA exe = 7z SFX（`System32	ar.exe`/bsdtar 可解）；
  **528 时代包内驱动是截断名 + SZDD 压缩**（`nvlddmkm.sy_`，魔数
  `53 5A 44 44`）——`C:\Windows\System32\expand.exe`（注意 Git Bash 的
  MSYS expand 会抢名，须绝对路径）解回 `nvlddmkm.sys`。
- 两版间消费值名完全一致（621 只多了 `RmIgnoreHulkErrors`）——Windows
  侧无跨版本兼容性问题预期。

### 9.4 Linux patcher 锚点矩阵（615/620 全线）

| 驱动 | 九锚点（include/construct/bindata/exit_cleanup/registry×2/nvoc/nv.c/A 标记） |
|---|---|
| 615.71.09（原 patch 基线） | 全部唯一命中 |
| 615.78.08 | 全部唯一命中 |
| 620.70.06 | 全部唯一命中（集成测试直测） |
| 620.73.04 | 全部唯一命中 |

patcher 对 **615.x 全线 + 620.x 采样线** 锚点稳定 → 跨版本兼容无预期问题
（锚缺失即 fail-closed 报版本不支持）。

### 9.5 get-vbios live 车道接入 sysfs（第二十五轮续，"nvflash 替代品"问题闭环）

`NvAPI_GPU_GetVbiosImage`（0xFC13EE11 → WDDM escape 0x0700004F）在 Linux
RM 无实现（libnvidia-api 带这个 QI，其后的 control 在 GSP-RM 里
not implemented）——`get-vbios` live 车道现已按平台分派：

- Windows：NVAPI 原路（WDDM escape）不变；
- **Linux：NVML minor number → `/proc/driver/nvidia/gpus` 映射 BDF →
  pci-sysfs ROM dump（`echo 1 > rom` → 读 → `echo 0`，root）**，同一渲染
  管线（`--out`/`--verbose`/`--dump` 全兼容），JSON 加
  `source:"sysfs-rom"` + `bdf`。笔记本电脑注意 dGPU D3cold 时 sysfs ROM
  读回空（报错指明）；真刷备份/校验场景不受影响。

nvflash 读取路径勘误（第二十五轮续，本地 Linux 版实查推翻初判）：Linux
nvflash（5.218 cert-bypassed）**不是 RM ioctl 车道**，而是**无驱动直读**：
自有 PCI 访问层（`CPCIBusUnixImpl`/`CPCIDeviceAccessorUnixImpl`）走
`/proc/bus/pci` + `/sys/bus/pci` 枚举 + `/dev/mem` 映射 BAR，直接以寄存器
序列驱动 GPU 内部 EEPROM/SPI 控制器（`CEEPROMSerial{Atmel,SST,MC}Impl`/
`CEEPROMParallel{Intel}Impl`），并经 `/proc/modules` **要求先卸载 NVIDIA
驱动**（字符串："adapter it is necessary to unload the NVIDIA kernel
driver first"）。与 sysfs 的真实关系是**互补而非替代**：

| | sysfs rom（nvoc） | Linux nvflash（无驱动直读） |
|---|---|---|
| 驱动要求 | 无（PCI core 层，驱动在位可用） | **必须卸载 NVIDIA 驱动** |
| 范围 | 仅 option ROM 区 | **全 flash 任意 offset**（vBIOS+InfoROM+preservation/ledger） |
| InfoROM | ✗ | ✓（`--ifronly` + ROM Meld 合并） |
| 写 | ✗ | ✓（erase/program/写保护） |
| 桥片 | ✗ | ✓ BR04/PLX8747 下游 GPU |
| 死 GPU | ✓（PCIe 硬件解码不依赖 vBIOS 内容） | ✓（同为寄存器级） |
| D3cold | ✗ 读回空 | ✗ 同样受电源状态限 |

对 nvoc 的影响：健康/驱动绑定 GPU 的 vBIOS 读 sysfs 仍是正解；nvflash 直读
的独特价值 = 全 flash 读写（含 InfoROM）+ 桥片 + 无驱动恢复场景。若未来
需要，nvoc 可照其类结构（`CEEPROM*Impl` 家族 = 控制器寄存器序列）逆向出
/dev/mem 直读——现无需求。
- **512 KiB 与 Windows**（第二十四轮问答定案）：该限是 **GSP 固件 vBIOS
  staging 接收端属性**（Turing `gsp_tu10x.bin` 静态分析 + loader Ampere/Ada
  容量审计），Windows 默认（非 GSP）模式无 GSP 参与、registry 镜像由
  nvlddmkm 直接消费，无此限。Linux Turing+ 强制 GSP（无 legacy 可选），
  Pascal 及更早走 legacy RM 但**没有任何 override 消费端**——Linux 的
  legacy 方向完全走不通，车道只有 GSP 一条。clamp 已拆：超 512 KiB 的
  payload 现在带 warning 直发，GSP 接受与否可实证探测（拒 = 回落 stock）。

### 9.6 "Blackwell NVAPI 读只回核心段"彻底解答（第二十五轮续）

**不是驱动的镜像就那么多，是我们自己的 buffer 上限。** nvapi-rs
`vbios_image()` 的 `NvAPI_GPU_GetVbiosImage` 调用原来给 1 MiB buffer
（docstring 写着 "typical VBIOS is 64–256 KiB"——391.35 时代 legacy GPU
V/F 曲线用途的假设）。handler 语义 = 写 `min(image_size, buffer_size)` 并
回填实际量：

- Turing（328 KB / 双 bank ~500 KB）< 1 MiB → 装得下 → live == nvflash
  字节级验证 ✓
- Blackwell（flash ~1.9 MB、legacy+E0 链 ~1.1 MB）> 1 MiB → **静默截断**
  → "只回核心段"的幻觉

修复：buffer 提到 4 MiB（= RmLinuxVbiosOverride 上限，覆盖所有在售 flash
尺寸；nvapi-rs 7525504）。残留一步：用户机 Blackwell 上 `get-vbios --out`
对照 nvflash `--save` 尺寸，排除驱动端另有内部上限的可能（若仍 1 MiB 截断
则驱动内部 buffer 上限实锤——两种结局都归档）。

### 9.7 GA106 实测修正 + 级联逆向（第二十五轮终）

**GA106 3060 实测推翻"buffer 越大越好"**：4 MiB 请求 → `NVAPI_INSUFFICIENT_
BUFFER (-174)`，而 nvflash 读出 **2,048,000 字节**（4 MiB > 2,048,000 →
"buffer < 镜像"语义不成立）。结论：**kernel 侧 handler 对 `size` 参数有
上限校验**（介于 1,024,000 可用与 4 MiB 被拒之间），超限报 -174；同一位
1 MiB 级 cap 也解释了 Blackwell 的静默截断。两个现象一个墙。

级联逆向（capstone 纯静态，`nvapi_cascade.py`）：

1. `nvapi64.dll`（shim）无 0xFC13EE11 → 实现在 `nvapi64_impl.dll`：
   QI 分发站 ×2（`cmp 0xFC13EE11`）+ 表项 ×2（fn rva 0x1AA950 巨型多路
   共享分发器 / 0xB99F0 转发族 → 运行时注册指针）
2. **escape 0x0700004F 全 DLL 唯一提交点 rva 0x155C26**（函数域
   ~0x1559B0-0x155CB8）：版本门 `[r14]==0x10008`（非我们的 0x20010！
   另有路径）→ `call 0x180380f00` / `0x1801bdac0` → 全局 flag 位 0x800
   test → `cmp ecx, 0xdead000` 魔数闸 → escape 提交（共享助手
   0x180399920）
3. **函数域内无 -174 立即数** → INSUFFICIENT_BUFFER 由 kernel 侧
   （nvlddmkm escape handler）产生后映射回来
4. kernel 侧：nvlddmkm 621 中 stamp 0x20010 命中 7 处（rva 0x195e1 /
   0x1a25f / 0x3d6bba / 0x3f1891 / 0x3f3cfd / 0xaae40f / 0xb650f6）——
   handler 的 stamp 校验候选待函数对齐反汇编（需 idalib 会话，capstone
   线性扫对不齐）；escape 号 0x0700004F 在 kernel 内无裸立即数（计算式
   构造）

**GA106 3060 实测关闭全案（阶梯实跑）**：4 MiB → -174（预期）；
1,024,000 档 → 驱动写入 **563,200 字节**并如实回报。**定性：563,200 =
RM 完整提取的 vBIOS 镜像**（与 Linux `kvbiosExtractVbiosFromRom` 同一
对象：base + expansions，非 flash 全量）——不是截断，是"完整但不同定义
的镜像"。vBIOS 本体（power wall / thermal / factory clock / PERF_CF）
全在其中，nvoc patch 所需齐备；nvflash 的 2,048,000 = 整个 flash
（+InfoROM +preservation），两者本来就是不同对象。三个尺寸各归其位：

| 对象 | GA106 | 通道 |
|---|---|---|
| RM 提取的 vBIOS | **563,200** | NVAPI（Windows）/ RM init（Linux）|
| 整个 flash | 2,048,000 | nvflash --save |
| option ROM 区 | — | sysfs rom（Linux）|

"核心段"措辞作废。残留：Blackwell 新代码复测一次（若回报 size ≤
1,024,000 即 RM 提取物完整返回，全代际关闭）。kernel 侧 4 MiB 拒收的
size 校验点定位转为学术问题（阶梯已双分支覆盖），7 处 stamp 候选
（rva 0x195e1/0x1a25f/0x3d6bba/0x3f1891/0x3f3cfd/0xaae40f/0xb650f6，
nvlddmkm 621）留 idalib 会话。

### 9.8 两套坐标系（第二十五轮终，GA106 Bit Offset 434 实证）

NVAPI 镜像是 **rebased 提取**（legacy image @ 0x0，flash 前缀被剥——
GA106 前缀 0x9200、GB206 前缀 0x35400；Linux RM 同逻辑
`src.baseOffset = pciOffset`），nvflash/sysfs 是 **flash 全量布局**。
偏移坐标系随布局而变，车道一致性地图：

| 车道 | patch 偏移基准 | 消费端基准 | 自洽 |
|---|---|---|---|
| romOverrideNN fragment（--mode patch） | live image（rebased） | 驱动 shadow = 驱动自己的提取（rebased） | ✓ 构造自洽（mVolt 同源可用即旁证） |
| `vbios` REG_BINARY 整镜像（--mode file --image） | 所给 dump（flash 布局） | 消费端自行解析链（vix 实证带前缀可用） | ✓ |
| Linux GSP payload | dump（flash 布局）内偏移 | GSP 解析器自行 skip 前缀 | ✓ |

**唯一危险动作 = 跨布局搬偏移**（nvflash dump 上量的偏移塞进 fragment
车道 → 整体错位一个前缀）。nvoc 现有车道内置基准，按现有用法安全；
手工搬移时 GA106 需减 0x9200、GB206 减 0x35400（或反之加回）。
