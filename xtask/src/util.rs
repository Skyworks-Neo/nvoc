//! Process helpers shared by every subcommand.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

pub type Res<T> = Result<T, String>;

/// Repository root, anchored to the xtask crate location so every subcommand
/// behaves identically no matter which workspace directory `cargo xtask` was
/// invoked from.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask always lives inside the workspace")
        .to_path_buf()
}

pub fn step(title: &str) {
    println!("{} {title}", ansi("1;36", "==>"));
}

pub fn warn(msg: &str) {
    println!("  {} {msg}", ansi("1;33", "[warn]"));
}

pub fn hint(msg: &str) {
    println!("         {} {msg}", ansi("36", "hint:"));
}

/// Wraps `text` in the SGR `code` when xtask's own output is an interactive
/// terminal. Children (cargo/ruff/pytest) color themselves; this only covers
/// xtask's echo lines. `NO_COLOR` / `TERM=dumb` opt out, and pipes, CI logs
/// and redirected files stay plain.
pub fn ansi(code: &str, text: &str) -> String {
    paint(std::io::stdout().is_terminal(), code, text)
}

/// Same gate as [`ansi`], but keyed on stderr (for the failure summary).
pub fn ansi_stderr(code: &str, text: &str) -> String {
    paint(std::io::stderr().is_terminal(), code, text)
}

fn paint(enabled: bool, code: &str, text: &str) -> String {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    let allowed = ENABLED.get_or_init(|| {
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        let dumb_term = std::env::var_os("TERM").is_some_and(|v| v == "dumb");
        !no_color && !dumb_term
    });
    if enabled && *allowed {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

pub fn display(command: &Command) -> String {
    let mut line = command.get_program().to_string_lossy().into_owned();
    for arg in command.get_args() {
        line.push(' ');
        line.push_str(&arg.to_string_lossy());
    }
    line
}

/// Runs a command with inherited stdio; fails when the child exits nonzero.
pub fn run(command: &mut Command) -> Res<()> {
    let shown = display(command);
    println!("  {} {shown}", ansi("1;32", "$"));
    let status = command
        .status()
        .map_err(|error| format!("failed to spawn `{shown}`: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{shown}` exited with {status}"))
    }
}

/// Like [`run`], but pipes the child's stderr through this process line by
/// line while collecting it into `stderr_log` (stdout stays inherited). The
/// log lets callers diagnose cargo failures after the fact; rustc diagnostics
/// all go to stderr, so nothing diagnostic is lost.
pub fn run_capture_stderr(command: &mut Command, stderr_log: &mut String) -> Res<()> {
    use std::io::{BufRead, BufReader, IsTerminal};
    // Piping stderr makes cargo's auto color detection see a non-tty stderr
    // and strip rustc diagnostic colors, even though this function forwards
    // the lines (escape codes included) to a real terminal below. Ask for
    // colors explicitly when our own stderr is a terminal; keep auto for
    // CI/redirected runs so captured logs stay free of ANSI codes.
    if std::io::stderr().is_terminal() {
        command.env("CARGO_TERM_COLOR", "always");
    }
    let shown = display(command);
    println!("  {} {shown}", ansi("1;32", "$"));
    command.stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("failed to spawn `{shown}`: {error}"))?;
    if let Some(stderr) = child.stderr.take() {
        let mut reader = BufReader::new(stderr);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    eprint!("{line}");
                    stderr_log.push_str(&line);
                }
                Err(error) => {
                    // The exit status stays the source of truth; keep the
                    // lines collected so far and stop draining.
                    eprintln!(
                        "  {} could not read child stderr: {error}",
                        ansi_stderr("1;33", "[warn]")
                    );
                    break;
                }
            }
        }
    }
    let status = child
        .wait()
        .map_err(|error| format!("failed to wait for `{shown}`: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{shown}` exited with {status}"))
    }
}

/// Like [`run`], but only prints the command when `dry_run` is set.
pub fn run_dry(command: &mut Command, dry_run: bool) -> Res<()> {
    if dry_run {
        println!(
            "  {} {} {}",
            ansi("1;35", "[dry-run]"),
            ansi("1;32", "$"),
            display(command)
        );
        Ok(())
    } else {
        run(command)
    }
}

