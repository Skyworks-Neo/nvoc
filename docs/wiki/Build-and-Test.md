# Build and Test

## One-stop entry (recommended)

- First-time setup (doctor + bootstrap: submodule, uv envs, pynvoc build):
  `cargo xtask setup` (add `--dry-run` to preview, `--install-missing` to auto-install uv)
- Local CI mirror (rustfmt + clippy + ruff + safe-tier tests):
  `cargo xtask ci` (`cargo xtask ci --fmt` force-applies fmt/lint fixes before the gate)
- Build the workspace (CUDA stressor generation selectable):
  `cargo xtask build [--release] [--cuda 12|11|none]`
- Run a component from source:
  `cargo xtask run gui|tui|cli|stressor`
- Full command surface: `cargo xtask help`

## Rust workspace

- Toolchain: `rust-toolchain.toml` tracks rustup's `stable` channel (workspace MSRV
  `1.95` stays in `Cargo.toml`), so bootstrap and `cargo xtask` reuse the same
  installed stable toolchain instead of pulling a second pinned release.
  `setup.sh`/`setup.cmd` explicitly install or update rustup's latest `stable`
  with the `minimal` profile plus `clippy`/`rustfmt`; no exact compiler version
  is pinned. Rustup downloads default to the Tsinghua (tuna) mirror
  (`RUSTUP_DIST_SERVER` / `RUSTUP_UPDATE_ROOT`, also used by xtask's target
  installs); set those variables to use another mirror or the official server.
- Build (exclude CUDA-Rust stressor):
  `cargo build --workspace --exclude cli-stressor-rs`
- CLI-only build (fast iteration; skips workspace binaries/CUDA stressor):
  `cargo build -p nvoc-cli`
- Format check:
  `cargo fmt --all -- --check`
- Lint:
  `cargo clippy --workspace --exclude cli-stressor-rs --all-targets -- -D warnings`
- vBIOS parser leaf-crate tests:
  `cargo test --package nvoc-vbios --all-targets`
- Core tests:
  `cargo test --package nvoc-core --all-targets`
- `cargo xtask setup` builds pynvoc with the fast `pynvoc-dev` profile
  (`inherits = "release"`, `opt-level = 1`, `lto = "off"`; artifacts in
  `target/pynvoc-dev`). Release wheels, CI release builds, and `--py-onefile`
  continue to use the full `[profile.release]` profile.

### Compile-time profiling

The workspace build (`cargo xtask build`, `cargo build --workspace`) includes the
CUDA stressor/auto-optimizer and is not a `nvoc-cli` compile-time baseline. For
CLI timings use raw Cargo in a throwaway target directory so the normal cache is
not invalidated:

```bash
CARGO_TARGET_DIR=target/profiling/dev cargo build -p nvoc-cli --timings
CARGO_TARGET_DIR=target/profiling/check cargo check -p nvoc-cli --timings
CARGO_TARGET_DIR=target/profiling/release cargo build --release -p nvoc-cli --timings
```

`nvapi-rs` is an independent workspace (`nvapi-rs/target`); run its tests with
`cargo test --manifest-path nvapi-rs/Cargo.toml --workspace --lib`. Root
`nvoc-cli` builds opt out of `nvapi-sys`'s default `unwrapped` feature (the
standalone `nvapi`/`nvapi-sys` API keeps it default-on). The dev profile uses
`debug = "line-tables-only"` to cut PDB/debug-info overhead while preserving
file/line backtraces.

## Python projects

- Lint/format:
  `ruff format . --check --output-format=github && ruff check . --output-format=github`
- GUI tests:
  `cd gui && uv sync && uv run pytest`
- TUI tests:
  `cd tui && uv sync && uv run pytest`
- GUI run:
  `cd gui && uv sync && uv run python main.py`

## CI mapping

Mirror the same command families locally before PR: Rust build/lint/test, then Python lint/tests for changed projects.

---

*Maintained from: `AGENTS.md`, project `pyproject.toml` files, CI workflow files.*
