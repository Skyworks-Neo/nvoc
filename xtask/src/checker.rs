//! `cargo xtask check`: the local mirror of the ci.yml lint gates, plus the
//! `ci --fmt` auto-fix pass that force-applies formatting and machine
//! applicable lint suggestions before the gate re-runs.

use crate::nvapi_cache;
use crate::util::{self, Res};
use std::process::Command;

/// Auto-apply every compliance fix the toolchain can make on its own:
/// rustfmt, clippy's machine-applicable suggestions, ruff format and ruff's
/// fixable lint violations. Verification is deliberately NOT part of this
/// pass — the caller re-runs [`check`] afterwards, which still fails on
/// anything the fixers could not resolve.
pub fn fix_all() -> Res<()> {
    let root = util::repo_root();

    util::step("auto-fix: rustfmt (cargo fmt --all)");
    let mut fmt = Command::new("cargo");
    fmt.args(["fmt", "--all"]).current_dir(&root);
    util::run(&mut fmt)?;

    // clippy --fix cannot run under -D warnings (the gate would abort before
    // applying suggestions); the plain run only emits fixable suggestions.
    // --allow-dirty is required because development trees are rarely clean.
    util::step("auto-fix: clippy --fix (workspace, CUDA stressor excluded)");
    let mut clippy = Command::new("cargo");
    clippy
        .args([
            "clippy",
            "--workspace",
            "--exclude",
            "cli-stressor-rs",
            "--all-targets",
            "--fix",
            "--allow-dirty",
        ])
        .current_dir(&root);
    nvapi_cache::run_guarded(&root, &mut clippy)?;

    util::step("auto-fix: clippy --fix (cli-stressor-rs, no default features)");
    let mut stressor = Command::new("cargo");
    stressor
        .args([
            "clippy",
            "-p",
            "cli-stressor-rs",
            "--all-targets",
            "--no-default-features",
            "--fix",
            "--allow-dirty",
        ])
        .current_dir(&root);
    nvapi_cache::run_guarded(&root, &mut stressor)?;

    let excludes = ruff_exclude_args(&root);
    util::step("auto-fix: ruff format (.)");
    let mut format = util::uv_run(&root, "nvoc-tui", &["ruff", "format", "."]);
    format.args(&excludes);
    util::run(&mut format)?;

    util::step("auto-fix: ruff check --fix (.)");
    let mut lint = util::uv_run(&root, "nvoc-tui", &["ruff", "check", ".", "--fix"]);
    lint.args(&excludes);
    util::run(&mut lint)
}

