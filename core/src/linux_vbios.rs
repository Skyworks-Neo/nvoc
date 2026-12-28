//! Linux GSP vBIOS override 运行时车道（B′，2026-11-29）。
//!
//! nvoc 自载内核补丁（[`crate::module_patch`]）后的用户态侧：payload 安装、
//! modprobe 参数管理、热应用（单卡 unbind/bind）/ 模块重载、状态对账、回退。
//! 对应 Windows 的 devreg 车道（`vbios_override.rs`）+ `--auto-apply`。
//!
//! 机制依据（stock 620.70.06 源码核实，详见
//! docs/reverse-engineering/vbios/linux-vbios-runtime-override-eval.md §6）：
//! - payload 在 **probe 期**经 `NVreg_RegistryBinaryFilePerDevice` →
//!   `request_firmware("nvidia/<rel>")` 读入该卡 registry（nv-pci.c）
//! - mode=2/size 走 `NVreg_RegistryDwordsPerDevice`（模块参数 → modprobe.d）
//! - boot args 每次 GPU attach 重做 → 覆盖 payload（**字节数不变**）+
//!   unbind/bind 即热换镜像；字节数变了必须重载模块（Size 是模块参数）
//! - 坏 payload → GSP 拒收回落 stock；删除 conf + 重载 → 全量回退
//!
//! 可测性：全部文件面操作以 `root` 为界（生产 = `/`），测试传临时根；
//! shell 出口（rmmod/modprobe/dmesg/modinfo/make/nvidia-smi）为薄包装，
//! 纯逻辑（重载计划/conf 解析）独立成可测函数。模块本身仅在 Linux 编译；
//! CLI 的 Windows 入口只保留 Linux-only 拒绝桩。

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::error::Error;
use crate::module_patch::{self, PatchReport};
use crate::result::VbiosSurfacePatch;
use crate::vbios::payload::{self, Payload};
use crate::vbios::tables_v3::RailRole;

/// 兼容性查询：本模块仅在 Linux 编译，因此恒为 true。
pub fn platform_supported() -> bool {
    cfg!(target_os = "linux")
}

// ── 基础助手 ────────────────────────────────────────────────────────────

fn run_cmd(mut cmd: Command, what: &str) -> Result<String, Error> {
    let out = cmd
        .output()
        .map_err(|e| Error::from(format!("{what}: spawn failed ({e})")))?;
    if !out.status.success() {
        return Err(Error::from(format!(
            "{what}: exit {} — {}",
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Resolve a helper tool the way a root/login shell would: honor `PATH`
/// first, then fall back to the standard sbin/bin directories. Debian's
/// non-login `PATH` omits `/usr/sbin` and `/sbin`, where kmod installs
/// `modinfo`, `depmod`, `rmmod`, and `modprobe`; without this fallback
/// `build-vbios-module` failed its modinfo marker check as user `dolphin`
/// even though the binaries were present.
fn resolve_tool(prog: &str) -> PathBuf {
    resolve_tool_with_path(prog, std::env::var_os("PATH").as_deref())
}

/// Injectable-PATH variant (pure for tests): the sbin fallback must be
/// reachable without mutating process state.
fn resolve_tool_with_path(prog: &str, path_env: Option<&std::ffi::OsStr>) -> PathBuf {
    if prog.contains('/') {
        return PathBuf::from(prog);
    }
    let mut candidates = Vec::new();
    if let Some(path) = path_env {
        candidates.extend(std::env::split_paths(path).map(|dir| dir.join(prog)));
    }
    candidates.extend(
        ["/usr/local/sbin", "/usr/sbin", "/sbin", "/usr/bin", "/bin"]
            .iter()
            .map(|dir| Path::new(dir).join(prog)),
    );
    candidates
        .into_iter()
        .find(|candidate| is_executable_file(candidate))
        .unwrap_or_else(|| PathBuf::from(prog))
}

/// A candidate is only usable when it is a file AND executable (a plain
/// 0644 file earlier on PATH must not shadow the real tool — Command::new
/// would fail with EACCES instead of continuing the search).
#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.is_file()
        && path
            .metadata()
            .map(|meta| meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

fn run_args(prog: &str, args: &[&str], what: &str) -> Result<String, Error> {
    run_cmd(
        {
            let mut c = Command::new(resolve_tool(prog));
            c.args(args);
            c
        },
        what,
    )
}

fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    let d = h.finalize();
    d.iter().map(|b| format!("{b:02x}")).collect()
}

// ── GPU 发现（/proc + /sys，零 NVML 依赖）───────────────────────────────

/// 一张 NVIDIA GPU 的身份（BDF + PCI ID + 型号）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuIdentity {
    /// PCI 域:总线:设备.功能（如 `0000-03-00-0`）。
    pub bdf: String,
    pub vendor: u16,
    pub device: u16,
    pub model: String,
}

/// 枚举 `/proc/driver/nvidia/gpus/*/information`（驱动已加载才可见）。
pub fn discover_gpus(root: &Path) -> Result<Vec<GpuIdentity>, Error> {
    let dir = root.join("proc/driver/nvidia/gpus");
    let entries = std::fs::read_dir(&dir)
        .map_err(|e| Error::from(format!("linux vbios: cannot list {} ({e})", dir.display())))?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let bdf = entry.file_name().to_string_lossy().to_string();
        let info = std::fs::read_to_string(entry.path().join("information")).unwrap_or_default();
        let model = info
            .lines()
            .find(|l| l.trim_start().starts_with("Model:"))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_string())
            .unwrap_or_else(|| "unknown model".to_string());
        let sys = root.join("sys/bus/pci/devices").join(&bdf);
        let read_id = |name: &str| -> u16 {
            std::fs::read_to_string(sys.join(name))
                .ok()
                .and_then(|s| u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok())
                .unwrap_or(0)
        };
        out.push(GpuIdentity {
            bdf,
            vendor: read_id("vendor"),
            device: read_id("device"),
            model,
        });
    }
    out.sort_by(|a, b| a.bdf.cmp(&b.bdf));
    Ok(out)
}

/// 选卡：`Some(bdf)` 精确匹配（列出可选）；None → 恰一张时自动选。
pub fn select_device(root: &Path, requested: Option<&str>) -> Result<GpuIdentity, Error> {
    let gpus = discover_gpus(root)?;
    if gpus.is_empty() {
        return Err(Error::from(
            "linux vbios: no NVIDIA GPUs in /proc/driver/nvidia/gpus — driver not loaded?",
        ));
    }
    match requested {
        Some(bdf) => gpus.iter().find(|g| g.bdf == bdf).cloned().ok_or_else(|| {
            Error::from(format!(
                "linux vbios: device {bdf} not found; available:\n{}",
                gpus.iter()
                    .map(|g| format!(
                        "  {}  {:04x}:{:04x}  {}",
                        g.bdf, g.vendor, g.device, g.model
                    ))
                    .collect::<Vec<_>>()
                    .join("\n")
            ))
        }),
        None => {
            if gpus.len() == 1 {
                Ok(gpus[0].clone())
            } else {
                Err(Error::from(format!(
                    "linux vbios: multiple GPUs and no --device:\n{}",
                    gpus.iter()
                        .map(|g| format!(
                            "  {}  {:04x}:{:04x}  {}",
                            g.bdf, g.vendor, g.device, g.model
                        ))
                        .collect::<Vec<_>>()
                        .join("\n")
                )))
            }
        }
    }
}

/// minor number → BDF（扫 `/proc/driver/nvidia/gpus/*/information` 的
/// `Device Minor:` 行）——NVML 侧只给 minor，sysfs ROM 路径要 BDF。
pub fn bdf_for_minor(root: &Path, minor: u32) -> Result<String, Error> {
    let gpus = discover_gpus(root)?;
    for entry in std::fs::read_dir(root.join("proc/driver/nvidia/gpus"))
        .map_err(|e| Error::from(format!("linux vbios: cannot list gpus ({e})")))?
        .flatten()
    {
        let info = std::fs::read_to_string(entry.path().join("information")).unwrap_or_default();
        for line in info.lines() {
            if let Some(rest) = line.trim_start().strip_prefix("Device Minor:")
                && rest.trim().parse::<u32>() == Ok(minor)
            {
                return Ok(entry.file_name().to_string_lossy().to_string());
            }
        }
    }
    let _ = &gpus;
    Err(Error::from(format!(
        "linux vbios: no GPU with NVML minor {minor} in /proc/driver/nvidia/gpus"
    )))
}

/// sysfs ROM dump（`echo 1 > …/rom` → 读 → `echo 0 > …/rom`；需 root）。
pub fn read_sysfs_rom(root: &Path, bdf: &str) -> Result<Vec<u8>, Error> {
    let rom = root.join("sys/bus/pci/devices").join(bdf).join("rom");
    // Some GPUs/platforms expose no PCI option-ROM BAR (integrated/SoC parts,
    // passive server cards, or firmware-restricted configurations), so the
    // attribute does not exist at all. Keep the "no option-ROM" capability
    // wording without assuming a specific SoC generation.
    if !rom.exists() {
        return Err(Error::from(format!(
            "linux vbios: {bdf} exposes no option-ROM sysfs attribute (no ROM BAR exposed: \
             integrated/SoC GPU, platform or firmware restricted); the raw VBIOS image is \
             not readable via pci-sysfs on this platform"
        )));
    }
    std::fs::write(&rom, "1").map_err(|e| {
        Error::from(format!(
            "linux vbios: cannot enable {} ({e}; root?)",
            rom.display()
        ))
    })?;
    let data = std::fs::read(&rom).unwrap_or_default();
    let _ = std::fs::write(&rom, "0");
    if data.is_empty() {
        return Err(Error::from(format!(
            "linux vbios: {} read back empty (in use by another reader?)",
            rom.display()
        )));
    }
    Ok(data)
}

// ── 补丁集（复用 Windows 整镜像车道的助手，双 target）──────────────────

/// Linux payload 阶段的补丁目标集（与 set-vbios-override 的字段同语义）。
#[derive(Debug, Clone, Default)]
pub struct VbiosPatchSet {
    /// 功耗预算 cap 条目（BIT 'P'+0x2C，tag 0x21）峰值瓦特——nvidia-smi
    /// Max Power Limit 的源头，功耗墙第一写点。
    pub power_peak_mw: Option<u32>,
    /// 同一 cap 条目的 min/default 域（`--power-min-w` / `--power-default`）。
    pub power_minimum_mw: Option<u32>,
    pub power_default_mw: Option<u32>,
    /// 任意 Policies 行的 min/default/max（`--power-policy`）。
    pub power_policy_override: Option<crate::operation::PowerPolicyOverride>,
    pub voltage_walls_mv: Vec<(RailRole, f64)>,
    pub thermal_temps: Vec<(usize, [i16; 3])>,
    pub factory_clock_khz: Vec<(usize, i64)>,
    pub factory_offset_khz: Vec<(usize, i64)>,
    /// 出厂时钟旗标（`is_clock`, index, flag）。
    pub factory_flags: Vec<(bool, usize, u8)>,
    /// Pascal 任意 VP profile（id, 三档 MHz）。
    pub pascal_profile_limits: Vec<(u8, [f64; 3])>,
    pub pascal_p0_limits: Option<[f64; 3]>,
    /// Turing+/Ampere/Ada VPState P0 上限（三档 MHz）。
    pub vp_p0_limits: Option<[f64; 3]>,
    /// Turing+/Ampere/Ada 任意 VP profile（id, 三档 MHz）。
    pub vp_profile_limits: Vec<(u8, [f64; 3])>,
    pub fan_force: Vec<(usize, Option<u8>)>,
    pub perf_cf_targets: Vec<(usize, u32)>,
    pub perf_cf_policies: Vec<(usize, bool)>,
    pub pascal_ladder_mhz: Option<f64>,
    pub vp_ladder_mhz: Option<f64>,
    /// GPC/V/F offset 全局门（i16 MHz）与 domain。
    pub vf_offset_range: Option<(i16, i16)>,
    pub vf_domain: usize,
}

impl VbiosPatchSet {
    pub fn is_empty(&self) -> bool {
        self.power_peak_mw.is_none()
            && self.power_minimum_mw.is_none()
            && self.power_default_mw.is_none()
            && self.power_policy_override.is_none()
            && self.voltage_walls_mv.is_empty()
            && self.thermal_temps.is_empty()
            && self.factory_clock_khz.is_empty()
            && self.factory_offset_khz.is_empty()
            && self.factory_flags.is_empty()
            && self.pascal_profile_limits.is_empty()
            && self.pascal_p0_limits.is_none()
            && self.vp_p0_limits.is_none()
            && self.vp_profile_limits.is_empty()
            && self.fan_force.is_empty()
            && self.perf_cf_targets.is_empty()
            && self.perf_cf_policies.is_empty()
            && self.pascal_ladder_mhz.is_none()
            && self.vp_ladder_mhz.is_none()
            && self.vf_offset_range.is_none()
    }
}

/// 就地应用补丁集（GB20x → 3x 族分派与 set-vbios-override 同一条管线）；
/// legacy checksum 由 [`payload::build_payload`] 兜底修复。
pub fn apply_patch_set(
    img: &mut [u8],
    set: &VbiosPatchSet,
    notes: &mut Vec<String>,
) -> Result<Vec<VbiosSurfacePatch>, Error> {
    let mut patches = Vec::new();
    if set.power_minimum_mw.is_some() || set.power_default_mw.is_some() {
        for p in crate::vbios::power_p2::patch_power_budget_limits_mw(
            img,
            set.power_minimum_mw,
            set.power_default_mw,
            set.power_peak_mw,
        )? {
            if let Some((old, new)) = p.minimum {
                patches.push(VbiosSurfacePatch {
                    source: "board-power-min".to_string(),
                    offset: p.minimum_offset,
                    old_raw: i64::from(old),
                    new_raw: i64::from(new),
                });
            }
            if let Some((old, new)) = p.default {
                patches.push(VbiosSurfacePatch {
                    source: "board-power-default".to_string(),
                    offset: p.default_offset,
                    old_raw: i64::from(old),
                    new_raw: i64::from(new),
                });
            }
            if let Some((old, new)) = p.peak {
                patches.push(VbiosSurfacePatch {
                    source: "board-power-cap".to_string(),
                    offset: p.peak_offset,
                    old_raw: i64::from(old),
                    new_raw: i64::from(new),
                });
            }
        }
    } else if let Some(peak) = set.power_peak_mw {
        for p in crate::vbios::power_p2::patch_power_budget_peak_mw(img, peak)? {
            patches.push(VbiosSurfacePatch {
                source: "power-budget".to_string(),
                offset: p.offset,
                old_raw: p.old_peak_mw.map(i64::from).unwrap_or(-1),
                new_raw: p.new_peak_mw.map(i64::from).unwrap_or(-1),
            });
        }
    }
    if let Some(over) = &set.power_policy_override {
        for write in crate::operation::patch_power_policy_override_any_family(img, over)? {
            patches.push(VbiosSurfacePatch {
                source: format!("power-policy-{}", write.field),
                offset: write.offset,
                old_raw: i64::from(write.old_raw),
                new_raw: i64::from(write.new_raw),
            });
        }
    }
    if !set.voltage_walls_mv.is_empty() {
        for (role, mv) in &set.voltage_walls_mv {
            crate::operation::patch_wall_any_family(img, *role, *mv)?;
            notes.push(format!("volt-wall {role:?} → {mv} mV applied"));
        }
    }
    for (idx, temps) in &set.thermal_temps {
        patches.extend(crate::operation::patch_thermal_temps_any_family(
            img, *idx, *temps,
        )?);
    }
    for (idx, khz) in &set.factory_clock_khz {
        patches.push(crate::operation::patch_factory_clock_any_family(
            img, true, *idx, *khz,
        )?);
    }
    for (idx, khz) in &set.factory_offset_khz {
        patches.push(crate::operation::patch_factory_clock_any_family(
            img, false, *idx, *khz,
        )?);
    }
    for (is_clock, idx, flag) in &set.factory_flags {
        patches.push(crate::operation::patch_factory_clock_flag_any_family(
            img, *is_clock, *idx, *flag,
        )?);
    }
    if let Some(limits) = &set.pascal_p0_limits {
        patches.extend(crate::operation::patch_pascal_p0_any_family(img, *limits)?);
    }
    for (profile_id, limits) in &set.pascal_profile_limits {
        patches.extend(crate::operation::patch_pascal_profile_any_family(
            img,
            *profile_id,
            *limits,
        )?);
    }
    if let Some(limits) = &set.vp_p0_limits {
        patches.extend(
            crate::vbios::legacy::patch_vp_p0_limits_turing(img, *limits)?
                .into_iter()
                .map(|p| VbiosSurfacePatch {
                    source: "vp-p0".to_string(),
                    offset: p.field_offset,
                    old_raw: i64::from(p.old_raw),
                    new_raw: i64::from(p.new_raw),
                }),
        );
    }
    for (profile_id, limits) in &set.vp_profile_limits {
        patches.extend(
            crate::vbios::legacy::patch_vp_profile_limits_turing(img, *profile_id, *limits)?
                .into_iter()
                .map(|p| VbiosSurfacePatch {
                    source: format!("vp-profile-{profile_id:02x}"),
                    offset: p.field_offset,
                    old_raw: i64::from(p.old_raw),
                    new_raw: i64::from(p.new_raw),
                }),
        );
    }
    for (ch, level) in &set.fan_force {
        patches.extend(crate::operation::patch_fan_force_any_family(
            img, *ch, *level, None,
        )?);
    }
    for (idx, raw) in &set.perf_cf_targets {
        patches.push(crate::operation::patch_perf_cf_target_any_family(
            img, *idx, *raw,
        )?);
    }
    for (idx, on) in &set.perf_cf_policies {
        patches.push(crate::operation::patch_perf_cf_policy_any_family(
            img, *idx, *on,
        )?);
    }
    if let Some(mhz) = set.pascal_ladder_mhz {
        for p in crate::vbios::legacy::patch_pascal_ladder_max(img, mhz)? {
            patches.push(VbiosSurfacePatch {
                source: "pascal-ladder".to_string(),
                offset: p.entry_offset,
                old_raw: i64::from(p.old_raw),
                new_raw: i64::from(p.new_raw),
            });
        }
    }
    if let Some(mhz) = set.vp_ladder_mhz {
        for p in crate::vbios::legacy::patch_vp_ladder_max(img, mhz)? {
            patches.push(VbiosSurfacePatch {
                source: "vp-ladder".to_string(),
                offset: p.entry_offset,
                old_raw: i64::from(p.old_raw),
                new_raw: i64::from(p.new_raw),
            });
        }
    }
    if let Some((min_mhz, max_mhz)) = set.vf_offset_range {
        let p = crate::operation::patch_vf_offset_range_any_family(
            img,
            set.vf_domain,
            min_mhz,
            max_mhz,
        )?;
        patches.push(VbiosSurfacePatch {
            source: "vf-offset-min".to_string(),
            offset: p.minimum_offset,
            old_raw: i64::from(p.old_min_mhz),
            new_raw: i64::from(p.new_min_mhz),
        });
        patches.push(VbiosSurfacePatch {
            source: "vf-offset-max".to_string(),
            offset: p.maximum_offset,
            old_raw: i64::from(p.old_max_mhz),
            new_raw: i64::from(p.new_max_mhz),
        });
    }
    Ok(patches)
}

// ── modprobe conf ───────────────────────────────────────────────────────

/// conf 的单卡条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfDevice {
    pub bdf: String,
    /// `RmLinuxVbiosOverrideSize`（payload 字节数；模块参数 → 改它须重载）。
    pub size: usize,
    /// firmware 相对路径（`nvidia/` 之下）。
    pub image_rel: String,
}

/// stock 模块参数字符串上限（kernel charp 1024B；loader 的 4094 扩容 patch
/// 不在 B′ 范围）。
const MODULE_STRING_MAX_BYTES: usize = 1024;

/// 序列化 nvoc 全权拥有的 `/etc/modprobe.d/nvoc-vbios.conf`。
pub fn serialize_conf(devices: &[ConfDevice]) -> String {
    let mut dwords = String::new();
    let mut binary = String::new();
    for d in devices {
        if !dwords.is_empty() {
            dwords.push(';');
            binary.push(';');
        }
        dwords.push_str(&format!(
            "pci={};RmLinuxVbiosOverride=2;RmLinuxVbiosOverrideSize={}",
            d.bdf, d.size
        ));
        binary.push_str(&format!(
            "pci={};RmLinuxVbiosOverrideImage={}",
            d.bdf, d.image_rel
        ));
    }
    format!(
        "# nvoc vBIOS override - managed by nvoc-cli (set-vbios-payload / reset-vbios-payload)\n\
         options nvidia NVreg_RegistryDwordsPerDevice=\"{dwords}\" \
         NVreg_RegistryBinaryFilePerDevice=\"{binary}\"\n"
    )
}

/// 解析 conf 回条目（status 对账 / 多卡合并）。只认 nvoc 自己的序列化形状
/// （无引号内空白），外来格式一律解析为空（fail-closed，不猜）。
pub fn parse_conf(text: &str) -> Vec<ConfDevice> {
    let mut sizes: BTreeMap<String, usize> = BTreeMap::new();
    let mut images: BTreeMap<String, String> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with("options ") {
            continue;
        }
        for (key, is_size) in [
            ("NVreg_RegistryDwordsPerDevice=", true),
            ("NVreg_RegistryBinaryFilePerDevice=", false),
        ] {
            let Some(rest) = line.split_whitespace().find(|t| t.starts_with(key)) else {
                continue;
            };
            let body = rest[key.len()..].trim_matches('"');
            let mut scope: Option<String> = None;
            for token in body.split(';') {
                if let Some(bdf) = token.strip_prefix("pci=") {
                    scope = Some(bdf.to_string());
                } else if let (Some(b), Some((k, v))) = (&scope, token.split_once('=')) {
                    if is_size && k == "RmLinuxVbiosOverrideSize" {
                        if let Ok(sz) = v.parse() {
                            sizes.insert(b.clone(), sz);
                        }
                    } else if !is_size && k == "RmLinuxVbiosOverrideImage" {
                        images.insert(b.clone(), v.to_string());
                    }
                }
            }
        }
    }
    let mut out: Vec<ConfDevice> = images
        .into_iter()
        .map(|(bdf, image_rel)| ConfDevice {
            size: sizes.get(&bdf).copied().unwrap_or(0),
            bdf,
            image_rel,
        })
        .collect();
    out.sort_by(|a, b| a.bdf.cmp(&b.bdf));
    out
}

