# Getting Started

Fast path (recommended): after cloning, `cargo xtask setup` checks and bootstraps
everything (submodule, Rust toolchain, uv, Python envs, pynvoc native build) and
prints per-item fix hints; then `cargo xtask run gui|tui|cli|stressor` launches a
component and `cargo xtask ci` mirrors the non-GPU CI gate. See
[Build-and-Test](./Build-and-Test.md).

Manual path:

1. Clone repository.
   ```bash
   git clone https://github.com/Skyworks-Neo/nvoc.git
   cd nvoc
   ```
2. Install Rust toolchain `stable` (MSRV `1.95`, tracked by `rust-toolchain.toml`) and Python `uv`.
   For NVOC-GUI, use a Python interpreter with Tk support (`tkinter`);
   Linux may require `tk`, `python3-tk`, or `python3-tkinter`.
3. Build optimizer first.
   ```bash
   cd auto-optimizer
   cargo build --release
   ```
4. Run one frontend.

GUI:
```bash
cd gui
uv sync
uv run python main.py
```

TUI:
```bash
cd tui
uv sync
uv run nvoc-tui
```

---

*Maintained from: `README.md`, `rust-toolchain.toml`, `gui/README.md`, `tui/README.md`.*