pub fn check() -> Res<()> {
    let root = util::repo_root();

    util::step("rustfmt (cargo fmt --all -- --check)");
    let mut fmt = Command::new("cargo");
    fmt.args(["fmt", "--all", "--", "--check"])
        .current_dir(&root);
    util::run(&mut fmt)?;

    util::step("clippy: workspace (CUDA stressor excluded)");
    let mut clippy = Command::new("cargo");
    clippy
        .args([
            "clippy",
            "--workspace",
            "--exclude",
            "cli-stressor-rs",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ])
        .current_dir(&root);
    nvapi_cache::run_guarded(&root, &mut clippy)?;

    cross_clippy_mirror(&root)?;
    link_attr_audit(&root)?;

    util::step("clippy: cli-stressor-rs (no default features)");
    let mut stressor = Command::new("cargo");
    stressor
        .args([
            "clippy",
            "-p",
            "cli-stressor-rs",
            "--all-targets",
            "--no-default-features",
            "--",
            "-D",
            "warnings",
        ])
        .current_dir(&root);
    nvapi_cache::run_guarded(&root, &mut stressor)?;

    util::step("cross-check: release Rust packages (aarch64-linux, where c_char = u8)");
    cross_check_arm64_release(&root)?;

    util::step("ruff format (.)");
    let excludes = ruff_exclude_args(&root);
    if !excludes.is_empty() {
        let skipped: Vec<&String> = excludes.iter().skip(1).step_by(2).collect();
        println!(
            "  local-only paths invisible to CI are excluded: {}",
            skipped
                .iter()
                .map(|path| path.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let mut format = util::uv_run(&root, "nvoc-tui", &["ruff", "format", ".", "--check"]);
    format.args(&excludes);
    util::run(&mut format)?;

    util::step("ruff check (.)");
    let mut lint = util::uv_run(&root, "nvoc-tui", &["ruff", "check", "."]);
    lint.args(&excludes);
    util::run(&mut lint)
}

/// Link-attribute audit: every `#[link(name = "...")]` naming a Windows
/// system library must sit under a cfg gate that strips it on non-Windows
/// targets. The 2026-11-29 Linux link failure (`-lkernel32` in nvoc-srv /
/// nvoc-auto-optimizer / lib_native.so) was an ungated extern block inside
/// nvapi-rs — the cross-target clippy mirror typechecks cfg-stripped code
/// but never links, so only this source-level audit catches the class.
///
/// Mechanism: line-walk per file with a brace-depth stack of "windows
/// gated" flags. A `#[cfg(...windows/msvc...)]` line arms a pending gate
/// consumed by the next `{` (fn/mod/extern body or inline block); any
/// `#[link(name = ...)]` for a Windows system library outside a gated
/// region (and not carrying its own adjacent cfg gate) is a violation.
/// Raw coverage is every workspace `.rs` outside `target/` and `.git/`
/// (tests included — `cargo test` on Linux compiles them too). Known
/// limitation (2026-11-29): the brace tracker can desync on pathological
/// source and produce a false NEGATIVE (thermal_channel_probe.rs slipped
/// one run before the file-level `#![cfg(windows)]` fix) — file-level
/// gates are the preferred fix shape precisely because the audit short-
/// circuits on them.
pub fn link_attr_audit(root: &std::path::Path) -> Res<()> {
    util::step("link-attr audit (windows system libs must be cfg-gated)");
    const WINDOWS_LIBS: &[&str] = &[
        "kernel32", "user32", "advapi32", "ntdll", "gdi32", "shell32", "ws2_32", "winmm",
        "setupapi", "d3d11", "d3d12", "dxgi", "dxguid", "cfgmgr32", "ole32", "oleaut32",
        "wintrust", "crypt32", "psapi", "powrprof", "userenv", "dbghelp", "winusb", "hid",
        "winhttp", "iphlpapi", "comdlg32", "shlwapi", "secur32", "netapi32",
    ];
    let mut files = 0usize;
    let mut violations: Vec<String> = Vec::new();
    let mut queue = vec![root.to_path_buf()];
    while let Some(dir) = queue.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
                continue;
            };
            if path.is_dir() {
                if name != "target" && name != ".git" {
                    queue.push(path);
                }
                continue;
            }
            if !name.ends_with(".rs") {
                continue;
            }
            files += 1;
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            audit_file(&path, &source, WINDOWS_LIBS, &mut violations);
        }
    }
    if violations.is_empty() {
        println!("  {files} files audited, every windows link attr gated");
        return Ok(());
    }
    for v in &violations {
        println!("  VIOLATION: {v}");
    }
    Err(format!(
        "link-attr audit: {} ungated windows link attribute(s) — wrap the owning item in \
         #[cfg(windows)] (or add a cfg(not(windows)) stub); cross-target clippy typechecks \
         but never links, so this audit is the only gate for the class",
        violations.len()
    ))
}

/// 单文件审计：返回违规列表。
fn audit_file(path: &std::path::Path, source: &str, libs: &[&str], violations: &mut Vec<String>) {
    // 文件级 `#![cfg(...windows...)]` 内属性 = 整文件门控（直接放行）。
    for (idx, raw_line) in source.lines().enumerate() {
        if idx > 40 {
            break;
        }
        let line = raw_line.trim_start();
        if line.starts_with("#![cfg(") && (line.contains("windows") || line.contains("msvc")) {
            return;
        }
        if !line.starts_with("//!") && !line.starts_with("//") && !line.is_empty() {
            break;
        }
    }
    let stripped_source = strip_non_code_file(source);
    let mut gated_stack: Vec<bool> = vec![false];
    let mut pending_gated = false;
    let mut prev_line_cfg_windows = false;
    for (idx, raw_line) in stripped_source.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim_start();
        let line_cfg_windows =
            line.starts_with("#[cfg(") && (line.contains("windows") || line.contains("msvc"));

        // link 属性判定：栈顶门控 / 同行自带 cfg / 紧邻上一行 cfg。
        let linked_lib = windows_link_lib(line, libs);
        if let Some(lib) = linked_lib {
            let gated = *gated_stack.last().unwrap_or(&false)
                || line_cfg_windows
                || (prev_line_cfg_windows && line.starts_with("#[link("));
            if !gated {
                violations.push(format!(
                    "{}:{line_no}: #[link(name = \"{lib}\")] is not cfg-gated for windows \
                     (non-Windows links pull -l{lib} and fail)",
                    path.display()
                ));
            }
        }

        // 花括号推进：cfg 行武装 pending，下一个 `{` 消费之。
        let mut opened = false;
        for ch in line.chars() {
            match ch {
                '{' => {
                    gated_stack.push(pending_gated || *gated_stack.last().unwrap_or(&false));
                    opened = true;
                }
                '}' if gated_stack.len() > 1 => {
                    gated_stack.pop();
                }
                _ => {}
            }
        }
        pending_gated = line_cfg_windows && !opened;
        prev_line_cfg_windows = line_cfg_windows;
    }
}

