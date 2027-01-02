use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, ensure};
use clap::Parser;
use nvoc_bench::http::{DEFAULT_HUB, upload};
use nvoc_bench::proto::{Client, Payload, SCHEMA, normalize_payload, validate_payload};
use nvoc_bench::unlock::{
    UnlockEvidence, arch_compatible, derive_compute_verified, load_compat_profile_v2,
    load_nvuu_unlock_v1, parse_pci_bdf, pci_arch, prefer_specific_arch, preflight_nvuu_unlock_v1,
};
use nvoc_cli_common::color;

#[derive(Parser)]
#[command(
    name = "nvbench",
    version,
    about = "Measure GPU GEMM throughput or submit a saved skyw-bench/v1 score"
)]
struct Args {
    /// Read an ssdiag nvuu-unlock/v1 report.
    #[arg(long, value_name = "PATH", conflicts_with = "compat_json")]
    unlock_json: Option<PathBuf>,
    /// Read a collect_compat.py nvuu-compat-profile/2 report.
    #[arg(long, value_name = "PATH")]
    compat_json: Option<PathBuf>,
    /// Use a saved payload or submission. Skips CUDA and live hardware discovery.
    #[arg(long, value_name = "PATH")]
    from_receipt: Option<PathBuf>,
    /// Save the public payload without a challenge or proof.
    #[arg(long, value_name = "PATH")]
    save: Option<PathBuf>,
    /// Submit without prompting.
    #[arg(long, conflicts_with = "no_upload")]
    upload: bool,
    /// Skip the submission prompt and keep results local.
    #[arg(long)]
    no_upload: bool,
    /// Emit one JSON object. Upload only with explicit --upload.
    #[arg(long)]
    json: bool,
    #[arg(long, value_name = "URL", default_value = DEFAULT_HUB)]
    hub: String,
    /// Public nickname, up to 24 ASCII letters, digits, dots, dashes or underscores.
    #[arg(long, value_name = "NAME")]
    nick: Option<String>,
    /// CUDA ordinal (default 0). Required to select a card in a multi-GPU report.
    #[arg(long, value_name = "N")]
    gpu_index: Option<u32>,
    /// Known stock TPC count for this SKU.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(i32).range(1..))]
    stock_tpc: Option<i32>,
    /// Optional unlocker version to include in the public record.
    #[arg(long, value_name = "VER")]
    unlocker_ver: Option<String>,
    /// Timed iterations per precision.
    #[arg(long, value_name = "N", default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=100000))]
    iters: u32,
    /// Provision a specific CUDA runtime version.
    #[arg(long, value_name = "VER", conflicts_with = "cuda_lib_dir")]
    cuda_lib_version: Option<String>,
    /// CUDA package mirror (tuna, aliyun or an index URL).
    #[arg(long, value_name = "M")]
    cuda_lib_mirror: Option<String>,
    /// Use local CUDA libraries and skip provisioning downloads.
    #[arg(long, value_name = "DIR")]
    cuda_lib_dir: Option<PathBuf>,
}

fn find_unlock(args: &Args) -> Option<PathBuf> {
    if args.from_receipt.is_some() || args.compat_json.is_some() || args.unlock_json.is_some() {
        return args.unlock_json.clone();
    }
    let local = PathBuf::from("unlock.json");
    if local.is_file() {
        return Some(local);
    }
    let path = std::env::current_exe().ok()?.with_file_name("unlock.json");
    path.is_file().then_some(path)
}

// Windows MetadataExt::file_index is unstable on the workspace MSRV.
// FILE_ID_INFO covers hard links that canonicalizing two paths would miss.
#[cfg(windows)]
fn file_id(path: &Path) -> io::Result<[u64; 3]> {
    use std::os::windows::io::{AsRawHandle, RawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            handle: RawHandle,
            class: i32,
            info: *mut std::ffi::c_void,
            len: u32,
        ) -> i32;
    }
    let file = fs::File::open(path)?;
    let mut id = [0u64; 3];
    // SAFETY: class FileIdInfo (18) writes a u64 volume serial and 16 ID bytes.
    // The handle stays open and the output buffer is aligned and sized for both.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            18,
            id.as_mut_ptr().cast(),
            std::mem::size_of_val(&id) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(id)
}

