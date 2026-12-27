//! `cargo xtask build`: workspace builds with the CUDA stressor generation as
//! the single knob.

use crate::args::BuildArgs;
use crate::nvapi_cache;
use crate::pathenv;
use crate::util::{self, Res};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Which CUDA driver generation the stressor targets. Mirrors the
/// `cuda11`/`cuda12` features of cli-stressor-rs, which are mutually
/// exclusive by compile_error!.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CudaMode {
    Cuda11,
    Cuda12,
    Off,
}

pub fn build(args: &BuildArgs) -> Res<()> {
    let result = if args.packages.is_empty() {
        build_tree(args)
    } else {
        build_packages(args)
    };
    // Convenience that only makes sense after a build that succeeded: put
    // target/release on the user PATH (idempotent, best-effort).
    if args.release {
        pathenv::ensure_release_on_user_path(&util::repo_root());
    }
    result?;
    if args.py_onefile {
        let result = py_onefile(&util::repo_root());
        // Registered even when the step fails: the jobs build independently,
        // so one dist directory can exist while the other job failed — a
        // successful TUI must not lose its PATH entry to a broken GUI. Only
        // what was actually built gets registered (see
        // ensure_onefile_on_user_path).
        pathenv::ensure_onefile_on_user_path(&util::repo_root());
        result?;
    }
    Ok(())
}

fn base(release: bool) -> Command {
    let mut command = Command::new("cargo");
    command.arg("build");
    if release {
        command.arg("--release");
        // Keep the release profile owned by Cargo.toml so xtask and direct
        // `cargo build --release` (also CI/release.yml) share one profile
        // hash; overriding codegen-units here made alternating entry points
        // rebuild the whole graph. A machine-specific override can still be
        // supplied via CARGO_PROFILE_RELEASE_CODEGEN_UNITS by the caller.
    }
    command
}

fn build_tree(args: &BuildArgs) -> Res<()> {
    let root = util::repo_root();
    let label = match args.cuda {
        CudaMode::Cuda12 => "cuda12 (default)",
        CudaMode::Cuda11 => "cuda11 (R470-era drivers)",
        CudaMode::Off => "skipped",
    };
    util::step(&format!("building workspace (CUDA stressor: {label})"));

    let mut tree = base(args.release);
    tree.arg("--workspace");
    for exclude in workspace_excludes(args.cuda) {
        tree.args(["--exclude", exclude]);
    }
    tree.args(tree_feature_args(args.cuda));
    nvapi_cache::run_guarded(&root, &mut tree)?;

    // cuda11/none need a second invocation because feature unification would
    // merge the mutually exclusive cudarc cuda-11040/cuda-12090 units inside
    // one build. Within that invocation the optimizer and the stressor agree
    // on one feature set per generation, so their tail is a single call.
    if let Some(tail_args) = tail_feature_args(args.cuda) {
        let mut tail = base(args.release);
        tail.arg("-p").arg("nvoc-auto-optimizer");
        tail.arg("-p").arg("cli-stressor-rs");
        tail.args(tail_args);
        nvapi_cache::run_guarded(&root, &mut tail)?;
    }
    Ok(())
}

fn build_packages(args: &BuildArgs) -> Res<()> {
    let root = util::repo_root();
    for (packages, feature_args) in package_groups(&args.packages, args.cuda) {
        let mut command = base(args.release);
        for package in packages {
            command.arg("-p").arg(package);
        }
        command.args(feature_args);
        nvapi_cache::run_guarded(&root, &mut command)?;
    }
    Ok(())
}

/// Feature arguments appended when building the CUDA stressor crate. Vulkan
/// and video are always on to match the `stressor-bundled` dependency edge,
/// release.yml, and the crate's own default features.
pub fn stressor_feature_args(cuda: CudaMode) -> Vec<&'static str> {
    match cuda {
        // cuda12 is no longer in the stressor's default features (the
        // cuda11/12/13 selectors are mutually exclusive), so the standalone
        // invocation passes it explicitly.
        CudaMode::Cuda12 => vec!["--features", "cuda12,vulkan,video"],
        CudaMode::Cuda11 => vec!["--no-default-features", "--features", "cuda11,vulkan,video"],
        CudaMode::Off => vec!["--no-default-features"],
    }
}