pub const CONF_REL: &str = "etc/modprobe.d/nvoc-vbios.conf";
pub const PAYLOAD_DIR_REL: &str = "lib/firmware/nvidia/nvoc";

// ── set ─────────────────────────────────────────────────────────────────

/// 应用方式：热换（单卡 unbind/bind）/ 模块重载 / 只写 conf。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyMode {
    Hot,
    Reload,
    None,
}

impl ApplyMode {
    pub fn parse(s: &str) -> Result<ApplyMode, Error> {
        match s {
            "hot" => Ok(ApplyMode::Hot),
            "reload" => Ok(ApplyMode::Reload),
            "none" => Ok(ApplyMode::None),
            other => Err(Error::from(format!(
                "linux vbios: --mode {other:?} must be hot|reload|none"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ApplyMode::Hot => "hot",
            ApplyMode::Reload => "reload",
            ApplyMode::None => "none",
        }
    }
}

/// `set-vbios-payload` 请求。
#[derive(Debug, Clone)]
pub struct SetRequest {
    pub device: Option<String>,
    /// vBIOS dump（None = sysfs 现读）。
    pub image: Option<Vec<u8>>,
    /// 预构建 payload（字节原样直通，只出对账警告）。
    pub payload: Option<Vec<u8>>,
    pub patch: VbiosPatchSet,
    pub mode: ApplyMode,
    /// 热模式跳过占用检查（自担风险）。
    pub assume_yes: bool,
    /// 应用后轮询设备回归；超时 = 自动回退**本次指令**的 conf+payload 更改
    /// （Windows --auto-apply 的 Linux 同构物；开机期拒收本来就自动回落
    /// stock——这是给"收下了但 GSP init 崩"的第三级失败补的网）。
    pub auto_apply: bool,
    /// auto-apply 轮询次数（500ms 间隔；默认 20 = 10s；测试调小）。
    pub auto_apply_polls: u32,
    pub dry_run: bool,
}

impl Default for SetRequest {
    fn default() -> Self {
        Self {
            device: None,
            image: None,
            payload: None,
            patch: VbiosPatchSet::default(),
            mode: ApplyMode::None,
            assume_yes: false,
            auto_apply: false,
            auto_apply_polls: 20,
            dry_run: false,
        }
    }
}

/// `set-vbios-payload` 回执。
#[derive(Debug, Clone)]
pub struct SetOutcome {
    pub device: GpuIdentity,
    pub payload_path: String,
    pub payload_size: usize,
    pub payload_sha256: String,
    pub legacy_offset: usize,
    pub legacy_length: usize,
    pub cut_at: Option<usize>,
    pub tail_trimmed: usize,
    pub checksum_repaired: bool,
    pub patches: Vec<VbiosSurfacePatch>,
    pub patch_notes: Vec<String>,
    pub conf_path: String,
    pub conf_devices: Vec<String>,
    pub mode: ApplyMode,
    pub applied: bool,
    /// auto-apply 验证失败 → 本次更改已自动还原（stock 在位）。
    pub rolled_back: bool,
    pub dry_run: bool,
    pub notes: Vec<String>,
}

/// Result of polling for the device to come back after an apply/reload.
#[derive(Debug, Clone, PartialEq, Eq)]
enum DeviceUpProbe {
    /// The device returned and (on a real host root) its acceptance probe
    /// listed it.
    Up,
    /// The device procfs entry did not return, or the acceptance probe ran
    /// but never listed the target GPU within the polling window.
    Down,
    /// The real-host acceptance probe (`nvidia-smi`) is missing/unusable, so
    /// GSP acceptance could not be verified. `procfs_present` records whether
    /// the target's procfs entry came back before the probe failed.
    ProbeUnavailable {
        procfs_present: bool,
        reason: String,
    },
}

/// auto-apply：轮询 `/proc/driver/nvidia/gpus/<bdf>` 回归（驱动重 probe 的
/// 正信号）；500ms 间隔。真实 host root 下还要求 `nvidia-smi` 能查询到该
/// GPU，避免仅凭 procfs 目录出现就误判驱动健康。假机树只检查 fake procfs。
/// `nvidia-smi` 不可用时返回 [`DeviceUpProbe::ProbeUnavailable`]，与"卡没
/// 回来 (GSP init 崩)"区分开但同样不静默接受。
fn wait_device_up(root: &Path, bdf: &str, polls: u32) -> DeviceUpProbe {
    wait_device_up_with(
        root,
        bdf,
        polls,
        std::time::Duration::from_millis(500),
        root == Path::new("/"),
        nvidia_smi_reports_bdf,
    )
}

fn wait_device_up_with<F>(
    root: &Path,
    bdf: &str,
    polls: u32,
    poll_interval: std::time::Duration,
    host_root: bool,
    nvidia_smi_probe: F,
) -> DeviceUpProbe
where
    F: Fn(&str) -> Result<bool, String>,
{
    let dev = root.join("proc/driver/nvidia/gpus").join(bdf);
    // 先睡后查：GSP init 需要数秒，首轮立即查只会看到旧状态。
    for _ in 0..polls {
        std::thread::sleep(poll_interval);
        if !dev.exists() {
            continue;
        }
        if !host_root {
            return DeviceUpProbe::Up;
        }
        match nvidia_smi_probe(bdf) {
            Ok(true) => return DeviceUpProbe::Up,
            Ok(false) => continue,
            Err(reason) => {
                return DeviceUpProbe::ProbeUnavailable {
                    procfs_present: true,
                    reason,
                };
            }
        }
    }
    DeviceUpProbe::Down
}

/// `nvidia-smi --query-gpu=pci.bus_id` must list this GPU (matches sysfs BDF
/// `0000:01:00.0` against nvidia-smi's `00000000:01:00.0` domain width).
/// `Err` means the probe tool itself is unavailable/unusable (missing binary,
/// non-zero exit), distinct from `Ok(false)` (ran but did not list this GPU).
fn nvidia_smi_reports_bdf(bdf: &str) -> Result<bool, String> {
    let out = run_args(
        "nvidia-smi",
        &["--query-gpu=pci.bus_id", "--format=csv,noheader"],
        "nvidia-smi pci.bus_id",
    )
    .map_err(|e| format!("nvidia-smi pci.bus_id probe unavailable: {e}"))?;
    Ok(out.lines().any(|line| bdf_matches_smi(line, bdf)))
}

fn bdf_matches_smi(smi_bdf: &str, bdf: &str) -> bool {
    let norm = |s: &str| {
        let s = s.trim().to_ascii_lowercase();
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() == 3 {
            let domain = u32::from_str_radix(parts[0], 16).ok();
            let bus = u32::from_str_radix(parts[1], 16).ok();
            Some((domain, bus, parts[2].to_string()))
        } else {
            None
        }
    };
    match (norm(smi_bdf), norm(bdf)) {
        (Some(a), Some(b)) => a == b,
        _ => smi_bdf.trim().eq_ignore_ascii_case(bdf.trim()),
    }
}

/// New lines in `after` that are not accounted for by `before` (multiset
/// difference, preserving `after` order). Used to distinguish log lines
/// emitted by the current apply from stale lines left by earlier attempts.
fn new_log_lines(before: &[String], after: &[String]) -> Vec<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for line in before {
        *counts.entry(line.clone()).or_default() += 1;
    }
    let mut out = Vec::new();
    for line in after {
        if let Some(n) = counts.get_mut(line)
            && *n > 0
        {
            *n -= 1;
            continue;
        }
        out.push(line.clone());
    }
    out
}

/// Parse a PCI BDF string into `(domain, bus, device)` (function ignored).
/// Accepts sysfs/kernel form `0000:01:00.0` / `0000:01:00` and the fake-root
/// test substitute `0000-03-00-0`.
fn parse_pci_bdf(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim();
    let (domain, bus, device) = if s.contains(':') {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
            return None;
        }
        let device = parts[2].split('.').next()?;
        (parts[0], parts[1], device)
    } else {
        let parts: Vec<&str> = s.split('-').collect();
        if (parts.len() != 3 && parts.len() != 4) || parts.iter().any(|p| p.is_empty()) {
            return None;
        }
        (parts[0], parts[1], parts[2])
    };
    Some((
        u32::from_str_radix(domain, 16).ok()?,
        u32::from_str_radix(bus, 16).ok()?,
        u32::from_str_radix(device, 16).ok()?,
    ))
}

/// Extract the target GPU BDF from the kernel log format emitted by
/// `module_patch.rs`: `NVRM: vbios_override: GPU %04x:%02x:%02x ...`
/// (domain:bus:device; no function).
fn kernel_log_gpu_bdf(line: &str) -> Option<(u32, u32, u32)> {
    let start = line.find("GPU ")? + "GPU ".len();
    let token = line[start..].split_whitespace().next()?;
    parse_pci_bdf(token)
}

/// True when a kernel log line belongs to `bdf` (or carries no parseable GPU
/// BDF token — kept fail-safe so unattributable rejection lines still count).
/// Prevents another GPU's `rejected override` line on a multi-GPU host from
/// forcing rollback of the healthy target.
fn log_line_matches_bdf(line: &str, bdf: &str) -> bool {
    match (kernel_log_gpu_bdf(line), parse_pci_bdf(bdf)) {
        (Some(line_bdf), Some(target_bdf)) => line_bdf == target_bdf,
        _ => true,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AutoApplyVerdict {
    /// Device is back and no new host rejection line was logged. `selected`
    /// indicates whether a new host-staging `selected:` line was observed;
    /// even then GSP/behavior acceptance is not proven by logs alone.
    Accepted { selected: bool },
    /// New kernel log line for the target reports host rejection
    /// (`rejected override`).
    Rejected,
    /// Device procfs entry did not return within the polling window.
    DeviceDown,
    /// Device acceptance could not be verified because the host probe tool is
    /// unavailable; not accepted (fail-safe).
    ProbeUnavailable {
        procfs_present: bool,
        reason: String,
    },
}

fn auto_apply_verdict(bdf: &str, probe: &DeviceUpProbe, new_lines: &[String]) -> AutoApplyVerdict {
    let target_lines: Vec<&String> = new_lines
        .iter()
        .filter(|line| log_line_matches_bdf(line, bdf))
        .collect();
    let rejected = target_lines.iter().any(|l| l.contains("rejected override"));
    if matches!(probe, DeviceUpProbe::Up) && !rejected {
        AutoApplyVerdict::Accepted {
            selected: target_lines.iter().any(|l| l.contains("selected:")),
        }
    } else if rejected {
        AutoApplyVerdict::Rejected
    } else {
        match probe {
            DeviceUpProbe::ProbeUnavailable {
                procfs_present,
                reason,
            } => AutoApplyVerdict::ProbeUnavailable {
                procfs_present: *procfs_present,
                reason: reason.clone(),
            },
            _ => AutoApplyVerdict::DeviceDown,
        }
    }
}

/// Remove a file for a rollback/reset path: `NotFound` means the desired
/// absent state already holds; every other error is propagated so a rollback
/// can never report success while the file it meant to remove remains.
fn remove_file_for_rollback(path: &Path, context: &str) -> Result<bool, Error> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(Error::from(format!(
            "{context}: cannot remove {} ({e})",
            path.display()
        ))),
    }
}

/// Write bytes to a sibling temporary file, fsync it, then atomically rename
/// over `path` (M3): a crash/ENOSPC mid-write can never leave a truncated
/// payload or half-written modprobe conf visible.
fn write_file_atomic(path: &Path, bytes: &[u8], context: &str) -> Result<(), Error> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .map_err(|e| Error::from(format!("{context}: cannot create parent dir ({e})")))?;
    let file_name = path
        .file_name()
        .ok_or_else(|| Error::from(format!("{context}: {} has no file name", path.display())))?
        .to_string_lossy()
        .to_string();
    let pid = std::process::id();
    let mut tmp = None;
    for attempt in 0..100u32 {
        let candidate = parent.join(format!(".{file_name}.tmp.{pid}.{attempt}"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                tmp = Some((candidate, file));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(Error::from(format!(
                    "{context}: cannot create temp file in {} ({e})",
                    parent.display()
                )));
            }
        }
    }
    let Some((tmp_path, mut file)) = tmp else {
        return Err(Error::from(format!(
            "{context}: cannot allocate unique temp file in {}",
            parent.display()
        )));
    };
    let write_result = file
        .write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| Error::from(format!("{context}: write temp file failed ({e})")));
    drop(file);
    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(e) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(Error::from(format!(
            "{context}: atomic rename to {} failed ({e})",
            path.display()
        )));
    }
    // Best-effort directory fsync so the rename itself is durable on Unix.
    #[cfg(unix)]
    if let Ok(dir) = std::fs::File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// 还原**本次指令**的更改：payload 恢复旧字节（或删新文件）+ conf 恢复旧
/// 文本（或删文件）——Windows --auto-apply 的"只回退本次"语义。
/// Every restore/removal is verified and any failure (including readback
/// mismatch) is propagated — a failed rollback must not be reported as
/// `rolled_back: true`.
fn revert_payload_changes(
    root: &Path,
    prev_payloads: &[(PathBuf, Vec<u8>)],
    new_payload_path: &Path,
    prev_conf: &Option<String>,
    conf_path: &Path,
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    let mut restored = BTreeSet::new();
    for (old_path, old_bytes) in prev_payloads {
        write_file_atomic(old_path, old_bytes, "rollback: restore old payload")?;
        let now = std::fs::read(old_path)
            .map_err(|e| Error::from(format!("rollback: read back restored payload ({e})")))?;
        if &now != old_bytes {
            return Err(Error::from(format!(
                "rollback: restored payload {} readback differs from snapshot ({} bytes vs expected {})",
                old_path.display(),
                now.len(),
                old_bytes.len()
            )));
        }
        restored.insert(old_path.clone());
        notes.push(format!(
            "rollback: restored previous payload {}",
            old_path.display()
        ));
    }
    if !restored.contains(new_payload_path) {
        remove_file_for_rollback(new_payload_path, "rollback: remove new payload")?;
        if prev_payloads.is_empty() {
            notes.push("rollback: removed this run's payload".to_string());
        } else {
            notes.push("rollback: removed this run's new payload".to_string());
        }
    }
    match prev_conf {
        Some(text) => {
            write_file_atomic(conf_path, text.as_bytes(), "rollback: restore conf")?;
            let now = std::fs::read_to_string(conf_path)
                .map_err(|e| Error::from(format!("rollback: read back restored conf ({e})")))?;
            if &now != text {
                return Err(Error::from(format!(
                    "rollback: restored conf {} readback differs from snapshot",
                    conf_path.display()
                )));
            }
            notes.push("rollback: restored previous conf".to_string());
        }
        None => {
            remove_file_for_rollback(conf_path, "rollback: remove new conf")?;
            notes.push("rollback: removed this run's conf".to_string());
        }
    }
    let _ = root;
    Ok(())
}