fn check_save(save: &Path, input: &Path) -> Result<()> {
    #[cfg(unix)]
    let same = {
        use std::os::unix::fs::MetadataExt;
        let a = fs::metadata(input)?;
        let b = fs::metadata(save)?;
        a.dev() == b.dev() && a.ino() == b.ino()
    };
    #[cfg(windows)]
    let same = match (file_id(save), file_id(input)) {
        (Ok(a), Ok(b)) => a == b,
        _ => fs::canonicalize(save)? == fs::canonicalize(input)?,
    };
    #[cfg(not(any(unix, windows)))]
    let same = fs::canonicalize(save)? == fs::canonicalize(input)?;
    ensure!(!same, "--save would overwrite input {}", input.display());
    Ok(())
}

fn read_json(path: &Path) -> Result<String> {
    fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))
}

fn import(json: &str) -> Result<Payload> {
    // Submission embeds the payload at its root. Ignore any old proof and
    // any private diagnostic extensions instead of forwarding untyped JSON.
    let mut p: Payload = serde_json::from_str(json)?;
    if let Some(oc) = &mut p.oc {
        if oc.tuned_by.eq_ignore_ascii_case("nvoc") {
            oc.tuned_by.clear();
        }
        if oc.vf_curve_mhz_mv.is_empty()
            && [
                oc.power_limit_w,
                oc.core_offset_mhz,
                oc.mem_offset_mhz,
                oc.volt_offset_uv,
            ]
            .into_iter()
            .all(|v| v.unwrap_or_default() == 0)
        {
            p.oc = None;
        }
    }
    normalize_payload(&mut p);
    validate_payload(&p)?;
    Ok(p)
}

fn validate_metadata_args(args: &Args) -> Result<()> {
    if let Some(nick) = &args.nick {
        let nick = nick.trim();
        ensure!(
            nick.len() <= 24
                && nick
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)),
            "nickname must be at most 24 ASCII letters, digits, underscores, dots or hyphens"
        );
    }
    if let Some(ver) = &args.unlocker_ver {
        let ver = ver.trim();
        ensure!(
            ver.len() <= 32
                && ver
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b)),
            "invalid unlocker version"
        );
    }
    Ok(())
}

fn merge(p: &mut Payload, card: UnlockEvidence, bdf: Option<&str>) -> Result<()> {
    let g = &mut p.gpu;
    let other = card.gpu;
    for (field, value) in [
        (&mut g.pci_id, other.pci_id),
        (&mut g.subsys_id, other.subsys_id),
    ] {
        ensure!(
            field.is_empty() || value.is_empty() || field.trim().eq_ignore_ascii_case(&value),
            "GPU identity mismatch in unlock report"
        );
        if field.is_empty() {
            *field = value;
        }
    }
    if let (Some(live), Some(report)) = (bdf, card.pci_bdf) {
        ensure!(
            parse_pci_bdf(live)? == parse_pci_bdf(&report)?,
            "PCI address mismatch in unlock report"
        );
    }
    let expected_arch = pci_arch(&g.pci_id);
    ensure!(
        arch_compatible(&g.arch, &other.arch),
        "GPU architecture mismatch in unlock report"
    );
    ensure!(
        other.arch.is_empty()
            || expected_arch.is_empty()
            || arch_compatible(expected_arch, &other.arch),
        "GPU architecture mismatch against PCI ID in unlock report"
    );
    g.arch = prefer_specific_arch(&g.arch, &other.arch);
    for (label, field, value) in [
        ("vbios", &mut g.vbios, other.vbios),
        ("driver", &mut g.driver, other.driver),
    ] {
        ensure!(
            field.is_empty() || value.is_empty() || field.trim().eq_ignore_ascii_case(&value),
            "GPU {label} mismatch in unlock report"
        );
        if field.is_empty() {
            *field = value;
        }
    }
    if g.name.is_empty() {
        g.name = other.name;
    }
    let existing = &mut p.unlock;
    let incoming = card.unlock;
    for (field, cur, next) in [
        ("active_tpc", &mut existing.active_tpc, incoming.active_tpc),
        ("stock_tpc", &mut existing.stock_tpc, incoming.stock_tpc),
        ("die_tpc", &mut existing.die_tpc, incoming.die_tpc),
        ("bar1_mib", &mut existing.bar1_mib, incoming.bar1_mib),
    ] {
        if *cur == 0 {
            *cur = next;
        } else if next != 0 && *cur != next {
            anyhow::bail!(
                "conflicting {field} between unlock report ({next}) and measurement ({cur})"
            );
        }
    }
    for (field, cur, next) in [
        ("pmc_boot_0", &mut existing.pmc_boot_0, incoming.pmc_boot_0),
        ("feat_plm", &mut existing.feat_plm, incoming.feat_plm),
        ("ss0", &mut existing.ss0, incoming.ss0),
        ("ss1", &mut existing.ss1, incoming.ss1),
        ("readout1", &mut existing.readout1, incoming.readout1),
    ] {
        let next = next.trim().to_ascii_lowercase();
        if cur.trim().is_empty() {
            *cur = next;
        } else if !next.is_empty() && !cur.trim().eq_ignore_ascii_case(&next) {
            anyhow::bail!(
                "conflicting {field} between unlock report ({next}) and measurement ({cur})"
            );
        }
    }
    if incoming.evidence.as_deref() == Some("register_verified") {
        let cur_status = existing.status.trim().to_ascii_lowercase();
        let next_status = incoming.status.trim().to_ascii_lowercase();
        if existing.evidence.as_deref() == Some("register_verified")
            && !cur_status.is_empty()
            && cur_status != "unknown"
            && !next_status.is_empty()
            && next_status != "unknown"
            && cur_status != next_status
        {
            anyhow::bail!(
                "conflicting unlock status between unlock report ({next_status}) and measurement ({cur_status})"
            );
        }
        existing.evidence = incoming.evidence;
        if !next_status.is_empty() && (next_status != "unknown" || cur_status.is_empty()) {
            existing.status = next_status;
        }
    }
    Ok(())
}