/// Runs a command capturing stdout (stderr inherited) and returns trimmed stdout.
pub fn capture(command: &mut Command) -> Res<String> {
    let shown = display(command);
    let output: Output = command
        .output()
        .map_err(|error| format!("failed to spawn `{shown}`: {error}"))?;
    if !output.status.success() {
        return Err(format!("`{shown}` exited with {}", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// True when the program can be spawned and reports success on `--version`.
pub fn have(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The PyPI mirror every uv invocation should use. uv commands run by xtask
/// pass `--no-config`, so the `[[tool.uv.index]]` pin in the root
/// pyproject.toml is never discovered; this env var is what actually steers
/// the index. Respects a value the caller already exported (that is the
/// documented override for a slow mirror).
pub const UV_DEFAULT_INDEX: &str = "https://pypi.tuna.tsinghua.edu.cn/simple";

/// Injects `UV_DEFAULT_INDEX` into a uv `Command` unless the environment
/// already defines it (or the older `UV_INDEX_URL`), so CI machines and
/// mirrors of choice keep working without xtask hard-coding over them.
fn apply_uv_index(command: &mut Command) {
    let already_set = std::env::var_os("UV_DEFAULT_INDEX").is_some()
        || std::env::var_os("UV_INDEX_URL").is_some();
    if !already_set {
        command.env("UV_DEFAULT_INDEX", UV_DEFAULT_INDEX);
    }
}

fn announce_conda_scrub() {
    static ANNOUNCED: OnceLock<()> = OnceLock::new();
    ANNOUNCED.get_or_init(|| {
        println!(
            "  {} conda environment detected; uv runs without CONDA_PREFIX so the project .venv is unambiguous",
            ansi("1;33", "[info]")
        );
    });
}

/// Returns a `uv` command with conda activation markers scrubbed and the
/// package index pinned. Every uv invocation in xtask should start here.
///
/// uv is conda-unaware: it targets the workspace `.venv` and exports
/// `VIRTUAL_ENV` for its children, so a `CONDA_PREFIX` left over from an
/// activated conda environment (common on Linux shells) adds nothing but
/// ambiguity. The concrete failure is maturin's `develop`, which refuses to
/// pick between the two ("Both VIRTUAL_ENV and CONDA_PREFIX are set. Please
/// unset one of them"); scrubbing at the uv boundary also keeps every
/// uv-spawned tool (sync, maturin, pyinstaller, ruff, pytest) consistent with
/// the environment uv actually uses. The notice prints once per process.
pub fn uv_command() -> Command {
    let mut command = Command::new("uv");
    if std::env::var_os("CONDA_PREFIX").is_some() {
        command.env_remove("CONDA_PREFIX");
        announce_conda_scrub();
    }
    apply_uv_index(&mut command);
    command
}

/// The rustup mirror used by setup/xtask automation. Downloads (`rustup target
/// add`, toolchain installs) route through Tsinghua TUNA by default, matching
/// the uv PyPI mirror; callers can override either endpoint for another mirror
/// or the official servers.
pub const RUSTUP_DIST_SERVER: &str = "https://mirrors.tuna.tsinghua.edu.cn/rustup";
pub const RUSTUP_UPDATE_ROOT: &str = "https://mirrors.tuna.tsinghua.edu.cn/rustup/rustup";

/// Returns a `rustup` command with the TUNA mirror injected unless the caller
/// already exported `RUSTUP_DIST_SERVER` / `RUSTUP_UPDATE_ROOT`.
pub fn rustup_command() -> Command {
    let mut command = Command::new("rustup");
    if std::env::var_os("RUSTUP_DIST_SERVER").is_none() {
        command.env("RUSTUP_DIST_SERVER", RUSTUP_DIST_SERVER);
    }
    if std::env::var_os("RUSTUP_UPDATE_ROOT").is_none() {
        command.env("RUSTUP_UPDATE_ROOT", RUSTUP_UPDATE_ROOT);
    }
    command
}

/// Builds the shared `uv run … maturin develop` command that installs the
/// pynvoc native extension into the project environment. `profile = None`
/// uses `--release` (release/onefile paths); `Some("pynvoc-dev")` selects the
/// fast setup profile declared in the root `Cargo.toml`.
///
/// It runs from `nvoc-python`, not the repo root: maturin resolves
/// `pyproject.toml` from the working directory, and the root manifest is the
/// uv workspace (no `[build-system]`), which would abort and leave whatever
/// stale wheel `uv sync` cached in place.
///
/// `sync_env` controls whether `uv run` performs its implicit environment
/// sync first. Setup syncs the pynvoc dev environment with pynvoc itself
/// skipped (`--no-install-package pynvoc`) and passes false so the native
/// compilation happens here, with cargo's `Compiling ...` lines visible,
/// rather than silently inside uv's PEP 517 build spinner.
///
/// Built on [`uv_command`], which drops a stray `CONDA_PREFIX`; see there for
/// why the maturin/conda pair is fatal.
pub fn maturin_develop(root: &Path, sync_env: bool, profile: Option<&str>) -> Command {
    let mut command = uv_command();
    command.args([
        "run",
        "--locked",
        "--package",
        "pynvoc",
        "--group",
        "dev",
        "--no-config",
    ]);
    if !sync_env {
        command.arg("--no-sync");
    }
    match profile {
        Some(name) => {
            command.args(["maturin", "develop", "--profile", name]);
        }
        None => {
            command.args(["maturin", "develop", "--release"]);
        }
    }
    command.current_dir(root.join("nvoc-python"));
    command
}

/// Builds `uv run --locked --package <package> --group dev --no-config …`,
/// the same invocation shape ci.yml uses for every Python step.
pub fn uv_run(root: &Path, package: &str, extra: &[&str]) -> Command {
    let mut command = uv_command();
    command.args([
        "run",
        "--locked",
        "--package",
        package,
        "--group",
        "dev",
        "--no-config",
    ]);
    command.args(extra);
    command.current_dir(root);
    command
}