/// 完整流水线：dump/补丁 → payload 校验 → 安装 firmware → conf → apply。
pub fn set_vbios_payload(root: &Path, req: &SetRequest) -> Result<SetOutcome, Error> {
    let device = select_device(root, req.device.as_deref())?;
    let mut notes: Vec<String> = Vec::new();

    // 1) payload 字节（补丁阶段或预构建）。
    let built_payload: Option<Payload>;
    let bytes: Vec<u8> = if let Some(pre) = &req.payload {
        built_payload = None;
        // 预构建 payload：字节原样直通（用户裁定不 clamp），只出对账警告。
        let p = payload::build_payload(pre, Some((device.vendor, device.device)), false);
        notes.push(format!(
            "prebuilt payload shipped raw (legacy at {:#x}, {} bytes)",
            p.legacy_offset,
            p.bytes.len()
        ));
        for w in &p.warnings {
            notes.push(format!("warning: {w}"));
        }
        p.bytes
    } else {
        let dump = match &req.image {
            Some(d) => d.clone(),
            None => {
                let d = read_sysfs_rom(root, &device.bdf)?;
                notes.push(format!(
                    "sysfs rom dump: {} bytes from {}",
                    d.len(),
                    device.bdf
                ));
                d
            }
        };
        if req.patch.is_empty() {
            return Err(Error::from(
                "linux vbios: nothing to do — give patch options, --payload, or --image \
                 with patches",
            ));
        }
        let mut img = dump;
        let patch_notes = &mut notes;
        let patches = apply_patch_set(&mut img, &req.patch, patch_notes)?;
        if !patches.is_empty() {
            notes.push(format!("{} patch write(s) applied", patches.len()));
        }
        let p = payload::build_payload(&img, Some((device.vendor, device.device)), true);
        for w in &p.warnings {
            notes.push(format!("warning: {w}"));
        }
        built_payload = Some(p.clone());
        p.bytes
    };

    let sha = sha256_hex(&bytes);
    let rel = format!("nvoc/{}-{}.bin", device.bdf, &sha[..16]);
    let payload_path =
        root.join(PAYLOAD_DIR_REL)
            .join(format!("{}-{}.bin", device.bdf, &sha[..16]));
    let conf_path = root.join(CONF_REL);

    // 2) conf 合并（替换本卡条目，保留其它卡）。
    let existing = std::fs::read_to_string(&conf_path).unwrap_or_default();
    let mut devices: Vec<ConfDevice> = parse_conf(&existing)
        .into_iter()
        .filter(|d| d.bdf != device.bdf)
        .collect();
    devices.push(ConfDevice {
        bdf: device.bdf.clone(),
        size: bytes.len(),
        image_rel: rel.clone(),
    });
    let conf_text = serialize_conf(&devices);
    validate_conf_parameter_lengths(&conf_text)?;

    // 3) 落盘（dry-run 只预演）。
    if req.dry_run {
        notes.push(format!("dry-run: would write {}", payload_path.display()));
        notes.push(format!("dry-run: would write {}", conf_path.display()));
        return Ok(SetOutcome {
            device,
            payload_path: payload_path.display().to_string(),
            payload_size: bytes.len(),
            payload_sha256: sha,
            legacy_offset: built_payload.as_ref().map(|p| p.legacy_offset).unwrap_or(0),
            legacy_length: built_payload.as_ref().map(|p| p.legacy_length).unwrap_or(0),
            cut_at: built_payload.as_ref().and_then(|p| p.cut_at),
            tail_trimmed: built_payload.as_ref().map(|p| p.tail_trimmed).unwrap_or(0),
            checksum_repaired: built_payload
                .as_ref()
                .map(|p| p.checksum_repaired)
                .unwrap_or(false),
            patches: Vec::new(),
            patch_notes: notes.clone(),
            conf_path: conf_path.display().to_string(),
            conf_devices: devices.iter().map(|d| d.bdf.clone()).collect(),
            mode: req.mode,
            applied: false,
            rolled_back: false,
            dry_run: true,
            notes,
        });
    }

    // auto-apply 快照：本次指令写盘前的全部同 BDF payload 与 conf 原件
    // （只回退本次；排序保证确定性，多份 stale 旧件也可完整恢复）。
    let prev_payloads: Vec<(PathBuf, Vec<u8>)> = {
        let mut hits = Vec::new();
        if let Ok(dir) = std::fs::read_dir(root.join(PAYLOAD_DIR_REL)) {
            let mut entries: Vec<_> = dir.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for f in entries {
                let name = f.file_name().to_string_lossy().to_string();
                if name.starts_with(&format!("{}-", device.bdf))
                    && name.ends_with(".bin")
                    && let Ok(bytes) = std::fs::read(f.path())
                {
                    hits.push((f.path(), bytes));
                }
            }
        }
        hits
    };
    let prev_conf = std::fs::read_to_string(&conf_path).ok();

    std::fs::create_dir_all(payload_path.parent().expect("has parent"))
        .map_err(|e| Error::from(format!("linux vbios: cannot create firmware dir ({e})")))?;
    write_file_atomic(&payload_path, &bytes, "linux vbios: cannot write payload")?;
    // 同 BDF 旧 sha 的 payload 清理（保留新文件）。
    if let Ok(dir) = std::fs::read_dir(root.join(PAYLOAD_DIR_REL)) {
        let keep = payload_path
            .file_name()
            .expect("named")
            .to_string_lossy()
            .to_string();
        for f in dir.flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if name.starts_with(&format!("{}-", device.bdf))
                && name.ends_with(".bin")
                && name != keep
            {
                let _ = std::fs::remove_file(f.path());
                notes.push(format!("removed stale payload {}", name));
            }
        }
    }
    if let Some(parent) = conf_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::from(format!("linux vbios: cannot create modprobe.d ({e})")))?;
    }
    write_file_atomic(
        &conf_path,
        conf_text.as_bytes(),
        "linux vbios: cannot write conf",
    )?;

    // 4) 应用 + auto-apply 验证（第三级失败网：GSP init 崩 → 自动还原本次更改）。
    let loaded_before = loaded_nvidia_modules(root);
    let log_before = override_log_lines(root, 500);
    let mut applied = false;
    let mut rolled_back = false;
    match req.mode {
        ApplyMode::None => {
            notes.push("mode none: conf written; takes effect on next driver load".to_string());
            if req.auto_apply {
                notes.push("auto-apply has nothing to verify in mode none".to_string());
            }
        }
        mode @ (ApplyMode::Hot | ApplyMode::Reload) => {
            let hot_bound_before = match mode {
                ApplyMode::Hot => Some(bound_driver_name(root, &device.bdf)),
                _ => None,
            };
            let apply_result = match mode {
                ApplyMode::Hot => apply_hot(root, &device.bdf, req.assume_yes, &mut notes),
                ApplyMode::Reload => apply_reload_with_target(root, &loaded_before, &mut notes),
                ApplyMode::None => unreachable!("matched above"),
            };
            match apply_result {
                Err(apply_err) => {
                    notes.push(format!("apply FAILED: {apply_err}"));
                    revert_payload_changes(
                        root,
                        &prev_payloads,
                        &payload_path,
                        &prev_conf,
                        &conf_path,
                        &mut notes,
                    )
                    .map_err(|revert_err| {
                        Error::from(format!(
                            "linux vbios: apply failed ({apply_err}); rollback also failed ({revert_err}); notes: {}",
                            notes.join("; ")
                        ))
                    })?;
                    let recovery = match mode {
                        ApplyMode::Hot => restore_hot_binding(
                            root,
                            &device.bdf,
                            hot_bound_before.flatten(),
                            &mut notes,
                        ),
                        ApplyMode::Reload => {
                            if loaded_nvidia_modules(root) == loaded_before {
                                notes.push(
                                    "driver module set is unchanged after the failed reload"
                                        .to_string(),
                                );
                                Ok(())
                            } else {
                                apply_reload_with_target(root, &loaded_before, &mut notes)
                            }
                        }
                        ApplyMode::None => unreachable!("matched above"),
                    };
                    return match recovery {
                        Ok(()) => Err(Error::from(format!(
                            "linux vbios: apply failed ({apply_err}); this run's payload/conf changes were rolled back and the previous module state was restored; notes: {}",
                            notes.join("; ")
                        ))),
                        Err(recovery_err) => Err(Error::from(format!(
                            "linux vbios: apply failed ({apply_err}); files were rolled back but driver recovery failed ({recovery_err}); notes: {}",
                            notes.join("; ")
                        ))),
                    };
                }
                Ok(()) => {
                    applied = true;
                    if req.auto_apply {
                        let probe = wait_device_up(root, &device.bdf, req.auto_apply_polls.max(1));
                        let after_log = override_log_lines(root, 500);
                        let new_lines = new_log_lines(&log_before, &after_log);
                        match auto_apply_verdict(&device.bdf, &probe, &new_lines) {
                            AutoApplyVerdict::Accepted { selected } => {
                                if selected {
                                    notes.push(
                                        "auto-apply: device is back; kernel log reports selected override \
                                         (host staging only) — GSP/behavior acceptance still needs \
                                         nvidia-smi/load verification"
                                            .to_string(),
                                    );
                                } else {
                                    notes.push(
                                        "auto-apply: device is back and no rejected override line is \
                                         visible; GSP/behavior acceptance still needs nvidia-smi/load \
                                         verification"
                                            .to_string(),
                                    );
                                }
                            }
                            verdict => {
                                let skip_recovery = match &verdict {
                                    AutoApplyVerdict::Accepted { .. } => {
                                        unreachable!("handled above")
                                    }
                                    AutoApplyVerdict::Rejected => {
                                        notes.push(
                                            "auto-apply: kernel log reports rejected override for the \
                                             target GPU — rolling back this command's changes"
                                                .to_string(),
                                        );
                                        false
                                    }
                                    AutoApplyVerdict::DeviceDown => {
                                        notes.push(
                                            "auto-apply: device did NOT come back (GSP init failed) — \
                                             rolling back this command's changes"
                                                .to_string(),
                                        );
                                        false
                                    }
                                    AutoApplyVerdict::ProbeUnavailable {
                                        procfs_present,
                                        reason,
                                    } => {
                                        if *procfs_present {
                                            notes.push(format!(
                                                "auto-apply: device procfs entry returned but the \
                                                 acceptance probe tool is unavailable ({reason}) — \
                                                 rolling back this command's changes (unverified GSP \
                                                 state is not accepted)"
                                            ));
                                            true
                                        } else {
                                            notes.push(format!(
                                                "auto-apply: acceptance probe tool is unavailable \
                                                 ({reason}) and the device procfs entry did not \
                                                 return — rolling back this command's changes"
                                            ));
                                            false
                                        }
                                    }
                                };
                                revert_payload_changes(
                                    root,
                                    &prev_payloads,
                                    &payload_path,
                                    &prev_conf,
                                    &conf_path,
                                    &mut notes,
                                )
                                .map_err(|revert_err| {
                                    Error::from(format!(
                                        "linux vbios: auto-apply rollback failed ({revert_err}); \
                                         this run's payload/conf changes may not have been fully \
                                         restored; notes: {}",
                                        notes.join("; ")
                                    ))
                                })?;
                                let recovery = if skip_recovery {
                                    notes.push(
                                        "auto-apply: device is up (procfs returned) and staged files \
                                         were rolled back; skipping a second hot unbind/bind or full \
                                         reload — the running driver keeps this attempt's loaded payload \
                                         until the next reload/reboot"
                                            .to_string(),
                                    );
                                    Ok(())
                                } else {
                                    match mode {
                                        ApplyMode::Hot => apply_hot_after_reset(
                                            root,
                                            &device.bdf,
                                            true,
                                            &mut notes,
                                        ),
                                        ApplyMode::Reload => apply_reload_with_target(
                                            root,
                                            &loaded_before,
                                            &mut notes,
                                        ),
                                        ApplyMode::None => unreachable!("matched above"),
                                    }
                                };
                                if let Err(recovery_err) = recovery {
                                    return Err(Error::from(format!(
                                        "linux vbios: auto-apply rolled back this run's payload/conf \
                                         changes, but driver recovery failed ({recovery_err}); notes: {}",
                                        notes.join("; ")
                                    )));
                                }
                                rolled_back = true;
                                applied = false;
                                collect_override_log(root, &mut notes);
                            }
                        }
                    }
                }
            }
        }
    }
    if !rolled_back {
        collect_override_log(root, &mut notes);
    }

    Ok(SetOutcome {
        device,
        payload_path: payload_path.display().to_string(),
        payload_size: bytes.len(),
        payload_sha256: sha,
        legacy_offset: built_payload.as_ref().map(|p| p.legacy_offset).unwrap_or(0),
        legacy_length: built_payload.as_ref().map(|p| p.legacy_length).unwrap_or(0),
        cut_at: built_payload.as_ref().and_then(|p| p.cut_at),
        tail_trimmed: built_payload.as_ref().map(|p| p.tail_trimmed).unwrap_or(0),
        checksum_repaired: built_payload
            .as_ref()
            .map(|p| p.checksum_repaired)
            .unwrap_or(false),
        patches: Vec::new(),
        patch_notes: Vec::new(),
        conf_path: conf_path.display().to_string(),
        conf_devices: devices.iter().map(|d| d.bdf.clone()).collect(),
        mode: req.mode,
        applied,
        rolled_back,
        dry_run: false,
        notes,
    })
}

// ── apply ───────────────────────────────────────────────────────────────