#[cfg(any(feature = "cuda11", feature = "cuda12", feature = "cuda13"))]
mod live {
    use super::*;
    use cli_stressor_rs::{BenchSuiteConfig, run_gemm4k_v1};
    use nvoc_bench::proto::{Bench, public_model};

    // The shared CUDA backend prints diagnostics to stdout, including during
    // DLL provisioning. Redirect only while driving it in this CLI process.
    #[cfg(unix)]
    fn diagnostics<T>(run: impl FnOnce() -> T) -> io::Result<T> {
        use std::os::fd::{AsFd, AsRawFd};
        unsafe extern "C" {
            fn dup2(old: i32, new: i32) -> i32;
        }
        let redirect = |fd| {
            // SAFETY: both descriptors remain open across dup2.
            if unsafe { dup2(fd, 1) } < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        };
        let original = io::stdout().as_fd().try_clone_to_owned()?;
        redirect(2)?;
        let result = run();
        let flush = io::stdout().flush();
        redirect(original.as_raw_fd())?;
        flush?;
        Ok(result)
    }

    #[cfg(windows)]
    fn diagnostics<T>(run: impl FnOnce() -> T) -> io::Result<T> {
        use std::os::windows::io::{AsRawHandle, RawHandle};
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetStdHandle(which: u32, handle: RawHandle) -> i32;
        }
        let redirect = |handle| {
            // SAFETY: SetStdHandle borrows these process-owned console handles.
            if unsafe { SetStdHandle(-11i32 as u32, handle) } == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        };
        let original = io::stdout().as_raw_handle();
        redirect(io::stderr().as_raw_handle())?;
        let result = run();
        let flush = io::stdout().flush();
        redirect(original)?;
        flush?;
        Ok(result)
    }

    pub(super) fn measure(
        args: &Args,
        p: &mut Payload,
        has_report: bool,
    ) -> Result<Option<String>> {
        let cfg = BenchSuiteConfig {
            gpu_index: args.gpu_index.unwrap_or_default(),
            iters: args.iters,
            cuda_lib_version: args.cuda_lib_version.clone(),
            cuda_lib_mirror: args.cuda_lib_mirror.clone(),
            cuda_lib_dir: args.cuda_lib_dir.clone(),
            ..BenchSuiteConfig::default()
        };
        let r = diagnostics(|| run_gemm4k_v1(&cfg))?.map_err(anyhow::Error::msg)?;
        match nvoc_bench::collect::collect(cfg.gpu_index, r.pci_bdf.as_deref()) {
            Ok(hw) => {
                p.gpu = hw.gpu;
                if p.gpu.name.is_empty() {
                    p.gpu.name = public_model(r.device_name.as_deref().unwrap_or_default());
                }
                p.oc = hw.oc;
                p.unlock.bar1_mib = hw.bar1_mib.unwrap_or_default();
            }
            Err(err) if has_report => {
                eprintln!("nvbench: NVML unavailable ({err:#}); using unlock report identity");
                if p.gpu.name.is_empty() {
                    p.gpu.name = public_model(r.device_name.as_deref().unwrap_or_default());
                }
            }
            Err(err) => return Err(err),
        }
        p.unlock.active_tpc = r.active_tpc_count.unwrap_or_default() as i32;
        p.bench = Some(Bench {
            suite: r.suite,
            matrix_n: r.matrix_n,
            iters: r.iters,
            fp16_tflops: r.fp16_tflops,
            bf16_tflops: r.bf16_tflops,
            tf32_tflops: r.tf32_tflops,
            fp32_tflops: r.fp32_tflops,
            clock_med_mhz: r.clock_med_mhz,
            clock_max_mhz: r.clock_max_mhz,
            power_med_w: r.power_med_w,
            power_max_w: r.power_max_w,
            temp_max_c: r.temp_max_c,
            rel_err: r.rel_err,
            sdc_errors: r.sdc_errors,
        });
        Ok(r.pci_bdf)
    }
}

