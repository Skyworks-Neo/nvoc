//! CUDA runtime-library provisioning (`--cuda-lib-version` / `--cuda-lib-dir`
//! / `--cuda-lib-mirror`): resolve, download, verify, extract, and preload
//! the exact cublas/cublasLt/nvrtc/cudart binaries a run should use.
//!
//! Why: FP8/FP4 kernel availability is a property of the loaded
//! cublasLt64_*.dll, and Windows' DLL search order lets a stray years-old
//! copy (exe directory, PATH toolkit) shadow the driver/toolkit one —
//! observed in practice (cublasLt 12.0.2 shadowing a CUDA 13.5 driver;
//! cublasLt 12.8.4 shipping zero E5M2 candidates on Ada). Explicit version
//! selection + preloading by full path makes the library choice
//! deterministic and matrix-recordable.
//!
//! Channel: NVIDIA's official PyPI wheels resolved via the PEP 503 simple
//! index (mirror-aware), sha256-verified against the index fragments,
//! extracted to a per-version cache (only the binaries the stressor needs),
//! and preloaded with `LoadLibraryExW(LOAD_WITH_ALTERED_SEARCH_PATH)` before
//! cudarc's dynamic loads — the preloaded module wins cudarc's name-based
//! lookup regardless of the system search order.
//!
//! Minimal set (PE import audit, verified by load test): cublas64 +
//! cublasLt64 (+ nvrtc64 + nvrtc-builtins, which cublasLt64 itself imports
//! for its JIT paths). The cudart runtime wheel is dead weight — nothing in
//! the audited binaries imports cudart64 (Windows; the Linux .so set keeps
//! the tiny runtime wheel since its ELF imports were not audited) — and the
//! nvrtc ".alt" variant is unused when the primary nvrtc loads.

use std::path::{Path, PathBuf};

use cli_stressor_rs::BackendError;

/// User-facing provisioning configuration (`--cuda-lib-*` flags).
#[derive(Debug, Clone, Default)]
pub struct CudaLibProvision {
    /// `--cuda-lib-version <V>`: "12.8" (latest 12.8.*) or an exact wheel
    /// version ("12.8.4.1"). The major must match the build's CUDA feature.
    pub version: Option<String>,
    /// `--cuda-lib-mirror tuna|aliyun|<index-base>`: PyPI simple-index mirror
    /// (mainland-China friendly). Default: pypi.org, falling back to
    /// TUNA/Aliyun for both the index and the file downloads when it is
    /// unreachable (mainland networks blackhole pypi.org with curl exit 28).
    pub mirror: Option<String>,
    /// `--cuda-lib-dir <DIR>`: skip download, preload DLLs from this directory.
    pub dir: Option<PathBuf>,
}

/// Builtin simple-index bases for the fallback chain: an unreachable pypi.org
/// index steps through these, and the file-download fallback rewrites
/// `files.pythonhosted.org/packages/<suffix>` onto them.
const MIRRORS: &[(&str, &str)] = &[
    ("tuna", "https://pypi.tuna.tsinghua.edu.cn"),
    ("aliyun", "https://mirrors.aliyun.com/pypi"),
];

const PYPI_INDEX: &str = "https://pypi.org/simple";
const PYPI_FILES: &str = "https://files.pythonhosted.org/packages";

/// Packages the stressor needs, per CUDA major (PyPI project names carry the
/// `-cu{major}` suffix through CUDA 12; CUDA 13 dropped it — the `-cu13`
/// names are empty placeholders, the real wheels are `nvidia-cublas` etc.).
/// The runtime (cudart) wheel is Windows-dropped after the import audit;
/// Linux keeps it (tiny) since its ELF imports were not audited.
fn packages_for_major(major: u32, windows: bool) -> Vec<String> {
    let suffix = if major >= 13 {
        String::new()
    } else {
        format!("-cu{major}")
    };
    let mut pkgs = vec![
        format!("nvidia-cublas{suffix}"),
        format!("nvidia-cuda-nvrtc{suffix}"),
    ];
    if !windows {
        pkgs.push(format!("nvidia-cuda-runtime{suffix}"));
    }
    pkgs
}

/// Resolve a PEP 503 simple-index href against the index URL it came from.
/// pypi.org emits absolute `https://files.pythonhosted.org/...` hrefs while
/// TUNA/aliyun emit relative ones (`../../packages/...`) — passing those
/// through to curl unresolved yields a 404 (curl exit 22). `#sha256=...`
/// fragments are stripped from the download URL; the checksum rides back
/// separately (pick_wheel extracts it) and is verified after download.
fn resolve_href(index_url: &str, href: &str) -> String {
    let no_fragment = href.split('#').next().unwrap_or(href).to_string();
    if no_fragment.starts_with("http://") || no_fragment.starts_with("https://") {
        return no_fragment;
    }
    let (scheme, rest) = match index_url.split_once("://") {
        Some(v) => v,
        None => return no_fragment,
    };
    let host_end = rest.find('/').unwrap_or(rest.len());
    let host = &rest[..host_end];
    if no_fragment.starts_with('/') {
        // Site-absolute: attach the index host.
        return format!("{scheme}://{host}{no_fragment}");
    }
    // Path-relative: merge against the index URL's directory, walking `../`.
    let base = &rest[..rest.rfind('/').map_or(rest.len(), |p| p + 1)];
    let mut segments: Vec<&str> = base
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    for seg in no_fragment.split('/') {
        match seg {
            ".." => {
                segments.pop();
            }
            "." => {}
            s => segments.push(s),
        }
    }
    // The merged segments already lead with the host (base includes it).
    format!("{scheme}://{}", segments.join("/"))
}

/// Parse a version string into numeric segments ("12.8.4.1" → [12, 8, 4, 1]);
/// non-numeric junk segments are dropped so wheel epochs never panic us.
pub(crate) fn parse_version_segments(v: &str) -> Vec<u32> {
    v.split('.')
        .filter_map(|s| s.trim().parse::<u32>().ok())
        .collect()
}