/// Whole-tree `--exclude` list for the requested CUDA mode. cuda12 keeps every
/// member in one invocation: the stressor's direct member selection (default
/// cuda12) and the optimizer's bundled activation unify to the same
/// {cuda12, vulkan, video} unit, so the workspace step builds the standalone
/// binary itself. cuda11/none must drop both CUDA crates or the workspace
/// selection's default cuda12 features would poison the tail's cuda11 units.
pub fn workspace_excludes(cuda: CudaMode) -> Vec<&'static str> {
    match cuda {
        CudaMode::Cuda12 => vec![],
        CudaMode::Cuda11 | CudaMode::Off => vec!["cli-stressor-rs", "nvoc-auto-optimizer"],
    }
}

/// Extra feature arguments for the workspace invocation. The bare `vulkan`
/// name is unambiguous (only the stressor declares it), so cargo applies it
/// there alone; without it the member-selected stressor binary would build
/// without the Vulkan backend the `stressor-bundled` edge always expects.
pub fn tree_feature_args(cuda: CudaMode) -> Vec<&'static str> {
    match cuda {
        CudaMode::Cuda12 => vec!["--features", "vulkan"],
        CudaMode::Cuda11 | CudaMode::Off => vec![],
    }
}

/// Feature arguments for the second invocation that builds the optimizer and
/// the stressor together in cuda11/none modes; `None` means cuda12, whose
/// workspace step already covers both. `--no-default-features` applies to
/// both selected packages and the bare `cuda11` name is unambiguous across
/// them (only the stressor declares it), so the stressor side still receives
/// exactly its {cuda11, vulkan} set — vulkan arrives via `stressor-bundled`.
pub fn tail_feature_args(cuda: CudaMode) -> Option<Vec<&'static str>> {
    match cuda {
        CudaMode::Cuda12 => None,
        CudaMode::Cuda11 => Some(vec![
            "--no-default-features",
            "--features",
            "stressor-bundled-cuda11,cuda11",
        ]),
        CudaMode::Off => Some(vec![
            "--no-default-features",
            "--features",
            "stressor-external",
        ]),
    }
}

/// Feature arguments for one explicitly-selected package; empty means default
/// features.
fn package_feature_args(package: &str, cuda: CudaMode) -> Vec<&'static str> {
    match package {
        "cli-stressor-rs" => stressor_feature_args(cuda),
        "nvoc-auto-optimizer" => optimizer_feature_args(cuda).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Folds explicitly-selected packages into one cargo invocation per feature
/// signature (first-seen order): same-signature packages share a single
/// build's parallelism instead of each paying a separate cargo start-up and
/// full graph re-scan. When the optimizer and the stressor are selected
/// together in cuda11/none modes they share the merged tree-tail signature.
fn package_groups<'a>(
    packages: &'a [String],
    cuda: CudaMode,
) -> Vec<(Vec<&'a str>, Vec<&'static str>)> {
    let pair_signature = if packages.iter().any(|p| p == "nvoc-auto-optimizer")
        && packages.iter().any(|p| p == "cli-stressor-rs")
    {
        tail_feature_args(cuda)
    } else {
        None
    };
    let mut groups: Vec<(Vec<&'a str>, Vec<&'static str>)> = Vec::new();
    for package in packages {
        let signature = if pair_signature.is_some()
            && matches!(package.as_str(), "nvoc-auto-optimizer" | "cli-stressor-rs")
        {
            pair_signature
                .clone()
                .expect("pair_signature is Some whenever it is read")
        } else {
            package_feature_args(package, cuda)
        };
        if let Some(group) = groups
            .iter_mut()
            .find(|(_, existing)| *existing == signature)
        {
            group.0.push(package.as_str());
        } else {
            groups.push((vec![package.as_str()], signature));
        }
    }
    groups
}

/// Feature arguments for auto-optimizer when its default features do not
/// apply; `None` means the default feature set (bundled cuda12) already covers
/// the mode.
pub fn optimizer_feature_args(cuda: CudaMode) -> Option<Vec<&'static str>> {
    match cuda {
        CudaMode::Cuda12 => None,
        CudaMode::Cuda11 => Some(vec![
            "--no-default-features",
            "--features",
            "stressor-bundled-cuda11",
        ]),
        CudaMode::Off => Some(vec![
            "--no-default-features",
            "--features",
            "stressor-external",
        ]),
    }
}