fn prepare(args: &Args) -> Result<Payload> {
    validate_metadata_args(args)?;
    let unlock = find_unlock(args);
    if let Some(save) = &args.save
        && save.try_exists()?
    {
        for path in [&args.from_receipt, &unlock, &args.compat_json]
            .into_iter()
            .flatten()
        {
            check_save(save, path)?;
        }
    }
    let unlock_raw = unlock.as_deref().map(read_json).transpose()?;
    let compat_raw = args.compat_json.as_deref().map(read_json).transpose()?;
    if let Some(raw) = &unlock_raw {
        preflight_nvuu_unlock_v1(raw, args.gpu_index.map(|i| i as usize))?;
    }
    let preflight_compat = compat_raw
        .as_deref()
        .map(load_compat_profile_v2)
        .transpose()?;
    let has_report = unlock_raw.is_some() || preflight_compat.is_some();
    let (mut p, bdf) = if let Some(path) = &args.from_receipt {
        (import(&read_json(path)?)?, None)
    } else {
        let payload = Payload {
            schema: SCHEMA.into(),
            client: Client {
                tool: "nvbench".into(),
                ver: env!("CARGO_PKG_VERSION").into(),
                os: std::env::consts::OS.into(),
                ..Client::default()
            },
            ..Payload::default()
        };
        #[cfg(any(feature = "cuda11", feature = "cuda12", feature = "cuda13"))]
        {
            if !has_report {
                nvoc_bench::collect::preflight_nvml()?;
            }
            let mut payload = payload;
            let bdf = live::measure(args, &mut payload, has_report)?;
            (payload, bdf)
        }
        #[cfg(not(any(feature = "cuda11", feature = "cuda12", feature = "cuda13")))]
        {
            ensure!(
                has_report,
                "nvbench was built without CUDA support. Use --from-receipt or build with --features cuda12"
            );
            (payload, None::<String>)
        }
    };
    let evidence = if let Some(raw) = &unlock_raw {
        if let Some(live_bdf) = bdf.as_deref() {
            Some(nvoc_bench::unlock::load_nvuu_unlock_v1_for_bdf(
                raw, live_bdf,
            )?)
        } else {
            Some(load_nvuu_unlock_v1(
                raw,
                args.gpu_index.map(|i| i as usize),
            )?)
        }
    } else {
        preflight_compat
    };
    let has_import = evidence.is_some();
    if let Some(card) = evidence {
        merge(&mut p, card, bdf.as_deref())?;
    }
    if let Some(ref nick) = args.nick {
        p.client.nick.clone_from(nick);
    }
    if let Some(ref version) = args.unlocker_ver {
        p.client.unlocker_ver.clone_from(version);
    }
    let u = &mut p.unlock;
    if let Some(stock) = args.stock_tpc {
        u.stock_tpc = stock;
    }
    if (args.from_receipt.is_none() || has_import || args.stock_tpc.is_some())
        && u.evidence.as_deref() != Some("register_verified")
        && [&u.ss0, &u.ss1, &u.feat_plm, &u.readout1]
            .iter()
            .all(|s| s.is_empty())
    {
        let result = derive_compute_verified(
            &p.gpu,
            u.bar1_mib,
            Some(u.active_tpc),
            Some(u.stock_tpc),
            p.bench.as_ref(),
        );
        u.status = result.status;
        u.evidence = result.evidence;
    }
    normalize_payload(&mut p);
    Ok(p)
}