/// 整文件代码剥离：移除字符串/原始字符串/字符字面量/行与块注释，保留
/// 行结构与代码骨架。字符字面量用 lookahead 判定（`'a'`/`'\n'`），泛型
/// 生命周期 `'a` 不误判；原始字符串按 `r#*"..."#*` 终结符跳过；块注释
/// 计嵌套。行内容以空格替换、换行保留——行号对齐审计无偏移。
fn strip_non_code_file(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let b: Vec<char> = source.chars().collect();
    let mut i = 0usize;
    let mut in_line_comment = false;
    let mut in_block_comment = 0usize;
    while i < b.len() {
        let ch = b[i];
        if in_line_comment {
            if ch == '\n' {
                in_line_comment = false;
                out.push(ch);
            }
            i += 1;
            continue;
        }
        if in_block_comment > 0 {
            if ch == '/' && i + 1 < b.len() && b[i + 1] == '*' {
                in_block_comment += 1;
                i += 2;
                continue;
            }
            if ch == '*' && i + 1 < b.len() && b[i + 1] == '/' {
                in_block_comment -= 1;
                i += 2;
                continue;
            }
            if ch == '\n' {
                out.push(ch);
            }
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < b.len() && b[i + 1] == '/' {
            in_line_comment = true;
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < b.len() && b[i + 1] == '*' {
            in_block_comment = 1;
            i += 2;
            continue;
        }
        if ch == 'r' && i + 1 < b.len() && (b[i + 1] == '"' || b[i + 1] == '#') {
            // 原始字符串：r 或 r#..# 前缀，终结符为对称 "#...
            let mut hashes = 0usize;
            let mut j = i + 1;
            while j < b.len() && b[j] == '#' {
                hashes += 1;
                j += 1;
            }
            if j < b.len() && b[j] == '"' {
                j += 1;
                let term: String = std::iter::once('"')
                    .chain(std::iter::repeat_n('#', hashes))
                    .collect();
                let mut k = j;
                while k + term.len() <= b.len() {
                    if b[k..k + term.len()].iter().collect::<String>() == term {
                        break;
                    }
                    if b[k] == '\n' {
                        out.push('\n');
                    }
                    k += 1;
                }
                for _ in 0..(k + term.len() - j) {
                    out.push(' ');
                }
                i = (k + term.len()).min(b.len());
                continue;
            }
        }
        if ch == '"' {
            out.push(' ');
            i += 1;
            while i < b.len() {
                if b[i] == '\\' {
                    // 转义：\x__ 跳 4、\u{...} 跳到 '}'，其余（\n \t \\ \' \" \0）
                    // 跳 2——统一 +3 会吞掉字符串收尾引号导致深度失同步
                    if i + 1 < b.len() && b[i + 1] == 'x' {
                        i += 4;
                        continue;
                    }
                    if i + 1 < b.len() && b[i + 1] == 'u' {
                        let mut k = i + 2;
                        while k < b.len() && b[k] != '}' {
                            k += 1;
                        }
                        i = k + 1;
                        continue;
                    }
                    i += 2;
                    continue;
                }
                if b[i] == '"' {
                    break;
                }
                if b[i] == '\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if ch == '\'' {
            // 字符字面量 lookahead：'\.' 或 'x'（3 长度闭合）才算，生命周期排除
            let is_char = (i + 2 < b.len() && b[i + 1] != '\\' && b[i + 2] == '\'')
                || (i + 3 < b.len() && b[i + 1] == '\\' && b[i + 3] == '\'');
            if is_char {
                for _ in 0..3 {
                    out.push(' ');
                }
                i += 3;
                continue;
            }
            out.push(ch);
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// 行内是否为 windows 系统库的 link 属性，返回库名。
fn windows_link_lib<'a>(line: &'a str, libs: &[&'a str]) -> Option<&'a str> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with("#[link(") {
        return None;
    }
    let lowered = trimmed.to_ascii_lowercase();
    libs.iter()
        .find(|lib| {
            lowered.contains(&format!("name = \"{lib}\""))
                || lowered.contains(&format!("name=\"{lib}\""))
        })
        .copied()
}

/// Re-runs the CI clippy shape against the platform this host is NOT, so
/// `#[cfg(...)]`-gated code compiles in the gate instead of silently
/// vanishing: platform-skewed imports and dead items pass the host clippy
/// yet fail `-D warnings` on the other platform's CI job (xtask's own
/// doctor.rs unused `PathBuf`, core's dead non-Windows stub — both caught
/// here). Windows hosts mirror the ubuntu job (`x86_64-unknown-linux-gnu`);
/// Linux hosts mirror the Windows jobs (`x86_64-pc-windows-msvc` — a
/// workspace-wide superset of ci.yml's auto-optimizer/srv Windows runs);
/// hosts with no CI platform (macOS) mirror nothing. Static checks only —
/// cross-compiled test binaries cannot execute locally, so behavioral
/// platform gaps still belong to CI. The target's rust-std is installed on
/// first use.
fn cross_clippy_mirror(root: &std::path::Path) -> Res<()> {
    let target = match std::env::consts::OS {
        "windows" => "x86_64-unknown-linux-gnu",
        "linux" => "x86_64-pc-windows-msvc",
        _ => return Ok(()),
    };

    util::step(&format!("clippy: cross-target mirror ({target})"));
    let installed = util::capture(util::rustup_command().args(["target", "list", "--installed"]))?
        .lines()
        .any(|line| line.trim() == target);
    if !installed {
        let mut add = util::rustup_command();
        add.args(["target", "add", target]);
        util::run(&mut add)?;
    }

    let mut clippy = Command::new("cargo");
    clippy
        .args([
            "clippy",
            "--workspace",
            "--exclude",
            "cli-stressor-rs",
            "--all-targets",
            "--target",
            target,
            "--",
            "-D",
            "warnings",
        ])
        .current_dir(root);
    nvapi_cache::run_guarded(root, &mut clippy)
}

/// Cross-checks every crate the release matrix natively compiles for
/// aarch64-linux — the one release target where `core::ffi::c_char` is `u8`
/// rather than `i8`: the release.yml Rust build line (nvoc-cli /
/// nvoc-auto-optimizer / cli-stressor-rs) plus pynvoc, which the
/// GUI/TUI onefile jobs compile through maturin. A c_char-skewed buffer
/// (e.g. `[i8]` passed to cudarc's `*mut c_char` APIs) passes every host
/// gate and only explodes in the arm64 release cell (E0308, the failed
/// 0.2.0-alpha.2 release attempt's linux-arm64 build). The workspace is
/// deliberately NOT
/// checked wholesale: nvoc-srv is Windows-only and would false-fail.
/// Check-only — no cross linker and no CUDA toolkit are needed; the
/// target's rust-std is installed on first use, mirroring
/// [`cross_clippy_mirror`].
fn cross_check_arm64_release(root: &std::path::Path) -> Res<()> {
    const TARGET: &str = "aarch64-unknown-linux-gnu";

    let installed = util::capture(util::rustup_command().args(["target", "list", "--installed"]))?
        .lines()
        .any(|line| line.trim() == TARGET);
    if !installed {
        let mut add = util::rustup_command();
        add.args(["target", "add", TARGET]);
        util::run(&mut add)?;
    }

    let mut check = Command::new("cargo");
    check
        .args([
            "check",
            "-p",
            "nvoc-vbios",
            "-p",
            "nvoc-cli",
            "-p",
            "nvoc-auto-optimizer",
            "-p",
            "cli-stressor-rs",
            "-p",
            "pynvoc",
            "--features",
            "cuda12,vulkan",
            "--target",
            TARGET,
        ])
        .current_dir(root);
    nvapi_cache::run_guarded(root, &mut check)
}

/// `--exclude` arguments for the ruff steps covering top-level paths git does
/// not track at all. ci.yml runs on a fresh checkout, so purely local working
/// trees (reverse-engineering scripts, wiki clones, …) must not fail the local
/// gate. Directories that also contain tracked files stay in scope: a new
/// untracked source file there is fair game for the gate.
fn ruff_exclude_args(root: &std::path::Path) -> Vec<String> {
    let Some(untracked) =
        git_top_paths(root, &["ls-files", "--others", "--exclude-standard", "-z"])
    else {
        return Vec::new();
    };
    let tracked = git_top_paths(root, &["ls-files", "-z"]).unwrap_or_default();
    // Fully-local tops are excluded whole. Tops WITH tracked content are
    // scanned for CI parity, but their untracked entries are still invisible
    // to CI — exclude those at second-component prefix granularity so a
    // partially-tracked top (e.g. RE artifacts beside committed blobs under
    // reverse/) doesn't drag local-only files into the gate.
    let tracked_tops: std::collections::HashSet<&str> =
        tracked.iter().map(String::as_str).collect();
    let mut raw_untracked =
        git_paths(root, &["ls-files", "--others", "--exclude-standard", "-z"]).unwrap_or_default();
    let mut excludes = exclude_tops(&untracked, &tracked);
    raw_untracked.retain(|path| {
        let top = first_component(path);
        tracked_tops.contains(top) && path.len() > top.len() && path.as_bytes()[top.len()] == b'/'
    });
    let mut sub_excludes: Vec<String> = raw_untracked
        .iter()
        .map(|path| second_component_prefix(path).to_string())
        .collect();
    excludes.append(&mut sub_excludes);
    excludes.sort();
    excludes.dedup();
    // `reverse/` 整目录排除（用户裁定 2026-10-25）：RE 工作区几乎全是本地
    // 产物，逐条第二段前缀 exclude 会随 untracked 内容无限增长；其内少数
    // tracked 脚本的格式/lint 门交给 ci.yml 的新鲜 checkout 侧（那里的
    // ruff 不带 exclude、只见 tracked 文件）。
    excludes.retain(|p| p != "reverse" && !p.starts_with("reverse/"));
    excludes.push("reverse".to_string());
    // Callers append the vec straight onto the ruff argv — keep the flags in
    // band, matching the original flat_map contract.
    excludes
        .iter()
        .flat_map(|top| ["--exclude".to_string(), top.clone()])
        .collect()
}

/// Distinct first path components reported by `git ls-files`.
fn git_paths(root: &std::path::Path, args: &[&str]) -> Option<Vec<String>> {
    let mut command = Command::new("git");
    command.args(args).current_dir(root);
    let listing = util::capture(&mut command).ok()?;
    Some(
        listing
            .split('\0')
            .filter(|entry| !entry.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

/// Longest directory-style prefix covering the first two path components
/// (`git ls-files` output is slash-separated): `a/b/c` -> `a/b`, `a/b` ->
/// `a/b`, a top-level `a` stays `a`.
fn second_component_prefix(path: &str) -> &str {
    let first = first_component(path);
    if first.len() == path.len() {
        return path;
    }
    let rest = &path[first.len() + 1..];
    match rest.find('/') {
        Some(index) => &path[..first.len() + 1 + index],
        None => path,
    }
}

/// Distinct first path components reported by `git ls-files`.
fn git_top_paths(root: &std::path::Path, args: &[&str]) -> Option<Vec<String>> {
    let mut command = Command::new("git");
    command.args(args).current_dir(root);
    let listing = util::capture(&mut command).ok()?;
    let mut tops: Vec<String> = listing
        .split('\0')
        .filter(|entry| !entry.is_empty())
        .map(|entry| first_component(entry).to_string())
        .collect();
    tops.sort();
    tops.dedup();
    Some(tops)
}

fn exclude_tops(untracked: &[String], tracked: &[String]) -> Vec<String> {
    let mut tops: Vec<String> = untracked
        .iter()
        .map(|path| first_component(path).to_string())
        .filter(|top| {
            !tracked
                .iter()
                .any(|tracked_path| first_component(tracked_path) == top.as_str())
        })
        .collect();
    tops.sort();
    tops.dedup();
    tops
}

fn first_component(path: &str) -> &str {
    match path.find(['/', '\\']) {
        Some(index) => &path[..index],
        None => path,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn second_component_prefix_covers_two_levels() {
        assert_eq!(super::second_component_prefix("a/b/c.py"), "a/b");
        assert_eq!(super::second_component_prefix("a/b"), "a/b");
        assert_eq!(super::second_component_prefix("a"), "a");
    }

    #[test]
    fn only_fully_local_top_level_paths_are_excluded() {
        let excludes = super::exclude_tops(
            &[
                "reverse/a.py".to_string(),
                "nvoc.wiki/x.md".to_string(),
                "tui/new_file.py".to_string(),
            ],
            &["tui/lib.py".to_string(), "README.md".to_string()],
        );
        assert_eq!(
            excludes,
            vec!["nvoc.wiki".to_string(), "reverse".to_string()]
        );
    }

    #[test]
    fn path_first_component_handles_both_separators() {
        assert_eq!(super::first_component("reverse/a.py"), "reverse");
        assert_eq!(super::first_component("reverse\\a.py"), "reverse");
        assert_eq!(super::first_component("README.md"), "README.md");
    }
}