/// Pick the best wheel (filename, url, sha256) from a PEP 503 simple-index
/// HTML body: matches the requested version prefix, the wanted platform tag,
/// and the highest parsed version. Returns None when nothing matches.
pub(crate) fn pick_wheel(
    index_html: &str,
    version_prefix: &str,
    want_windows: bool,
) -> Option<(String, String, String)> {
    let prefix_segments = parse_version_segments(version_prefix);
    let mut best: Option<(Vec<u32>, String, String, String)> = None;
    let mut rest = index_html;
    while let Some(pos) = rest.find("<a href=\"") {
        let after = &rest[pos + 9..];
        let (url, url_rest) = match after.split_once('"') {
            Some(v) => v,
            None => break,
        };
        // The checksum rides the href as a PEP 503 "#sha256=..." fragment.
        let hash = url
            .split_once("#sha256=")
            .map(|(_, h)| h.to_string())
            .unwrap_or_default();
        // Anchor text runs from the tag's closing '>' (there may be extra
        // attributes like data-requires-python between href and '>') to
        // '</a>'.
        let text = match url_rest
            .split_once('>')
            .and_then(|(_, t)| t.split_once("</a>"))
        {
            Some((t, _)) => t.to_string(),
            None => break,
        };
        // Advance past this anchor entirely.
        match rest[pos..].find("</a>") {
            Some(end) => rest = &rest[pos + end + 4..],
            None => break,
        }
        if !text.ends_with(".whl") {
            continue;
        }
        let platform_ok = if want_windows {
            text.contains("win_amd64")
        } else {
            text.contains("manylinux") && text.contains("x86_64")
        };
        if !platform_ok {
            continue;
        }
        // Wheel filename layout: {pkg_normalized}-{version}-py3-none-{tags}
        // — the version is the second dash-separated field (trimming the
        // "-py3..." tail, which would otherwise corrupt the segment parse).
        let version = text.split('-').nth(1).unwrap_or_default().to_string();
        let segs = parse_version_segments(&version);
        if segs.len() < 2 || segs[0] != prefix_segments[0] {
            continue;
        }
        // Requested "12.8" accepts 12.8.*; requested "12.8.4.1" accepts only
        // that exact version.
        let prefix_ok = if prefix_segments.len() == 2 && version_prefix.split('.').count() == 2 {
            segs[0] == prefix_segments[0] && segs[1] == prefix_segments[1]
        } else {
            segs == prefix_segments
        };
        if !prefix_ok {
            continue;
        }
        let better = best
            .as_ref()
            .map(|(bsegs, _, _, _)| segs > *bsegs)
            .unwrap_or(true);
        if better {
            best = Some((segs, text, url.to_string(), hash));
        }
    }
    best.map(|(_, text, url, hash)| (text, url, hash))
}

/// The binary names the stressor needs from the wheels, per platform.
/// All lowercase: the caller lowercases filenames before the prefix compare
/// (cublasLt64_ would never match its own lowercased name otherwise — that
/// bug silently dropped the single most important DLL from the cache).
pub(crate) fn wanted_binary_prefixes(windows: bool) -> &'static [&'static str] {
    if windows {
        &[
            "cublas64_",
            "cublaslt64_",
            "cudart64_",
            "nvrtc64_",
            "nvrtc-builtins64_",
        ]
    } else {
        &[
            "libcublas.so.",
            "libcublaslt.so.",
            "libcudart.so.",
            "libnvrtc.so.",
            "libnvrtc-builtins.so.",
        ]
    }
}

fn curl_to_string(url: &str) -> Result<String, BackendError> {
    let output = std::process::Command::new("curl")
        // Short connect budget on purpose: the index page is tiny and the
        // auto-fallback chain moves to the next mirror instead of letting a
        // blackholed host eat multiple full connect timeouts.
        .args(["-fsSL", "--connect-timeout", "10", "--retry", "1", url])
        .output()
        .map_err(|err| BackendError::Other(format!("curl launch failed: {err}")))?;
    if !output.status.success() {
        return Err(BackendError::Other(format!(
            "curl fetch failed (exit {:?}) for {url}",
            output.status
        )));
    }
    String::from_utf8(output.stdout)
        .map_err(|err| BackendError::Other(format!("index is not utf-8: {err}")))
}

/// Hex-encode a SHA-256 digest (sha2 0.11's GenericArray no longer impls
/// LowerHex).
fn sha256_hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Feed the bytes appended to `path` since the last call into `hasher`.
/// curl writes the download append-only, so the whole-file SHA-256 is
/// accumulated incrementally DURING the transfer instead of a single-core
/// full re-read afterwards; a `curl --retry` restart truncates the file,
/// which resets the chain. Short reads (writer mid-flush) resume on the
/// next call — a truncated digest can only fail verification, never pass.
fn hash_appended(
    path: &Path,
    hashed: &mut u64,
    hasher: &mut sha2::Sha256,
) -> Result<(), BackendError> {
    use sha2::Digest;
    use std::io::{Read, Seek, SeekFrom};
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if size < *hashed {
        // curl --retry restarted the transfer from byte 0.
        *hasher = sha2::Sha256::new();
        *hashed = 0;
    }
    if size == *hashed {
        return Ok(());
    }
    let mut file = std::fs::File::open(path)
        .map_err(|err| BackendError::Other(format!("hash read {}: {err}", path.display())))?;
    file.seek(SeekFrom::Start(*hashed))
        .map_err(|err| BackendError::Other(format!("hash seek {}: {err}", path.display())))?;
    let mut buf = vec![0u8; 1 << 20];
    let mut remaining = size - *hashed;
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        let n = file
            .read(&mut buf[..want])
            .map_err(|err| BackendError::Other(format!("hash read {}: {err}", path.display())))?;
        if n == 0 {
            // The writer has not flushed this range yet; resume next poll.
            return Ok(());
        }
        hasher.update(&buf[..n]);
        *hashed += n as u64;
        remaining -= n as u64;
    }
    Ok(())
}

/// Rewrite a files.pythonhosted.org file URL onto a mirror's packages root
/// (TUNA/Aliyun mirror the identical /packages/ suffix path).
fn mirror_file_url(url: &str, mirror_packages_base: &str) -> String {
    if let Some(suffix) = url.strip_prefix(PYPI_FILES) {
        format!("{mirror_packages_base}{suffix}")
    } else {
        url.to_string()
    }
}

/// Content-Length of a URL via HEAD (last header wins across redirects);
/// None when the server does not answer with one.
fn curl_head_size(url: &str) -> Option<u64> {
    let output = std::process::Command::new("curl")
        .args(["-fsSLI", "--connect-timeout", "15", url])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut size = None;
    for line in text.lines() {
        if let Some(n) = line
            .to_ascii_lowercase()
            .strip_prefix("content-length:")
            .and_then(|v| v.trim().parse::<u64>().ok())
        {
            size = Some(n);
        }
    }
    size
}

