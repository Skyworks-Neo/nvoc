# nvflash 历时考古：新一代卡为什么需要新 nvflash

日期：2026-11-29（第二十五轮续）· 语料：本地 reverse/NVflash 5.13→5.814 十四
个版本（2010-2024+），字符串集逐代 diff（`nvflash_strings_survey.py`，可复跑）。

## 1. 结论：五层叠加要求，每代加一层

"新卡要新 nvflash"不是单一原因，是**五层要求的叠加演进**，每层由特定版本引入：

### 1.1 签名/证书体系（最重的一层，每一两代加深）

| 版本 | 引入 |
|---|---|
| **5.218**（Maxwell 2，2015） | **HULK 安全 vBIOS 验证出现**：`VBIOS Signature Check failed`、`hulkData:`、BCRT 错误码全套（BODY_SIGNATURE_MISMATCH / CERT20_RSA_SIG_VERIFICATION_FAILED…）、`Nvflash Skip VBIOS SIG Check` feature 字符串。vBIOS 从裸字节变成签名对象 |
| 5.227（Pascal） | CERT20 证书格式（RSA1K）、`CEEPROMSecureFlashImpl`/`CEEPROMDatabaseImpl`（许可烧写库） |
| 5.265 | `GPU Initialization scripts signature check failed. Update aborted`——**初始化段也要签名** |
| 5.287 | HULK license 机制（`--license`，工程卡） |
| **5.527**（Turing，2017） | `Note: VIBOS need to be signed image for the GPU`、`--wrhlk license.hulk`（写 HULK license 段）——Turing 起 vBIOS 整体签名 |
| 5.541 | **XUSB FW 组件**（Turing 把 USB-C 控制器固件装进 vBIOS）签名/版本/通用表全套检查——新组件类别 |
| 5.667（Ampere+） | CERT 2.0 验证、reference designator/system ID 闸（数据中心卡） |
| 5.814（Blackwell） | `Please use CEC-signed firmware`、firmware **secure version / key index** 兼容检查、HVCI（Windows Memory Integrity）交互警告、OCSP/SSL（BMC 网络链路证书） |

安全面字符串计数演进：5.100=3 → 5.218=316 → 5.527=909 → 5.780=1262。

### 1.2 flash 访问协议每代换轨（老 nvflash 不会说新卡的"话"）

| 版本 | 访问路径 |
|---|---|
| 5.227+ | `\\.\NVFLASH` 自装内核驱动 + DeviceIoControl |
| **5.527+** | 加 `nvapi_QueryInterface`（与我们 RE 的 NVAPI 车道同源！NVAPI 枚举 + D3 cold capability） |
| **5.590** | **PushPoll uCode 协议**：flash 操作委托给卡上 uCode（`NV_UCODE_PUSHPOLL_PAYLOAD_CMD_GET_ROMDIR / VB_PATCH / READ / WRITE`） |
| 5.667 | SES target SPI 访问（服务器机柜）、CEC path flashing |
| 5.780 | BMC/IPMI/SMBPBI、AP0/AP1 SPI block protect 地址、EC_FW 版本兼容 |
| 5.814 | SPI clock shmoo 测试、in-band firmware update 停用 |

### 1.3 flash 器件/文件系统演化（"unknown EEPROM" 拒绝的经典原因）

EEPROM preservation table（5.218）→ 保护区间/状态寄存器重试（5.265）→
**EEPROM FS ledger**（5.590，InfoROM-on-flash 文件系统）→ **SFDP** JEDEC
发现（5.780，现代 SPI 器件）→ AP0/AP1 block protect 地址（5.780）。

### 1.4 ID 闸门层层加深

PCI ID → **Board ID mismatch**（5.227，被 patch 了十年的名闸）→ GPU Device
ID / MCU chip ID（5.527）→ reference designator / system ID（5.667）→
firmware secure version / key index（5.814）。

### 1.5 vBIOS 组件清单膨胀

XUSB FW（5.541，Turing）、InfoROM 备份/保留对象、preservation data
tuning（5.236）、双镜像 MCU/GMAC（5.227，移动）、InfoROM FS 结构（5.590）。

## 2. 芯片代际 ↔ nvflash 版本覆盖