/// One PyInstaller onefile job, mirroring release.yml exactly: a `uv sync`
/// with the component's dependency group followed by `uv run … pyinstaller`
/// against its spec. Both jobs run concurrently; interleaving their live
/// output would be unreadable, so each job writes to its own log file under
/// target/xtask/ and the tail is printed only on failure.
#[derive(Debug, Clone, Copy)]
struct PyJob {
    label: &'static str,
    dir: &'static str,
    group: &'static str,
    spec: &'static str,
    /// Artifact name from the spec (`name=`), without the platform suffix.
    exe: &'static str,
}

const PY_JOBS: [PyJob; 2] = [
    PyJob {
        label: "tui",
        dir: "tui",
        group: "dev",
        spec: "nvoc_tui.spec",
        exe: "nvoc-tui",
    },
    PyJob {
        label: "gui",
        dir: "gui",
        group: "build",
        spec: "nvoc_gui.spec",
        exe: "NVOC-GUI",
    },
];

impl PyJob {
    fn cwd(&self, root: &Path) -> PathBuf {
        root.join(self.dir)
    }

    fn log_path(&self, root: &Path) -> PathBuf {
        root.join("target")
            .join("xtask")
            .join(format!("pyinstaller-{}.log", self.label))
    }

    fn dist_exe(&self, root: &Path) -> PathBuf {
        let name = if cfg!(windows) {
            format!("{}.exe", self.exe)
        } else {
            self.exe.to_string()
        };
        self.cwd(root).join("dist").join(name)
    }

    /// Runs `uv sync` then `uv run … pyinstaller`, both with stdout+stderr
    /// redirected to the job log. Returns the dist artifact path on success.
    fn run(&self, root: &Path) -> Res<PathBuf> {
        let cwd = self.cwd(root);
        let log_path = self.log_path(root);
        if let Some(parent) = log_path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!("py-onefile: could not create {}: {error}", parent.display())
            })?;
        }
        for (index, mut command) in [self.sync_command(&cwd), self.pyinstaller_command(&cwd)]
            .into_iter()
            .enumerate()
        {
            let shown = util::display(&command);
            // First command truncates, later commands append: the pyinstaller
            // step must not wipe the uv sync output above it — that output is
            // the only record of WHICH pynvoc wheel got frozen into the exe.
            let log = std::fs::OpenOptions::new()
                .write(true)
                .append(index > 0)
                .truncate(index == 0)
                .create(true)
                .open(&log_path)
                .map_err(|error| {
                    format!("py-onefile: could not open {}: {error}", log_path.display())
                })?;
            command.stdout(Stdio::from(log));
            // Share the same file via a fresh handle so both stdout and stderr
            // land in the log without needing a pipe drain thread.
            let stderr_handle = std::fs::OpenOptions::new()
                .append(true)
                .open(&log_path)
                .ok()
                .map(Stdio::from);
            if let Some(handle) = stderr_handle {
                command.stderr(handle);
            }
            let status = command
                .status()
                .map_err(|error| format!("failed to spawn `{shown}`: {error}"))?;
            if !status.success() {
                return Err(format!(
                    "pyinstaller [{label}] step `{shown}` exited with {status}; log: {log}",
                    label = self.label,
                    log = log_path.display()
                ));
            }
        }
        Ok(self.dist_exe(root))
    }

    fn sync_command(&self, cwd: &Path) -> Command {
        let mut command = crate::util::uv_command();
        command
            .args(["sync", "--locked", "--group", self.group, "--no-config"])
            .arg("--no-editable")
            // --no-editable installs pynvoc from uv's built-wheel cache, whose
            // key is the nvoc-python DIRECTORY mtime + version — edits under
            // python/ or src/ never invalidate it, so a stale wheel (old
            // wrapper without newly wrapped functions) shadows the editable
            // .pth and gets frozen into the executables. Refresh forces a
            // rebuild from the current tree every onefile build.
            .args(["--refresh-package", "pynvoc"])
            .current_dir(cwd);
        command
    }

    fn pyinstaller_command(&self, cwd: &Path) -> Command {
        let mut command = crate::util::uv_command();
        command
            .args(["run", "--locked", "--group", self.group, "--no-config"])
            .arg("--no-editable")
            .args(["pyinstaller", "--clean", "--noconfirm"])
            .arg(self.spec)
            .current_dir(cwd);
        command
    }
}