fn fmt_mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / 1048576.0)
}

/// Download with a live progress report: spawns curl and polls the partial
/// file size every 1.5 s, printing discrete lines at 5% steps. Discrete
/// lines (instead of curl's carriage-return meter) stay legible under the multi-GPU
/// fan-out's line-prefixing and inside captured logs.
/// Returns the SHA-256 hex digest of the downloaded file (accumulated
/// incrementally during the transfer — see `hash_appended`).
fn curl_download_progress(url: &str, out: &Path, label: &str) -> Result<String, BackendError> {
    use sha2::{Digest, Sha256};
    use std::process::Stdio;
    let total = curl_head_size(url);
    match total {
        Some(n) => println!(
            "[CUDA] lib provision: downloading {label} ({})...",
            fmt_mib(n)
        ),
        None => println!("[CUDA] lib provision: downloading {label}..."),
    }
    let mut child = std::process::Command::new("curl")
        .args([
            "-fL",
            "--connect-timeout",
            "15",
            "--retry",
            "2",
            "-o",
            out.to_string_lossy().as_ref(),
            url,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| BackendError::Other(format!("curl launch failed: {err}")))?;
    let mut last_step = 0u64;
    let mut hasher = Sha256::new();
    let mut hashed = 0u64;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let size = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
        hash_appended(out, &mut hashed, &mut hasher)?;
        match total {
            Some(total) if total > 0 => {
                let pct = size.min(total) * 100 / total;
                if pct / 5 > last_step {
                    last_step = pct / 5;
                    println!(
                        "[CUDA] lib provision:   {label}: {} / {} ({}%)",
                        fmt_mib(size),
                        fmt_mib(total),
                        pct
                    );
                }
            }
            _ => {
                // No Content-Length: report every ~50 MiB of raw progress.
                if size / (50 * 1048576) > last_step {
                    last_step = size / (50 * 1048576);
                    println!(
                        "[CUDA] lib provision:   {label}: {} downloaded",
                        fmt_mib(size)
                    );
                }
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Err(BackendError::Other(format!(
                        "curl download failed (exit {status:?}) for {url}"
                    )));
                }
                break;
            }
            Ok(None) => continue,
            Err(err) => return Err(BackendError::Other(format!("curl wait failed: {err}"))),
        }
    }
    // Catch up the tail written after the last poll, then finalize.
    hash_appended(out, &mut hashed, &mut hasher)?;
    let digest = sha256_hex(hasher.finalize().as_slice());
    if let Some(total) = total {
        println!(
            "[CUDA] lib provision:   {label}: {} downloaded (complete)",
            fmt_mib(total)
        );
    }
    Ok(digest)
}

/// Host component of an absolute http(s) URL ("https://a/b" -> "a").
fn host_of(url: &str) -> &str {
    url.split('/').nth(2).unwrap_or(url)
}

/// Preferred index first (a base that already served this run), then the
/// remaining bases in their declared order. A preferred base that is not
/// part of the chain is ignored (degrades to the declared order).
fn order_index_bases<'a>(bases: &'a [String], preferred: Option<&str>) -> Vec<&'a str> {
    let Some(p) = preferred.and_then(|p| bases.iter().map(String::as_str).find(|b| *b == p)) else {
        return bases.iter().map(String::as_str).collect();
    };
    std::iter::once(p)
        .chain(bases.iter().map(String::as_str).filter(|b| *b != p))
        .collect()
}

/// Returns (source host, SHA-256 hex digest of the downloaded file).
fn download_with_fallback(
    url: &str,
    out: &Path,
    label: &str,
    mirror: Option<&str>,
) -> Result<(String, String), BackendError> {
    // Attempt order: the resolved URL first, then the builtin CN mirrors for
    // files.pythonhosted.org content (mainland-China fallback).
    let mut sources: Vec<String> = vec![url.to_string()];
    if mirror.is_none() && url.starts_with(PYPI_FILES) {
        for (_, base) in MIRRORS {
            sources.push(mirror_file_url(url, &format!("{base}/packages")));
        }
    }
    let mut last_err = None;
    for src in &sources {
        let host = host_of(src).to_string();
        println!("[CUDA] lib provision: source {host}");
        match curl_download_progress(src, out, label) {
            Ok(digest) => return Ok((host, digest)),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| BackendError::Other("no download source".to_string())))
}

/// `python -m zipfile -e` interpreter candidates with per-OS command names:
/// Windows installs `python` (plus the `py` launcher), never `python3` —
/// asking for python3 there only reaches the Microsoft Store alias stub,
/// which prints an ad and exits nonzero. Unix is the reverse.
fn python_zipfile_candidates() -> &'static [(&'static str, &'static [&'static str])] {
    if cfg!(windows) {
        &[("python", &[]), ("py", &["-3"])]
    } else {
        &[("python3", &[]), ("python", &[])]
    }
}

/// Pure-Rust zip extraction (wheels are ZIP per PEP 427): the one extractor
/// guaranteed present on a python-less, dev-tool-less machine is our own
/// binary. `ZipArchive::extract` also sanitizes entry paths (absolute
/// targets, `..` traversal) that an external-tool call would not.
fn extract_zip_rust(wheel: &Path, into: &Path) -> Result<(), BackendError> {
    let file = std::fs::File::open(wheel)
        .map_err(|err| BackendError::Other(format!("open {}: {err}", wheel.display())))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|err| BackendError::Other(format!("zip read {}: {err}", wheel.display())))?;
    archive
        .extract(into)
        .map_err(|err| BackendError::Other(format!("zip extract {}: {err}", wheel.display())))
}

