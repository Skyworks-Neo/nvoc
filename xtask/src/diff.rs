//! Diff-driven test-tier selection for the local CI gate.
//!
//! `.github/workflows/ci.yml` opens with a paths-filter job that skips
//! component jobs untouched by the PR, but locally `cargo xtask ci` used to
//! run every suite unconditionally — paying the Tk-flaky-on-Windows GUI tier
//! even for stressor-only branches. On a feature branch the default now maps
//! the working-tree diff against the merge-base with `origin/main` to a tier
//! plan using the same component table as ci.yml; shared surfaces (workspace
//! Cargo files, the xtask itself, the CI definition, the Python lockfiles)
//! force the full plan, and `--full` always overrides. `--diff <ref>` pins
//! the base explicitly.

use crate::util;
use std::path::Path;
use std::process::Command;

/// Which suites the gate will run this invocation.
#[derive(Debug)]
pub struct TestPlan {
    pub cargo_crates: Vec<&'static str>,
    pub pytest_tui: bool,
    pub pytest_gui: bool,
    pub pytest_nvoc_python: bool,
}

impl TestPlan {
    fn full() -> Self {
        Self {
            // The stressor stub suite (--no-default-features, no GPU
            // footprint) was historically absent from the safe tier: diff
            // mode exists precisely so a stressor-only branch exercises the
            // crate it touched, so it belongs in the full plan too.
            cargo_crates: vec![
                "nvoc-core",
                "nvoc-cli",
                "nvoc-srv",
                "nvoc-autostart",
                "pynvoc",
                "nvoc-auto-optimizer",
                "cli-stressor-rs",
            ],
            pytest_tui: true,
            pytest_gui: true,
            pytest_nvoc_python: true,
        }
    }

    fn empty() -> Self {
        Self {
            cargo_crates: Vec::new(),
            pytest_tui: false,
            pytest_gui: false,
            pytest_nvoc_python: false,
        }
    }
}

/// One component of the ci.yml filter table: display name, file globs that
/// touch it, and what the tier runs (rust crates / pytest suites).
struct Component {
    name: &'static str,
    globs: &'static [&'static str],
    crates: &'static [&'static str],
    pytest: &'static [&'static str],
}

/// Mirrors the `changes` job in .github/workflows/ci.yml (minus the `_base`
/// entries, which live in [`FORCE_FULL_GLOBS`]).
const COMPONENTS: &[Component] = &[
    Component {
        name: "nvoc-core",
        globs: &["core/"],
        crates: &["nvoc-core"],
        pytest: &[],
    },
    Component {
        name: "nvoc-cli",
        globs: &["cli/", "cli-common/"],
        crates: &["nvoc-cli"],
        pytest: &[],
    },
    Component {
        name: "nvoc-srv",
        globs: &["srv/"],
        crates: &["nvoc-srv"],
        pytest: &[],
    },
    Component {
        // Uses cli-common's elevation probe.
        name: "nvoc-autostart",
        globs: &["autostart/", "cli-common/"],
        crates: &["nvoc-autostart"],
        pytest: &[],
    },
    Component {
        name: "nvoc-python",
        globs: &["nvoc-python/"],
        crates: &["pynvoc"],
        pytest: &["nvoc-python/tests/"],
    },
    Component {
        name: "auto-optimizer",
        globs: &["auto-optimizer/"],
        crates: &["nvoc-auto-optimizer"],
        pytest: &[],
    },
    Component {
        // cli-common is a workspace dependency of the stressor crate.
        name: "cli-stressor-rs",
        globs: &["cli-stressor-rs/", "cli-common/"],
        crates: &["cli-stressor-rs"],
        pytest: &[],
    },
    Component {
        name: "tui",
        globs: &["tui/"],
        crates: &[],
        pytest: &["tui/tests/"],
    },
    Component {
        name: "gui",
        globs: &["gui/"],
        crates: &[],
        pytest: &["gui/tests/"],
    },
];