/// `/proc/*/fd` 扫 `/dev/nvidia*` 占用者（热换前置检查）。
pub fn dev_nvidia_users(root: &Path) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let Ok(procs) = std::fs::read_dir(root.join("proc")) else {
        return out;
    };
    // `/dev/nvidia0` 的 `Path::starts_with("/dev/nvidia")` 是 false
    // （按组件比较，`nvidia0` != `nvidia`）；必须比较父目录 + 文件名前缀。
    let dev_dir = root.join("dev");
    for p in procs.flatten() {
        let Ok(pid) = p.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(fds) = std::fs::read_dir(p.path().join("fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            if let Ok(target) = std::fs::read_link(fd.path())
                && target.parent() == Some(dev_dir.as_path())
                && target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("nvidia"))
            {
                let cmdline = std::fs::read_to_string(p.path().join("cmdline"))
                    .map(|c| c.split('\0').next().unwrap_or("").to_string())
                    .unwrap_or_default();
                out.push((pid, cmdline));
                break;
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// 热换：单卡 unbind → bind（probe 期重读 firmware + 重做 GSP boot args）。
/// H2 hot-mode preflight: module parameters are captured at module load, so
/// unbind/bind can only succeed when the loaded `NVreg_Registry*PerDevice`
/// values already match the planned conf and the conf's payload file exists
/// at the recorded size. A changed content-addressed filename or size means
/// `--mode reload` (or reboot) is mandatory.
fn hot_mode_preflight(root: &Path, bdf: &str) -> Result<(), Error> {
    let conf_text = std::fs::read_to_string(root.join(CONF_REL)).unwrap_or_default();
    let conf_devices = parse_conf(&conf_text);
    let fake_root_without_sysfs_params =
        root != Path::new("/") && !root.join("sys/module/nvidia/parameters").exists();
    if conf_devices.is_empty() {
        if fake_root_without_sysfs_params {
            // Legacy fake-root tests call apply_hot without modeling sysfs
            // module parameters; real roots always require a managed conf.
            return Ok(());
        }
        return Err(Error::from(format!(
            "linux vbios: --mode hot requires a valid nvoc-vbios.conf entry for {bdf} — \
             use --mode reload (or reboot)"
        )));
    }
    let Some(target) = conf_devices.iter().find(|d| d.bdf == bdf) else {
        return Err(Error::from(format!(
            "linux vbios: {bdf} has no entry in nvoc-vbios.conf — cannot hot-apply; \
             use --mode reload (or reboot)"
        )));
    };
    let (loaded_dw, loaded_bin) = loaded_module_registry_params(root);
    if loaded_dw.is_none() && loaded_bin.is_none() {
        if root != Path::new("/") {
            // Unmodeled fake-root sysfs: only the explicit mismatch test path
            // creates parameter files; preserve file-surface unit tests.
            return Ok(());
        }
        return Err(Error::from(
            "linux vbios: cannot read loaded nvidia module registry parameters — refusing \
             --mode hot; use --mode reload (or reboot)",
        ));
    }
    if loaded_params_match_conf_text(root, &conf_text) != Some(true) {
        return Err(Error::from(
            "linux vbios: loaded nvidia module registry parameters do not match nvoc-vbios.conf — \
             --mode hot cannot change module parameters or payload filename/size; use --mode \
             reload (or reboot) after stopping GPU holders",
        ));
    }
    let payload_name = target
        .image_rel
        .rsplit('/')
        .next()
        .unwrap_or(&target.image_rel);
    let payload_path = root.join(PAYLOAD_DIR_REL).join(payload_name);
    match std::fs::metadata(&payload_path) {
        Ok(meta) if meta.len() as usize == target.size => Ok(()),
        Ok(meta) => Err(Error::from(format!(
            "linux vbios: payload {} is {} bytes but conf records {} bytes — --mode hot cannot \
             change size; use --mode reload (or reboot)",
            payload_path.display(),
            meta.len(),
            target.size
        ))),
        Err(e) => Err(Error::from(format!(
            "linux vbios: payload {} recorded by nvoc-vbios.conf is missing ({e}) — use --mode \
             reload (or reboot)",
            payload_path.display()
        ))),
    }
}

pub fn apply_hot(
    root: &Path,
    bdf: &str,
    assume_yes: bool,
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    apply_hot_inner(root, bdf, assume_yes, notes, true)
}

/// Hot apply used by `reset-vbios-payload --mode hot` after the reset
/// preflight already ran and the conf/payload files were removed:
/// `hot_mode_preflight` intentionally requires the planned conf to still
/// exist, so reset skips only that check. The bound-driver and holder checks
/// below remain in force; with the payload file gone, rebind falls back to
/// stock even though the load-time module parameters still name the old
/// file. A full module reload is still required to clear those parameters.
fn apply_hot_after_reset(
    root: &Path,
    bdf: &str,
    assume_yes: bool,
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    apply_hot_inner(root, bdf, assume_yes, notes, false)
}

fn bound_driver_name(root: &Path, bdf: &str) -> Option<String> {
    let dev = root.join("sys/bus/pci/devices").join(bdf);
    let driver_dir = dev.join("driver");
    std::fs::read_link(&driver_dir)
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .or_else(|| {
            std::fs::read_to_string(driver_dir.join("uevent"))
                .ok()
                .and_then(|s| {
                    s.lines()
                        .find(|l| l.starts_with("DRIVER="))
                        .map(|l| l[7..].trim().to_string())
                })
        })
}

/// Best-effort restore of the PCI binding after a failed hot apply. If the
/// binding did not change (preflight/holder failure before unbind), do
/// nothing — in particular never unbind just because a rollback ran with an
/// implicit accept. If the device ended up unbound, try binding it back.
fn restore_hot_binding(
    root: &Path,
    bdf: &str,
    before: Option<String>,
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    let after = bound_driver_name(root, bdf);
    if after == before {
        notes.push("driver binding is unchanged after the failed hot apply".to_string());
        return Ok(());
    }
    match after.as_deref() {
        Some("nvidia") => apply_hot_after_reset(root, bdf, true, notes),
        None => {
            let bind = root.join("sys/bus/pci/drivers/nvidia/bind");
            notes.push(format!("recovery: bind {bdf}"));
            std::fs::write(&bind, bdf)
                .map_err(|e| Error::from(format!("linux vbios: recovery bind {bdf} failed ({e})")))
        }
        Some(other) => Err(Error::from(format!(
            "linux vbios: {bdf} is bound to {other:?}, not nvidia — cannot recover hot binding"
        ))),
    }
}

fn apply_hot_inner(
    root: &Path,
    bdf: &str,
    assume_yes: bool,
    notes: &mut Vec<String>,
    require_staged_conf: bool,
) -> Result<(), Error> {
    let dev = root.join("sys/bus/pci/devices").join(bdf);
    let driver_dir = dev.join("driver");
    let bound = bound_driver_name(root, bdf);
    match bound.as_deref() {
        Some("nvidia") => {}
        Some(other) => {
            return Err(Error::from(format!(
                "linux vbios: {bdf} is bound to {other:?}, not nvidia — cannot hot-apply"
            )));
        }
        None => {
            return Err(Error::from(format!(
                "linux vbios: {bdf} has no bound driver — nothing to unbind (load the \
                 patched module first, or use --mode reload)"
            )));
        }
    }
    if require_staged_conf {
        hot_mode_preflight(root, bdf)?;
    }
    let users = dev_nvidia_users(root);
    if !users.is_empty() {
        let list = users
            .iter()
            .map(|(pid, cmd)| format!("  pid {pid}: {}", if cmd.is_empty() { "?" } else { cmd }))
            .collect::<Vec<_>>()
            .join("\n");
        if !assume_yes {
            return Err(Error::from(format!(
                "linux vbios: /dev/nvidia* is held by running processes — unbind would hang \
                 or kill them; stop them or pass --yes:\n{list}"
            )));
        }
        notes.push(format!(
            "warning: proceeding with {} holder(s) of /dev/nvidia* (--yes):\n{list}",
            users.len()
        ));
    }
    notes.push(format!("hot apply: unbind {bdf} → bind {bdf}"));
    std::fs::write(driver_dir.join("unbind"), bdf)
        .map_err(|e| Error::from(format!("linux vbios: unbind {bdf} failed ({e})")))?;
    // Write through the driver dir, not `<device>/driver/bind`: the driver
    // core removes the `<device>/driver` symlink on unbind, so that path is
    // dangling right after the unbind above (ENOENT on a real host).
    let bind = root.join("sys/bus/pci/drivers/nvidia/bind");
    std::fs::write(&bind, bdf)
        .map_err(|e| Error::from(format!("linux vbios: bind {bdf} failed ({e})",)))?;
    Ok(())
}

/// 纯逻辑：给定已加载模块集合，计算重载计划：
/// - `removals`：rmmod 逆依赖序（先卸载依赖 nvidia 的模块）；
/// - `reloads`：**正向依赖序**（先 modprobe nvidia，再 modeset/drm/uvm/peermem）。
///
/// 旧实现把 removals 直接当 reloads 顺序，遇到部分失败或需要显式加载依赖时
/// 容易漏模块；这里把卸载序与加载序分开。
pub fn planned_reload(loaded: &[String]) -> (Vec<String>, Vec<String>) {
    const REMOVE_ORDER: [&str; 5] = [
        "nvidia_uvm",
        "nvidia_peermem",
        "nvidia_drm",
        "nvidia_modeset",
        "nvidia",
    ];
    const LOAD_ORDER: [&str; 5] = [
        "nvidia",
        "nvidia_modeset",
        "nvidia_drm",
        "nvidia_uvm",
        "nvidia_peermem",
    ];
    let removals: Vec<String> = REMOVE_ORDER
        .iter()
        .filter(|m| loaded.iter().any(|l| l == *m))
        .map(|m| m.to_string())
        .collect();
    let reloads: Vec<String> = LOAD_ORDER
        .iter()
        .filter(|m| loaded.iter().any(|l| l == *m))
        .map(|m| m.to_string())
        .collect();
    (removals, reloads)
}

fn loaded_nvidia_modules(root: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(root.join("proc/modules")) else {
        return Vec::new();
    };
    text.lines()
        .filter(|l| l.starts_with("nvidia"))
        .filter_map(|l| l.split_whitespace().next().map(str::to_string))
        .collect()
}

fn format_holders(users: &[(u32, String)]) -> String {
    users
        .iter()
        .map(|(pid, cmd)| format!("  pid {pid}: {}", if cmd.is_empty() { "?" } else { cmd }))
        .collect::<Vec<_>>()
        .join("\n")
}

fn check_nvidia_holders(root: &Path, context: &str) -> Result<(), Error> {
    let users = dev_nvidia_users(root);
    if users.is_empty() {
        return Ok(());
    }
    Err(Error::from(format!(
        "linux vbios: /dev/nvidia* is held by running processes — {context}; stop them first:\n{}",
        format_holders(&users)
    )))
}

/// 真实 host root 才允许执行 rmmod/modprobe；fake root 仅用于文件面模拟，
/// 不能把宿主机驱动栈当作假机树来卸载。
fn require_host_root(action: &str, root: &Path) -> Result<(), Error> {
    if root == Path::new("/") {
        Ok(())
    } else {
        Err(Error::from(format!(
            "linux vbios: --mode {action} mutates the host nvidia module stack and is not \
             supported with an alternate root ({}) — use --mode none or --dry-run",
            root.display()
        )))
    }
}

fn require_root_privileges(action: &str) -> Result<(), Error> {
    #[cfg(unix)]
    {
        let uid = run_args("id", &["-u"], "id -u")?;
        if uid.trim() != "0" {
            return Err(Error::from(format!(
                "linux vbios: --mode {action} requires root (running uid {}); re-run with sudo",
                uid.trim()
            )));
        }
    }
    let _ = action;
    Ok(())
}

fn vermagic_matches_kernel(vermagic: &str, kernel: &str) -> bool {
    let kernel = kernel.trim();
    !kernel.is_empty() && vermagic.split_whitespace().next() == Some(kernel)
}

fn validate_patched_module_for_reload() -> Result<(), Error> {
    let marker = run_args(
        "modinfo",
        &["-F", "vbios_override_per_gpu", "nvidia"],
        "modinfo vbios_override_per_gpu",
    )?;
    if marker.trim() != "1" {
        return Err(Error::from(format!(
            "linux vbios: installed nvidia module does not carry vbios_override_per_gpu=1 \
             (got {:?}) — install the patched module first (build-vbios-module --install)",
            marker.trim()
        )));
    }
    let version = run_args("modinfo", &["-F", "version", "nvidia"], "modinfo version")?;
    if version.trim().is_empty() {
        return Err(Error::from(
            "linux vbios: installed nvidia module metadata has no version — refusing reload",
        ));
    }
    let vermagic = run_args("modinfo", &["-F", "vermagic", "nvidia"], "modinfo vermagic")?;
    let kernel = run_args("uname", &["-r"], "uname -r")?;
    if !vermagic_matches_kernel(&vermagic, &kernel) {
        return Err(Error::from(format!(
            "linux vbios: installed nvidia module vermagic {:?} does not match running kernel {:?} \
             — refusing reload (wrong module for this kernel)",
            vermagic.trim(),
            kernel.trim()
        )));
    }
    Ok(())
}

/// Shared reload preconditions (root, privilege, holders, patched module).
fn reload_preconditions(root: &Path) -> Result<(), Error> {
    require_host_root("reload", root)?;
    require_root_privileges("reload")?;
    check_nvidia_holders(root, "module reload needs all GPU holders stopped")?;
    validate_patched_module_for_reload()?;
    Ok(())
}

/// Best-effort recovery of the module stack to `target_loaded` after a
/// partial rmmod/modprobe failure. Modules already loaded are skipped.
fn restore_module_stack(root: &Path, target_loaded: &[String], notes: &mut Vec<String>) {
    let current = loaded_nvidia_modules(root);
    let (_, reloads) = planned_reload(target_loaded);
    for m in &reloads {
        if current.iter().any(|c| c == m) {
            continue;
        }
        match run_args("modprobe", &[m], &format!("modprobe {m} (recovery)")) {
            Ok(_) => notes.push(format!("recovery: modprobe {m}")),
            Err(re) => notes.push(format!("recovery: modprobe {m} failed: {re}")),
        }
    }
}

/// Unload the currently loaded nvidia stack, then load every module that was
/// present in `target_loaded` in dependency order. Used both for normal
/// reload (`target_loaded = current`) and for rollback after a failed apply
/// (`target_loaded = snapshot taken before apply`, so modules that were
/// already removed by the failed attempt are restored too).
fn reload_stack(
    root: &Path,
    target_loaded: &[String],
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    let current = loaded_nvidia_modules(root);
    let (removals, _) = planned_reload(&current);
    let (_, reloads) = planned_reload(target_loaded);
    let mut removed: Vec<String> = Vec::new();
    for m in &removals {
        if let Err(err) = run_args("rmmod", &[m], &format!("rmmod {m}")) {
            notes.push(format!("rmmod {m} failed: {err}"));
            restore_module_stack(root, target_loaded, notes);
            return Err(err);
        }
        removed.push(m.clone());
        notes.push(format!("rmmod {m}"));
    }
    if removed.is_empty() && reloads.is_empty() {
        run_args("modprobe", &["nvidia"], "modprobe nvidia")?;
        notes.push("modprobe nvidia".to_string());
        return Ok(());
    }
    for m in &reloads {
        if let Err(err) = run_args("modprobe", &[m], &format!("modprobe {m}")) {
            notes.push(format!(
                "modprobe {m} failed after unload (attempting module-stack recovery): {err}"
            ));
            restore_module_stack(root, target_loaded, notes);
            return Err(err);
        }
        notes.push(format!("modprobe {m}"));
    }
    Ok(())
}

fn apply_reload_with_target(
    root: &Path,
    target_loaded: &[String],
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    reload_preconditions(root)?;
    reload_stack(root, target_loaded, notes)
}

/// 模块级重载（首次装载参数 / Size 变化 / 全卡回退）。
/// 前置检查：真实 host root、root 权限、无 `/dev/nvidia*` 占用者、已安装
/// module 带 `vbios_override_per_gpu=1` marker；失败时不会继续 rmmod。
pub fn apply_reload(root: &Path, notes: &mut Vec<String>) -> Result<(), Error> {
    reload_preconditions(root)?;
    let loaded = loaded_nvidia_modules(root);
    if loaded.is_empty() {
        notes.push("no nvidia modules loaded — plain modprobe will pick up the conf".to_string());
    }
    reload_stack(root, &loaded, notes)
}

/// 内核日志里的 override 行（`vbios_override:` staged/rejected）。
/// 只对真实 host root 读取内核日志；fake root 直接返回空，绝不把宿主
/// dmesg/journal 混入假机树报告。
pub fn override_log_lines(root: &Path, limit: usize) -> Vec<String> {
    if root != Path::new("/") {
        return Vec::new();
    }
    let text = run_args("dmesg", &[], "dmesg").unwrap_or_else(|_| {
        run_args("journalctl", &["-k", "-b", "--no-pager"], "journalctl -k").unwrap_or_default()
    });
    let matches: Vec<String> = text
        .lines()
        .filter(|l| l.contains("vbios_override") || l.contains("rejected override"))
        .map(str::to_string)
        .collect();
    if matches.len() > limit {
        matches[matches.len() - limit..].to_vec()
    } else {
        matches
    }
}

fn collect_override_log(root: &Path, notes: &mut Vec<String>) {
    let lines = override_log_lines(root, 5);
    if lines.is_empty() {
        notes.push("kernel log: no vbios_override lines yet (check dmesg after apply)".to_string());
    } else {
        for l in lines {
            notes.push(format!("kernel: {l}"));
        }
    }
}

// ── reset ───────────────────────────────────────────────────────────────

/// `reset-vbios-payload` 回执。
#[derive(Debug, Clone)]
pub struct ResetOutcome {
    pub removed: Vec<String>,
    pub conf_devices_before: Vec<String>,
    pub mode: ApplyMode,
    pub applied: bool,
    pub dry_run: bool,
    pub notes: Vec<String>,
}

/// Details carried from a multi-GPU `reset --mode hot` failure so the outer
/// error path can restore runtime/binding state after files are restored.
#[derive(Debug)]
struct HotResetFailureContext {
    /// Targets re-probed to stock before the failure (now need a hot re-apply
    /// with the restored staged files to return to the previous override).
    probed_to_stock: Vec<String>,
    /// Targets whose `apply_hot_after_reset` failed (binding may be unbound).
    failed_targets: Vec<String>,
    /// Driver binding captured before the reset touched each target.
    before_bindings: Vec<(String, Option<String>)>,
}

/// Restore the conf and payload snapshot taken before a reset mutation.
fn restore_reset_snapshot(
    conf_path: &Path,
    prev_conf: Option<&[u8]>,
    prev_payloads: &[(PathBuf, Vec<u8>)],
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    for (path, bytes) in prev_payloads {
        write_file_atomic(path, bytes, "reset rollback: restore payload")?;
    }
    match prev_conf {
        Some(bytes) => write_file_atomic(conf_path, bytes, "reset rollback: restore conf")?,
        None => {
            remove_file_for_rollback(conf_path, "reset rollback: remove conf")?;
        }
    }
    notes.push(format!(
        "rollback: restored {} payload file(s) and previous conf",
        prev_payloads.len()
    ));
    Ok(())
}

/// 回退：删 conf + 全部 payload → reload/hot → stock VBIOS。
/// Backward-compatible wrapper (hot reset requires no holder override).
pub fn reset_vbios_payload(
    root: &Path,
    req_device: Option<&str>,
    mode: ApplyMode,
    dry_run: bool,
) -> Result<ResetOutcome, Error> {
    reset_vbios_payload_with_assume_yes(root, req_device, mode, false, dry_run)
}

/// 回退：删 conf + 全部 payload → reload/hot → stock VBIOS。
/// Preflights grading (H5): holders/root/patched-module for reload and
/// holder/--yes for hot are checked BEFORE any file is removed; files are
/// snapshotted and restored if the subsequent reload/hot apply fails.
pub fn reset_vbios_payload_with_assume_yes(
    root: &Path,
    req_device: Option<&str>,
    mode: ApplyMode,
    assume_yes: bool,
    dry_run: bool,
) -> Result<ResetOutcome, Error> {
    let conf_path = root.join(CONF_REL);
    let payload_dir = root.join(PAYLOAD_DIR_REL);
    let existing = std::fs::read_to_string(&conf_path).unwrap_or_default();
    let devices: Vec<ConfDevice> = parse_conf(&existing);
    let mut removed = Vec::new();
    let mut notes = Vec::new();
    if devices.is_empty() {
        if !existing.trim().is_empty() {
            return Err(Error::from(format!(
                "linux vbios: {} exists but is not an nvoc-managed conf — refusing to reset \
                 (inspect/remove it manually if it is corrupt)",
                conf_path.display()
            )));
        }
        notes.push("no nvoc payload conf present — nothing to reset".to_string());
        return Ok(ResetOutcome {
            removed,
            conf_devices_before: Vec::new(),
            mode,
            applied: false,
            dry_run,
            notes,
        });
    }
    let targets: Vec<&ConfDevice> = match req_device {
        Some(bdf) => {
            let hit = devices.iter().filter(|d| d.bdf == bdf).collect::<Vec<_>>();
            if hit.is_empty() {
                return Err(Error::from(format!(
                    "linux vbios: {bdf} is not in the nvoc conf ({})",
                    devices
                        .iter()
                        .map(|d| d.bdf.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
            hit
        }
        None => devices.iter().collect(),
    };

    if dry_run {
        notes.push(format!("dry-run: would remove {}", conf_path.display()));
        notes.push(format!(
            "dry-run: would remove payloads under {}",
            payload_dir.display()
        ));
        return Ok(ResetOutcome {
            removed,
            conf_devices_before: devices.iter().map(|d| d.bdf.clone()).collect(),
            mode,
            applied: false,
            dry_run: true,
            notes,
        });
    }

    // Preflight BEFORE deleting anything (H5): holders/root/patched-module
    // failures must not leave the staged files half-removed.
    match mode {
        ApplyMode::Reload => reload_preconditions(root)?,
        ApplyMode::Hot => {
            let users = dev_nvidia_users(root);
            if !users.is_empty() {
                let list = format_holders(&users);
                if !assume_yes {
                    return Err(Error::from(format!(
                        "linux vbios: /dev/nvidia* is held by running processes — hot reset \
                         would hang or kill them; stop them or pass --yes:\n{list}"
                    )));
                }
                notes.push(format!(
                    "warning: proceeding with {} holder(s) of /dev/nvidia* (--yes):\n{list}",
                    users.len()
                ));
            }
        }
        ApplyMode::None => {}
    }

    // Snapshot every file this reset will delete/rewrite so a failed apply
    // can put the previous state back verbatim.
    let prev_conf = std::fs::read(&conf_path).ok();
    let mut prev_payloads: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    if targets.len() == devices.len() {
        match std::fs::read_dir(&payload_dir) {
            Ok(dir) => {
                let mut entries: Vec<_> = dir.flatten().collect();
                entries.sort_by_key(|e| e.file_name());
                for f in entries {
                    let name = f.file_name().to_string_lossy().to_string();
                    if name.ends_with(".bin") {
                        let bytes = std::fs::read(f.path()).map_err(|e| {
                            Error::from(format!(
                                "linux vbios: cannot snapshot payload {} ({e})",
                                f.path().display()
                            ))
                        })?;
                        prev_payloads.push((f.path(), bytes));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(Error::from(format!(
                    "linux vbios: cannot list payloads ({e})"
                )));
            }
        }
    } else {
        for t in &targets {
            let name = t.image_rel.rsplit('/').next().unwrap_or(&t.image_rel);
            let path = payload_dir.join(name);
            match std::fs::read(&path) {
                Ok(bytes) => prev_payloads.push((path, bytes)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(Error::from(format!(
                        "linux vbios: cannot snapshot payload {} ({e})",
                        path.display()
                    )));
                }
            }
        }
    }

    // conf：单卡 → 重写去掉该卡；全部 → 删文件。
    if targets.len() == devices.len() {
        remove_file_for_rollback(&conf_path, "linux vbios: cannot remove conf")?;
        removed.push(conf_path.display().to_string());
    } else {
        let keep: Vec<ConfDevice> = devices
            .iter()
            .filter(|d| !targets.iter().any(|t| t.bdf == d.bdf))
            .cloned()
            .collect();
        write_file_atomic(
            &conf_path,
            serialize_conf(&keep).as_bytes(),
            "linux vbios: cannot rewrite conf",
        )?;
        removed.push(format!(
            "{} (kept {} card(s))",
            conf_path.display(),
            keep.len()
        ));
    }
    // payload 文件：按 conf 里登记的 rel 清（整个 nvoc 目录只在全清时删）。
    if targets.len() == devices.len() {
        match std::fs::read_dir(&payload_dir) {
            Ok(dir) => {
                for f in dir.flatten() {
                    let name = f.file_name().to_string_lossy().to_string();
                    if name.ends_with(".bin") {
                        remove_file_for_rollback(&f.path(), "linux vbios: cannot remove payload")?;
                        removed.push(name);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(Error::from(format!(
                    "linux vbios: cannot list payloads ({e})"
                )));
            }
        }
    } else {
        for t in &targets {
            let name = t.image_rel.rsplit('/').next().unwrap_or(&t.image_rel);
            remove_file_for_rollback(
                &payload_dir.join(name),
                "linux vbios: cannot remove payload",
            )?;
            removed.push(name.to_string());
        }
    }
    let mut hot_failure_ctx: Option<HotResetFailureContext> = None;
    let apply_result: Result<bool, Error> = match mode {
        ApplyMode::None => Ok(false),
        ApplyMode::Hot => {
            let before_bindings: Vec<(String, Option<String>)> = targets
                .iter()
                .map(|t| (t.bdf.clone(), bound_driver_name(root, &t.bdf)))
                .collect();
            let mut hot_notes = Vec::new();
            let mut first_err: Option<Error> = None;
            let mut probed_to_stock: Vec<String> = Vec::new();
            let mut failed_targets: Vec<String> = Vec::new();
            for t in &targets {
                match apply_hot_after_reset(root, &t.bdf, assume_yes, &mut hot_notes) {
                    Ok(()) => probed_to_stock.push(t.bdf.clone()),
                    Err(e) => {
                        hot_notes.push(format!("hot reset {} failed: {e}", t.bdf));
                        failed_targets.push(t.bdf.clone());
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                }
            }
            notes.extend(hot_notes);
            match first_err {
                Some(e) => {
                    let probed_desc = if probed_to_stock.is_empty() {
                        "none".to_string()
                    } else {
                        probed_to_stock.join(", ")
                    };
                    hot_failure_ctx = Some(HotResetFailureContext {
                        probed_to_stock,
                        failed_targets,
                        before_bindings,
                    });
                    Err(Error::from(format!(
                        "hot reset failed (re-probed to stock before failure: {probed_desc}): {e}"
                    )))
                }
                None => Ok(true),
            }
        }
        ApplyMode::Reload => apply_reload(root, &mut notes).map(|_| true),
    };
    let applied = match apply_result {
        Ok(applied) => applied,
        Err(apply_err) => {
            if let Err(restore_err) =
                restore_reset_snapshot(&conf_path, prev_conf.as_deref(), &prev_payloads, &mut notes)
            {
                return Err(Error::from(format!(
                    "linux vbios: reset apply failed ({apply_err}); file rollback ALSO failed \
                     ({restore_err}); notes: {}",
                    notes.join("; ")
                )));
            }
            let mut recovery_errors: Vec<String> = Vec::new();
            let mut reprobed_desc = "none".to_string();
            if let Some(ctx) = hot_failure_ctx {
                reprobed_desc = if ctx.probed_to_stock.is_empty() {
                    "none".to_string()
                } else {
                    ctx.probed_to_stock.join(", ")
                };
                // Targets that were re-probed to stock: files are restored, so
                // hot-apply again to return them to the staged override state.
                // Respect the caller's --yes: holders that appeared after the
                // first probe must not be unbound without consent.
                for bdf in &ctx.probed_to_stock {
                    match apply_hot_after_reset(root, bdf, assume_yes, &mut notes) {
                        Ok(()) => notes.push(format!(
                            "recovery: re-applied staged override on {bdf} after reset rollback"
                        )),
                        Err(e) => {
                            notes.push(format!(
                                "recovery: re-apply staged override on {bdf} failed: {e}"
                            ));
                            recovery_errors.push(format!("{bdf}: {e}"));
                        }
                    }
                }
                // Failed targets: restore the driver binding (consistent with
                // the set path's restore_hot_binding) if it changed/failed.
                for (bdf, before) in &ctx.before_bindings {
                    if !ctx.failed_targets.iter().any(|f| f == bdf) {
                        continue;
                    }
                    match restore_hot_binding(root, bdf, before.clone(), &mut notes) {
                        Ok(()) => notes.push(format!(
                            "recovery: binding state checked/restored for failed target {bdf}"
                        )),
                        Err(e) => {
                            notes.push(format!(
                                "recovery: binding restore for failed target {bdf} failed: {e}"
                            ));
                            recovery_errors.push(format!("{bdf}: {e}"));
                        }
                    }
                }
            }
            if recovery_errors.is_empty() {
                return Err(Error::from(format!(
                    "linux vbios: reset apply failed ({apply_err}); removed conf/payload files were \
                     restored and runtime bindings were restored (re-probed to stock before \
                     failure: {reprobed_desc}); notes: {}",
                    notes.join("; ")
                )));
            }
            return Err(Error::from(format!(
                "linux vbios: reset apply failed ({apply_err}); removed conf/payload files were \
                 restored, but runtime recovery failed for {} (re-probed to stock before failure: \
                 {reprobed_desc}); notes: {}",
                recovery_errors.join(", "),
                notes.join("; ")
            )));
        }
    };
    if applied {
        collect_override_log(root, &mut notes);
    }
    Ok(ResetOutcome {
        removed,
        conf_devices_before: devices.iter().map(|d| d.bdf.clone()).collect(),
        mode,
        applied,
        dry_run: false,
        notes,
    })
}

// ── status ──────────────────────────────────────────────────────────────

/// payload 目录快照。
#[derive(Debug, Clone)]
pub struct PayloadSnapshot {
    pub name: String,
    pub size: usize,
    pub sha256: String,
    /// SHA-256 prefix/full token encoded in the payload filename
    /// (`<bdf>-<sha>.bin`), when parseable.
    pub expected_sha: Option<String>,
    /// Whether the content SHA matches the filename token (`None` when the
    /// filename carries no parseable SHA token).
    pub sha_matches_name: Option<bool>,
    /// Referenced by a conf device entry.
    pub referenced: bool,
    /// Present in the payload dir but not referenced by conf.
    pub stale: bool,
}

/// Extract the expected SHA-256 token from a staged payload filename
/// (`<bdf>-<prefix-or-full-sha>.bin`). Returns `None` when the final
/// `-`-delimited stem token is not a parseable 8..=64-char even-length hex
/// SHA prefix/full digest.
fn expected_sha_from_payload_name(name: &str) -> Option<String> {
    let stem = name.strip_suffix(".bin")?;
    let (_, token) = stem.rsplit_once('-')?;
    if token.len() < 8
        || token.len() > 64
        || !token.len().is_multiple_of(2)
        || !token.chars().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    Some(token.to_ascii_lowercase())
}

/// Compare a computed lowercase SHA-256 hex digest against a filename token
/// (hex prefix or the full 64-char digest; case-insensitive).
fn sha_matches_token(actual_sha256: &str, token: &str) -> bool {
    let token = token.to_ascii_lowercase();
    token.len() <= actual_sha256.len()
        && actual_sha256
            .as_bytes()
            .get(..token.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(token.as_bytes()))
}

/// Extract a quoted module-parameter value from an nvoc modprobe conf line:
/// `NVreg_RegistryDwordsPerDevice="..."` / `NVreg_RegistryBinaryFilePerDevice="..."`.
/// Check EVERY quoted value on each modprobe `options` line (M2): both
/// `NVreg_RegistryDwordsPerDevice` and `NVreg_RegistryBinaryFilePerDevice`
/// have the stock 1024-byte kernel charp limit; checking only the first
/// quoted value missed multi-GPU overflow of the binary-file parameter.
fn validate_conf_parameter_lengths(conf_text: &str) -> Result<(), Error> {
    for line in conf_text.lines().filter(|l| l.starts_with("options ")) {
        for (idx, value) in line.split('"').skip(1).step_by(2).enumerate() {
            if value.len() + 32 > MODULE_STRING_MAX_BYTES {
                return Err(Error::from(format!(
                    "linux vbios: modprobe parameter #{} is {} bytes over the stock 1024-byte \
                     limit — too many GPUs for one conf (B′ carries no parameter-length patch)",
                    idx + 1,
                    value.len()
                )));
            }
        }
    }
    Ok(())
}

fn conf_parameter_value(conf: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let start = conf.find(&needle)? + needle.len();
    let rest = &conf[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Loaded module's `NVreg_RegistryDwordsPerDevice` /
/// `NVreg_RegistryBinaryFilePerDevice` sysfs parameter values. Missing files
/// return `None` for that entry.
fn loaded_module_registry_params(root: &Path) -> (Option<String>, Option<String>) {
    let dw = std::fs::read_to_string(
        root.join("sys/module/nvidia/parameters/NVreg_RegistryDwordsPerDevice"),
    )
    .ok();
    let bin = std::fs::read_to_string(
        root.join("sys/module/nvidia/parameters/NVreg_RegistryBinaryFilePerDevice"),
    )
    .ok();
    (dw, bin)
}

/// Compare loaded module parameters against an nvoc-managed conf. Returns
/// `None` when no conf is parsed or the fake tree has no sysfs parameter
/// files at all (unknown), `Some(true)` on exact match, `Some(false)` on
/// mismatch.
fn loaded_params_match_conf_text(root: &Path, conf_text: &str) -> Option<bool> {
    let conf_devices = parse_conf(conf_text);
    if conf_devices.is_empty() {
        return None;
    }
    let (loaded_dw_raw, loaded_bin_raw) = loaded_module_registry_params(root);
    if loaded_dw_raw.is_none() && loaded_bin_raw.is_none() {
        return None;
    }
    let canonical = serialize_conf(&conf_devices);
    let normalize = |raw: Option<String>| {
        raw.map(|s| {
            let t = s.trim();
            if t == "(null)" {
                String::new()
            } else {
                t.to_string()
            }
        })
        .unwrap_or_default()
    };
    match (
        conf_parameter_value(&canonical, "NVreg_RegistryDwordsPerDevice"),
        conf_parameter_value(&canonical, "NVreg_RegistryBinaryFilePerDevice"),
    ) {
        (Some(want_dw), Some(want_bin)) => {
            Some(normalize(loaded_dw_raw) == want_dw && normalize(loaded_bin_raw) == want_bin)
        }
        _ => None,
    }
}

/// `get-vbios-payload-status` 报告。
#[derive(Debug, Clone)]
pub struct StatusReport {
    pub driver_version: Option<String>,
    pub kernel: Option<String>,
    pub module_path: Option<String>,
    /// 已装 nvidia.ko（磁盘 modinfo 判据）是否带
    /// `vbios_override_per_gpu` MODULE_INFO。**不代表 loaded module 已激活**；
    /// 激活状态看 `loaded_patched_module`。
    pub patched_module: bool,
    /// modinfo 解析到的已装 nvidia.ko srcversion（仅 host root）。
    pub installed_module_srcversion: Option<String>,
    /// `/sys/module/nvidia/srcversion`（loaded module；fake root 也可读）。
    pub loaded_module_srcversion: Option<String>,
    /// loaded module 是否就是带 marker 的已装 patched 模块；None = 缺少
    /// host modinfo 或任一 srcversion，无法判断。
    pub loaded_patched_module: Option<bool>,
    /// loaded module 的 RegistryDwordsPerDevice / RegistryBinaryFilePerDevice
    /// 是否与 nvoc conf 一致；None = 无 conf 或读不到 sysfs 参数。
    pub loaded_params_match_conf: Option<bool>,
    pub gpus: Vec<GpuIdentity>,
    pub conf_path: String,
    pub conf_devices: Vec<ConfDevice>,
    pub payloads: Vec<PayloadSnapshot>,
    /// Payload filenames whose content SHA does not match their filename token.
    pub sha_mismatches: Vec<String>,
    /// Payload filenames not referenced by conf (stale leftovers).
    pub stale_payloads: Vec<String>,
    pub override_log: Vec<String>,
    pub power_summary: Option<String>,
    pub notes: Vec<String>,
}

/// 只读对账：模块在位？conf/payload/SHA 一致？kernel log 怎么说？
pub fn status(root: &Path) -> Result<StatusReport, Error> {
    let mut notes = Vec::new();
    let driver_version = std::fs::read_to_string(root.join("proc/driver/nvidia/version"))
        .ok()
        .and_then(|s| s.lines().next().map(str::to_string));
    // Host-scoped probes (kernel release, installed-module metadata, host
    // nvidia-smi power rows) only make sense against the real machine root.
    // A custom root (NVOC_LINUX_VBIOS_ROOT) simulates another machine: mixing
    // host state into its report would fabricate power rows / reload notes
    // that belong to the host, not the simulated tree.
    let host_root = root == Path::new("/");
    let kernel = if host_root {
        run_args("uname", &["-r"], "uname -r")
            .ok()
            .map(|s| s.trim().to_string())
    } else {
        None
    };

    let modinfo = if host_root {
        run_args("modinfo", &["nvidia"], "modinfo nvidia").ok()
    } else {
        None
    };
    if !host_root {
        notes.push(format!(
            "host probes skipped (modinfo/uname/nvidia-smi): root {} is not /",
            root.display()
        ));
    }
    let module_path = modinfo
        .as_ref()
        .and_then(|t| t.lines().find(|l| l.starts_with("filename:")))
        .map(|l| l.split_whitespace().nth(1).unwrap_or("").to_string());
    let patched_module = modinfo
        .as_ref()
        .map(|t| t.contains("vbios_override_per_gpu"))
        .unwrap_or(false);
    let installed_module_srcversion = modinfo
        .as_ref()
        .and_then(|t| t.lines().find(|l| l.starts_with("srcversion:")))
        .and_then(|l| l.split_whitespace().nth(1))
        .map(str::to_string);
    let loaded_module_srcversion =
        std::fs::read_to_string(root.join("sys/module/nvidia/srcversion"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    let loaded_patched_module = if host_root {
        match (&loaded_module_srcversion, &installed_module_srcversion) {
            (Some(loaded), Some(installed)) => Some(patched_module && loaded == installed),
            _ => None,
        }
    } else {
        None
    };
    if host_root {
        if modinfo.is_none() {
            notes.push("modinfo nvidia failed — driver not installed or in PATH?".to_string());
        } else if !patched_module {
            notes.push(
                "installed nvidia module metadata lacks vbios_override_per_gpu — run \
                 build-vbios-module first"
                    .to_string(),
            );
        } else if let (Some(disk_src), Some(loaded_src)) =
            (&installed_module_srcversion, &loaded_module_srcversion)
            && disk_src != loaded_src
        {
            notes.push(format!(
                "installed nvidia.ko srcversion {disk_src} differs from loaded module {loaded_src} — \
                 reload required to activate the patched module"
            ));
        }
    }

    let gpus = discover_gpus(root)?;
    let conf_path = root.join(CONF_REL);
    let conf_text = std::fs::read_to_string(&conf_path).unwrap_or_default();
    let conf_devices = parse_conf(&conf_text);
    if conf_text.is_empty() {
        notes.push(format!("no conf at {}", conf_path.display()));
    }
    let loaded_params_match_conf = if conf_devices.is_empty() {
        None
    } else {
        loaded_params_match_conf_text(root, &conf_text)
    };
    if loaded_params_match_conf == Some(false) {
        notes.push(
            "loaded module registry parameters do not match /etc/modprobe.d/nvoc-vbios.conf — \
             reload required to activate the current conf (--mode hot cannot apply conf changes)"
                .to_string(),
        );
    }

    let mut payloads = Vec::new();
    if let Ok(dir) = std::fs::read_dir(root.join(PAYLOAD_DIR_REL)) {
        for f in dir.flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if !name.ends_with(".bin") {
                continue;
            }
            match std::fs::read(f.path()) {
                Ok(bytes) => {
                    let sha256 = sha256_hex(&bytes);
                    let expected_sha = expected_sha_from_payload_name(&name);
                    let sha_matches_name = expected_sha
                        .as_deref()
                        .map(|token| sha_matches_token(&sha256, token));
                    payloads.push(PayloadSnapshot {
                        size: bytes.len(),
                        sha256,
                        name,
                        expected_sha,
                        sha_matches_name,
                        referenced: false,
                        stale: false,
                    });
                }
                Err(e) => notes.push(format!("cannot read payload {name}: {e}")),
            }
        }
    }
    payloads.sort_by(|a, b| a.name.cmp(&b.name));
    let referenced_names: BTreeSet<String> = conf_devices
        .iter()
        .map(|d| d.image_rel.rsplit('/').next().unwrap_or("").to_string())
        .collect();
    let mut sha_mismatches = Vec::new();
    let mut stale_payloads = Vec::new();
    for p in &mut payloads {
        p.referenced = referenced_names.contains(&p.name);
        p.stale = !p.referenced;
        match (&p.expected_sha, p.sha_matches_name) {
            (Some(expected), Some(false)) => {
                notes.push(format!(
                    "payload {} SHA256 prefix {expected} != content sha256 {} — payload \
                     altered or stale; re-run set-vbios-payload",
                    p.name, p.sha256
                ));
                sha_mismatches.push(p.name.clone());
            }
            (Some(_), Some(true)) => {}
            _ => notes.push(format!(
                "payload {} filename carries no parseable SHA256 prefix — cannot \
                 reconcile its content hash against the filename/conf",
                p.name
            )),
        }
        if p.stale {
            notes.push(format!(
                "unreferenced stale payload {} ({} bytes, sha256 {}) is not referenced \
                 by conf — remove it or re-run set-vbios-payload",
                p.name, p.size, p.sha256
            ));
            stale_payloads.push(p.name.clone());
        }
    }
    // 对账：conf 引用的 payload 必须在盘，size 与 SHA（文件名 token）一致。
    for d in &conf_devices {
        let name = d.image_rel.rsplit('/').next().unwrap_or("");
        match payloads.iter().find(|p| p.name == name) {
            None => notes.push(format!("conf references missing payload {name}")),
            Some(p) => {
                if p.size != d.size {
                    notes.push(format!(
                        "conf size {} != payload {} bytes for {name} — reload required after a \
                         same-name replace, or re-run set-vbios-payload",
                        d.size, p.size
                    ));
                }
                if let (Some(expected), Some(false)) = (&p.expected_sha, p.sha_matches_name)
                    && !sha_mismatches.contains(&p.name)
                {
                    notes.push(format!(
                        "conf payload {name} SHA256 prefix {expected} != content sha256 {} — \
                         payload altered or stale",
                        p.sha256
                    ));
                    sha_mismatches.push(p.name.clone());
                }
            }
        }
    }

    let power_summary = if host_root {
        run_args(
            "nvidia-smi",
            &[
                "--query-gpu=index,pci.bus_id,name,power.min_limit,power.max_limit,power.limit,power.default_limit",
                "--format=csv,noheader",
            ],
            "nvidia-smi power query",
        )
        .ok()
        .map(|s| s.trim().to_string())
    } else {
        None
    };

    Ok(StatusReport {
        driver_version,
        kernel,
        module_path,
        patched_module,
        installed_module_srcversion,
        loaded_module_srcversion,
        loaded_patched_module,
        loaded_params_match_conf,
        gpus,
        conf_path: conf_path.display().to_string(),
        conf_devices,
        payloads,
        sha_mismatches,
        stale_payloads,
        override_log: {
            let lines = override_log_lines(root, 10);
            if host_root && lines.is_empty() {
                notes.push(
                    "kernel log: no vbios_override lines visible — if not running as root, \
                     dmesg_restrict or journal permissions may hide kernel messages; retry with \
                     sudo dmesg or sudo journalctl -k -b"
                        .to_string(),
                );
            }
            lines
        },
        power_summary,
        notes,
    })
}

// ── build-vbios-module ──────────────────────────────────────────────────

/// `build-vbios-module` 回执。
#[derive(Debug, Clone)]
pub struct ModuleBuildOutcome {
    pub driver_version: String,
    pub kernel: Option<String>,
    pub patch_report: PatchReport,
    pub built: Vec<String>,
    pub installed: Vec<String>,
    pub verified: bool,
    pub reloaded: bool,
    pub dry_run: bool,
    pub notes: Vec<String>,
}

/// 补丁源树 → `make modules` → 校验 modinfo → 装 `updates/vbios-override/`
/// + depmod →（可选）重载。
#[allow(clippy::too_many_arguments)]
pub fn build_module(
    root: &Path,
    source: &Path,
    jobs: u32,
    install: bool,
    reload: bool,
    dry_run: bool,
) -> Result<ModuleBuildOutcome, Error> {
    let mut notes = Vec::new();
    let version = module_patch::probe_driver_version(source)?;
    if !source
        .join("src/nvidia/src/kernel/gpu/gsp/kernel_gsp.c")
        .is_file()
    {
        return Err(Error::from(format!(
            "build-vbios-module: {} is not an open-gpu-kernel-modules tree",
            source.display()
        )));
    }
    let kernel = run_args("uname", &["-r"], "uname -r")
        .ok()
        .map(|s| s.trim().to_string());

    if dry_run {
        // G4: dry-run MUST NOT touch the source tree (no apply_patch, no
        // backups, no writes). Report the planned idempotency state only.
        let patch_report = module_patch::PatchReport {
            driver_version: version.clone(),
            already_patched: module_patch::is_patched(source),
            edits: Vec::new(),
            backups: Vec::new(),
        };
        notes.push(format!(
            "dry-run: source tree untouched; would patch and run make -j{jobs} modules in {}",
            source.display()
        ));
        return Ok(ModuleBuildOutcome {
            driver_version: version,
            kernel,
            patch_report,
            built: Vec::new(),
            installed: Vec::new(),
            verified: false,
            reloaded: false,
            dry_run: true,
            notes,
        });
    }

    let patch_report = module_patch::apply_patch(source)?;
    if patch_report.already_patched {
        notes
            .push("source tree already carries the override patch (idempotent re-run)".to_string());
    }

    let make_out = run_cmd(
        {
            let mut c = Command::new("make");
            c.arg(format!("-j{jobs}"))
                .arg("modules")
                .current_dir(source);
            c
        },
        "make modules",
    )?;
    let tail: Vec<&str> = make_out.lines().collect();
    notes.push(format!("make modules: {} lines of output", tail.len()));

    // 产物：kernel-open/ 下全部 .ko（含根与子目录一层）。
    let mut built = Vec::new();
    let ko_dir = source.join("kernel-open");
    for entry in std::fs::read_dir(&ko_dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".ko") {
            built.push(entry.path().display().to_string());
        }
    }
    if built.is_empty() {
        return Err(Error::from(format!(
            "build-vbios-module: no .ko produced under {} — make failed earlier?",
            ko_dir.display()
        )));
    }
    built.sort();

    // 校验补丁判据（MODULE_INFO 在 nvidia.ko 里）。
    let nvidia_ko = built
        .iter()
        .find(|p| p.ends_with("/nvidia.ko"))
        .ok_or_else(|| Error::from("build-vbios-module: nvidia.ko not among the built modules"))?;
    let marker = run_args(
        "modinfo",
        &["-F", "vbios_override_per_gpu", nvidia_ko],
        "modinfo vbios_override_per_gpu",
    )
    .map(|s| s.trim().to_string());
    let verified = matches!(marker.as_deref(), Ok("1"));
    if !verified {
        return Err(Error::from(format!(
            "build-vbios-module: nvidia.ko lacks vbios_override_per_gpu=1 ({marker:?}) — \
             patch did not reach the build"
        )));
    }

    let mut installed = Vec::new();
    if install {
        let kernel = kernel.as_deref().ok_or_else(|| {
            Error::from("build-vbios-module: uname -r failed — cannot pick install dir")
        })?;
        let dst_dir = root
            .join("usr/lib/modules")
            .join(kernel)
            .join("updates/vbios-override");
        std::fs::create_dir_all(&dst_dir).map_err(|e| {
            Error::from(format!(
                "build-vbios-module: cannot create install dir ({e})"
            ))
        })?;
        for ko in &built {
            let name = Path::new(ko)
                .file_name()
                .expect("named")
                .to_string_lossy()
                .to_string();
            let dst = dst_dir.join(&name);
            std::fs::copy(ko, &dst).map_err(|e| {
                Error::from(format!("build-vbios-module: install {name} failed ({e})"))
            })?;
            installed.push(dst.display().to_string());
        }
        run_args("depmod", &["-a", kernel], "depmod -a")?;
        notes.push(format!(
            "installed {} module(s) to {}; depmod -a {kernel} done — updates/ now wins on \
             next modprobe",
            installed.len(),
            dst_dir.display()
        ));
    }

    let reloaded = if reload && install {
        apply_reload(root, &mut notes)?;
        true
    } else {
        if reload && !install {
            notes
                .push("--reload needs --install (reload the freshly installed module)".to_string());
        }
        false
    };

    Ok(ModuleBuildOutcome {
        driver_version: version,
        kernel,
        patch_report,
        built,
        installed,
        verified,
        reloaded,
        dry_run: false,
        notes,
    })
}

// ── 测试 ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// 合成镜像测试助手（原 vbios::image_chain::testutil，拆 leaf crate 后
    /// 只在 core 内保留最小副本）。
    fn push_image(
        buf: &mut Vec<u8>,
        sig: [u8; 2],
        image_type: u8,
        device: u16,
        last: bool,
        header_size: u16,
        npde_last: Option<bool>,
    ) -> (usize, usize, usize) {
        debug_assert!(buf.len().is_multiple_of(512));
        let start = buf.len();
        let raw = 0x40 + usize::from(header_size) + usize::from(npde_last.is_some()) * 0x10;
        let size = raw.div_ceil(512) * 512;
        buf.resize(start + size, 0xFF);
        buf[start..start + 2].copy_from_slice(&sig);
        let header = start + 0x40;
        buf[start + 0x18..start + 0x1A].copy_from_slice(&0x40u16.to_le_bytes());
        buf[header..header + 4].copy_from_slice(if sig == [0x55, 0xAA] {
            b"PCIR".as_slice()
        } else {
            b"NPDS".as_slice()
        });
        buf[header + 4..header + 6].copy_from_slice(&0x10DEu16.to_le_bytes());
        buf[header + 6..header + 8].copy_from_slice(&device.to_le_bytes());
        buf[header + 0x0A..header + 0x0C].copy_from_slice(&header_size.to_le_bytes());
        buf[header + 0x10..header + 0x12].copy_from_slice(&((size / 512) as u16).to_le_bytes());
        buf[header + 0x14] = image_type;
        buf[header + 0x15] = if last { 0x80 } else { 0x00 };
        if let Some(nl) = npde_last {
            let at = (header + usize::from(header_size) + 0xF) & !0xF;
            buf[at..at + 4].copy_from_slice(b"NPDE");
            buf[at + 4..at + 6].copy_from_slice(&0x101u16.to_le_bytes());
            buf[at + 6..at + 8].copy_from_slice(&0x0Cu16.to_le_bytes());
            buf[at + 0x0A] = if nl { 0x80 } else { 0x00 };
        }
        repair_checksum(buf, start, size);
        (start, start + size, header)
    }

    fn repair_checksum(buf: &mut [u8], start: usize, size: usize) {
        let end = start + size;
        buf[end - 1] = 0;
        let sum = buf[start..end].iter().fold(0u8, |a, &x| a.wrapping_add(x));
        buf[end - 1] = sum.wrapping_neg();
    }

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "nvoc-linux-vbios-{tag}-{}-{}",
            std::process::id(),
            std::time::Instant::now().elapsed().as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    /// 造一台"已加载驱动"的假机：/proc/driver/nvidia/gpus + sysfs 绑定关系。
    fn fake_machine(root: &Path, bdf: &str, device: u16) {
        std::fs::create_dir_all(root.join("proc/driver/nvidia/gpus").join(bdf)).unwrap();
        std::fs::write(
            root.join("proc/driver/nvidia/gpus")
                .join(bdf)
                .join("information"),
            format!("Model: \t\tFake RTX {device:04x}\nBus Location: \t{bdf}\nDevice Minor: \t0\n"),
        )
        .unwrap();
        let sys = root.join("sys/bus/pci/devices").join(bdf);
        std::fs::create_dir_all(&sys).unwrap();
        std::fs::write(sys.join("vendor"), "0x10de\n").unwrap();
        std::fs::write(sys.join("device"), format!("0x{device:04x}\n")).unwrap();
        // 绑定关系：driver 目录（真实 sysfs 是 symlink；测试用 uevent 判据）。
        let drv = sys.join("driver");
        std::fs::create_dir_all(&drv).unwrap();
        std::fs::write(drv.join("uevent"), "DRIVER=nvidia\nVERSION=620.70.06\n").unwrap();
        std::fs::write(drv.join("unbind"), "").unwrap();
        std::fs::create_dir_all(root.join("sys/bus/pci/drivers/nvidia")).unwrap();
        std::fs::write(root.join("sys/bus/pci/drivers/nvidia/bind"), "").unwrap();
    }

    #[test]
    fn discover_and_select() {
        // Windows 测试机目录名不容冒号——bdf 对代码是透明字符串，测试用替身。
        let root = temp_root("discover");
        fake_machine(&root, "0000-03-00-0", 0x1F08);
        fake_machine(&root, "0000-04-00-0", 0x2504);
        let gpus = discover_gpus(&root).unwrap();
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].bdf, "0000-03-00-0");
        assert_eq!(gpus[0].vendor, 0x10DE);
        assert_eq!(gpus[0].device, 0x1F08);
        assert!(gpus[0].model.contains("Fake RTX"));
        let err = select_device(&root, None).unwrap_err();
        assert!(err.to_string().contains("multiple GPUs"));
        let hit = select_device(&root, Some("0000-04-00-0")).unwrap();
        assert_eq!(hit.device, 0x2504);
        assert!(select_device(&root, Some("0000-09-00-0")).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn conf_roundtrip_and_limit() {
        let dev = ConfDevice {
            bdf: "0000-03-00-0".to_string(),
            size: 328192,
            image_rel: "nvoc/0000-03-00-0-abc123def4567890.bin".to_string(),
        };
        let text = serialize_conf(std::slice::from_ref(&dev));
        let parsed = parse_conf(&text);
        assert_eq!(parsed, vec![dev.clone()]);
        assert!(text.contains("RmLinuxVbiosOverride=2"));
        assert!(text.contains("RmLinuxVbiosOverrideSize=328192"));
        // 多卡合并 + 替换语义。
        let devices = vec![
            dev,
            ConfDevice {
                bdf: "0000-04-00-0".to_string(),
                size: 409600,
                image_rel: "nvoc/0000-04-00-0-1111222233334444.bin".to_string(),
            },
        ];
        let text = serialize_conf(&devices);
        let mut parsed = parse_conf(&text);
        parsed.retain(|d| d.bdf != "0000-03-00-0");
        parsed.push(ConfDevice {
            bdf: "0000-03-00-0".to_string(),
            size: 331776,
            image_rel: "nvoc/0000-03-00-0-9999888877776666.bin".to_string(),
        });
        parsed.sort_by(|a, b| a.bdf.cmp(&b.bdf));
        assert_eq!(parse_conf(&serialize_conf(&parsed)), parsed);
        assert!(parse_conf(&serialize_conf(&parsed))[0].size == 331776);
        // 超长参数（>1024B）拒绝在 set 流程里（这里只测序列化形状）。
        let many: Vec<ConfDevice> = (0..40)
            .map(|i| ConfDevice {
                bdf: format!("0000-{i:02x}-00-0"),
                size: 328192,
                image_rel: format!("nvoc/0000-{i:02x}-00-0-abcdefabcdefabcd.bin"),
            })
            .collect();
        let text = serialize_conf(&many);
        let value = text.split('"').nth(1).unwrap().len();
        assert!(value > MODULE_STRING_MAX_BYTES);
    }

    #[test]
    fn set_payload_end_to_end_hot() {
        let root = temp_root("set");
        fake_machine(&root, "0000-03-00-0", 0x1F08);
        // 合成单 bank dump：0x1F08 在真实 PCI DB 是 TU106（Turing，族门放行），
        // 但字节不是真族镜像——预期在补丁阶段被"族未识别"拦下（fail-closed）。
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);

        let req = SetRequest {
            device: Some("0000-03-00-0".to_string()),
            image: Some(dump.clone()),
            payload: None,
            patch: VbiosPatchSet {
                thermal_temps: vec![(0, [95, 95, 95])],
                ..VbiosPatchSet::default()
            },
            mode: ApplyMode::Hot,
            assume_yes: true,
            auto_apply: false,
            auto_apply_polls: 2,
            dry_run: false,
        };
        let err = set_vbios_payload(&root, &req).unwrap_err();
        // 合成 dump 非 GB20x/3x 真形状：报错点随实现细节落在族未识别 /
        // 3x 上下文 / 族门，任一都算 fail-closed 生效。
        assert!(
            err.to_string().contains("family")
                || err.to_string().contains("3x context")
                || err.to_string().contains("EFI")
                || err.to_string().contains("no GSP-RM lane")
                || err.to_string().contains("outside"),
            "{err}"
        );

        // 空 patch 集 + 无预构建 payload = 明确的"无事可做"。
        let req = SetRequest {
            device: Some("0000-03-00-0".to_string()),
            image: Some(dump),
            payload: None,
            patch: VbiosPatchSet::default(),
            mode: ApplyMode::None,
            assume_yes: false,
            auto_apply: false,
            auto_apply_polls: 2,
            dry_run: false,
        };
        let err = set_vbios_payload(&root, &req).unwrap_err();
        assert!(err.to_string().contains("nothing to do"), "{err}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn hot_apply_refuses_held_device() {
        let root = temp_root("held");
        fake_machine(&root, "0000-03-00-0", 0x2504);
        // 造一个持有 /dev/nvidia0 的"进程"（fd 需 symlink；仅 unix 测）。
        #[cfg(unix)]
        {
            let pid_dir = root.join("proc/4242/fd");
            std::fs::create_dir_all(&pid_dir).unwrap();
            std::os::unix::fs::symlink(root.join("dev/nvidia0"), pid_dir.join("3")).unwrap();
            std::fs::write(root.join("proc/4242/cmdline"), "miner\0").unwrap();
            let mut notes = Vec::new();
            let err = apply_hot(&root, "0000-03-00-0", false, &mut notes).unwrap_err();
            assert!(err.to_string().contains("pid 4242"), "{err}");
            assert!(err.to_string().contains("miner"));
            // --yes 放行并执行 unbind/bind。
            apply_hot(&root, "0000-03-00-0", true, &mut notes).expect("forced");
            assert_eq!(
                std::fs::read_to_string(
                    root.join("sys/bus/pci/devices/0000-03-00-0/driver/unbind")
                )
                .unwrap(),
                "0000-03-00-0"
            );
            assert_eq!(
                std::fs::read_to_string(root.join("sys/bus/pci/drivers/nvidia/bind")).unwrap(),
                "0000-03-00-0"
            );
        }
        #[cfg(not(unix))]
        {
            // 无 symlink 的测试环境只验占用扫描不炸。
            assert!(dev_nvidia_users(&root).is_empty());
        }
        let _ = std::fs::remove_dir_all(root);
    }

    /// auto-apply 成功路径：设备回归 → applied、不回退。
    #[test]
    fn auto_apply_success_keeps_changes() {
        let root = temp_root("auto-ok");
        fake_machine(&root, "0000-03-00-0", 0x1F08);
        std::fs::create_dir_all(root.join(PAYLOAD_DIR_REL)).unwrap();
        std::fs::create_dir_all(root.join(CONF_REL).parent().unwrap()).unwrap();
        std::fs::write(
            root.join(CONF_REL),
            "# pre-existing conf
",
        )
        .unwrap();
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        let req = SetRequest {
            device: Some("0000-03-00-0".to_string()),
            image: None,
            payload: Some(dump),
            patch: VbiosPatchSet::default(),
            mode: ApplyMode::Hot,
            assume_yes: true,
            auto_apply: true,
            auto_apply_polls: 2,
            dry_run: false,
        };
        let out = set_vbios_payload(&root, &req).expect("apply");
        assert!(out.applied && !out.rolled_back, "{:?}", out.notes);
        assert!(root.join(CONF_REL).is_file());
        assert!(
            out.notes.iter().any(|n| n.contains("device is back")),
            "{:?}",
            out.notes
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// auto-apply 回滚路径：设备不回归（假机缺 gpus 条目）→ 本次 conf+payload
    /// 自动还原（Windows --auto-apply 的"只回退本次"语义）。
    #[test]
    fn auto_apply_rollback_restores_previous() {
        let root = temp_root("auto-revert");
        fake_machine(&root, "0000-03-00-0", 0x1F08);
        // 第三级失败模拟：apply 后 gpus 条目不回归——select 仍需它存在，
        // 由后台线程在首轮轮询前（100ms << 500ms）抽走。
        std::thread::spawn({
            let dir = root.join("proc/driver/nvidia/gpus/0000-03-00-0");
            move || {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let _ = std::fs::remove_dir_all(dir);
            }
        });
        std::fs::create_dir_all(root.join(PAYLOAD_DIR_REL)).unwrap();
        std::fs::create_dir_all(root.join(CONF_REL).parent().unwrap()).unwrap();
        std::fs::write(
            root.join(CONF_REL),
            "# pre-existing conf
",
        )
        .unwrap();
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        let req = SetRequest {
            device: Some("0000-03-00-0".to_string()),
            image: None,
            payload: Some(dump),
            patch: VbiosPatchSet::default(),
            mode: ApplyMode::Hot,
            assume_yes: true,
            auto_apply: true,
            auto_apply_polls: 2,
            dry_run: false,
        };
        let out = set_vbios_payload(&root, &req).expect("apply+rollback");
        assert!(out.rolled_back && !out.applied, "{:?}", out.notes);
        // payload 文件被删（无旧件可还原）、conf 恢复为旧文本。
        let payload_dir = root.join(PAYLOAD_DIR_REL);
        let leftovers: Vec<_> = std::fs::read_dir(&payload_dir)
            .unwrap()
            .flatten()
            .map(|f| f.file_name().to_string_lossy().to_string())
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        assert_eq!(
            std::fs::read_to_string(root.join(CONF_REL)).unwrap(),
            "# pre-existing conf
"
        );
        assert!(
            out.notes.iter().any(|n| n.contains("rolling back")),
            "{:?}",
            out.notes
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// auto-apply rollback recovery failure must carry both contexts: files
    /// were rolled back, but driver recovery failed.
    #[test]
    fn auto_apply_recovery_failure_reports_rollback_context() {
        let root = temp_root("auto-recovery-fail");
        let bdf = "0000:03:00.0";
        fake_machine(&root, bdf, 0x1F08);
        std::thread::spawn({
            let dir = root.join("proc/driver/nvidia/gpus").join(bdf);
            let uevent = root
                .join("sys/bus/pci/devices")
                .join(bdf)
                .join("driver/uevent");
            move || {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let _ = std::fs::write(uevent, "DRIVER=vfio-pci\n");
                let _ = std::fs::remove_dir_all(dir);
            }
        });
        std::fs::create_dir_all(root.join(PAYLOAD_DIR_REL)).unwrap();
        std::fs::create_dir_all(root.join(CONF_REL).parent().unwrap()).unwrap();
        let old_conf = "# pre-existing conf\n";
        std::fs::write(root.join(CONF_REL), old_conf).unwrap();
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        let req = SetRequest {
            device: Some(bdf.to_string()),
            image: None,
            payload: Some(dump),
            patch: VbiosPatchSet::default(),
            mode: ApplyMode::Hot,
            assume_yes: true,
            auto_apply: true,
            auto_apply_polls: 1,
            dry_run: false,
        };
        let err = set_vbios_payload(&root, &req).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("auto-apply rolled back this run's payload/conf changes"),
            "{msg}"
        );
        assert!(msg.contains("driver recovery failed"), "{msg}");
        assert!(msg.contains("vfio-pci"), "{msg}");
        assert_eq!(
            std::fs::read_to_string(root.join(CONF_REL)).unwrap(),
            old_conf
        );
        let leftovers: Vec<_> = std::fs::read_dir(root.join(PAYLOAD_DIR_REL))
            .unwrap()
            .flatten()
            .map(|f| f.file_name().to_string_lossy().to_string())
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// minor → BDF 映射（fake machine 的 Device Minor 行）。
    #[test]
    fn bdf_for_minor_maps() {
        let root = temp_root("minor");
        fake_machine(&root, "0000-03-00-0", 0x1F08);
        assert_eq!(bdf_for_minor(&root, 0).unwrap(), "0000-03-00-0");
        let err = bdf_for_minor(&root, 7).unwrap_err();
        assert!(err.to_string().contains("no GPU with NVML minor 7"));
        let _ = std::fs::remove_dir_all(root);
    }

    /// 无 option-ROM BAR 的平台（集成/SoC、被动散热服务器卡或固件限制）
    /// `rom` 属性不存在：报平台缺口，而不是把 ENOENT 说成 root 权限问题，
    /// 也不绑定具体 SoC 型号。
    #[test]
    fn missing_rom_attribute_reports_platform_gap() {
        let root = temp_root("no-rom");
        fake_machine(&root, "000f-01-00-0", 0x2E12);
        let err = read_sysfs_rom(&root, "000f-01-00-0").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("no option-ROM sysfs attribute"), "{msg}");
        assert!(msg.contains("no ROM BAR exposed"), "{msg}");
        assert!(!msg.contains("GB10"), "{msg}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn planned_reload_order() {
        let loaded = vec![
            "nvidia".to_string(),
            "nvidia_drm".to_string(),
            "nvidia_modeset".to_string(),
            "nvidia_uvm".to_string(),
        ];
        let (removals, reloads) = planned_reload(&loaded);
        assert_eq!(
            removals,
            vec!["nvidia_uvm", "nvidia_drm", "nvidia_modeset", "nvidia"]
        );
        // Unload is reverse-dependency order; load is dependency-first order.
        assert_eq!(
            reloads,
            vec!["nvidia", "nvidia_modeset", "nvidia_drm", "nvidia_uvm"]
        );
        let (removals, reloads) = planned_reload(&["nvidia".to_string()]);
        assert_eq!(removals, vec!["nvidia"]);
        assert_eq!(reloads, vec!["nvidia"]);
        let (removals, reloads) = planned_reload(&[]);
        assert!(removals.is_empty());
        assert!(reloads.is_empty());
    }

    #[test]
    fn reload_rejects_fake_root_and_preflights_holders() {
        let root = temp_root("reload-guard");
        fake_machine(&root, "0000-03-00-0", 0x1F08);
        let mut notes = Vec::new();
        assert!(vermagic_matches_kernel(
            "example-kernel SMP preempt mod_unload modversions ",
            "example-kernel\n"
        ));
        assert!(!vermagic_matches_kernel(
            "other-kernel SMP preempt mod_unload modversions ",
            "example-kernel"
        ));
        assert!(!vermagic_matches_kernel("", "example-kernel"));
        let err = apply_reload(&root, &mut notes).unwrap_err();
        assert!(err.to_string().contains("alternate root"), "{err}");
        assert!(
            notes.is_empty(),
            "fake-root rejection must precede any shell call"
        );
        #[cfg(unix)]
        {
            let pid_dir = root.join("proc/4242/fd");
            std::fs::create_dir_all(&pid_dir).unwrap();
            std::os::unix::fs::symlink(root.join("dev/nvidia0"), pid_dir.join("3")).unwrap();
            std::fs::write(root.join("proc/4242/cmdline"), "holder\0").unwrap();
            let err = check_nvidia_holders(&root, "reload test").unwrap_err();
            assert!(err.to_string().contains("pid 4242"), "{err}");
            assert!(err.to_string().contains("holder"), "{err}");
            let _ = std::fs::remove_dir_all(root.join("proc/4242"));
            assert!(check_nvidia_holders(&root, "reload test").is_ok());
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn apply_failure_rolls_back_files_and_restores_all_prior_payloads() {
        let root = temp_root("apply-rollback");
        fake_machine(&root, "0000-03-00-0", 0x1F08);
        // Force apply_hot to fail after files have been written.
        let driver_dir = root.join("sys/bus/pci/devices/0000-03-00-0/driver");
        std::fs::write(driver_dir.join("uevent"), "DRIVER=vfio-pci\n").unwrap();
        std::fs::create_dir_all(root.join(PAYLOAD_DIR_REL)).unwrap();
        std::fs::create_dir_all(root.join(CONF_REL).parent().unwrap()).unwrap();
        let old_conf = "# pre-existing conf\n";
        std::fs::write(root.join(CONF_REL), old_conf).unwrap();
        let old1 = "0000-03-00-0-1111111111111111.bin".to_string();
        let old2 = "0000-03-00-0-2222222222222222.bin".to_string();
        std::fs::write(root.join(PAYLOAD_DIR_REL).join(&old1), b"old-one").unwrap();
        std::fs::write(root.join(PAYLOAD_DIR_REL).join(&old2), b"old-two").unwrap();

        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        let req = SetRequest {
            device: Some("0000-03-00-0".to_string()),
            image: None,
            payload: Some(dump),
            patch: VbiosPatchSet::default(),
            mode: ApplyMode::Hot,
            assume_yes: true,
            auto_apply: false,
            auto_apply_polls: 1,
            dry_run: false,
        };
        let err = set_vbios_payload(&root, &req).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("apply failed"), "{msg}");
        assert!(msg.contains("rolled back"), "{msg}");
        assert_eq!(
            std::fs::read_to_string(root.join(CONF_REL)).unwrap(),
            old_conf
        );
        assert_eq!(
            std::fs::read(root.join(PAYLOAD_DIR_REL).join(&old1)).unwrap(),
            b"old-one"
        );
        assert_eq!(
            std::fs::read(root.join(PAYLOAD_DIR_REL).join(&old2)).unwrap(),
            b"old-two"
        );
        let mut names: Vec<String> = std::fs::read_dir(root.join(PAYLOAD_DIR_REL))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(names, vec![old1, old2], "new payload must be removed");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn status_fake_root_isolates_host_and_checks_loaded_params() {
        let root = temp_root("status-params");
        fake_machine(&root, "0000-03-00-0", 0x1F08);
        std::fs::create_dir_all(root.join(PAYLOAD_DIR_REL)).unwrap();
        std::fs::create_dir_all(root.join(CONF_REL).parent().unwrap()).unwrap();
        std::fs::create_dir_all(root.join("sys/module/nvidia/parameters")).unwrap();
        let payload = vec![0u8; 1024];
        let payload_name = format!("0000-03-00-0-{}.bin", &sha256_hex(&payload)[..16]);
        std::fs::write(root.join(PAYLOAD_DIR_REL).join(&payload_name), &payload).unwrap();
        let conf = serialize_conf(&[ConfDevice {
            bdf: "0000-03-00-0".to_string(),
            size: payload.len(),
            image_rel: format!("nvoc/{payload_name}"),
        }]);
        std::fs::write(root.join(CONF_REL), &conf).unwrap();
        std::fs::write(root.join("sys/module/nvidia/srcversion"), "LOADEDSRC\n").unwrap();
        let want_dw = conf_parameter_value(&conf, "NVreg_RegistryDwordsPerDevice").unwrap();
        let want_bin = conf_parameter_value(&conf, "NVreg_RegistryBinaryFilePerDevice").unwrap();
        std::fs::write(
            root.join("sys/module/nvidia/parameters/NVreg_RegistryDwordsPerDevice"),
            format!("{want_dw}\n"),
        )
        .unwrap();
        std::fs::write(
            root.join("sys/module/nvidia/parameters/NVreg_RegistryBinaryFilePerDevice"),
            format!("{want_bin}\n"),
        )
        .unwrap();
        let st = status(&root).unwrap();
        assert_eq!(st.loaded_module_srcversion.as_deref(), Some("LOADEDSRC"));
        assert_eq!(st.installed_module_srcversion, None);
        assert_eq!(st.loaded_patched_module, None);
        assert_eq!(st.loaded_params_match_conf, Some(true));
        assert!(st.override_log.is_empty(), "{:?}", st.override_log);
        assert!(st.notes.iter().any(|n| n.contains("host probes skipped")));
        assert!(!st.notes.iter().any(|n| n.contains("modinfo nvidia failed")));

        std::fs::write(
            root.join("sys/module/nvidia/parameters/NVreg_RegistryDwordsPerDevice"),
            "(null)\n",
        )
        .unwrap();
        let st = status(&root).unwrap();
        assert_eq!(st.loaded_params_match_conf, Some(false));
        assert!(
            st.notes.iter().any(|n| n.contains("do not match")),
            "{:?}",
            st.notes
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn auto_apply_verdict_uses_only_new_log_lines_and_target_bdf() {
        let bdf = "0000:03:00.0";
        let up = DeviceUpProbe::Up;
        let before = vec!["old rejected override line".to_string()];
        let after = before.clone();
        assert!(new_log_lines(&before, &after).is_empty());
        assert_eq!(
            auto_apply_verdict(bdf, &up, &new_log_lines(&before, &after)),
            AutoApplyVerdict::Accepted { selected: false }
        );
        let target_selected = "NVRM: vbios_override: GPU 0000:03:00 selected: 123 bytes from offset 0x0 staged for GSP".to_string();
        let after_selected = vec![before[0].clone(), target_selected.clone()];
        assert_eq!(
            auto_apply_verdict(bdf, &up, &new_log_lines(&before, &after_selected)),
            AutoApplyVerdict::Accepted { selected: true }
        );
        let target_rejected = "NVRM: vbios_override: GPU 0000:03:00 rejected override at image-validation (0x12); using stock VBIOS".to_string();
        let after_rejected = vec![before[0].clone(), target_rejected.clone()];
        assert_eq!(
            auto_apply_verdict(bdf, &up, &new_log_lines(&before, &after_rejected)),
            AutoApplyVerdict::Rejected
        );
        // Interleaved rejection line from another GPU in the same window
        // must not trigger rollback of the healthy target.
        let other_rejected = "NVRM: vbios_override: GPU 0000:04:00 rejected override at image-validation (0x12); using stock VBIOS".to_string();
        let other_selected = "NVRM: vbios_override: GPU 0000:04:00 selected: 99 bytes from offset 0x0 staged for GSP".to_string();
        let interleaved = vec![before[0].clone(), other_rejected.clone(), other_selected];
        assert_eq!(
            auto_apply_verdict(bdf, &up, &new_log_lines(&before, &interleaved)),
            AutoApplyVerdict::Accepted { selected: false }
        );
        assert_eq!(
            auto_apply_verdict(
                bdf,
                &DeviceUpProbe::Down,
                std::slice::from_ref(&other_rejected)
            ),
            AutoApplyVerdict::DeviceDown
        );
        // Target rejection still wins over an unavailable probe (fail-safe).
        let unavailable = DeviceUpProbe::ProbeUnavailable {
            procfs_present: true,
            reason: "nvidia-smi pci.bus_id probe unavailable: spawn failed".to_string(),
        };
        assert_eq!(
            auto_apply_verdict(bdf, &unavailable, std::slice::from_ref(&target_rejected)),
            AutoApplyVerdict::Rejected
        );
        assert_eq!(
            auto_apply_verdict(bdf, &unavailable, &[]),
            AutoApplyVerdict::ProbeUnavailable {
                procfs_present: true,
                reason: "nvidia-smi pci.bus_id probe unavailable: spawn failed".to_string(),
            }
        );
        assert_eq!(
            auto_apply_verdict(bdf, &DeviceUpProbe::Down, &[]),
            AutoApplyVerdict::DeviceDown
        );
        // Kernel GPU token uses `%04x:%02x:%02x`; match canonical and fake BDFs.
        assert!(log_line_matches_bdf(&target_rejected, "0000:03:00.0"));
        assert!(log_line_matches_bdf(&target_rejected, "0000-03-00-0"));
        assert!(!log_line_matches_bdf(&other_rejected, "0000:03:00.0"));
        assert!(!log_line_matches_bdf(&other_rejected, "0000-03-00-0"));
        assert!(bdf_matches_smi("00000000:01:00.0", "0000:01:00.0"));
        assert!(bdf_matches_smi("0000:01:00.0", "0000:01:00.0"));
        assert!(!bdf_matches_smi("00000000:02:00.0", "0000:01:00.0"));
    }

    #[test]
    fn wait_device_up_distinguishes_probe_unavailable_from_down() {
        let root = temp_root("probe-state");
        let bdf = "0000:03:00.0";
        fake_machine(&root, bdf, 0x1F08);
        let fast = std::time::Duration::from_millis(1);
        assert_eq!(
            wait_device_up_with(&root, bdf, 2, fast, false, |_| panic!(
                "fake root must not run the host acceptance probe"
            )),
            DeviceUpProbe::Up
        );
        assert_eq!(
            wait_device_up_with(&root, bdf, 2, fast, true, |_| Err(
                "nvidia-smi missing".to_string()
            )),
            DeviceUpProbe::ProbeUnavailable {
                procfs_present: true,
                reason: "nvidia-smi missing".to_string(),
            }
        );
        assert_eq!(
            wait_device_up_with(&root, bdf, 2, fast, true, |_| Ok(true)),
            DeviceUpProbe::Up
        );
        assert_eq!(
            wait_device_up_with(&root, bdf, 2, fast, true, |_| Ok(false)),
            DeviceUpProbe::Down
        );
        std::fs::remove_dir_all(root.join("proc/driver/nvidia/gpus").join(bdf)).unwrap();
        assert_eq!(
            wait_device_up_with(&root, bdf, 1, fast, true, |_| Err(
                "nvidia-smi missing".to_string()
            )),
            DeviceUpProbe::Down,
            "missing procfs entry is DeviceDown even if the probe tool is missing"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn status_and_reset_dry_run() {
        let root = temp_root("status");
        fake_machine(&root, "0000-03-00-0", 0x1F08);
        // 无 conf → status 不炸、reset 空转。
        let st = status(&root).unwrap();
        assert!(st.conf_devices.is_empty());
        assert!(st.notes.iter().any(|n| n.contains("no conf at")));
        let out = reset_vbios_payload(&root, None, ApplyMode::Reload, false).unwrap();
        assert!(out.removed.is_empty());
        assert!(out.notes.iter().any(|n| n.contains("nothing to reset")));
        // 有 conf + payload → dry-run 预演，不动文件。
        std::fs::create_dir_all(root.join(PAYLOAD_DIR_REL)).unwrap();
        std::fs::create_dir_all(root.join(CONF_REL).parent().unwrap()).unwrap();
        let payload_bytes = vec![0u8; 328192];
        let payload_name = format!("0000-03-00-0-{}.bin", &sha256_hex(&payload_bytes)[..16]);
        std::fs::write(
            root.join(CONF_REL),
            serialize_conf(&[ConfDevice {
                bdf: "0000-03-00-0".to_string(),
                size: payload_bytes.len(),
                image_rel: format!("nvoc/{payload_name}"),
            }]),
        )
        .unwrap();
        std::fs::write(
            root.join(PAYLOAD_DIR_REL).join(&payload_name),
            &payload_bytes,
        )
        .unwrap();
        let st = status(&root).unwrap();
        assert_eq!(st.conf_devices.len(), 1);
        assert_eq!(st.payloads.len(), 1);
        assert!(st.sha_mismatches.is_empty(), "{:?}", st.notes);
        assert!(st.stale_payloads.is_empty(), "{:?}", st.notes);
        assert_eq!(
            st.payloads[0].expected_sha.as_deref().map(str::len),
            Some(16)
        );
        assert_eq!(st.payloads[0].sha_matches_name, Some(true));
        assert!(st.payloads[0].referenced && !st.payloads[0].stale);
        // Fake root: host-scoped probes (modinfo/uname/nvidia-smi) are
        // skipped — the report must carry no host state at all, just an
        // explicit skip note.
        assert!(st.module_path.is_none());
        assert!(!st.patched_module);
        assert!(st.power_summary.is_none());
        assert!(
            st.notes.iter().any(|n| n.contains("host probes skipped")),
            "{:?}",
            st.notes
        );
        assert!(
            !st.notes.iter().any(|n| n.contains("modinfo nvidia failed")),
            "fake root must not run host modinfo: {:?}",
            st.notes
        );
        let out = reset_vbios_payload(&root, None, ApplyMode::Reload, true).unwrap();
        assert!(out.dry_run);
        assert!(root.join(CONF_REL).is_file(), "dry-run must not delete");
        // 实删 + mode none（Reload/modprobe 是真 shell 出口，只在 Linux 机上跑）。
        let out = reset_vbios_payload(&root, None, ApplyMode::None, false).unwrap();
        assert!(out.removed.iter().any(|r| r.contains("nvoc-vbios.conf")));
        assert!(!root.join(CONF_REL).exists());
        assert!(!out.applied);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn payload_name_sha_helpers_support_prefix_and_full_digest() {
        let full = sha256_hex(b"fixture-payload");
        assert_eq!(full.len(), 64);
        assert!(sha_matches_token(&full, &full));
        assert!(sha_matches_token(&full, &full[..16]));
        assert!(sha_matches_token(&full, &full[..16].to_ascii_uppercase()));
        let mut wrong_full = full.clone().into_bytes();
        wrong_full[0] = if wrong_full[0] == b'0' { b'1' } else { b'0' };
        let wrong_full = String::from_utf8(wrong_full).unwrap();
        assert!(!sha_matches_token(&full, &wrong_full));
        assert!(!sha_matches_token(&full, "abc"));
        assert_eq!(
            expected_sha_from_payload_name(&format!("0000-03-00-0-{}.bin", &full[..16])),
            Some(full[..16].to_string())
        );
        assert_eq!(
            expected_sha_from_payload_name(&format!("0000-03-00-0-{full}.bin")),
            Some(full)
        );
        assert_eq!(expected_sha_from_payload_name("0000-03-00-0-xyz.bin"), None);
        assert_eq!(
            expected_sha_from_payload_name("0000-03-00-0-short.bin"),
            None
        );
    }

    /// Fixture regression G46/F46: same-size tampered payload and unreferenced
    /// stale payload must be reported, not silently accepted.
    #[test]
    fn payload_status_reconciles_sha_and_reports_stale_files() {
        let root = temp_root("payload-sha");
        fake_machine(&root, "0000-03-00-0", 0x1F08);
        std::fs::create_dir_all(root.join(PAYLOAD_DIR_REL)).unwrap();
        std::fs::create_dir_all(root.join(CONF_REL).parent().unwrap()).unwrap();

        let payload = b"payload-bytes-v1";
        let sha = sha256_hex(payload);
        let name = format!("0000-03-00-0-{}.bin", &sha[..16]);
        let payload_path = root.join(PAYLOAD_DIR_REL).join(&name);
        std::fs::write(&payload_path, payload).unwrap();
        std::fs::write(
            root.join(CONF_REL),
            serialize_conf(&[ConfDevice {
                bdf: "0000-03-00-0".to_string(),
                size: payload.len(),
                image_rel: format!("nvoc/{name}"),
            }]),
        )
        .unwrap();

        let st = status(&root).unwrap();
        assert!(st.sha_mismatches.is_empty(), "{:?}", st.notes);
        assert!(st.stale_payloads.is_empty(), "{:?}", st.notes);
        let snap = st.payloads.iter().find(|p| p.name == name).unwrap();
        assert_eq!(snap.sha_matches_name, Some(true));
        assert!(snap.referenced && !snap.stale);
        assert!(
            !st.notes.iter().any(|n| n.contains("SHA256")),
            "{:?}",
            st.notes
        );

        // Same-size malformed content under the same filename: size still
        // matches conf, but the filename SHA prefix must catch it.
        std::fs::write(&payload_path, b"payload-bytes-v2").unwrap();
        assert_eq!(b"payload-bytes-v2".len(), payload.len());
        let st = status(&root).unwrap();
        assert_eq!(st.sha_mismatches, vec![name.clone()]);
        let snap = st.payloads.iter().find(|p| p.name == name).unwrap();
        assert_eq!(snap.sha_matches_name, Some(false));
        assert_ne!(snap.sha256, sha);
        assert!(
            st.notes
                .iter()
                .any(|n| n.contains("SHA256 prefix") && n.contains("altered or stale")),
            "{:?}",
            st.notes
        );
        assert!(
            !st.notes.iter().any(|n| n.contains("conf size")),
            "same-size write must not be caught only by size: {:?}",
            st.notes
        );

        // Restore clean match and add an unreferenced stale payload (its own
        // filename hash matches its bytes so only the stale rule fires).
        std::fs::write(&payload_path, payload).unwrap();
        let stale_bytes = b"stale-old-payload";
        let stale_sha = sha256_hex(stale_bytes);
        let stale_name = format!("0000-03-00-0-{}.bin", &stale_sha[..16]);
        std::fs::write(root.join(PAYLOAD_DIR_REL).join(&stale_name), stale_bytes).unwrap();
        let st = status(&root).unwrap();
        assert!(st.sha_mismatches.is_empty(), "{:?}", st.notes);
        assert_eq!(st.stale_payloads, vec![stale_name.clone()]);
        let stale = st.payloads.iter().find(|p| p.name == stale_name).unwrap();
        assert!(stale.stale && !stale.referenced);
        assert_eq!(stale.sha_matches_name, Some(true));
        assert!(
            st.notes
                .iter()
                .any(|n| n.contains("unreferenced stale payload") && n.contains(&stale_name)),
            "{:?}",
            st.notes
        );

        // Missing conf target remains reported too.
        std::fs::remove_file(&payload_path).unwrap();
        let st = status(&root).unwrap();
        assert!(
            st.notes
                .iter()
                .any(|n| n.contains("conf references missing payload") && n.contains(&name)),
            "{:?}",
            st.notes
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn resolve_tool_prefers_path_then_sbin_fallbacks() {
        // A path-qualified program is returned untouched.
        assert_eq!(resolve_tool("/bin/sh"), PathBuf::from("/bin/sh"));
        // Missing tools retain their name so the spawn error names the tool.
        assert_eq!(
            resolve_tool("nvoc-definitely-missing-tool"),
            PathBuf::from("nvoc-definitely-missing-tool")
        );
        // With PATH removed entirely, the sbin/bin fallback must still find
        // standard tools (Unix) — the branch the old test never reached.
        #[cfg(unix)]
        {
            let resolved = resolve_tool_with_path("sh", None);
            assert!(resolved.is_file(), "{resolved:?}");
            assert!(
                resolved.starts_with("/usr/local/sbin")
                    || resolved.starts_with("/usr/sbin")
                    || resolved.starts_with("/sbin")
                    || resolved.starts_with("/usr/bin")
                    || resolved.starts_with("/bin"),
                "{resolved:?}"
            );
        }
        #[cfg(not(unix))]
        {
            // Non-Unix hosts have no /sbin-style fallback targets; an empty
            // PATH therefore degrades to the bare program name.
            assert_eq!(resolve_tool_with_path("sh", None), PathBuf::from("sh"));
        }
    }

    #[test]
    #[cfg(unix)]
    fn resolve_tool_skips_non_executable_path_entries() {
        let dir =
            std::env::temp_dir().join(format!("nvoc-resolve-tool-shadow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let shadow = dir.join("nvoc-shadow-tool");
        std::fs::write(&shadow, b"not a program").unwrap();
        // 0644: present on PATH but not executable — must be skipped instead
        // of producing an EACCES spawn failure.
        use std::fs::Permissions;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&shadow, Permissions::from_mode(0o644)).unwrap();
        let path_env = std::ffi::OsString::from(&dir);
        assert_eq!(
            resolve_tool_with_path("nvoc-shadow-tool", Some(&path_env)),
            PathBuf::from("nvoc-shadow-tool"),
            "no executable candidate anywhere → bare name"
        );
        std::fs::set_permissions(&shadow, Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            resolve_tool_with_path("nvoc-shadow-tool", Some(&path_env)),
            shadow,
            "executable candidate on PATH wins"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn write_loaded_params_for_conf_test(root: &Path, conf: &str) {
        let dir = root.join("sys/module/nvidia/parameters");
        std::fs::create_dir_all(&dir).unwrap();
        let dw = conf_parameter_value(conf, "NVreg_RegistryDwordsPerDevice").unwrap();
        let bin = conf_parameter_value(conf, "NVreg_RegistryBinaryFilePerDevice").unwrap();
        std::fs::write(dir.join("NVreg_RegistryDwordsPerDevice"), format!("{dw}\n")).unwrap();
        std::fs::write(
            dir.join("NVreg_RegistryBinaryFilePerDevice"),
            format!("{bin}\n"),
        )
        .unwrap();
    }

    fn write_test_staged_conf(root: &Path, bdf: &str, payload: &[u8]) -> (PathBuf, String) {
        let dir = root.join(PAYLOAD_DIR_REL);
        std::fs::create_dir_all(&dir).unwrap();
        let name = format!("{bdf}-{}.bin", &sha256_hex(payload)[..16]);
        let path = dir.join(&name);
        std::fs::write(&path, payload).unwrap();
        let conf = serialize_conf(&[ConfDevice {
            bdf: bdf.to_string(),
            size: payload.len(),
            image_rel: format!("nvoc/{name}"),
        }]);
        let conf_path = root.join(CONF_REL);
        std::fs::create_dir_all(conf_path.parent().unwrap()).unwrap();
        std::fs::write(&conf_path, &conf).unwrap();
        (path, conf)
    }

    #[test]
    fn modprobe_param_length_checks_both_values_and_atomic_write() {
        let good = serialize_conf(&[ConfDevice {
            bdf: "0000-03-00-0".to_string(),
            size: 496_640,
            image_rel: "nvoc/0000-03-00-0-1466816dd35ae256.bin".to_string(),
        }]);
        validate_conf_parameter_lengths(&good).unwrap();
        let long_bin = "x".repeat(MODULE_STRING_MAX_BYTES);
        let long_conf = format!(
            "options nvidia NVreg_RegistryDwordsPerDevice=\"short\" \
             NVreg_RegistryBinaryFilePerDevice=\"{long_bin}\"\n"
        );
        let err = validate_conf_parameter_lengths(&long_conf).unwrap_err();
        assert!(err.to_string().contains("parameter #2"), "{err}");

        let root = temp_root("atomic-write");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("file.bin");
        write_file_atomic(&path, b"one", "test").unwrap();
        write_file_atomic(&path, b"two-longer", "test").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two-longer");
        let leftover: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".tmp."))
            .collect();
        assert!(leftover.is_empty(), "{leftover:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hot_preflight_rejects_param_or_payload_mismatch_and_allows_match() {
        let root = temp_root("hot-preflight");
        fake_machine(&root, "0000-03-00-0", 0x2504);
        let (payload_path, conf) = write_test_staged_conf(&root, "0000-03-00-0", &[1, 2, 3, 4]);
        let pdir = root.join("sys/module/nvidia/parameters");
        std::fs::create_dir_all(&pdir).unwrap();
        std::fs::write(pdir.join("NVreg_RegistryDwordsPerDevice"), "(null)\n").unwrap();
        std::fs::write(pdir.join("NVreg_RegistryBinaryFilePerDevice"), "(null)\n").unwrap();
        let mut notes = Vec::new();
        let err = apply_hot(&root, "0000-03-00-0", true, &mut notes).unwrap_err();
        assert!(err.to_string().contains("do not match"), "{err}");
        assert_eq!(
            std::fs::read_to_string(root.join("sys/bus/pci/devices/0000-03-00-0/driver/unbind"))
                .unwrap(),
            "",
            "preflight failure must not unbind"
        );
        write_loaded_params_for_conf_test(&root, &conf);
        std::fs::write(&payload_path, [1, 2, 3, 4, 5]).unwrap();
        let err = apply_hot(&root, "0000-03-00-0", true, &mut notes).unwrap_err();
        assert!(err.to_string().contains("is 5 bytes"), "{err}");
        std::fs::write(&payload_path, [1, 2, 3, 4]).unwrap();
        apply_hot(&root, "0000-03-00-0", true, &mut notes).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("sys/bus/pci/devices/0000-03-00-0/driver/unbind"))
                .unwrap(),
            "0000-03-00-0"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("sys/bus/pci/drivers/nvidia/bind")).unwrap(),
            "0000-03-00-0"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reset_preflights_and_restores_files_on_apply_failure() {
        let foreign = temp_root("reset-foreign");
        std::fs::create_dir_all(foreign.join(CONF_REL).parent().unwrap()).unwrap();
        std::fs::write(foreign.join(CONF_REL), "# foreign config\n").unwrap();
        let err = reset_vbios_payload(&foreign, None, ApplyMode::None, false).unwrap_err();
        assert!(
            err.to_string().contains("not an nvoc-managed conf"),
            "{err}"
        );
        assert!(foreign.join(CONF_REL).is_file());
        let _ = std::fs::remove_dir_all(&foreign);

        let root = temp_root("reset-guard");
        fake_machine(&root, "0000-03-00-0", 0x2504);
        let (payload_path, conf) = write_test_staged_conf(&root, "0000-03-00-0", &[1, 2, 3, 4]);
        write_loaded_params_for_conf_test(&root, &conf);
        #[cfg(unix)]
        {
            let pid_dir = root.join("proc/4242/fd");
            std::fs::create_dir_all(&pid_dir).unwrap();
            std::os::unix::fs::symlink(root.join("dev/nvidia0"), pid_dir.join("3")).unwrap();
            std::fs::write(root.join("proc/4242/cmdline"), "holder\0").unwrap();
            let err =
                reset_vbios_payload_with_assume_yes(&root, None, ApplyMode::Hot, false, false)
                    .unwrap_err();
            assert!(err.to_string().contains("pid 4242"), "{err}");
            assert!(
                root.join(CONF_REL).is_file(),
                "holder preflight must precede delete"
            );
            assert!(
                payload_path.is_file(),
                "holder preflight must precede delete"
            );
            // With --yes, deletion proceeds and reset hot unbinds/binds after
            // reset's own holder preflight. The payload file is gone, so the
            // rebind falls back to stock; clearing the load-time module
            // parameters still requires a later reload.
            let out = reset_vbios_payload_with_assume_yes(&root, None, ApplyMode::Hot, true, false)
                .unwrap();
            assert!(out.applied, "{:?}", out.notes);
            assert!(!root.join(CONF_REL).exists(), "conf must be deleted");
            assert!(!payload_path.exists(), "payload must be deleted");
            assert_eq!(
                std::fs::read_to_string(
                    root.join("sys/bus/pci/devices/0000-03-00-0/driver/unbind")
                )
                .unwrap(),
                "0000-03-00-0"
            );
            assert_eq!(
                std::fs::read_to_string(root.join("sys/bus/pci/drivers/nvidia/bind")).unwrap(),
                "0000-03-00-0"
            );
            let _ = std::fs::remove_dir_all(root.join("proc/4242"));
        }
        let _ = std::fs::remove_dir_all(&root);

        // A failure during the post-delete hot apply restores the snapshot.
        let failing = temp_root("reset-guard-fail");
        fake_machine(&failing, "0000-03-00-0", 0x2504);
        let (payload_path, conf) = write_test_staged_conf(&failing, "0000-03-00-0", &[5, 6, 7, 8]);
        write_loaded_params_for_conf_test(&failing, &conf);
        let driver_dir = failing.join("sys/bus/pci/devices/0000-03-00-0/driver");
        std::fs::write(driver_dir.join("uevent"), "DRIVER=vfio-pci\n").unwrap();
        let err = reset_vbios_payload_with_assume_yes(&failing, None, ApplyMode::Hot, false, false)
            .unwrap_err();
        assert!(err.to_string().contains("restored"), "{err}");
        assert!(failing.join(CONF_REL).is_file(), "conf must be restored");
        assert_eq!(std::fs::read(&payload_path).unwrap(), [5, 6, 7, 8]);
        let _ = std::fs::remove_dir_all(&failing);
    }

    /// reset --mode hot across two targets: if the second target's bind
    /// fails after the first was already re-probed to stock, the earlier
    /// target must be hot-reapplied with the restored staged files and the
    /// error must report which target was re-probed.
    #[test]
    fn reset_hot_multi_gpu_failure_restores_reprobed_target_and_files() {
        let root = temp_root("reset-multi-hot");
        let bdf1 = "0000:03:00.0";
        let bdf2 = "0000:04:00.0";
        fake_machine(&root, bdf1, 0x2504);
        fake_machine(&root, bdf2, 0x2504);
        let payload_dir = root.join(PAYLOAD_DIR_REL);
        std::fs::create_dir_all(&payload_dir).unwrap();
        let payload = vec![7u8; 16];
        let sha = sha256_hex(&payload);
        let name1 = format!("{bdf1}-{}.bin", &sha[..16]);
        let name2 = format!("{bdf2}-{}.bin", &sha[..16]);
        std::fs::write(payload_dir.join(&name1), &payload).unwrap();
        std::fs::write(payload_dir.join(&name2), &payload).unwrap();
        let conf = serialize_conf(&[
            ConfDevice {
                bdf: bdf1.to_string(),
                size: payload.len(),
                image_rel: format!("nvoc/{name1}"),
            },
            ConfDevice {
                bdf: bdf2.to_string(),
                size: payload.len(),
                image_rel: format!("nvoc/{name2}"),
            },
        ]);
        let conf_path = root.join(CONF_REL);
        std::fs::create_dir_all(conf_path.parent().unwrap()).unwrap();
        std::fs::write(&conf_path, &conf).unwrap();
        // Make only the second target's hot re-probe fail: its unbind write
        // hits a directory (EISDIR) after the first target was re-probed.
        let drv2 = root.join("sys/bus/pci/devices").join(bdf2).join("driver");
        std::fs::remove_file(drv2.join("unbind")).unwrap();
        std::fs::create_dir(drv2.join("unbind")).unwrap();

        let err = reset_vbios_payload_with_assume_yes(&root, None, ApplyMode::Hot, false, false)
            .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("restored"), "{msg}");
        assert!(msg.contains(bdf2), "{msg}");
        assert!(msg.contains("re-probed to stock before failure"), "{msg}");
        assert!(msg.contains(bdf1), "{msg}");
        assert!(
            msg.contains(&format!(
                "recovery: re-applied staged override on {bdf1} after reset rollback"
            )),
            "{msg}"
        );
        assert_eq!(std::fs::read_to_string(&conf_path).unwrap(), conf);
        assert_eq!(std::fs::read(payload_dir.join(&name1)).unwrap(), payload);
        assert_eq!(std::fs::read(payload_dir.join(&name2)).unwrap(), payload);
        assert_eq!(
            std::fs::read_to_string(root.join("sys/bus/pci/drivers/nvidia/bind")).unwrap(),
            bdf1,
            "the earlier re-probed target must be bound back with the restored override"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hot_preflight_failure_rolls_back_without_unbinding_holders() {
        let root = temp_root("hot-preflight-rollback");
        fake_machine(&root, "0000-03-00-0", 0x2504);
        let (old_payload_path, old_conf) =
            write_test_staged_conf(&root, "0000-03-00-0", &[9, 9, 9, 9]);
        write_loaded_params_for_conf_test(&root, &old_conf);
        let pid_dir = root.join("proc/4242/fd");
        std::fs::create_dir_all(&pid_dir).unwrap();
        std::os::unix::fs::symlink(root.join("dev/nvidia0"), pid_dir.join("3")).unwrap();
        std::fs::write(root.join("proc/4242/cmdline"), "holder\0").unwrap();

        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x2504, false, 0x18, None);
        let req = SetRequest {
            device: Some("0000-03-00-0".to_string()),
            image: None,
            payload: Some(dump),
            patch: VbiosPatchSet::default(),
            mode: ApplyMode::Hot,
            assume_yes: false,
            auto_apply: false,
            auto_apply_polls: 1,
            dry_run: false,
        };
        let err = set_vbios_payload(&root, &req).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("apply failed"), "{msg}");
        assert!(msg.contains("rolled back"), "{msg}");
        assert!(msg.contains("driver binding is unchanged"), "{msg}");
        assert_eq!(
            std::fs::read_to_string(root.join("sys/bus/pci/devices/0000-03-00-0/driver/unbind"))
                .unwrap(),
            "",
            "failed preflight rollback must not unbind the held GPU"
        );
        assert_eq!(
            std::fs::read_to_string(root.join(CONF_REL)).unwrap(),
            old_conf
        );
        assert_eq!(std::fs::read(&old_payload_path).unwrap(), [9, 9, 9, 9]);
        let payloads: Vec<String> = std::fs::read_dir(root.join(PAYLOAD_DIR_REL))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            payloads.len(),
            1,
            "new payload must be removed: {payloads:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