fn extract_wheel(wheel: &Path, into: &Path) -> Result<(), BackendError> {
    // Route by magic: wheels are ZIP (PEP 427, "PK\x03\x04"). The pure-Rust
    // extractor below is the primary path; GNU tar cannot read zip and
    // would only spew errors. tar remains for non-zip payloads.
    let mut magic = [0u8; 4];
    let is_zip = std::fs::File::open(wheel)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic))
        .is_ok_and(|()| magic == *b"PK\x03\x04");
    let mut failures: Vec<String> = Vec::new();
    if !is_zip {
        let status = std::process::Command::new("tar")
            .args([
                "-xf",
                wheel.to_string_lossy().as_ref(),
                "-C",
                into.to_string_lossy().as_ref(),
            ])
            .status();
        if status.as_ref().is_ok_and(|s| s.success()) {
            return Ok(());
        }
    }
    // Pure-Rust zip extraction first: it is the only extractor guaranteed to
    // exist — stock Windows ships neither unzip nor python, GNU tar cannot
    // read zip, and Windows' own bsdtar is deliberately not tried for zip
    // payloads (the magic routing keeps Linux GNU tar quiet). A machine
    // without a dev environment must not need any external tool.
    if is_zip {
        match extract_zip_rust(wheel, into) {
            Ok(()) => return Ok(()),
            Err(err) => failures.push(format!("rust-zip: {err}")),
        }
    }
    match std::process::Command::new("unzip")
        .args([
            "-o",
            wheel.to_string_lossy().as_ref(),
            "-d",
            into.to_string_lossy().as_ref(),
        ])
        .status()
    {
        Ok(s) if s.success() => return Ok(()),
        Ok(s) => failures.push(format!("unzip exited {s}")),
        Err(err) => failures.push(format!("unzip: {err}")),
    }
    for (cmd, pre) in python_zipfile_candidates() {
        match std::process::Command::new(cmd)
            .args(*pre)
            .args([
                "-m",
                "zipfile",
                "-e",
                wheel.to_string_lossy().as_ref(),
                into.to_string_lossy().as_ref(),
            ])
            .status()
        {
            Ok(s) if s.success() => return Ok(()),
            Ok(s) => failures.push(format!("{cmd} exited {s}")),
            Err(err) => failures.push(format!("{cmd}: {err}")),
        }
    }
    Err(BackendError::Other(format!(
        "wheel extraction failed ({})",
        failures.join("; ")
    )))
}

/// Unix: for every collected versioned soname `lib<name>.so.<N>`, add an
/// unversioned `lib<name>.so` symlink in the cache dir (idempotent). See the
/// call site for why (cudarc's candidate list never matches the wheel name).
#[cfg(unix)]
fn add_soname_symlinks(out_dir: &Path) -> Result<(), BackendError> {
    for entry in out_dir
        .read_dir()
        .map_err(|err| BackendError::Other(format!("cache dir scan: {err}")))?
    {
        let name = entry
            .ok()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .unwrap_or_default();
        let Some(dot_so) = name.rfind(".so.") else {
            continue;
        };
        // Versioned soname only (`libX.so.<digits>`); skip existing links.
        if name[..dot_so].ends_with(".so")
            || !name[dot_so + 4..].bytes().all(|b| b.is_ascii_digit())
        {
            continue;
        }
        // NVRTC stays on the SYSTEM copy: its output is PTX that the driver
        // JIT-compiles, so an NVRTC newer than the driver emits PTX the
        // driver rejects (CUDA_ERROR_UNSUPPORTED_PTX_VERSION — observed with
        // NVRTC 13.4 on a CUDA 13.0 driver, which disabled every NVRTC-built
        // kernel). cublasLt is safe to take from the wheel: it ships
        // precompiled SASS and never touches the driver's JIT.
        if name.starts_with("libnvrtc") {
            continue;
        }
        let link = out_dir.join(&name[..dot_so + 3]);
        if link.symlink_metadata().is_ok() {
            continue;
        }
        if std::os::unix::fs::symlink(&name, &link).is_ok() {
            println!(
                "[CUDA] lib provision: soname link {} -> {}",
                link.display(),
                name
            );
        }
    }
    Ok(())
}

/// Non-unix: nothing to do (Windows DLL names already match the candidates).
#[cfg(not(unix))]
fn add_soname_symlinks(_out_dir: &Path) -> Result<(), BackendError> {
    Ok(())
}

/// Wanted-binary predicate over an already-lowercased file name, shared by
/// the direct-from-wheel collector and the extracted-tree walker.
fn is_wanted_binary(name_lower: &str, windows: bool) -> bool {
    // The nvrtc ".alt" alternate build is dead weight when the primary
    // nvrtc loads (verified by NVRTC compile + stress on the minimal set)
    // — 82 MB of cache per version for nothing.
    if name_lower.contains(".alt.") {
        return false;
    }
    let ext_ok = if windows {
        name_lower.ends_with(".dll")
    } else {
        name_lower.contains(".so")
    };
    ext_ok
        && wanted_binary_prefixes(windows)
            .iter()
            .any(|p| name_lower.starts_with(p))
}

fn collect_binaries(root: &Path, windows: bool, out_dir: &Path) -> Result<usize, BackendError> {
    let mut copied = 0usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir)
            .map_err(|err| BackendError::Other(format!("read_dir {}: {err}", dir.display())))?;
        for entry in entries {
            let entry = entry.map_err(|err| BackendError::Other(err.to_string()))?;
            let path = entry.path();
            let meta = entry
                .metadata()
                .or_else(|_| std::fs::metadata(&path))
                .map_err(|err| {
                    BackendError::Other(format!("metadata {}: {err}", path.display()))
                })?;
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let name_lower = name.to_ascii_lowercase();
            if !is_wanted_binary(&name_lower, windows) {
                continue;
            }
            // fs::copy follows symlinks so real .so files land in the cache.
            let target = out_dir.join(&name);
            std::fs::copy(&path, &target)
                .map_err(|err| BackendError::Other(format!("copy {}: {err}", path.display())))?;
            copied += 1;
        }
    }
    // Linux soname compatibility: cudarc's dlopen candidates start with the
    // UNVERSIONED `lib<name>.so` (then Windows-style `64_<major>` variants),
    // while wheels only ship the versioned `lib<name>.so.<N>` — neither form
    // collides, so LD_LIBRARY_PATH never resolves and the loader falls
    // through to the system libraries (observed: cublasLt=120803 instead of
    // the cached 13.4). Compatibility symlinks make the unversioned
    // candidate hit the cache first.
    if !windows {
        add_soname_symlinks(out_dir)?;
    }
    Ok(copied)
}