fn scorecard(p: &Payload) {
    let g = &p.gpu;
    let u = &p.unlock;
    println!(
        "{}",
        color::stylize_title(&format!("NVBench  {}  {}  {}", g.name, g.pci_id, g.arch))
    );
    if let Some(b) = &p.bench {
        println!(
            "{}   {} × {}   {} iterations",
            b.suite, b.matrix_n, b.matrix_n, b.iters
        );
        for (name, rate) in [
            ("FP32", b.fp32_tflops),
            ("TF32", b.tf32_tflops),
            ("FP16", b.fp16_tflops),
            ("BF16", b.bf16_tflops),
        ] {
            if rate > 0.0 {
                println!("  {name}  {rate:>8.2} TFLOPS");
            } else {
                println!("  {name}   unavailable");
            }
        }
        println!(
            "Median / peak   {} / {} MHz   {:.1} / {:.1} W   peak {} °C",
            b.clock_med_mhz, b.clock_max_mhz, b.power_med_w, b.power_max_w, b.temp_max_c
        );
        println!(
            "Integrity   {} SDC errors   relative error {:.3e}",
            b.sdc_errors, b.rel_err
        );
    }
    let count = |n: i32| if n > 0 { n.to_string() } else { "—".into() };
    println!(
        "Unlock   {}   {}   active / stock TPCs {} / {}   BAR1 {} MiB",
        u.status,
        u.evidence.as_deref().unwrap_or("unverified"),
        count(u.active_tpc),
        count(u.stock_tpc),
        count(u.bar1_mib)
    );
}

