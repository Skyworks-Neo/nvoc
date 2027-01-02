# NVOC

[English](#english) | [中文](#chinese)

[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](./LICENSE)

<a id="english"></a>
## English

NVOC is a monorepo for NVIDIA GPU overclocking and stability tools. The stack centers on a Rust command-line optimizer that controls NVIDIA GPUs through NVAPI / NVML, uses CUDA or OpenCL stress workloads to validate stability, and exposes GUI, TUI, and service frontends for different operating environments.

Overclocking can crash the display driver, reset the GPU, or make a machine unstable. Run write operations only when you understand the target GPU, driver, cooling, and recovery path.

## Documentation & Wiki Policy

For this repository size and contributor model, documentation is maintained in this monorepo first.

- Canonical docs path: [`docs/wiki/`](./docs/wiki/)
- English Home: [`docs/wiki/Home.md`](./docs/wiki/Home.md)
- Chinese Home: [`docs/wiki/Home-zh.md`](./docs/wiki/Home-zh.md)
- Review flow: open PRs in `nvoc`, review here, then sync to GitHub Wiki (`nvoc-wiki`) if needed.

If wiki pages differ from `docs/wiki`, treat `docs/wiki` as source of truth and sync the wiki repo.

## Components (canonical)

This section is the canonical component inventory for the monorepo. `CONTRIBUTING.md` and `AGENTS.md` intentionally reference this table instead of duplicating entries.

### User-facing products

| Component                              | Path | Purpose |
|----------------------------------------|---|---|
| NVOC-AUTO-OPTIMIZER                    | [auto-optimizer/](./auto-optimizer/) | Rust CLI for V-F curve export/import, autoscan, result fixing, and retained VFP reset workflows. Use NVOC-CLI for GPU discovery, status, general resets, and NVAPI / NVML setting writes. |
| NVOC-CLI                               | [cli/](./cli/) | Focused Rust wrapper over `nvoc-core` with flat function-style commands and NVAPI/NVML backend selection. |
| NVBENCH                                | [bench/](./bench/) | Run the fixed 4096² GPU benchmark, inspect read-only hardware and unlock evidence, and save or opt in to submitting a score. |
| NVOC-STRESSOR CUDA (Rust, recommended) | [cli-stressor-rs/](./cli-stressor-rs/) | Rust CUDA stress tool for CUDA-capable systems and native Rust pipeline usage. |
| NVOC-STRESSOR OpenCL                   | [cli-stressor-opencl/](./cli-stressor-opencl/) | Lightweight OpenCL stress tool for broader backend coverage without CUDA-specific dependencies. |
| NVOC-GUI                               | [gui/](./gui/) | Python GUI frontend for dashboard, autoscan, overclock, V-F curve, fan control, and live CLI output workflows. |
| NVOC-TUI                               | [tui/](./tui/) | Textual terminal UI frontend for machines where a desktop GUI is unavailable or undesirable. |
| NVOC-SRV                               | [srv/](./srv/) | Closed-loop GPU control service (fan PID thermal control) with a loopback HTTP control plane; Windows SCM + Linux systemd. |

### Internal libraries and experimental modules

| Component | Path | Scope |
|---|---|---|
| NVOC-CORE | [core/](./core/) | Core overclocking/domain library shared by Rust components. |
| NVOC-CLI-COMMON | [cli-common/](./cli-common/) | Shared CLI support layer for Rust command-line components. |
| NVOC-PYTHON (pynvoc) | [nvoc-python/](./nvoc-python/) | Python bindings and shared Python-side integration surface. |

Read the component README before building or running that component. The backend compatibility matrix lives in [cli/README.md](./cli/README.md#compatibility-overview-interface--gpu-generation--basic-functions); the autoscan command reference and scanning theory live in [auto-optimizer/README-en.md](./auto-optimizer/README-en.md) and [auto-optimizer/README.md](./auto-optimizer/README.md).

## Requirements

- NVIDIA GPU with a compatible driver.
- Administrator privileges on Windows or sudo privileges on Linux for operations that write overclocking settings.
- Rust toolchain for `auto-optimizer/` and `srv/`.
- Python plus `uv` for the Python frontends and OpenCL stressor.
- Python Tk support (`tkinter`) for NVOC-GUI. On Linux this may require a
  system package such as `tk`, `python3-tk`, or `python3-tkinter`.
- OpenCL runtime support for `cli-stressor-opencl/`.

Platform support and feature availability vary by GPU generation and backend. The CLI README contains the current support matrix for RTX 50/40/30/20, GTX 16/10/9, Volta, mobile GPUs, NVAPI, and NVML.

## Quick Start

### One-command development path

Contributors can bootstrap and verify the whole workspace with the bundled
`xtask` orchestrator (Rust toolchain auto-installs itself via `rust-toolchain.toml`):

```bash
git clone https://github.com/Skyworks-Neo/nvoc.git
cd nvoc
cargo xtask setup     # doctor + bootstrap: submodule, uv envs, pynvoc build, fix hints
cargo xtask ci        # local mirror of the non-GPU CI gate (fmt + clippy + ruff + tests)
cargo xtask run gui   # or: tui | cli | stressor
```

On a fresh machine, start with the bundled bootstrap shim instead — `setup.cmd`
(Windows) or `./setup.sh` (Linux/macOS): it installs rustup and uv when they are
missing, checks the MSVC linker prerequisite (Windows), and hands off to the
doctor. `cargo xtask` itself requires an existing Rust toolchain and therefore
cannot install it from the inside. On Windows, `setup.cmd --msys2 [llvm|gcc]`
additionally bootstraps an [MSYS2 toolchain environment](./docs/design/msys2-gnullvm-compat.md)
— clang64/gnullvm (LLVM, default, verified) or ucrt64/windows-gnu (GCC); the
doctor branches on the resolved rustc host triple, so both the msvc and the
gnu-like faces pass the same setup.

`cargo xtask help` lists the full surface, including `build --cuda 12|11|none`
(R470-era drivers take `11`) and `test --tier gpu-readonly` for the ignored
read-only hardware suites. GPU-write tests are never run by xtask. The manual
steps below remain the canonical, platform-specific reference.

### Download a prebuilt release (recommended)

Download the executable for your operating system and architecture from the
[GitHub Releases page](https://github.com/Skyworks-Neo/nvoc/releases), together with
`SHA256SUMS`. Artifact names include the component, version, operating system, and
architecture; for example, choose the `nvoc-auto-optimizer-...-linux-amd64` artifact
for 64-bit x86 Linux.

Keep the executable and `SHA256SUMS` in the same directory, then verify the downloaded
artifact on Linux, WSL, or another environment providing GNU `sha256sum`:

```bash
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify <downloaded-artifact> --repo Skyworks-Neo/nvoc
```

The checksum command must report the downloaded artifact as `OK`, and the GitHub CLI
command must verify its build-provenance attestation before you run it. Linux
executables may also need `chmod +x <downloaded-artifact>`.

Windows executables are not currently Authenticode-signed, so a SmartScreen warning is
expected. NVIDIA driver, CUDA, Vulkan, and OpenCL runtime libraries are not bundled;
consult the relevant component README for runtime requirements.

### 1 — Clone the monorepo

```bash
git clone https://github.com/Skyworks-Neo/nvoc.git
cd nvoc
```

Initialize the `nvapi-rs` submodule at the commit pinned by this repository:

```bash
git submodule update --init
```

Do not check out a branch inside the submodule: the pinned commit is the version
validated by NVOC's CI.

### 2 — Install the Rust toolchain (rustup)

The project requires Rust **1.95 or newer** with the `minimal` profile, `clippy`, and `rustfmt`;
`rust-toolchain.toml` tracks the current `stable` channel so rustup reuses the stable
toolchain installed by the bootstrap scripts.

**Linux:**

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
# Choose the default (1) installation, then reload the shell:
source "$HOME/.cargo/env"
# The repo's rust-toolchain.toml selects the stable channel; cargo/rustc use
# the installed stable toolchain (or rustup installs it on first use).
```

**Windows:**

Download and run the installer from [https://rustup.rs](https://rustup.rs), or use `winget`:

```powershell
winget install Rustlang.Rustup
# After installation, restart the terminal.
# rust-toolchain.toml selects the stable channel; cargo/rustc use the
# installed stable toolchain (or rustup installs it on first use).
```

Verify:

```bash
cargo --version    # should resolve to the current stable toolchain via rust-toolchain.toml
rustc --version
```

### 3 — Install uv (Python package manager)

**Linux:**

```bash
curl -LsSf https://astral.sh/uv/install.sh | sh
```

**Windows:**

```powershell
winget install astral-sh.uv
# — or via pip —
pip install uv
```

Verify:

```bash
uv --version
```

### 4 — Build the Rust optimizer

```bash
cd auto-optimizer
cargo build --release
```

The binary is emitted at `auto-optimizer/target/release/nvoc-auto-optimizer` (Linux) or
`auto-optimizer\target\release\nvoc-auto-optimizer.exe` (Windows).

### NVBench

Run these commands from the workspace root. Build `nvbench` separately so the
CLI's privileged core features stay out of the benchmark.

```bash
cargo build --locked --release -p nvoc-bench --features cuda12
./target/release/nvbench --no-upload --save score.json
cargo run --locked -p nvoc-bench -- --from-receipt score.json --json
```

The live benchmark reads GPU settings without changing them. It checks for
`unlock.json` in the working directory and then beside the executable. Use
`--unlock-json` or `--compat-json` to select a report explicitly. To keep a run
fully offline, supply the CUDA libraries with `--cuda-lib-dir`. Missing runtime
libraries can otherwise trigger the stressor's existing package download.

Review `score.json` before sharing. A saved run needs no CUDA installation.
Pass `--from-receipt score.json --upload` to submit it to `https://bench.skyw.top`.
HTTPS uploads invoke system `curl` (`curl.exe` on Windows 10 1803+ or `curl` on Linux/macOS).
Interactive submission defaults to **No**. JSON and noninteractive runs require
explicit `--upload`.

### CUDA stressor and single-binary optimizer

The default `nvoc-auto-optimizer` build embeds `cli-stressor-rs` and self-spawns a worker
subprocess for CUDA isolation. A fatal CUDA failure therefore terminates the worker rather than
running inside the optimizer process. The standalone `cli-stressor-rs` binary remains
available for direct stress testing and for optimizer builds using `stressor-external`; releases
publish it as a separate versioned executable rather than placing it in the optimizer tools
archive. Releases also publish `nvoc-auto-optimizer` directly as the bundled, single executable;
release packaging no longer creates a separate tools/stressor archive.

Feature flags control the backends and the CUDA driver generation (the two
generations are mutually exclusive, enforced at compile time):

| Flag | Enables | Dependencies |
|---|---|---|
| `cuda12` (default) | CUDA GEMM / memcpy / reduction / atomic kernels via the CUDA 12.9 API (NVRTC up to `compute_90`) | `cudarc`, `half`; NVIDIA driver ≥ 536 + CUDA runtime libraries at runtime |
| `cuda11` | Same kernels via the CUDA 11.4 API surface for R470-era drivers (no `cuDeviceGetUuid_v2`, NVRTC capped at `sm_86`) | `cudarc`, `half`; R470+ driver + CUDA runtime libraries at runtime |
| `vulkan` | Vulkan graphics stress (FurMark-style 3D render workloads; offscreen on every OS, windowed presentation on Windows) | `ash`, `naga` (GLSL→SPIR-V at runtime); needs a Vulkan driver at runtime |
| `video` | NVIDIA video-engine stress: NVENC→NVDEC encode/decode closed loop with frame CRC validation (no ffmpeg; runtime-loads the driver-shipped `nvEncodeAPI64.dll`/`libnvidia-encode.so.1` + `nvcuvid`) | `libloading`; driver with NVENC/NVDEC at runtime |

**MODS-inspired validation/stress features** (reverse-engineered from NVIDIA's production MODS
toolchain — see `docs/reverse-engineering/mods/`):

- `--pulse-mode fixed|sweep` — duty-cycle power pulsing for the Vulkan renderer (50 Hz floor
  aligns with the RM power-capping period; the sweep probes VRM transients up to the kHz range),
  with measured duty/Hz reported next to FPS.
- `--mem-mode auto|resident|stream` — the ride-on-load verify working set is sized from the
  reported L2 cache (cache-resident pattern checks vs a VRAM-sweeping address-walk slab).
- `--sdc-log <PATH>` — JSONL SDC event stream: structured fault records (seed / index /
  expected / actual) with clock/temperature/power telemetry sampled at detection time, plus a
  500 ms telemetry cadence for SDC-rate-vs-frequency mapping.
- `--video` / `--video-only` — NVENC→NVDEC closed loop: synthetic frames are encoded (all-I),
  decoded, and CRC-validated against the source pattern (`--video-validate`, on by default).
- The resident-check tick runs on a highest-priority CUDA stream so the SDC cadence survives a
  saturated foreground load; the Vulkan render queue can be dropped to LOW global priority
  (`--vulkan-queue-priority-low`).

**Build with CUDA (modern drivers — the default):**

```bash
cargo build --release -p cli-stressor-rs
```

**Build for R470-era drivers (CUDA 11 generation):**

```bash
cargo build --release -p cli-stressor-rs --no-default-features --features cuda11
```

**Build with Vulkan added:**

```bash
cargo build --release -p cli-stressor-rs --features vulkan
```

**Quick test run:**

```bash
cargo run --release -p cli-stressor-rs -- --duration 30 --precisions fp16,tf32
```

**Vulkan render stress (pure-Vulkan mode, no CUDA driver needed):**

```bash
cargo run --release -p cli-stressor-rs --features vulkan -- --vulkan-only --gpu-index 0 --duration 30
```

> `--vulkan-only` renders headless offscreen and selects the GPU directly via
> `--gpu-index` (Vulkan-side PCI-sorted index) / `--pci-bus` / `--gpu-uuid`,
> without touching CUDA. Add `--vulkan` instead to stack the render load on
> top of the CUDA stress; the sidecar then follows the CUDA device by UUID.

**Run with a config file:**

```bash
cargo run --release -p cli-stressor-rs -- --profile standard
```

> **No CUDA Toolkit is needed to build** — `cudarc` ships pregenerated bindings and
> loads the NVRTC/cuBLAS/cudart libraries dynamically at runtime. The NVIDIA driver
> and the runtime libraries below are only required to run the stressor.
>
> **Windows runtime DLLs:** `nvrtc64_*.dll`, `cublasLt64_*.dll`, `cublas64_*.dll`, `cudart64_*.dll`
> must be on `PATH` or next to the executable (names vary by CUDA version).
>
> **Linux runtime `.so` files:** `libnvrtc.so.*`, `libcublasLt.so.*`, `libcublas.so.*`,
> `libcudart.so.*` must be discoverable by the dynamic loader. Set `LD_LIBRARY_PATH` or
> configure `ldconfig`.
>
> **Stub build:** `cargo build -p cli-stressor-rs --no-default-features` compiles a
> stub that skips all CUDA paths (used for non-GPU CI).
>
> The bundled optimizer defaults to the cuda12 generation (`stressor-bundled-cuda12`);
> R470-era systems build it with `cargo build --release -p nvoc-auto-optimizer
> --no-default-features --features stressor-bundled-cuda11`. For broader GPU coverage,
> see the compatibility notes in
> [cli-stressor-rs/README.md](./cli-stressor-rs/README.md).

### 5 — Build the native Python bindings (pynvoc)

The Python frontends depend on `pynvoc`, a native extension built with maturin from
`nvoc-python/`. Run this from the repository root:

```bash
cd nvoc-python
uv sync
uv run maturin develop --release
cd ..
```

> **Note:** This step requires the Rust toolchain (step 2) because `pynvoc` compiles
> Rust code via PyO3. On Windows you also need the MSVC build tools (installed with
> "Desktop development with C++" in Visual Studio Build Tools).

### 6 — Run a frontend

**GUI (requires tkinter):**

```bash
cd gui
uv sync
uv run python main.py
```

**TUI:**

```bash
cd tui
uv sync
uv run nvoc-tui
```

### 7 — Package a standalone executable (PyInstaller)

PyInstaller produces OS-specific executables; build on the target OS.

#### NVOC-GUI

**Linux:**

```bash
cd gui
uv sync --group build
uv run --frozen --no-editable --group build pyinstaller --clean --noconfirm nvoc_gui.spec
# Output: gui/dist/NVOC-GUI
```

**Windows:**

```powershell
Set-Location gui
uv sync --group build
uv run --frozen --no-editable --group build pyinstaller --clean --noconfirm nvoc_gui.spec
# Output: gui\dist\NVOC-GUI.exe
```

#### NVOC-TUI

**Linux:**

```bash
cd tui
uv sync --group dev
uv run --frozen --no-editable --group dev pyinstaller --clean --noconfirm nvoc_tui.spec
# Output: tui/dist/nvoc-tui
```

**Windows:**

```powershell
Set-Location tui
uv sync --group dev
uv run --frozen --no-editable --group dev pyinstaller --clean --noconfirm nvoc_tui.spec
# Output: tui\dist\nvoc-tui.exe
```

> **Note:** If a Linux build environment cannot write to the workspace venv or
> Cargo target directory, redirect those paths:
>
> ```bash
> UV_PROJECT_ENVIRONMENT=/tmp/nvoc-venv \
> UV_CACHE_DIR=/tmp/uv-cache \
> CARGO_HOME=/tmp/cargo-home \
> CARGO_TARGET_DIR=/tmp/nvoc-cargo-target \
> uv run --frozen --no-editable --group dev pyinstaller --clean --noconfirm nvoc_tui.spec
> ```

### Autoscan & Stress Testing

Use `nvoc-auto-optimizer optimize --gpu <id>` for the integrated autoscan workflow. It selects
the embedded `40-50` profile for GeForce RTX 40/50-series GPUs, `low-vram` for other GPUs with
6–8 GiB, and `standard` for other GPUs above 8 GiB. GPUs below 6 GiB require an explicit
profile/config override. The legacy low-level autoscan commands remain available.

Do not use the OpenCL stressor as the final stability gate for overclocking. It is not high-pressure enough and can produce autoscan / V-F curve results higher than the GPU can safely sustain, which may cause instability or hardware failure. Revalidate OpenCL-derived results with the CUDA stressor or heavier real workloads before relying on them.

## Repository Layout

```text
nvoc/
├── auto-optimizer/       # Rust CLI core and autoscan implementation
├── bench/                # NVBench read-only GPU benchmark and submission client
├── cli-stressor-opencl/  # OpenCL stress workload
├── gui/                  # Python GUI frontend
├── srv/                  # Closed-loop control service (fan PID) + HTTP control plane
└── tui/                  # Python Textual terminal frontend
```

## Development

Each component keeps its own build metadata because the monorepo contains both Rust and Python projects.

Common commands:

```bash
cd auto-optimizer && cargo build
cd srv && cargo build
cd gui && uv sync
cd tui && uv sync && uv run pytest
cd cli-stressor-opencl && uv sync
```

When changing shared behavior, start with `auto-optimizer/`, then verify the GUI/TUI/service wrappers that invoke it.

## License

This repository is licensed under the Apache License 2.0. See [LICENSE](./LICENSE) for the full text and [NOTICE](./NOTICE) for repository-level notices.

<a id="chinese"></a>
## 中文

NVOC 是一个 NVIDIA GPU 超频与稳定性工具的 monorepo。核心是 Rust 编写的命令行优化器，通过 NVAPI / NVML 控制 NVIDIA GPU，配合 CUDA 或 OpenCL 压力测试验证稳定性，并提供 GUI、TUI、Windows Service 等前端。

超频可能导致显示驱动崩溃、GPU 重置或系统不稳定。执行写入类操作前，请确认目标 GPU、驱动、散热和恢复路径。

## 组件

该章节是 monorepo 组件清单的唯一权威来源；`CONTRIBUTING.md` 与 `AGENTS.md` 仅引用此处，不再重复维护列表。

### 用户向产品

| 组件                          | 路径 | 用途 |
|-----------------------------|---|---|
| NVOC-AUTO-OPTIMIZER         | [auto-optimizer/](./auto-optimizer/) | Rust CLI，负责 V-F 曲线导入导出、autoscan、结果后处理和保留的 VFP 重置流程。GPU 发现、状态读取、通用重置和 NVAPI / NVML 写入由 NVOC-CLI 负责。 |
| NVOC-CLI                    | [cli/](./cli/) | `nvoc-core` 的精简 Rust 包装器，提供扁平函数式命令和 NVAPI/NVML 后端选择。 |
| NVBENCH                     | [bench/](./bench/) | 运行固定 4096² 矩阵乘法测试，只读采集硬件及解锁证据，保存成绩或选择提交。 |
| NVOC-STRESSOR CUDA（Rust，推荐） | [cli-stressor-rs/](./cli-stressor-rs/) | 面向 CUDA 环境与 Rust 原生流水线的 Rust CUDA 压力测试工具。 |
| NVOC-STRESSOR OpenCL        | [cli-stressor-opencl/](./cli-stressor-opencl/) | 轻量 OpenCL 压力测试工具，用于不依赖 CUDA 专有依赖的后端覆盖。 |
| NVOC-GUI                    | [gui/](./gui/) | Python 图形界面，提供 Dashboard、Autoscan、Overclock、V-F Curve、Fan Control 和实时 CLI 输出。 |
| NVOC-TUI                    | [tui/](./tui/) | 基于 Textual 的终端界面，适用于没有桌面环境或不适合运行 GUI 的机器。 |
| NVOC-SRV                    | [srv/](./srv/) | GPU 闭环控制服务（风扇 PID 控温）+ localhost HTTP 控制面；Windows SCM + Linux systemd。 |

### 内部库与实验模块

| 组件 | 路径 | 说明 |
|---|---|---|
| NVOC-CORE | [core/](./core/) | Rust 共享核心库，承载超频/设备领域能力。 |
| NVOC-CLI-COMMON | [cli-common/](./cli-common/) | Rust CLI 共享支撑层。 |
| NVOC-PYTHON (pynvoc) | [nvoc-python/](./nvoc-python/) | Python 绑定与跨 Python 组件共享接口。 |

构建或运行某个组件前，请先阅读对应子目录 README。后端兼容性矩阵在 [cli/README.md](./cli/README.md#compatibility-overview-interface--gpu-generation--basic-functions) 中；autoscan 命令参考和扫描原理在 [auto-optimizer/README.md](./auto-optimizer/README.md) 和 [auto-optimizer/README-en.md](./auto-optimizer/README-en.md) 中。

## 依赖

- 支持的 NVIDIA GPU 与驱动。
- Windows 管理员权限，或 Linux sudo 权限，用于写入超频参数。
- `auto-optimizer/` 与 `srv/` 需要 Rust 工具链。
- Python 前端与 OpenCL 压力测试工具推荐使用 `uv` 管理环境。
- NVOC-GUI 需要 Python Tk 支持（`tkinter`）。Linux 上可能需要安装
  `tk`、`python3-tk` 或 `python3-tkinter` 等系统包。
- `cli-stressor-opencl/` 需要 OpenCL 运行环境。

不同 GPU 世代与后端支持的功能不同，请以 CLI README 中的兼容性矩阵为准。

## 快速开始

### 开发者一键路径

贡献者可以用仓库自带的 `xtask` 编排器（Rust 工具链由 `rust-toolchain.toml` 自动安装）
一条命令完成环境体检与验证：

```bash
git clone https://github.com/Skyworks-Neo/nvoc.git
cd nvoc
cargo xtask setup     # 环境体检 + 引导：submodule、uv 环境、pynvoc 构建、逐项修复提示
cargo xtask ci        # 本地镜像非 GPU CI 门禁（fmt + clippy + ruff + 测试）
cargo xtask run gui   # 也可以是：tui | cli | stressor
```

全新机器请改用仓库自带的引导脚本起步——`setup.cmd`（Windows）或 `./setup.sh`
（Linux/macOS）：缺少 rustup/uv 时自动安装、预检 MSVC 链接器（Windows），
然后交接给环境体检。`cargo xtask` 本身要求已有 Rust 工具链，无法从内部安装。
Windows 上 `setup.cmd --msys2 [llvm|gcc]` 还可选引导一套
[MSYS2 工具链环境](./docs/design/msys2-gnullvm-compat.md)
——clang64/gnullvm（LLVM，默认，已实测）或 ucrt64/windows-gnu（GCC）——doctor 按
解析到的 rustc host 三元组分流，msvc 与 gnu-like 两个构建面走同一份 setup。

`cargo xtask help` 查看完整命令面，包括 `build --cuda 12|11|none`（R470 世代驱动用
`11`）和 `test --tier gpu-readonly`（被 ignore 的只读硬件测试套件）。xtask 永远不会
运行 GPU 写入路径测试。下方的手工步骤仍是权威的、分平台的参考。

### 下载预构建版本（推荐）

从 [GitHub Releases 页面](https://github.com/Skyworks-Neo/nvoc/releases)下载与操作系统和
架构匹配的可执行文件，并同时下载 `SHA256SUMS`。产物名包含组件、版本、操作系统和架构；
例如，64 位 x86 Linux 应选择 `nvoc-auto-optimizer-...-linux-amd64` 产物。

将可执行文件与 `SHA256SUMS` 放在同一目录，然后在 Linux、WSL 或其他提供 GNU
`sha256sum` 的环境中验证下载的产物：

```bash
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify <下载的产物> --repo Skyworks-Neo/nvoc
```

运行产物前，校验和命令必须将下载的产物报告为 `OK`，GitHub CLI 命令必须成功验证其构建
来源证明。Linux 可执行文件可能还需要执行 `chmod +x <下载的产物>`。

Windows 产物目前没有 Authenticode 签名，因此出现 SmartScreen 警告属于预期行为。
发布产物不捆绑 NVIDIA 驱动、CUDA、Vulkan 和 OpenCL 运行库；运行要求请查阅对应组件的
README。

### 1 — 克隆 monorepo

```bash
git clone https://github.com/Skyworks-Neo/nvoc.git
cd nvoc
```

按本仓库固定的 commit 初始化 `nvapi-rs` 子模块：

```bash
git submodule update --init
```

请勿在子模块内另行切换分支：NVOC 的 CI 验证的是本仓库固定的 commit。

### 2 — 安装 Rust 工具链（rustup）

项目要求 Rust **1.95 或更新版本**，使用 `minimal` 配置文件，包含 `clippy` 和 `rustfmt`；
`rust-toolchain.toml` 跟踪当前的 `stable` 通道，因此 rustup 会复用引导脚本安装的 stable
工具链。

**Linux：**

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
# 选择默认安装（1），然后重新加载 shell：
source "$HOME/.cargo/env"
# 仓库的 rust-toolchain.toml 选择 stable 通道；cargo/rustc 直接使用已安装的
# stable 工具链（缺失时由 rustup 在首次使用时安装）。
```

**Windows：**

从 [https://rustup.rs](https://rustup.rs) 下载并运行安装程序，或使用 `winget`：

```powershell
winget install Rustlang.Rustup
# 安装完成后重启终端。
# rust-toolchain.toml 选择 stable 通道；cargo/rustc 直接使用已安装的
# stable 工具链（缺失时由 rustup 在首次使用时安装）。
```

验证：

```bash
cargo --version    # 应通过 rust-toolchain.toml 解析为当前 stable 工具链
rustc --version
```

### 3 — 安装 uv（Python 包管理器）

**Linux：**

```bash
curl -LsSf https://astral.sh/uv/install.sh | sh
```

**Windows：**

```powershell
winget install astral-sh.uv
# — 或通过 pip —
pip install uv
```

验证：

```bash
uv --version
```

### 4 — 构建 Rust 优化器

```bash
cd auto-optimizer
cargo build --release
```

构建产物位于 `auto-optimizer/target/release/nvoc-auto-optimizer`（Linux）或
`auto-optimizer\target\release\nvoc-auto-optimizer.exe`（Windows）。

### NVBench

在仓库根目录单独构建 `nvbench`，避免引入 CLI 启用的高权限核心功能。

```bash
cargo build --locked --release -p nvoc-bench --features cuda12
./target/release/nvbench --no-upload --save score.json
cargo run --locked -p nvoc-bench -- --from-receipt score.json --json
```

测试只读取 GPU 设置。程序依次在当前目录和可执行文件所在目录查找 `unlock.json`，
也可用 `--unlock-json` 或 `--compat-json` 指定报告。完全离线运行时，请通过
`--cuda-lib-dir` 指定本地 CUDA 库，否则缺少运行库时可能触发压力测试工具已有的下载流程。

请在分享前检查 `score.json`。读取已保存的成绩无需安装 CUDA。使用
`--from-receipt score.json --upload` 可将成绩提交到 `https://bench.skyw.top`。
HTTPS 上传调用系统 `curl`（Windows 10 1803+ 使用 `curl.exe`，Linux/macOS 使用 `curl`）。
交互提示默认不提交。JSON 模式和非交互模式仅在显式传入 `--upload` 时提交。

###（可选）构建 CUDA 压力测试工具

CUDA 压力测试工具（`cli-stressor-rs`）是可选的，仅在使用真实 GPU 负载进行
autoscan 稳定性验证时需要。**构建不需要 CUDA Toolkit**——`cudarc` 使用预生成绑定，
在运行时动态加载 NVRTC/cuBLAS/cudart 库；只有运行压测时才需要 NVIDIA 驱动与下方的
运行时库（可从 CUDA Toolkit 手动提取）。

通过 feature flag 控制后端与 CUDA 驱动世代（两个世代互斥，编译期强制）：

| Flag | 启用功能 | 依赖 |
|---|---|---|
| `cuda12`（默认） | 经 CUDA 12.9 API 的 CUDA GEMM / memcpy / reduction / atomic 内核（NVRTC 上限 `compute_90`） | `cudarc`、`half`；运行时需要 NVIDIA 驱动 ≥ 536 + CUDA 运行时库 |
| `cuda11` | 面向 R470 世代驱动的 CUDA 11.4 API 面（无 `cuDeviceGetUuid_v2`，NVRTC 上限 `sm_86`） | `cudarc`、`half`；R470+ 驱动 + CUDA 运行时库 |
| `vulkan` | Vulkan 图形压力测试（FurMark 式 3D 渲染负载；全平台 offscreen，仅 Windows 出窗） | `ash`、`naga`（运行时 GLSL→SPIR-V）；运行时需要 Vulkan 驱动 |

**CUDA 构建（现代驱动，即默认）：**

```bash
cargo build --release -p cli-stressor-rs
```

**面向 R470 世代驱动构建（CUDA 11 世代）：**

```bash
cargo build --release -p cli-stressor-rs --no-default-features --features cuda11
```

**追加 Vulkan 构建：**

```bash
cargo build --release -p cli-stressor-rs --features vulkan
```

**快速测试运行：**

```bash
cargo run --release -p cli-stressor-rs -- --duration 30 --precisions fp16,tf32
```

**Vulkan 渲染压测（纯 Vulkan 模式，无需 CUDA 驱动）：**

```bash
cargo run --release -p cli-stressor-rs --features vulkan -- --vulkan-only --gpu-index 0 --duration 30
```

> `--vulkan-only` 无头 offscreen 渲染，GPU 直接通过 `--gpu-index`（Vulkan 侧 PCI
> 排序索引）/ `--pci-bus` / `--gpu-uuid` 选择，完全不依赖 CUDA。改传 `--vulkan`
> 则在 CUDA 压测之上叠加渲染负载，此时 sidecar 按 CUDA UUID 对齐同一块卡。

**使用配置文件运行：**

```bash
cargo run --release -p cli-stressor-rs -- --profile standard
```

> **Windows 运行时 DLL：** `nvrtc64_*.dll`、`cublasLt64_*.dll`、`cublas64_*.dll`、`cudart64_*.dll`
> 需在 `PATH` 中或与可执行文件同目录（名称因 CUDA 版本而异）。
>
> **Linux 运行时 `.so` 文件：** `libnvrtc.so.*`、`libcublasLt.so.*`、`libcublas.so.*`、
> `libcudart.so.*` 需可被动态链接器找到。可设置 `LD_LIBRARY_PATH` 或配置 `ldconfig`。
>
> **存根构建：** `cargo build -p cli-stressor-rs --no-default-features` 会编译一个
> 跳过所有 CUDA 路径的存根（用于无 GPU 的 CI）。
>
> 内置压测的优化器默认使用 cuda12 世代（`stressor-bundled-cuda12`）；R470 世代系统请用
> `cargo build --release -p nvoc-auto-optimizer --no-default-features --features
> stressor-bundled-cuda11` 构建。如需兼容更多 GPU 架构，请参阅
> [cli-stressor-rs/README.md](./cli-stressor-rs/README.md) 中的兼容性说明。

### 5 — 构建原生 Python 绑定（pynvoc）

Python 前端依赖 `pynvoc`，这是一个通过 maturin 从 `nvoc-python/` 构建的原生扩展。
从仓库根目录执行：

```bash
cd nvoc-python
uv sync
uv run maturin develop --release
cd ..
```

> **注意：** 此步骤需要 Rust 工具链（步骤 2），因为 `pynvoc` 通过 PyO3 编译 Rust 代码。
> 在 Windows 上还需要 MSVC 构建工具（通过 Visual Studio Build Tools 安装
> "Desktop development with C++"）。

### 6 — 运行前端

**GUI（需要 tkinter）：**

```bash
cd gui
uv sync
uv run python main.py
```

**TUI：**

```bash
cd tui
uv sync
uv run nvoc-tui
```

### 7 — 打包为独立可执行文件（PyInstaller）

PyInstaller 生成对应平台的可执行文件，需在目标操作系统上构建。

#### NVOC-GUI

**Linux：**

```bash
cd gui
uv sync --group build
uv run --frozen --no-editable --group build pyinstaller --clean --noconfirm nvoc_gui.spec
# 产物：gui/dist/NVOC-GUI
```

**Windows：**

```powershell
Set-Location gui
uv sync --group build
uv run --frozen --no-editable --group build pyinstaller --clean --noconfirm nvoc_gui.spec
# 产物：gui\dist\NVOC-GUI.exe
```

#### NVOC-TUI

**Linux：**

```bash
cd tui
uv sync --group dev
uv run --frozen --no-editable --group dev pyinstaller --clean --noconfirm nvoc_tui.spec
# 产物：tui/dist/nvoc-tui
```

**Windows：**

```powershell
Set-Location tui
uv sync --group dev
uv run --frozen --no-editable --group dev pyinstaller --clean --noconfirm nvoc_tui.spec
# 产物：tui\dist\nvoc-tui.exe
```

> **注意：** 如果 Linux 构建环境无法写入 workspace venv 或 Cargo target 目录，
> 可以将这些路径重定向：
>
> ```bash
> UV_PROJECT_ENVIRONMENT=/tmp/nvoc-venv \
> UV_CACHE_DIR=/tmp/uv-cache \
> CARGO_HOME=/tmp/cargo-home \
> CARGO_TARGET_DIR=/tmp/nvoc-cargo-target \
> uv run --frozen --no-editable --group dev pyinstaller --clean --noconfirm nvoc_tui.spec
> ```

### Autoscan 与压力测试

如需使用 autoscan，请配置压力测试模块，并阅读 [auto-optimizer/test/](./auto-optimizer/test/) 下的脚本。CUDA 压力测试默认配置面向 8G+ 显存显卡；6G-8G 显存显卡请使用 `cli-stressor-rs-6g-8g.toml`。

不要将 OpenCL stressor 作为超频最终稳定性判据。它的压力不足，可能得到高于 GPU 安全承受范围的 autoscan / V-F 曲线结果，并进一步导致不稳定或硬件故障。依赖 OpenCL 结果前，请使用 CUDA stressor 或更重的真实负载重新验证。

## 许可证

本仓库采用 Apache License 2.0 许可发布。完整条款见 [LICENSE](./LICENSE)，仓库级声明见 [NOTICE](./NOTICE)。