/// Inflate only the wanted binaries straight from the wheel into the cache
/// dir: no whole-wheel tmp extraction, no second copy pass (the old route
/// wrote the ~1.4 GB cublas payload twice), and the wanted entries inflate
/// on rayon threads in parallel — cublas + cublasLt are two giant entries,
/// so the wall time roughly halves versus the single-threaded extractor.
fn collect_binaries_from_wheel(
    wheel: &Path,
    windows: bool,
    out_dir: &Path,
) -> Result<usize, BackendError> {
    use rayon::prelude::*;
    let file = std::fs::File::open(wheel)
        .map_err(|err| BackendError::Other(format!("open {}: {err}", wheel.display())))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|err| BackendError::Other(format!("zip read {}: {err}", wheel.display())))?;
    // First pass (no inflation — entry headers only): pick wanted indices by
    // basename; the .alt/prefix rules are the extracted-tree walker's.
    // Symlink entries are skipped: zip stores the link TARGET as the entry
    // content, so inflating one would drop a text-garbage file into the
    // cache where the loader expects a real ELF/DLL (the old fs::copy path
    // followed symlinks instead; the Linux soname pass recreates the
    // unversioned links itself).
    let wanted: Vec<usize> = (0..archive.len())
        .filter_map(|i| {
            let entry = archive.by_index(i).ok()?;
            if entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
                return None;
            }
            let name = entry.name().ok()?;
            let base = name
                .rsplit('/')
                .next()
                .unwrap_or(&name)
                .to_ascii_lowercase();
            is_wanted_binary(&base, windows).then_some(i)
        })
        .collect();
    if wanted.is_empty() {
        return Ok(0);
    }
    let wheel_name = wheel.display().to_string();
    wanted
        .par_iter()
        .map(|&i| -> Result<(), BackendError> {
            // ZipArchive is a stateful &mut reader, so each worker opens its
            // own handle (central-directory re-parse is microseconds next to
            // a multi-100 MiB inflate).
            let mut ar = zip::ZipArchive::new(
                std::fs::File::open(wheel)
                    .map_err(|err| BackendError::Other(format!("open {wheel_name}: {err}")))?,
            )
            .map_err(|err| BackendError::Other(format!("zip read {wheel_name}: {err}")))?;
            let mut zentry = ar
                .by_index(i)
                .map_err(|err| BackendError::Other(format!("zip entry {i}: {err}")))?;
            // zip 9's name() is fallible (entry-name decode); a decode error
            // surfaces at File::create with the empty name.
            let name = zentry
                .name()
                .map(|n| n.rsplit('/').next().unwrap_or_default().to_string())
                .unwrap_or_default();
            let target = out_dir.join(&name);
            let mut out = std::fs::File::create(&target).map_err(|err| {
                BackendError::Other(format!("create {}: {err}", target.display()))
            })?;
            std::io::copy(&mut zentry, &mut out)
                .map_err(|err| BackendError::Other(format!("inflate {name}: {err}")))?;
            Ok(())
        })
        .collect::<Result<(), BackendError>>()?;
    // Same post-pass as the extracted-tree walker (Linux dlopen candidates).
    if !windows {
        add_soname_symlinks(out_dir)?;
    }
    Ok(wanted.len())
}

fn cache_root(requested: &str) -> Result<PathBuf, BackendError> {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|_| PathBuf::from("."));
    let dir = base.join("nvoc").join("cuda-dlls").join(requested);
    std::fs::create_dir_all(&dir)
        .map_err(|err| BackendError::Other(format!("cache dir {}: {err}", dir.display())))?;
    Ok(dir)
}

/// Build major must match the compile-time CUDA feature (cudarc's candidate
/// names and bindings come from exactly one generation).
pub(crate) fn build_cuda_major() -> u32 {
    if cfg!(feature = "cuda13") {
        13
    } else if cfg!(feature = "cuda11") {
        11
    } else {
        12
    }
}

fn preload_dir(dir: &Path, windows: bool) -> Result<usize, BackendError> {
    if !windows {
        // Linux: cudarc's dlopen resolves via LD_LIBRARY_PATH — no preload
        // here; the caller prints the setup prompt instead.
        return Ok(0);
    }
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
    };
    let mut loaded = 0usize;
    let mut failures: Vec<String> = Vec::new();
    let entries = std::fs::read_dir(dir)
        .map_err(|err| BackendError::Other(format!("read_dir {}: {err}", dir.display())))?;
    for entry in entries {
        let entry = entry.map_err(|err| BackendError::Other(err.to_string()))?;
        let path = entry.path();
        if path.extension().map(|e| e != "dll").unwrap_or(true) {
            continue;
        }
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            LoadLibraryExW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                LOAD_WITH_ALTERED_SEARCH_PATH,
            )
        };
        if handle.is_null() {
            failures.push(path.to_string_lossy().to_string());
        } else {
            loaded += 1;
            // Intentionally leaked: the module must stay registered for the
            // process lifetime so cudarc's name-based lookup hits it.
        }
    }
    if loaded == 0 {
        return Err(BackendError::Other(format!(
            "no DLL could be preloaded from {}: {failures:?}",
            dir.display()
        )));
    }
    Ok(loaded)
}