/// Packages the GUI and the TUI into onefile executables concurrently. The
/// first failing job aborts the step with its log tail; successful artifacts
/// are reported with their dist paths.
fn py_onefile(root: &Path) -> Res<()> {
    // Both specs bundle the pynvoc native extension, so it must be installed
    // into the uv environment before pyinstaller freezes it. Shared with
    // doctor::setup (and release.yml) through util::maturin_develop.
    util::step("pyinstaller prerequisite: pynvoc (maturin develop --release)");
    let mut maturin = util::maturin_develop(root, true, None);
    util::run(&mut maturin)?;

    util::step("pyinstaller: onefile GUI + TUI (concurrent)");
    let mut handles = Vec::new();
    for job in PY_JOBS {
        let root = root.to_path_buf();
        handles.push((job, std::thread::spawn(move || job.run(&root))));
    }
    let mut failure: Option<String> = None;
    for (job, handle) in handles {
        match handle.join() {
            Ok(Ok(dist)) => println!("  [{}] onefile artifact: {}", job.label, dist.display()),
            Ok(Err(message)) => {
                let tail = log_tail(&job.log_path(root));
                let mut message = if tail.is_empty() {
                    message
                } else {
                    format!("{message}\n--- {} log tail ---\n{tail}", job.label)
                };
                // The advice rides in the failure message so it lands next to
                // the log tail the user is already reading.
                if let Some(hint) = failure_hint(&tail) {
                    message.push_str("\n         hint: ");
                    message.push_str(hint);
                }
                failure = failure.or(Some(message));
            }
            Err(_) => {
                failure = failure.or(Some(format!("pyinstaller [{}] worker panicked", job.label)));
            }
        }
    }
    match failure {
        Some(message) => Err(message),
        None => Ok(()),
    }
}

/// Last few lines of a job log, for pointing at the actual pyinstaller error.
fn log_tail(path: &Path) -> String {
    let content = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(30);
    lines[start..].join("\n")
}