fn wants_upload(args: &Args) -> Result<bool> {
    if args.upload {
        return Ok(true);
    }
    if args.no_upload || args.json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Ok(false);
    }
    print!("Submit this result to {}? [y/N] ", args.hub);
    io::stdout().flush()?;
    let mut reply = String::new();
    io::stdin().read_line(&mut reply)?;
    Ok(matches!(
        reply.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

fn run(args: &Args) -> Result<()> {
    let p = prepare(args)?;
    if !args.json {
        scorecard(&p);
    }
    validate_payload(&p)?;
    if let Some(path) = &args.save {
        fs::write(path, serde_json::to_vec_pretty(&p)?)
            .with_context(|| format!("saving {}", path.display()))?;
    }
    if let Some(b) = &p.bench
        && b.sdc_errors > 0
    {
        anyhow::bail!(
            "GEMM integrity failure ({} SDC errors), submission disabled",
            b.sdc_errors
        );
    }
    let receipt = if wants_upload(args)? {
        Some(upload(&args.hub, &p)?)
    } else {
        None
    };
    if args.json {
        let mut json = serde_json::to_value(&p)?;
        if let Some(r) = receipt {
            json["receipt"] = serde_json::to_value(r)?;
        }
        println!("{json}");
    } else if let Some(r) = receipt {
        let url = if r.url.starts_with('/') {
            format!("{}{}", args.hub.trim_end_matches('/'), r.url)
        } else {
            r.url
        };
        println!("{}   {url}", r.tier);
        if !r.reason.is_empty() {
            println!("{}", r.reason);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(e) if e.use_stderr() && std::env::args_os().any(|arg| arg == "--json") => {
            println!("{}", serde_json::json!({"error": e.to_string()}));
            return ExitCode::from(2);
        }
        Err(e) => e.exit(),
    };
    color::init(args.json || !io::stdout().is_terminal());
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if args.json {
                println!("{}", serde_json::json!({"error": format!("{e:#}")}));
            } else {
                eprintln!("nvbench: {e:#}");
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAVED: &str = r#"{"schema":"skyw-bench/v1","client":{"tool":"nvbench"},
        "gpu":{"pci_id":"10de:2216","name":"NVIDIA GeForce RTX 3080 host01"},
        "unlock":{"status":"unknown","active_tpc":34},"oc":{"tuned_by":"nvoc"},
        "challenge":"old","pow_nonce":999,"canary_digest":"old"}"#;

    #[test]
    fn import_never_replays_proofs_or_invents_oc() {
        let p = import(SAVED).unwrap();
        assert!(p.oc.is_none());
        assert_eq!(p.gpu.name, "NVIDIA GeForce RTX 3080");
        let encoded = serde_json::to_string(&p).unwrap();
        assert!(!encoded.contains("old"));
        assert!(import(&encoded).is_ok());
        let measured = SAVED.replace(
            r#""tuned_by":"nvoc""#,
            r#""tuned_by":"nvoc","core_offset_mhz":-40"#,
        );
        let oc = import(&measured).unwrap().oc.unwrap();
        assert_eq!(oc.core_offset_mhz, Some(-40));
        assert!(oc.tuned_by.is_empty());
    }

    #[test]
    fn save_cannot_replace_inputs_even_via_aliases() {
        let dir = std::env::temp_dir().join(format!("nvbench-alias-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let input = dir.join("input.json");
        fs::write(&input, SAVED).unwrap();
        for flag in ["--from-receipt", "--unlock-json", "--compat-json"] {
            let args = Args::parse_from([
                "nvbench",
                flag,
                input.to_str().unwrap(),
                "--save",
                input.to_str().unwrap(),
            ]);
            assert!(
                prepare(&args)
                    .unwrap_err()
                    .to_string()
                    .contains("overwrite")
            );
        }
        #[cfg(any(unix, windows))]
        {
            let hard = dir.join("hard");
            fs::hard_link(&input, &hard).unwrap();
            assert!(check_save(&hard, &input).is_err());
            fs::remove_file(hard).unwrap();
        }
        #[cfg(unix)]
        {
            let sym = dir.join("sym");
            std::os::unix::fs::symlink(&input, &sym).unwrap();
            assert!(check_save(&sym, &input).is_err());
            fs::remove_file(sym).unwrap();
        }
        assert_eq!(read_json(&input).unwrap(), SAVED);
        fs::remove_file(input).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn only_matching_evidence_can_supplement_a_saved_measurement() {
        let mut p = import(SAVED).unwrap();
        let json = r#"{"schema":"nvuu-unlock/v1","gpus":[{"pci_id":"10de:2216",
          "pci_bdf":"0000:01:00.0","feat_plm":"0xffffffff",
          "ss0":"0x88888888","ss1":"0x00000008","active_tpc":null}]}"#;
        let card = load_nvuu_unlock_v1(json, None).unwrap();
        assert!(merge(&mut p.clone(), card.clone(), Some("0000:02:00.0")).is_err());
        merge(&mut p, card.clone(), Some("00000000:01:00.0")).unwrap();
        assert_eq!(p.unlock.active_tpc, 34);
        assert_eq!(p.unlock.evidence.as_deref(), Some("register_verified"));
        assert_eq!(p.unlock.status, "unlocked");
        let chip_only_json = r#"{"schema":"nvuu-unlock/v1","gpus":[{"pci_id":"10de:2216",
          "pci_bdf":"01:00.0","pmc_boot_0":"0xb72000a1","bar1_mib":16384}]}"#;
        let chip_only = load_nvuu_unlock_v1(chip_only_json, None).unwrap();
        merge(&mut p, chip_only, Some("0000:01:00.0")).unwrap();
        assert_eq!(p.unlock.evidence.as_deref(), Some("register_verified"));
        assert_eq!(p.unlock.status, "unlocked");
        assert_eq!(p.unlock.ss0, "0x88888888");
        assert_eq!(p.unlock.feat_plm, "0xffffffff");
        assert_eq!(p.unlock.pmc_boot_0, "0xb72000a1");
        assert_eq!(p.unlock.bar1_mib, 16384);
        let conflict_reg = load_nvuu_unlock_v1(
            r#"{"schema":"nvuu-unlock/v1","gpus":[{"pci_id":"10de:2216","ss0":"0x11111111"}]}"#,
            None,
        )
        .unwrap();
        assert!(merge(&mut p.clone(), conflict_reg, None).is_err());
        let conflict_arch = load_nvuu_unlock_v1(
            r#"{"schema":"nvuu-unlock/v1","gpus":[{"pci_id":"10de:2216","pmc_boot_0":"0x192000a1"}]}"#,
            None,
        )
        .unwrap();
        assert!(merge(&mut p.clone(), conflict_arch, None).is_err());
        let stale_json = r#"{"schema":"nvuu-unlock/v1","gpus":[{"pci_id":"10de:2216",
          "pci_bdf":"0000:01:00.0","ss0":"0x88888888","ss1":"0x00000008","active_tpc":38}]}"#;
        let stale = load_nvuu_unlock_v1(stale_json, None).unwrap();
        assert!(merge(&mut p.clone(), stale, Some("0000:01:00.0")).is_err());
        p.gpu.pci_id = "10de:2488".into();
        assert!(merge(&mut p, card, None).is_err());
    }
}