| nvflash | 已知芯片码（字符串证据） | 对应时代 |
|---|---|---|
| 5.13 / 5.100 | （NV50 时代码 G98/NB9P 形态） | Fermi 前 |
| 5.218 | GF=8 GK=159 GM=106 | Maxwell 2 |
| 5.227-5.287 | GF/GK/GM + **GP=1**（Pascal 表起步） | Pascal |
| 5.527 | +**GV100** | Volta |
| 5.590 | +**TU10x**（Turing 上车） | Turing |
| 5.670 | TU10x 加强 | Turing/Ampere |
| 5.780 | +**AD10x** | Ada |
| 5.814 | 同 5.780（GB20x 用 ID 表非字符串） | Blackwell |

访问接口演进：5.218-linux 无显式设备串（RM ioctl）；5.227+ `\\.\NVFLASH`；
5.527+ `nvapi_QueryInterface` 双路并存。

## 3. 对 nvoc 的意义（回应"nvflash 替代品"问题链）

- **nvflash 的护城河全在 flash 写入路径**（协议 + 证书 + ID 闸门）；**读取
  路径是平凡的**（sysfs rom / nvoc payload 管线 / /proc）。
- nvoc 不刷 flash——RAM override 只面对 GSP 接收端的解析 + PCI ID +
  checksum 契约（现全为 warning）。**nvflash 的五层闸门全部不适用于 nvoc
  车道**——这就是"绕开 nvflash"成立的根本原因。
- 真·刷 flash 仍然只有 nvflash 一条路（协议 + 证书是 NVIDIA 闭源壁垒；
  开源 RM 树里没有 EEPROM/flash 控制实现——`gspifpub.h` 是 CC 启动协议非
  flash 接口）。
- nvflash 5.527+ 与我们同走 `nvapi_QueryInterface`——它的 NVAPI 枚举/
  D3-cold 能力探测可作为 Linux QI 车道的旁证。

## 4. Linux 版 nvflash 的真实读路径（勘误，2026-11-29 第二次实查）

初判"Linux RM ioctl 车道"**错误**。`NVFlash_Cert_Bypassed_v5.218.0.1_Linux`
实查（Itanium mangled 类清单 + 路径字符串）：

- **无驱动直读**：`CPCIBusUnixImpl`/`CPCIDeviceAccessorUnixImpl` 走
  `/proc/bus/pci` + `/sys/bus/pci` 枚举、`/dev/mem` 映射 BAR，直接以寄存器
  序列驱动 GPU 内部 EEPROM/SPI 控制器（`CEEPROMSerialAtmelImpl`/
  `SerialSSTImpl`/`SerialMCImpl`/`SerialImpl`/`ParallelIntelImpl`——控制器
  家族即 RE 蓝图）；`/proc/modules` 检查 + 字符串要求"先卸载 NVIDIA kernel
  driver"。
- 范围 = **全 flash 任意 offset**（vBIOS + InfoROM + preservation），
  `--ifronly` / ROM Meld（`CROMMeldInforomFlashImpl`/`CROMMeldNVFLASHImpl`）
  —— 刷 vBIOS 时 InfoROM 合并回写。
- 桥片支持：`CDeviceBridgeBR04Impl` / `CDeviceBridgePLX8747Impl`（多 GPU 板
  的 NVIDIA 桥片 / PLX 交换芯片下游 GPU）。
- `CCrossPlatformUnixImpl` = 与 Windows 版共享的跨平台抽象（Windows 侧用
  `\.\NVFLASH` 自装驱动做同样的事）。
- 读取容忍未知 EEPROM：`unknown EEPROM acceptable for read operations
  (level=1)`。
- 与 sysfs 的关系 = **互补**：sysfs 在驱动绑定状态下可用、仅 option ROM 区；
  nvflash 直读需卸载驱动、但全 flash + 写 + 桥片。

## 5. 语料与复现

- 语料：`reverse/NVflash/`（14 版本）
- 脚本：`nvflash_strings_survey.py`（字符串集 diff + 关键字分类 + 代际计数）
- Linux 覆盖：`NVFlash_Cert_Bypassed_v5.218.0.1_Linux/nvflash`（Linux 版
  nvflash 自 5.218 就存在——cert-bypass 版，**无驱动直读**非 RM ioctl）
