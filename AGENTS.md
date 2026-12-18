# Repository Guidelines

## Project Structure & Module Organization

NVOC is a Rust/Python monorepo for NVIDIA GPU overclocking and stress tooling. The canonical component inventory (including user-facing vs internal modules) lives in [`README.md` → "Components (canonical)"](./README.md#components-canonical). TUI code lives in `tui/nvoc_tui/`, tests in `tui/tests/`, and styles in `tui/nvoc_tui/styles/`. Platform helpers are in `auto-optimizer/test/` and `auto-optimizer/systemd/`.

## Build, Test, and Development Commands

- `cargo xtask setup`: one-stop environment doctor + bootstrap (submodule, uv envs, pynvoc build); `--dry-run` to preview.
- `cargo xtask ci`: local mirror of the ci.yml gate (rustfmt + clippy + ruff + safe-tier tests). The fmt/clippy/ruff gates always run; the test tiers are diff-driven on a feature branch — only components touched by the working-tree diff vs origin/main run (a stressor-only branch skips the Tk-flaky GUI/TUI/Python tiers; shared surfaces like workspace Cargo files, xtask, or lockfiles force everything). `--full` overrides, `--diff <ref>` pins the base, `--fmt` force-applies fmt/lint fixes first; see `cargo xtask help` for build/run/test tiers.
- `cargo build --workspace --exclude cli-stressor-rs`: build Rust crates without CUDA linkage.
- `cargo fmt --all -- --check`: check Rust formatting.
- `cargo clippy --workspace --exclude cli-stressor-rs --all-targets -- -D warnings`: run Rust CI linting.
- `cargo test --package nvoc-core --all-targets`: run non-GPU Rust core tests.
- `cd gui && uv sync && uv run pytest`: run GUI unit tests.
- `cd tui && uv sync && uv run pytest`: run TUI unit tests.
- `ruff format . --check --output-format=github && ruff check . --output-format=github`: mirror CI's Python format and lint checks.
- `cd gui && uv sync && uv run python main.py`: run the GUI.
- `cd tui && uv sync && uv run nvoc-tui`: run the TUI.

## Coding Style & Naming Conventions

Rust uses edition 2024 and the `stable` toolchain tracked by `rust-toolchain.toml` (MSRV `1.95` in `Cargo.toml`); keep `rustfmt` and clippy clean. Python uses Ruff, 4-space indentation, `snake_case` modules/functions, and `PascalCase` classes. Keep Textual widget IDs stable unless updating controllers, tests, and config sync together.

## Testing Guidelines

Keep tests near changed code. Rust integration tests use `*/tests/*.rs`; GUI tests live in `gui/tests/`; TUI tests live in `tui/tests/`; Python tests use `pytest` and `test_*.py`. Keep GPU-mutating tests ignored or hardware-gated. Report checks run and GPU availability.

## Commit & Pull Request Guidelines

Use short, imperative commit summaries, often with prefixes like `core: Added tests`, `fix(clippy): ...`, or `Fix #137`. PRs should name the component, behavior change, linked issues, and tests run.

## Safety & Configuration Notes

Treat overclocking writes as high risk. Prefer read-only validation first, document backend assumptions, and keep recovery behavior visible.