fn ensure_downloaded(requested: &str, mirror: Option<&str>) -> Result<PathBuf, BackendError> {
    let major = parse_version_segments(requested)
        .first()
        .copied()
        .ok_or_else(|| BackendError::Other(format!("invalid --cuda-lib-version: {requested}")))?;
    let build_major = build_cuda_major();
    if major != build_major {
        return Err(BackendError::Other(format!(
            "--cuda-lib-version {requested} does not match this build's CUDA generation (CUDA {build_major} headers): rebuild with --features cuda{major}, e.g. cargo build -p cli-stressor-rs --features cuda{major} --release"
        )));
    }
    let dir = cache_root(requested)?;
    let marker = dir.join(".complete");
    if marker.exists() {
        println!(
            "[CUDA] lib provision: {requested} already cached in {}",
            dir.display()
        );
        return Ok(dir);
    }
    let windows = cfg!(windows);
    // Index bases in preference order. An explicit --cuda-lib-mirror pins a
    // single base; the default chains pypi.org -> TUNA -> Aliyun so a
    // mainland network (pypi.org blackholed, curl exit 28) provisions with
    // no flags at all. The first base serving a matching wheel is
    // remembered for the remaining packages of this run.
    let index_bases: Vec<String> = match mirror {
        Some("tuna") => vec![format!("{}/simple", MIRRORS[0].1)],
        Some("aliyun") => vec![format!("{}/simple", MIRRORS[1].1)],
        Some(custom) if custom.starts_with("http") => vec![format!("{custom}/simple")],
        Some(other) => {
            return Err(BackendError::Other(format!(
                "--cuda-lib-mirror: unknown mirror {other} (use tuna, aliyun, or an index base URL)"
            )));
        }
        None => vec![
            PYPI_INDEX.to_string(),
            format!("{}/simple", MIRRORS[0].1),
            format!("{}/simple", MIRRORS[1].1),
        ],
    };
    let mut preferred_index: Option<String> = None;
    let tmp = dir.join("tmp");
    std::fs::create_dir_all(&tmp).map_err(|err| BackendError::Other(format!("tmp dir: {err}")))?;
    let mut resolved: Vec<String> = Vec::new();
    for pkg in packages_for_major(major, windows) {
        // Try the remembered index first, then the rest of the chain; a
        // fetch failure OR a missing wheel on one base moves to the next.
        let ordered = order_index_bases(&index_bases, preferred_index.as_deref());
        let mut picked: Option<(&str, String, String, String)> = None;
        let mut last_err: Option<BackendError> = None;
        for index_base in ordered {
            let index_url = format!("{index_base}/{pkg}/");
            println!("[CUDA] lib provision: resolving {pkg} from {index_url}");
            let found = curl_to_string(&index_url).and_then(|html| {
                pick_wheel(&html, requested, windows).ok_or_else(|| {
                    BackendError::Other(format!(
                        "no {pkg} wheel matching version {requested} for this platform on {index_url}"
                    ))
                })
            });
            match found {
                Ok((filename, url, sha)) => {
                    if preferred_index.as_deref() != Some(index_base) {
                        preferred_index = Some(index_base.to_string());
                        if index_base != PYPI_INDEX {
                            println!(
                                "[CUDA] lib provision: pypi.org unusable, continuing on {} for this run",
                                host_of(index_base)
                            );
                        }
                    }
                    picked = Some((index_base, filename, url, sha));
                    break;
                }
                Err(err) => {
                    println!("[CUDA] lib provision:   index failed: {err}");
                    last_err = Some(err);
                }
            }
        }
        let Some((index_base, filename, url, sha)) = picked else {
            return Err(last_err.unwrap_or_else(|| {
                BackendError::Other(format!("no usable PyPI index for {pkg}"))
            }));
        };
        let index_url = format!("{index_base}/{pkg}/");
        let url = resolve_href(&index_url, &url);
        println!("[CUDA] lib provision: {pkg} -> {filename}");
        let wheel_path = tmp.join(&filename);
        // Digest arrives already computed (hashing overlapped the download).
        let (source, got) = download_with_fallback(&url, &wheel_path, &filename, mirror)?;
        if !got.eq_ignore_ascii_case(&sha) {
            return Err(BackendError::Other(format!(
                "sha256 mismatch for {filename}: expected {sha}, got {got}"
            )));
        }
        println!("[CUDA] lib provision: {filename} sha256 OK (from {source})");
        // Fast path: inflate only the wanted binaries straight into the
        // cache (parallel, single write). External extractors stay as the
        // fallback for anything the native zip reader rejects.
        let copied = collect_binaries_from_wheel(&wheel_path, windows, &dir).or_else(|err| {
            println!(
                "[CUDA] lib provision: native wheel reader failed ({err}); falling back to external extractors"
            );
            extract_wheel(&wheel_path, &tmp).and_then(|_| collect_binaries(&tmp, windows, &dir))
        })?;
        if copied == 0 {
            return Err(BackendError::Other(format!(
                "no wanted binaries found inside {filename}"
            )));
        }
        resolved.push(format!("{pkg} {filename}"));
        let _ = std::fs::remove_file(&wheel_path);
    }
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::write(
        &marker,
        format!("requested={requested}\n{}", resolved.join("\n")),
    )
    .map_err(|err| BackendError::Other(err.to_string()))?;
    Ok(dir)
}

/// Entry point called before any CUDA API use: provisions (if a version is
/// requested) and preloads (Windows) the DLLs, returning the directory they
/// came from (None = system libraries, behavior unchanged).
pub fn prepare(provision: &CudaLibProvision) -> Result<Option<PathBuf>, BackendError> {
    let windows = cfg!(windows);
    let dir = match (&provision.dir, &provision.version) {
        (Some(d), _) => {
            preload_dir(d, windows)?;
            Some(d.clone())
        }
        (None, Some(v)) => {
            let d = ensure_downloaded(v, provision.mirror.as_deref())?;
            let loaded = preload_dir(&d, windows)?;
            if windows {
                println!(
                    "[CUDA] lib provision: preloaded {loaded} DLL(s) from {}",
                    d.display()
                );
            } else {
                println!(
                    "[CUDA] lib provision: libraries cached in {} - Linux has no in-process preload, point the loader at them:",
                    d.display()
                );
                println!(
                    "[CUDA] lib provision:   bash/zsh: LD_LIBRARY_PATH=\"{0}:$LD_LIBRARY_PATH\" <command>",
                    d.display()
                );
                println!(
                    "[CUDA] lib provision:   fish:     env LD_LIBRARY_PATH=\"{0}:$LD_LIBRARY_PATH\" <command>",
                    d.display()
                );
                println!(
                    "[CUDA] lib provision:   persist:  set -x LD_LIBRARY_PATH {0} $LD_LIBRARY_PATH  (fish: config.fish)",
                    d.display()
                );
                println!(
                    "[CUDA] lib provision: without this the system-installed cublasLt/nvrtc are used instead (compare [CUDA] versions to tell which)"
                );
            }
            Some(d)
        }
        (None, None) => None,
    };
    Ok(dir)
}

#[cfg(all(test, feature = "cuda"))]
mod tests {
    use super::*;

    #[test]
    fn packages_use_the_right_naming_per_generation() {
        // CUDA <= 12: -cu{major} suffix. CUDA >= 13: bare names (the -cu13
        // PyPI packages are empty placeholders).
        let win12 = packages_for_major(12, true);
        assert_eq!(win12, vec!["nvidia-cublas-cu12", "nvidia-cuda-nvrtc-cu12"]);
        let win13 = packages_for_major(13, true);
        assert_eq!(win13, vec!["nvidia-cublas", "nvidia-cuda-nvrtc"]);
        // Linux keeps the (unaudited) runtime wheel.
        let linux12 = packages_for_major(12, false);
        assert_eq!(linux12.len(), 3);
        assert!(linux12[2].contains("runtime"));
    }

    #[test]
    fn parse_version_segments_orders_correctly() {
        assert_eq!(parse_version_segments("12.8.4.1"), vec![12, 8, 4, 1]);
        assert!(parse_version_segments("12.9.3.13") > parse_version_segments("12.9.3.4"));
        assert_eq!(parse_version_segments("12.8"), vec![12, 8]);
    }