/// Maps recognizable pyinstaller log signatures to actionable advice, so a
/// failed onefile job points at the fix instead of only at a log tail. First
/// match wins; pure so tests can feed samples.
fn failure_hint(tail: &str) -> Option<&'static str> {
    if tail.contains("No module named '_tkinter'") {
        // The GUI spec imports customtkinter at build time, which needs the
        // `_tkinter` extension a source-built python never compiled. The
        // distro's tkinter package only serves the distro interpreter, so
        // `apt install python3-tk` reports "already installed" while the
        // build keeps failing.
        Some(
            "the frozen environment's python lacks the _tkinter extension; the distro's \
             python3-tk package only fixes the distro interpreter. Run `cargo xtask setup` \
             first (it rebuilds the environment on uv's Tcl/Tk-bundled python \
             automatically), then rebuild",
        )
    } else if tail.contains("Python shared library") && tail.contains("was not found") {
        // Debian/Ubuntu ship the interpreter without the shared libpython that
        // PyInstaller needs for the embedded interpreter; the split package is
        // named after the interpreter's minor version (e.g. libpython3.13).
        Some(
            "the environment's Python lacks the shared libpython PyInstaller needs; on \
             Debian/Ubuntu install the matching `libpython3.<minor>` package (see the log \
             line above, e.g. `apt install libpython3.13`), or switch the environment to \
             uv's bundled Python (`uv python install <version> && uv venv --clear \
             --python <version>`, then re-run `cargo xtask setup`)",
        )
    } else if tail.contains("ModuleNotFoundError") {
        Some(
            "a dependency is missing from the uv environment; re-run `cargo xtask setup` \
             to rebuild the environments, then rebuild",
        )
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::CudaMode;

    #[test]
    fn py_jobs_run_in_their_component_directory() {
        let root = std::path::Path::new("/repo");
        for job in super::PY_JOBS {
            assert_eq!(job.cwd(root), root.join(job.dir));
            let cwd = job.cwd(root);
            for command in [job.sync_command(&cwd), job.pyinstaller_command(&cwd)] {
                assert_eq!(
                    command.get_current_dir(),
                    Some(job.cwd(root).as_path()),
                    "[{}] uv must run inside {}/",
                    job.label,
                    job.dir
                );
                assert!(
                    command.get_program().eq_ignore_ascii_case("uv"),
                    "[{}] must invoke uv directly",
                    job.label
                );
            }
        }
    }

    #[test]
    fn pyinstaller_log_signatures_map_to_hints() {
        let hint = super::failure_hint("ModuleNotFoundError: No module named '_tkinter'")
            .expect("tkinter signature recognized");
        assert!(hint.contains("python3-tk"));
        assert!(hint.contains("cargo xtask setup"));
        // Any other missing module falls back to the generic environment fix.
        let hint = super::failure_hint("ModuleNotFoundError: No module named 'customtkinter'")
            .expect("missing module recognized");
        assert!(hint.contains("cargo xtask setup"));
        let hint = super::failure_hint(
            "ERROR: Python shared library ('libpython3.13.so.1.0') was not found!",
        )
        .expect("missing shared library recognized");
        assert!(hint.contains("libpython3.13"));
        assert_eq!(super::failure_hint("linker crashed; core dumped"), None);
    }

    #[test]
    fn stressor_features_mirror_the_dependency_edge() {
        // `stressor-bundled` pulls cli-stressor-rs/{cuda,vulkan,video}; the
        // standalone invocations must request the same set, with the CUDA
        // generation named explicitly since it left the default features.
        assert_eq!(
            super::stressor_feature_args(CudaMode::Cuda12),
            vec!["--features", "cuda12,vulkan,video"]
        );
        assert_eq!(
            super::stressor_feature_args(CudaMode::Cuda11),
            vec!["--no-default-features", "--features", "cuda11,vulkan,video"]
        );
        assert_eq!(
            super::stressor_feature_args(CudaMode::Off),
            vec!["--no-default-features"]
        );
    }

    #[test]
    fn only_cuda12_uses_default_optimizer_features() {
        assert_eq!(super::optimizer_feature_args(CudaMode::Cuda12), None);
        assert!(super::optimizer_feature_args(CudaMode::Cuda11).is_some());
        assert!(super::optimizer_feature_args(CudaMode::Off).is_some());
    }

    #[test]
    fn cuda12_builds_everything_in_one_invocation() {
        assert!(super::workspace_excludes(CudaMode::Cuda12).is_empty());
        assert_eq!(
            super::tree_feature_args(CudaMode::Cuda12),
            vec!["--features", "vulkan"]
        );
        assert_eq!(super::tail_feature_args(CudaMode::Cuda12), None);
    }

    #[test]
    fn cuda11_and_none_split_into_workspace_plus_merged_tail() {
        for mode in [CudaMode::Cuda11, CudaMode::Off] {
            let excludes = super::workspace_excludes(mode);
            assert!(excludes.contains(&"cli-stressor-rs"), "{mode:?}");
            assert!(excludes.contains(&"nvoc-auto-optimizer"), "{mode:?}");
            assert!(super::tree_feature_args(mode).is_empty(), "{mode:?}");
            let tail = super::tail_feature_args(mode).expect("tail invocation required");
            assert_eq!(tail.first(), Some(&"--no-default-features"), "{mode:?}");
        }
        assert_eq!(
            super::tail_feature_args(CudaMode::Cuda11),
            Some(vec![
                "--no-default-features",
                "--features",
                "stressor-bundled-cuda11,cuda11"
            ])
        );
        assert_eq!(
            super::tail_feature_args(CudaMode::Off),
            Some(vec![
                "--no-default-features",
                "--features",
                "stressor-external"
            ])
        );
    }

    #[test]
    fn cuda12_default_feature_packages_share_one_invocation() {
        let packages = ["nvoc-cli", "nvoc-auto-optimizer", "nvoc-srv"]
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let groups = super::package_groups(&packages, CudaMode::Cuda12);
        assert_eq!(groups.len(), 1);
        assert_eq!(
            groups[0].0,
            vec!["nvoc-cli", "nvoc-auto-optimizer", "nvoc-srv"]
        );
        assert!(groups[0].1.is_empty());
    }

    #[test]
    fn cuda11_optimizer_stressor_pair_shares_the_tail_signature() {
        let packages = ["nvoc-auto-optimizer", "cli-stressor-rs"]
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let groups = super::package_groups(&packages, CudaMode::Cuda11);
        assert_eq!(groups.len(), 1);
        assert_eq!(
            groups[0].1,
            super::tail_feature_args(CudaMode::Cuda11).unwrap()
        );
    }

    #[test]
    fn cuda11_lone_stressor_keeps_its_own_signature() {
        let packages = vec!["cli-stressor-rs".to_string()];
        let groups = super::package_groups(&packages, CudaMode::Cuda11);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1, super::stressor_feature_args(CudaMode::Cuda11));
    }
}