/// Shared surfaces: any hit forces the full plan (a workspace-wide Cargo
/// change, the gate itself, or a lockfile affects everything).
const FORCE_FULL_GLOBS: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "rustfmt.toml",
    ".cargo/",
    "nvapi-rs/",
    "xtask/",
    ".github/workflows/",
    "pyproject.toml",
    "uv.lock",
];

fn matches(path: &str, glob: &str) -> bool {
    if glob.ends_with('/') {
        path.starts_with(glob)
    } else {
        path == glob
    }
}

fn git_output(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Diff the working tree (committed + staged + unstaged) against the merge
/// base with `base`, plus untracked files.
fn changed_files(root: &Path, base: &str) -> Option<(String, Vec<String>)> {
    let merge_base = git_output(root, &["merge-base", "HEAD", base])?
        .trim()
        .to_string();
    let mut files = git_output(root, &["diff", "--name-only", &merge_base])?
        .lines()
        .map(str::to_string)
        .collect::<Vec<_>>();
    if let Some(untracked) = git_output(root, &["ls-files", "--others", "--exclude-standard"]) {
        files.extend(untracked.lines().map(str::to_string));
    }
    files.sort();
    files.dedup();
    Some((merge_base, files))
}

fn default_base(root: &Path) -> Option<String> {
    for candidate in ["origin/main", "main"] {
        if git_output(root, &["rev-parse", "--verify", "--quiet", candidate])
            .is_some_and(|sha| !sha.trim().is_empty())
        {
            return Some(candidate.to_string());
        }
    }
    None
}

/// Resolve the tier plan for this invocation and print it.
pub fn resolve(force_full: bool, explicit_base: Option<&str>) -> TestPlan {
    if force_full {
        util::step("diff: --full forces every tier");
        return TestPlan::full();
    }
    let root = util::repo_root();
    let base = explicit_base
        .map(str::to_string)
        .or_else(|| default_base(&root));
    let Some(base) = base else {
        util::step("diff: no git base found; running the full plan");
        return TestPlan::full();
    };
    let Some((merge_base, files)) = changed_files(&root, &base) else {
        util::step("diff: git diff failed; running the full plan");
        return TestPlan::full();
    };
    if files
        .iter()
        .any(|f| FORCE_FULL_GLOBS.iter().any(|g| matches(f, g)))
    {
        util::step(&format!(
            "diff: shared surface changed vs {base} (@{}); full plan",
            &merge_base[..7.min(merge_base.len())]
        ));
        return TestPlan::full();
    }
    let mut plan = TestPlan::empty();
    let mut touched: Vec<&'static str> = Vec::new();
    for component in COMPONENTS {
        if files
            .iter()
            .any(|f| component.globs.iter().any(|g| matches(f, g)))
        {
            touched.push(component.name);
            plan.cargo_crates.extend_from_slice(component.crates);
            plan.pytest_tui |= component.pytest.contains(&"tui/tests/");
            plan.pytest_gui |= component.pytest.contains(&"gui/tests/");
            plan.pytest_nvoc_python |= component.pytest.contains(&"nvoc-python/tests/");
        }
    }
    if touched.is_empty() {
        util::step(&format!(
            "diff: no component changes vs {base} (@{}); gates only",
            &merge_base[..7.min(merge_base.len())]
        ));
        return plan;
    }
    let pytest_parts = [
        plan.pytest_tui.then_some("tui"),
        plan.pytest_gui.then_some("gui"),
        plan.pytest_nvoc_python.then_some("nvoc-python"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let tiers = if pytest_parts.is_empty() {
        format!("cargo [{}]", plan.cargo_crates.join(", "))
    } else {
        format!(
            "cargo [{}] + pytest [{}]",
            plan.cargo_crates.join(", "),
            pytest_parts
        )
    };
    util::step(&format!(
        "diff: {} vs {base} (@{}) → {} (--full to force every tier)",
        touched.join(", "),
        &merge_base[..7.min(merge_base.len())],
        tiers
    ));
    plan
}