    #[test]
    fn resolve_href_variants() {
        let tuna = "https://pypi.tuna.tsinghua.edu.cn/simple/nvidia-cublas/";
        // TUNA-style path-relative href with ../ segments and a sha fragment.
        assert_eq!(
            resolve_href(tuna, "../../packages/42/4c/88be/x.whl#sha256=56682"),
            "https://pypi.tuna.tsinghua.edu.cn/packages/42/4c/88be/x.whl"
        );
        // pypi.org-style absolute href: unchanged, fragment stripped.
        assert_eq!(
            resolve_href(
                tuna,
                "https://files.pythonhosted.org/packages/aa/x.whl#sha256=abc"
            ),
            "https://files.pythonhosted.org/packages/aa/x.whl"
        );
        // Site-absolute href: host joined.
        assert_eq!(
            resolve_href("https://pypi.org/simple/nvidia-cublas/", "/packages/x.whl"),
            "https://pypi.org/packages/x.whl"
        );
    }

    #[test]
    fn pick_wheel_matches_prefix_and_platform() {
        let html = r#"
        <a href="https://files.pythonhosted.org/packages/aa/nvidia_cublas_cu12-12.8.4.1-py3-none-win_amd64.whl#sha256=aaaa">nvidia_cublas_cu12-12.8.4.1-py3-none-win_amd64.whl</a><br/>
        <a href="https://files.pythonhosted.org/packages/bb/nvidia_cublas_cu12-12.9.3.13-py3-none-win_amd64.whl#sha256=bbbb">nvidia_cublas_cu12-12.9.3.13-py3-none-win_amd64.whl</a><br/>
        <a href="https://files.pythonhosted.org/packages/cc/nvidia_cublas_cu12-12.9.3.13-py3-none-manylinux_2_27_x86_64.whl#sha256=cccc">nvidia_cublas_cu12-12.9.3.13-py3-none-manylinux_2_27_x86_64.whl</a><br/>
        <a href="https://files.pythonhosted.org/packages/dd/nvidia_cublas_cu12-12.8.9.9-py3-none-win_amd64.whl#sha256=dddd" data-requires-python="&gt;=3">nvidia_cublas_cu12-12.8.9.9-py3-none-win_amd64.whl</a><br/>
        "#;
        // "12.8" prefix accepts the highest 12.8.*.
        let (name, _, _) = pick_wheel(html, "12.8", true).expect("12.8 match");
        assert_eq!(name, "nvidia_cublas_cu12-12.8.9.9-py3-none-win_amd64.whl");
        // Exact version match.
        let (name, _, _) = pick_wheel(html, "12.9.3.13", true).expect("exact match");
        assert_eq!(name, "nvidia_cublas_cu12-12.9.3.13-py3-none-win_amd64.whl");
        // Linux pick ignores win wheels.
        let (name, _, _) = pick_wheel(html, "12.9.3.13", false).expect("linux match");
        assert!(name.contains("manylinux"));
        // No 13.x here: prefix 13.0 misses.
        assert!(pick_wheel(html, "13.0", true).is_none());
    }

    #[test]
    fn wanted_prefixes_cover_the_stressor_binaries() {
        // Regression: prefixes must be lowercase so the lowercased filename
        // compare never drops cublasLt64_12.dll (the preloading bug that made
        // the cache useless while the run still "worked" on a shadowed DLL).
        for p in wanted_binary_prefixes(true) {
            assert_eq!(p.to_ascii_lowercase(), *p, "{p} must be lowercase");
        }
        let lt = "cublaslt64_12.dll";
        assert!(
            wanted_binary_prefixes(true)
                .iter()
                .any(|p| lt.starts_with(p))
        );
        let lt_linux = "libcublasLt.so.12".to_ascii_lowercase();
        assert!(
            wanted_binary_prefixes(false)
                .iter()
                .any(|p| lt_linux.starts_with(p))
        );
    }

    #[test]
    fn mirror_rewrite_keeps_the_packages_suffix() {
        let url = "https://files.pythonhosted.org/packages/aa/bb/nvidia_cublas_cu12-12.8.4.1-py3-none-win_amd64.whl";
        let rewritten = mirror_file_url(url, "https://pypi.tuna.tsinghua.edu.cn/packages");
        assert!(rewritten.starts_with("https://pypi.tuna.tsinghua.edu.cn/packages/"));
        assert!(rewritten.ends_with("nvidia_cublas_cu12-12.8.4.1-py3-none-win_amd64.whl"));
    }

    #[test]
    fn extract_wheel_unzips_without_external_tools() {
        // Real zip bytes written with the same crate the extractor uses:
        // nested dirs + two files, round-tripped through extract_wheel's
        // pure-Rust path (no unzip/python/tar involved — the python-less
        // Windows machine that motivated this path has none of them).
        use std::io::Write as _;
        let tmp = std::env::temp_dir().join(format!("nvoc-extract-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let wheel = tmp.join("fake-1.0-py3-none-win_amd64.whl");
        let mut zw = zip::ZipWriter::new(std::fs::File::create(&wheel).unwrap());
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("nvidia/cublas/bin/x.txt", opts).unwrap();
        zw.write_all(b"hello wheel").unwrap();
        zw.start_file("top.txt", opts).unwrap();
        zw.write_all(b"top").unwrap();
        zw.finish().unwrap();
        let into = tmp.join("out");
        std::fs::create_dir_all(&into).unwrap();
        extract_wheel(&wheel, &into).expect("pure-Rust extraction must succeed");
        assert_eq!(
            std::fs::read(into.join("nvidia/cublas/bin/x.txt")).unwrap(),
            b"hello wheel"
        );
        assert_eq!(std::fs::read(into.join("top.txt")).unwrap(), b"top");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn python_candidates_use_the_os_command_name() {
        // Regression: Windows has no python3 (that name only reaches the
        // Microsoft Store alias stub, which prints an ad and exits
        // nonzero); it installs `python` and the `py` launcher. Unix is
        // the reverse (python3 first).
        let cands = python_zipfile_candidates();
        if cfg!(windows) {
            assert_eq!(cands[0].0, "python");
            assert_eq!(cands[1].0, "py");
            assert!(!cands.iter().any(|(c, _)| *c == "python3"));
        } else {
            assert_eq!(cands[0].0, "python3");
            assert_eq!(cands[1].0, "python");
        }
    }

    #[test]
    fn index_chain_puts_the_preferred_base_first() {
        let bases: Vec<String> = ["pypi", "tuna", "aliyun"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            order_index_bases(&bases, None),
            vec!["pypi", "tuna", "aliyun"]
        );
        assert_eq!(
            order_index_bases(&bases, Some("tuna")),
            vec!["tuna", "pypi", "aliyun"]
        );
        assert_eq!(
            order_index_bases(&bases, Some("aliyun")),
            vec!["aliyun", "pypi", "tuna"]
        );
        // A preferred base absent from the chain must not panic or
        // duplicate entries — it just degrades to the declared order.
        assert_eq!(
            order_index_bases(&bases, Some("elsewhere")),
            vec!["pypi", "tuna", "aliyun"]
        );
    }

    #[test]
    fn hash_appended_matches_whole_file_digest() {
        use sha2::Digest;
        use std::io::Write as _;
        let tmp = std::env::temp_dir().join(format!("nvoc-hash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join("blob.bin");
        let chunks: Vec<Vec<u8>> = vec![
            b"hello ".to_vec(),
            b"incremental ".to_vec(),
            vec![0xABu8; 3 * 1048576 + 5], // exercises the 1 MiB buffer loop
            b"tail".to_vec(),
        ];
        let mut hasher = sha2::Sha256::new();
        let mut hashed = 0u64;
        for chunk in &chunks {
            std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(&path)
                .unwrap()
                .write_all(chunk)
                .unwrap();
            hash_appended(&path, &mut hashed, &mut hasher).unwrap();
        }
        let incremental = sha256_hex(hasher.finalize().as_slice());
        let whole = sha256_hex(sha2::Sha256::digest(std::fs::read(&path).unwrap()).as_slice());
        assert_eq!(incremental, whole);
        assert_eq!(hashed, std::fs::metadata(&path).unwrap().len());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn collect_binaries_from_wheel_extracts_wanted_only() {
        use std::io::Write as _;
        let tmp = std::env::temp_dir().join(format!("nvoc-collect-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let wheel = tmp.join("fake.whl");
        let mut zw = zip::ZipWriter::new(std::fs::File::create(&wheel).unwrap());
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let (wanted_entry, wanted_name) = if cfg!(windows) {
            ("nvidia/cublas/bin/cublas64_13.dll", "cublas64_13.dll")
        } else {
            ("nvidia/cublas/lib/libcublas.so.13", "libcublas.so.13")
        };
        zw.start_file(wanted_entry, opts).unwrap();
        zw.write_all(b"dll-bytes").unwrap();
        // A second wanted entry exercises the parallel arm.
        let second = if cfg!(windows) {
            "nvidia/cublas/bin/cublasLt64_13.dll"
        } else {
            "nvidia/cublas/lib/libcublasLt.so.13"
        };
        zw.start_file(second, opts).unwrap();
        zw.write_all(b"lt-bytes").unwrap();
        // Both platforms' entries live in one wheel; the per-platform
        // predicate picks the right subset for each collector call below.
        zw.start_file("nvidia/cublas/lib/libcublas.so.13", opts)
            .unwrap();
        zw.write_all(b"dll-bytes").unwrap();
        zw.start_file("nvidia/cublas/lib/libcublasLt.so.13", opts)
            .unwrap();
        zw.write_all(b"lt-bytes").unwrap();
        zw.start_file("nvidia/cublas/bin/nvrtc64_134_0.alt.dll", opts)
            .unwrap();
        zw.write_all(b"alt-junk").unwrap();
        zw.start_file("license.txt", opts).unwrap();
        zw.write_all(b"junk").unwrap();
        // A symlink entry (zip stores the link target as content): inflating
        // it must NOT produce a text file that shadows the real .so via the
        // unversioned dlopen candidate.
        zw.add_symlink("nvidia/cublas/lib/libcublas.so", "libcublas.so.13", opts)
            .unwrap();
        zw.finish().unwrap();
        let out = tmp.join("cache");
        std::fs::create_dir_all(&out).unwrap();
        let n = collect_binaries_from_wheel(&wheel, cfg!(windows), &out).unwrap();
        assert_eq!(n, 2);
        assert_eq!(std::fs::read(out.join(wanted_name)).unwrap(), b"dll-bytes");
        let second_name = second.rsplit('/').next().unwrap();
        assert_eq!(std::fs::read(out.join(second_name)).unwrap(), b"lt-bytes");
        assert!(!out.join("nvrtc64_134_0.alt.dll").exists());
        assert!(!out.join("license.txt").exists());
        assert!(!out.join("libcublas.so").exists());
        // The Linux collector pass on the same wheel: collects exactly the
        // real versioned .so files, skips the symlink, the .alt build and
        // the non-.so junk.
        let out_linux = tmp.join("cache-linux");
        std::fs::create_dir_all(&out_linux).unwrap();
        let n_linux = collect_binaries_from_wheel(&wheel, false, &out_linux).unwrap();
        assert_eq!(n_linux, 2);
        assert_eq!(
            std::fs::read(out_linux.join("libcublas.so.13")).unwrap(),
            b"dll-bytes"
        );
        assert_eq!(
            std::fs::read(out_linux.join("libcublasLt.so.13")).unwrap(),
            b"lt-bytes"
        );
        // The wheel's symlink entry must not have been inflated as garbage;
        // the soname pass owns the unversioned link instead (unix hosts get
        // the real symlink, non-unix hosts get nothing).
        #[cfg(unix)]
        {
            let meta = std::fs::symlink_metadata(out_linux.join("libcublas.so")).unwrap();
            assert!(meta.is_symlink());
            assert_eq!(
                std::fs::read_link(out_linux.join("libcublas.so")).unwrap(),
                std::path::Path::new("libcublas.so.13")
            );
        }
        #[cfg(not(unix))]
        assert!(!out_linux.join("libcublas.so").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn wanted_entry_predicate_matches_walker_rules() {
        // .alt builds are skipped; the platform extension gate applies;
        // names arrive pre-lowercased (the walker lowercases first).
        assert!(is_wanted_binary("cublas64_13.dll", true));
        assert!(is_wanted_binary("cublaslt64_12.dll", true));
        assert!(!is_wanted_binary("nvrtc64_134_0.alt.dll", true));
        assert!(!is_wanted_binary("license.txt", true));
        assert!(!is_wanted_binary("libcublas.so.13", true));
        assert!(is_wanted_binary("libcublas.so.13", false));
        assert!(is_wanted_binary("libcublaslt.so.12", false));
        assert!(!is_wanted_binary("cublas64_13.dll", false));
    }
}
