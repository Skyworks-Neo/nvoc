//! Typed, read-only import of ssdiag and collect_compat measurements.
//! Platform inventory, file names and loader log strings never enter a receipt.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::proto::{Bench, GPU, Unlock, public_model, valid_driver, valid_vbios};

#[derive(Debug, Clone)]
pub struct UnlockEvidence {
    pub gpu: GPU,
    pub unlock: Unlock,
    /// Local device matching only. The public protocol has no PCI address.
    pub pci_bdf: Option<String>,
}

struct DieEntry {
    name: &'static str,
    chip_id: u32,
    pci_base: u16,
}

const DIES: &[DieEntry] = &[
    DieEntry {
        name: "gp100",
        chip_id: 0x130,
        pci_base: 0x1580,
    },
    DieEntry {
        name: "gp102",
        chip_id: 0x132,
        pci_base: 0x1b00,
    },
    DieEntry {
        name: "gp104",
        chip_id: 0x134,
        pci_base: 0x1b80,
    },
    DieEntry {
        name: "gp106",
        chip_id: 0x136,
        pci_base: 0x1c00,
    },
    DieEntry {
        name: "gp107",
        chip_id: 0x137,
        pci_base: 0x1c80,
    },
    DieEntry {
        name: "gp108",
        chip_id: 0x138,
        pci_base: 0x1d00,
    },
    DieEntry {
        name: "gv100",
        chip_id: 0x140,
        pci_base: 0x1d80,
    },
    DieEntry {
        name: "gv11b",
        chip_id: 0x14b,
        pci_base: 0xffff,
    },
    DieEntry {
        name: "tu102",
        chip_id: 0x162,
        pci_base: 0x1e00,
    },
    DieEntry {
        name: "tu104",
        chip_id: 0x164,
        pci_base: 0x1e80,
    },
    DieEntry {
        name: "tu106",
        chip_id: 0x166,
        pci_base: 0x1f00,
    },
    DieEntry {
        name: "tu116",
        chip_id: 0x168,
        pci_base: 0x2180,
    },
    DieEntry {
        name: "tu117",
        chip_id: 0x167,
        pci_base: 0x1f80,
    },
    DieEntry {
        name: "ga100",
        chip_id: 0x170,
        pci_base: 0x2080,
    },
    DieEntry {
        name: "ga102",
        chip_id: 0x172,
        pci_base: 0x2200,
    },
    DieEntry {
        name: "ga103",
        chip_id: 0x173,
        pci_base: 0x2400,
    },
    DieEntry {
        name: "ga104",
        chip_id: 0x174,
        pci_base: 0x2480,
    },
    DieEntry {
        name: "ga106",
        chip_id: 0x176,
        pci_base: 0x2500,
    },
    DieEntry {
        name: "ga107",
        chip_id: 0x177,
        pci_base: 0x2580,
    },
    DieEntry {
        name: "gh100",
        chip_id: 0x180,
        pci_base: 0x2300,
    },
    DieEntry {
        name: "ad102",
        chip_id: 0x192,
        pci_base: 0x2680,
    },
    DieEntry {
        name: "ad103",
        chip_id: 0x193,
        pci_base: 0x2700,
    },
    DieEntry {
        name: "ad104",
        chip_id: 0x194,
        pci_base: 0x2780,
    },
    DieEntry {
        name: "ad106",
        chip_id: 0x196,
        pci_base: 0x2800,
    },
    DieEntry {
        name: "ad107",
        chip_id: 0x197,
        pci_base: 0x2880,
    },
    DieEntry {
        name: "gb100",
        chip_id: 0x1a0,
        pci_base: 0x2900,
    },
    DieEntry {
        name: "gb102",
        chip_id: 0x1a2,
        pci_base: 0xffff,
    },
    DieEntry {
        name: "gb202",
        chip_id: 0x1b2,
        pci_base: 0x2b80,
    },
    DieEntry {
        name: "gb203",
        chip_id: 0x1b3,
        pci_base: 0x2c00,
    },
    DieEntry {
        name: "gb205",
        chip_id: 0x1b5,
        pci_base: 0x2f00,
    },
    DieEntry {
        name: "gb206",
        chip_id: 0x1b6,
        pci_base: 0x2d00,
    },
    DieEntry {
        name: "gb207",
        chip_id: 0x1b7,
        pci_base: 0x2d80,
    },
];

fn device_id(pci_id: &str) -> Option<u16> {
    let (vendor, device) = pci_id.trim().split_once(':')?;
    if !vendor.eq_ignore_ascii_case("10de")
        || device.len() != 4
        || !device.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    u16::from_str_radix(device, 16).ok()
}

pub fn parse_pci_bdf(raw: &str) -> Result<nvoc_core::PciAddress> {
    let trimmed = raw.trim();
    let full = if trimmed.matches(':').count() == 1 {
        format!("0000:{trimmed}")
    } else {
        trimmed.to_owned()
    };
    Ok(full.parse()?)
}

pub(crate) fn product_arch(name: &str) -> &'static str {
    use nvoc_core::GpuType;
    match nvoc_core::detect_gpu_type(name, "") {
        GpuType::ServerBlackwell
        | GpuType::WorkstationBlackwell
        | GpuType::Desktop50Series
        | GpuType::Mobile50Series
        | GpuType::Gb10Soc => return "blackwell",
        GpuType::ServerHopper => return "hopper",
        GpuType::ServerVolta => return "volta",
        _ => {}
    }
    for tok in name.split(|c: char| !c.is_ascii_alphanumeric()) {
        match tok.to_ascii_uppercase().as_str() {
            "B100" | "B200" | "B300" | "GB200" | "GB300" | "BLACKWELL" => return "blackwell",
            "H100" | "H200" | "H800" | "H20" | "GH200" => return "hopper",
            "V100" | "V100S" => return "volta",
            _ => {}
        }
    }
    ""
}

pub fn pci_arch(pci_id: &str) -> &'static str {
    let Some(id) = device_id(pci_id) else {
        return "";
    };
    let catalog_entry = nvoc_vbios::families::device_info(id).or_else(|| {
        nvoc_vbios::families::EDITOR_ONLY
            .iter()
            .find(|e| e.id == id)
    });
    // The VBIOS catalog starts with Turing. Keep the Pascal/Volta fallback,
    // GA100 list, and the hub's GB205 ID (absent in older catalogs).
    if id >= 0x1e00
        && id != 0x2f02
        && catalog_entry.is_none()
        && !nvoc_vbios::families::GA100_DEVICE_IDS.contains(&id)
    {
        return "";
    }
    if let Some(die) = DIES.iter().find(|die| die.pci_base == id & 0xff80) {
        return die.name;
    }
    catalog_entry
        .map(|entry| product_arch(entry.product))
        .unwrap_or("")
}

fn architecture(boot: Option<u32>, pci_id: &str, label: &str) -> &'static str {
    let chip = match boot.unwrap_or_default() >> 20 {
        // Consumer GA10x boards report 0xb7x. GB202 also has an RM alias.
        id @ 0xb70..=0xb7f => id & 0x1ff,
        0x211 => 0x1b2,
        id => id,
    };
    if let Some(die) = DIES.iter().find(|die| die.chip_id == chip) {
        return die.name;
    }
    let from_pci = pci_arch(pci_id);
    if !from_pci.is_empty() {
        return from_pci;
    }
    let name = label
        .split_ascii_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.starts_with("blackwell") || name == "gb2" {
        return "blackwell";
    }
    if name.starts_with("gb1") {
        return "gb100";
    }
    if name.starts_with("hopper") || name.starts_with("gh1") {
        return "gh100";
    }
    if name.starts_with("volta") || name.starts_with("gv1") {
        return "gv100";
    }
    DIES.iter()
        .find(|die| die.name == name)
        .map_or("", |die| die.name)
}

fn arch_family(arch: &str) -> &'static str {
    let a = arch.trim().to_ascii_lowercase();
    if a.starts_with("gp10") || a == "pascal" {
        "pascal"
    } else if a.starts_with("gv1") || a == "volta" {
        "volta"
    } else if a.starts_with("tu1") || a == "turing" {
        "turing"
    } else if a.starts_with("ga10") || a == "ampere" {
        "ampere"
    } else if a.starts_with("gh1") || a == "hopper" {
        "hopper"
    } else if a.starts_with("ad10") || a == "ada" {
        "ada"
    } else if a.starts_with("gb1")
        || a.starts_with("gb2")
        || a == "blackwell"
        || a == "blackwell-gb20x"
    {
        "blackwell"
    } else {
        ""
    }
}

fn is_generic_arch(arch: &str) -> bool {
    matches!(
        arch.trim().to_ascii_lowercase().as_str(),
        "" | "pascal"
            | "volta"
            | "turing"
            | "ampere"
            | "hopper"
            | "ada"
            | "blackwell"
            | "blackwell-gb20x"
    )
}

pub fn arch_compatible(a: &str, b: &str) -> bool {
    let a = a.trim().to_ascii_lowercase();
    let b = b.trim().to_ascii_lowercase();
    if a.is_empty() || b.is_empty() || a == b {
        return true;
    }
    let fa = arch_family(&a);
    let fb = arch_family(&b);
    !fa.is_empty() && fa == fb && (is_generic_arch(&a) || is_generic_arch(&b))
}

pub fn prefer_specific_arch(existing: &str, incoming: &str) -> String {
    let a = existing.trim().to_ascii_lowercase();
    let b = incoming.trim().to_ascii_lowercase();
    if !b.is_empty() && (a.is_empty() || (is_generic_arch(&a) && !is_generic_arch(&b))) {
        b
    } else {
        a
    }
}

pub(crate) fn is_blackwell(gpu: &GPU) -> bool {
    let arch = gpu.arch.trim().to_ascii_lowercase();
    arch.starts_with("gb1")
        || arch.starts_with("gb2")
        || arch.starts_with("blackwell")
        || pci_arch(&gpu.pci_id).starts_with("gb")
}

fn ampere_or_ada(arch: &str) -> bool {
    arch.starts_with("ga10") || arch.starts_with("ad10") || matches!(arch, "ampere" | "ada")
}

fn consumer_ampere_or_ada(arch: &str) -> bool {
    ampere_or_ada(arch) && arch != "ga100"
}

fn consumer_pascal_or_turing(arch: &str) -> bool {
    (arch.starts_with("gp10") && arch != "gp100")
        || arch.starts_with("tu1")
        || matches!(arch, "pascal" | "turing")
}

fn unsupported_unlock_arch(gpu: &GPU, arch: &str) -> bool {
    is_blackwell(gpu)
        || arch.starts_with("gh1")
        || arch == "hopper"
        || arch.starts_with("gv1")
        || arch == "volta"
        || matches!(arch, "ga100" | "gp100")
}

/// No register access is required for this tier. Consumer Ampere/Ada verifies
/// tensor unlock from FP16/FP32 >= 2.8; consumer Pascal/Turing requires an
/// observed TPC gain or BAR1 >= 4096 MiB. Datacenter and Blackwell dies fail
/// closed because throughput alone cannot prove an unlock there.
pub fn derive_compute_verified(
    gpu: &GPU,
    bar1_mib: i32,
    active_tpc: Option<i32>,
    stock_tpc: Option<i32>,
    bench: Option<&Bench>,
) -> Unlock {
    let active_tpc = active_tpc.unwrap_or_default();
    let stock_tpc = stock_tpc.unwrap_or_default();
    let arch = if gpu.arch.trim().is_empty() {
        pci_arch(&gpu.pci_id).to_owned()
    } else {
        gpu.arch.trim().to_ascii_lowercase()
    };
    let verified = !unsupported_unlock_arch(gpu, &arch)
        && bench.is_some_and(|b| {
            if b.fp32_tflops <= 0.0 {
                return false;
            }
            if consumer_ampere_or_ada(&arch) {
                b.fp16_tflops / b.fp32_tflops >= 2.8
            } else if consumer_pascal_or_turing(&arch) {
                (stock_tpc > 0 && active_tpc > stock_tpc) || bar1_mib >= 4096
            } else {
                false
            }
        });
    Unlock {
        status: if verified { "unlocked" } else { "unknown" }.into(),
        evidence: verified.then(|| "compute_verified".into()),
        bar1_mib,
        active_tpc,
        stock_tpc,
        ..Unlock::default()
    }
}

#[derive(Deserialize)]
struct Diagnostic {
    schema: String,
    gpus: Vec<Card>,
}

#[derive(Deserialize)]
struct Inventory {
    #[serde(alias = "device_id")]
    pci_id: Option<String>,
    #[serde(alias = "subsys")]
    subsys_id: Option<String>,
    #[serde(alias = "desc")]
    name: Option<String>,
    arch: Option<String>,
    family: Option<String>,
    vbios: Option<String>,
    driver: Option<String>,
    #[serde(alias = "bdf")]
    pci_bdf: Option<String>,
}

impl Inventory {
    fn identify(&self, boot: Option<u32>) -> Result<GPU> {
        let pci_id = self
            .pci_id
            .as_deref()
            .context("selected GPU has no PCI ID")?
            .trim()
            .to_ascii_lowercase();
        ensure!(
            device_id(&pci_id).is_some(),
            "expected an NVIDIA PCI ID (10de:xxxx)"
        );
        let raw = self
            .subsys_id
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let subsys_id = if raw.len() == 8 && raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            // Windows SUBSYS stores device first, vendor second.
            format!("{}:{}", &raw[4..], &raw[..4])
        } else {
            ensure!(
                raw.is_empty()
                    || raw.split_once(':').is_some_and(|(v, d)| {
                        v.len() == 4
                            && d.len() == 4
                            && v.bytes().chain(d.bytes()).all(|b| b.is_ascii_hexdigit())
                    }),
                "invalid subsystem ID"
            );
            raw
        };
        let label = self
            .arch
            .as_ref()
            .or(self.family.as_ref())
            .map_or("", String::as_str);
        let arch = architecture(boot, &pci_id, label).into();
        let vbios = self.vbios.as_deref().unwrap_or_default().trim();
        let driver = self.driver.as_deref().unwrap_or_default().trim();
        Ok(GPU {
            pci_id,
            subsys_id,
            arch,
            name: public_model(self.name.as_deref().unwrap_or_default()),
            vbios: if valid_vbios(vbios) {
                vbios.to_ascii_lowercase()
            } else {
                String::new()
            },
            driver: if valid_driver(driver) {
                driver.into()
            } else {
                String::new()
            },
        })
    }
}

// ssdiag renders words in hex, whereas collect_compat.py emits JSON integers.
#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "EncodedWord")]
struct Word(u32);

#[derive(Deserialize)]
#[serde(untagged)]
enum EncodedWord {
    Number(u32),
    Hex(String),
}

impl TryFrom<EncodedWord> for Word {
    type Error = anyhow::Error;
    fn try_from(raw: EncodedWord) -> Result<Self> {
        match raw {
            EncodedWord::Number(n) => Ok(Self(n)),
            EncodedWord::Hex(s) => {
                let s = s.trim();
                let digits = s
                    .strip_prefix("0x")
                    .or_else(|| s.strip_prefix("0X"))
                    .context("expected a hex register")?;
                ensure!(
                    (1..=8).contains(&digits.len())
                        && digits.bytes().all(|b| b.is_ascii_hexdigit()),
                    "invalid register value"
                );
                Ok(Self(u32::from_str_radix(digits, 16)?))
            }
        }
    }
}

#[derive(Default, Deserialize)]
struct Readout {
    status: Option<String>,
    pmc_boot_0: Option<Word>,
    feat_plm: Option<Word>,
    ss0: Option<Word>,
    ss1: Option<Word>,
    readout1: Option<Word>,
    bar1_mib: Option<i32>,
    stock_tpc: Option<i32>,
    active_tpc: Option<i32>,
    die_tpc: Option<i32>,
    tpc_exact: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReportSource {
    SsdiagV1,
    /// `collect_compat.py` v2 profiles can omit `PLM` from the sampled bank table.
    CompatProfileV2,
}

impl Readout {
    fn status(&self, gpu: &GPU, source: ReportSource) -> &'static str {
        let arch = gpu.arch.trim().to_ascii_lowercase();
        // An incomplete ssdiag verdict cannot be upgraded solely because
        // the pair happens to match (e.g., a failed PLM or readout probe).
        match self.status.as_deref() {
            Some("locked") => return "locked",
            Some("partial") => return "partial",
            Some("unlocked") | None => (),
            _ => return "unknown",
        }
        if unsupported_unlock_arch(gpu, &arch) {
            return "unknown";
        }
        if consumer_ampere_or_ada(&arch) || arch.starts_with("tu10") {
            // A partial, unreadable or stale register pair cannot verify an unlock.
            let valid = |v: Word| v.0 >> 16 != 0xbadf && v.0 != u32::MAX;
            if let (Some(a), Some(b)) = (self.ss0, self.ss1)
                && valid(a)
                && valid(b)
            {
                if a.0 == 0x8888_8888 && b.0 == 8 {
                    let open = match source {
                        ReportSource::SsdiagV1 => self.feat_plm.is_some_and(|v| v.0 == u32::MAX),
                        ReportSource::CompatProfileV2 => {
                            self.feat_plm.is_none_or(|v| v.0 == u32::MAX)
                        }
                    };
                    return if open && self.readout1.is_none_or(|v| v.0 & 0x07ff_ffff == 0) {
                        "unlocked"
                    } else {
                        "partial"
                    };
                }
                return if a.0 == 0x8888_8888 || b.0 == 8 {
                    "partial"
                } else {
                    "locked"
                };
            }
            return "unknown";
        }
        // On TU116/TU117 the carrier is the fuse shadow. Only an explicit
        // diagnostic verdict is meaningful, even with SS0=0 and SS1=2.
        if self.status.is_some() {
            "unlocked"
        } else {
            "unknown"
        }
    }

    fn evidence(
        self,
        gpu: GPU,
        bdf: Option<String>,
        source: ReportSource,
    ) -> Result<UnlockEvidence> {
        let hex = |v: Option<Word>| v.map(|v| format!("0x{:08x}", v.0)).unwrap_or_default();
        let has_unlock_reg = [self.feat_plm, self.ss0, self.ss1, self.readout1]
            .into_iter()
            .flatten()
            .any(|v| v.0 >> 16 != 0xbadf);
        let has_verdict = matches!(
            self.status.as_deref(),
            Some("locked" | "partial" | "unlocked")
        );
        let measured = has_unlock_reg || has_verdict;
        let unlock = Unlock {
            status: if measured {
                self.status(&gpu, source)
            } else {
                "unknown"
            }
            .into(),
            evidence: measured.then(|| "register_verified".into()),
            pmc_boot_0: hex(self.pmc_boot_0),
            feat_plm: hex(self.feat_plm),
            ss0: hex(self.ss0),
            ss1: hex(self.ss1),
            readout1: hex(self.readout1),
            bar1_mib: self.bar1_mib.unwrap_or_default(),
            stock_tpc: self.stock_tpc.unwrap_or_default(),
            active_tpc: self
                .active_tpc
                .filter(|_| self.tpc_exact != Some(false))
                .unwrap_or_default(),
            die_tpc: self.die_tpc.unwrap_or_default(),
        };
        ensure!(
            [
                unlock.bar1_mib,
                unlock.active_tpc,
                unlock.stock_tpc,
                unlock.die_tpc
            ]
            .into_iter()
            .all(|x| x >= 0),
            "negative BAR1 or TPC measurement"
        );
        Ok(UnlockEvidence {
            gpu,
            unlock,
            pci_bdf: bdf.filter(|s| !s.is_empty()),
        })
    }
}

#[derive(Deserialize)]
struct Sample {
    value: Option<Word>,
    #[serde(default)]
    bucket: String,
}

#[derive(Deserialize)]
struct Card {
    #[serde(alias = "index")]
    gpu_index: Option<usize>,
    #[serde(flatten)]
    inventory: Inventory,
    #[serde(default)]
    fields: BTreeMap<String, Sample>,
    unlock: Option<Readout>,
    #[serde(flatten)]
    readout: Readout,
}

pub fn preflight_nvuu_unlock_v1(json: &str, gpu_index: Option<usize>) -> Result<()> {
    let report: Diagnostic = serde_json::from_str(json)?;
    ensure!(report.schema == "nvuu-unlock/v1", "expected nvuu-unlock/v1");
    ensure!(!report.gpus.is_empty(), "ssdiag report contains no GPUs");
    if gpu_index.is_some() || report.gpus.len() == 1 {
        let _ = load_nvuu_unlock_v1(json, gpu_index)?;
        return Ok(());
    }
    for card in report.gpus {
        if let Some(bdf) = card.inventory.pci_bdf.as_deref()
            && !bdf.trim().is_empty()
        {
            let _ = parse_pci_bdf(bdf)?;
        }
        let r = card.unlock.unwrap_or(card.readout);
        if card.inventory.pci_id.is_some() {
            let gpu = card.inventory.identify(r.pmc_boot_0.map(|w| w.0))?;
            let _ = r.evidence(gpu, card.inventory.pci_bdf, ReportSource::SsdiagV1)?;
        }
    }
    Ok(())
}

pub fn load_nvuu_unlock_v1_for_bdf(json: &str, pci_bdf: &str) -> Result<UnlockEvidence> {
    let want = parse_pci_bdf(pci_bdf)?;
    let report: Diagnostic = serde_json::from_str(json)?;
    ensure!(report.schema == "nvuu-unlock/v1", "expected nvuu-unlock/v1");
    let mut selected = report.gpus.into_iter().filter(|card| {
        card.inventory
            .pci_bdf
            .as_deref()
            .and_then(|s| parse_pci_bdf(s).ok())
            == Some(want)
    });
    let card = selected
        .next()
        .context("selected PCI BDF absent from ssdiag report")?;
    ensure!(
        selected.next().is_none(),
        "duplicate PCI BDF in ssdiag report"
    );
    let r = card.unlock.unwrap_or(card.readout);
    let gpu = card.inventory.identify(r.pmc_boot_0.map(|w| w.0))?;
    r.evidence(gpu, card.inventory.pci_bdf, ReportSource::SsdiagV1)
}

pub fn load_nvuu_unlock_v1(json: &str, gpu_index: Option<usize>) -> Result<UnlockEvidence> {
    let report: Diagnostic = serde_json::from_str(json)?;
    ensure!(report.schema == "nvuu-unlock/v1", "expected nvuu-unlock/v1");
    ensure!(!report.gpus.is_empty(), "ssdiag report contains no GPUs");
    ensure!(
        report.gpus.len() == 1 || gpu_index.is_some(),
        "select one of the reported GPUs with --gpu-index"
    );
    let mut selected = report
        .gpus
        .into_iter()
        .enumerate()
        .filter(|(i, card)| gpu_index.is_none_or(|n| card.gpu_index.unwrap_or(*i) == n));
    let (_, card) = selected
        .next()
        .context("GPU index absent from ssdiag report")?;
    ensure!(
        selected.next().is_none(),
        "duplicate GPU index in ssdiag report"
    );
    let r = card.unlock.unwrap_or(card.readout);
    let gpu = card.inventory.identify(r.pmc_boot_0.map(|w| w.0))?;
    r.evidence(gpu, card.inventory.pci_bdf, ReportSource::SsdiagV1)
}

pub fn load_compat_profile_v2(json: &str) -> Result<UnlockEvidence> {
    let profile: Diagnostic = serde_json::from_str(json)?;
    ensure!(
        profile.schema == "nvuu-compat-profile/2",
        "expected nvuu-compat-profile/2"
    );
    let [card]: [Card; 1] = profile
        .gpus
        .try_into()
        .map_err(|_| anyhow::anyhow!("expected exactly one GPU in compatibility profile"))?;
    // Field labels are padded for the diagnostic table. Restrict reads to
    // the selected die's bank and never combine a live pair with a cold one.
    let fields: BTreeMap<_, _> = card
        .fields
        .into_iter()
        .filter(|(_, s)| s.bucket.is_empty() || s.bucket == "ok")
        .map(|(key, s)| {
            (
                key.split_ascii_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_ascii_lowercase(),
                s.value,
            )
        })
        .collect();
    let get = |key: &str| fields.get(key).copied().flatten();
    let mut r = card.unlock.unwrap_or(card.readout);
    r.pmc_boot_0 = r
        .pmc_boot_0
        .or_else(|| get("pmc_boot_0"))
        .or_else(|| get("pmc_boot_0 chip-id"));
    let gpu = card.inventory.identify(r.pmc_boot_0.map(|w| w.0))?;
    let turing = gpu.arch.starts_with("tu");
    let bank = if turing {
        "turing 0x4096xx"
    } else {
        "0x823xxx amp/ada/gb"
    };
    let live = |name: &str| get(&format!("{bank} {name}"));
    if live("ss0").is_some() || live("ss1").is_some() {
        r.ss0 = live("ss0");
        r.ss1 = live("ss1");
        r.readout1 = live(if turing { "readout" } else { "readout_1" });
        r.feat_plm = live("plm").or_else(|| get("feat_plm"));
    } else if r.ss0.is_none() && r.ss1.is_none() {
        r.ss0 = get("ss0").or_else(|| get("feat_ss0"));
        r.ss1 = get("ss1").or_else(|| get("feat_ss1"));
        r.feat_plm = r.feat_plm.or_else(|| get("feat_plm"));
        r.readout1 = r
            .readout1
            .or_else(|| get("readout1"))
            .or_else(|| get("feat_readout_1"));
    }
    r.evidence(gpu, card.inventory.pci_bdf, ReportSource::CompatProfileV2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::Payload;
    use serde_json::json;

    #[test]
    fn ssdiag_single_preserves_partial_topology() {
        let input = r#"{"schema":"nvuu-unlock/v1","gpus":[{
            "pci_id":"10DE:2216","subsys_id":"196e:138b","bdf":"01:00.0",
            "pmc_boot_0":"0xb72000a1","feat_plm":"0xFFFFFFFF",
            "ss0":"0x88888888","ss1":"0x8","readout1":0,
            "active_tpc":null,"stock_tpc":34,"die_tpc":42,"bar1_mib":256
        }]}"#;
        let e = load_nvuu_unlock_v1(input, None).unwrap();
        assert_eq!(e.gpu.pci_id, "10de:2216");
        assert_eq!(e.gpu.arch, "ga102");
        assert_eq!(e.pci_bdf.as_deref(), Some("01:00.0"));
        assert_eq!(e.unlock.evidence.as_deref(), Some("register_verified"));
        assert_eq!(e.unlock.status, "unlocked");
        assert_eq!(e.unlock.feat_plm, "0xffffffff");
        assert_eq!(e.unlock.ss1, "0x00000008");
        assert_eq!(e.unlock.readout1, "0x00000000");
        assert_eq!(e.unlock.active_tpc, 0);
        assert_eq!(e.unlock.stock_tpc, 34);
        assert_eq!(e.unlock.die_tpc, 42);
        assert_eq!(e.unlock.bar1_mib, 256);
        assert!(load_nvuu_unlock_v1(input, Some(1)).is_err());
        assert!(load_compat_profile_v2(input).is_err());
        assert!(load_nvuu_unlock_v1(&input.replace("0x8\"", "0x100000000\""), None).is_err());
    }

    #[test]
    fn ssdiag_selects_one_matching_gpu() {
        let input = r#"{"schema":"nvuu-unlock/v1","gpus":[
            {"gpu_index":4,"pci_id":"10de:2216"},
            {"gpu_index":2,"pci_id":"10de:2783"}
        ]}"#;
        assert!(load_nvuu_unlock_v1(input, None).is_err());
        assert!(load_nvuu_unlock_v1(input, Some(0)).is_err());
        assert_eq!(
            load_nvuu_unlock_v1(input, Some(2)).unwrap().gpu.arch,
            "ad104"
        );
        assert!(load_nvuu_unlock_v1(&input.replace(":4,", ":2,"), Some(2)).is_err());
    }

    #[test]
    fn ssdiag_uses_array_order_and_does_not_fabricate_readings() {
        let input = r#"{"schema":"nvuu-unlock/v1","tool":"ssdiag","gpus":[
            {"pci_id":null,"pmc_boot_0":null,"status":"unknown"},
            {"pci_id":"10de:21c4","pci_bdf":"0000:03:00.0","name":null,
             "arch":"tu116","pmc_boot_0":"0x168000a1","feat_plm":"0xffffff8f",
             "ss0":"0x00000000","ss1":"0x00000002","readout1":"0x00000000",
             "bar1_mib":null,"status":"unlocked","die_tpc":12,
             "stock_tpc":null,"active_tpc":null,"tpc_exact":false},
            {"pci_id":"10de:2488","status":"unknown","ss0":null,"ss1":null}
        ]}"#;
        assert!(load_nvuu_unlock_v1(input, Some(0)).is_err());
        let e = load_nvuu_unlock_v1(input, Some(1)).unwrap();
        assert_eq!(e.gpu.arch, "tu116");
        assert_eq!(e.unlock.status, "unlocked");
        assert_eq!(e.unlock.active_tpc, 0);
        assert_eq!(e.unlock.stock_tpc, 0);
        assert_eq!(e.pci_bdf.as_deref(), Some("0000:03:00.0"));
        assert!(
            load_nvuu_unlock_v1(input, Some(2))
                .unwrap()
                .unlock
                .evidence
                .is_none()
        );
    }

    #[test]
    fn ssdiag_respects_die_specific_verdicts() {
        for (pci, ss0, ss1, status) in [
            ("10de:21c4", 0, 2, "unknown"), // TU116
            ("10de:1f82", 0, 2, "unknown"), // TU117
            ("10de:2216", 0x8888_8888u32, 7, "partial"),
            ("10de:2783", 0x8888_8888, 7, "partial"),
            ("10de:2783", 0xbadf_5040, 8, "unknown"),
            ("10de:2c05", 0x8888_8888, 8, "unknown"),
        ] {
            let input = json!({"schema":"nvuu-unlock/v1","gpus":[{
                "pci_id":pci, "ss0":ss0,"ss1":ss1
            }]})
            .to_string();
            assert_eq!(
                load_nvuu_unlock_v1(&input, None).unwrap().unlock.status,
                status
            );
        }
    }

    #[test]
    fn profile_uses_live_bank_and_never_imports_platform_or_oc() {
        let input = r#"{"schema":"nvuu-compat-profile/2","platform":{"cpu":"host01"},
            "gpus":[{"device_id":"10de:2488","family":"ga102 (Ampere)",
                "desc":"NVIDIA GeForce RTX 3070 host01","subsys":"15017377",
                "driver":"nvidia-smi","vbios":"94.04.46.40.D6","bdf":"07:00.0",
                "fields":{
                    "PMC_BOOT_0 chip-id":{"value":3074424993,"bucket":"ok"},
                    "FEAT 0x823820":{"value":7,"bucket":"ok"},
                    "FEAT_READOUT_1":{"value":4194432,"bucket":""},
                    "turing 0x4096xx      SS0":{"value":3135197248,"bucket":""},
                    "0x823xxx amp/ada/gb  SS0":{"value":2290649224,"bucket":""},
                    "0x823xxx amp/ada/gb  SS1":{"value":8,"bucket":""},
                    "0x823xxx amp/ada/gb  READOUT_1":{"value":0,"bucket":""}
                }}],"oc":{"tuned_by":"nvoc"}}"#;
        let e = load_compat_profile_v2(input).unwrap();
        assert_eq!(e.gpu.arch, "ga104");
        assert_eq!(e.gpu.subsys_id, "7377:1501");
        assert_eq!(e.gpu.vbios, "94.04.46.40.d6");
        assert_eq!(e.gpu.driver, "");
        assert_eq!(e.gpu.name, "NVIDIA GeForce RTX 3070");
        assert_eq!(e.unlock.pmc_boot_0, "0xb74000a1");
        assert_eq!(e.unlock.status, "unlocked");
        assert_eq!(e.unlock.evidence.as_deref(), Some("register_verified"));
        let payload = Payload {
            gpu: e.gpu,
            unlock: e.unlock,
            ..Payload::default()
        };
        let public = serde_json::to_string(&payload).unwrap();
        assert!(!public.contains("host01") && !public.contains("tuned_by"));
        // PCI identity and family labels are fallback data, not die probes.
        assert_eq!(
            load_compat_profile_v2(&input.replace("2488", "2216"))
                .unwrap()
                .gpu
                .arch,
            "ga104"
        );
    }

    #[test]
    fn profile_never_scrapes_logs_or_combines_incomplete_samples() {
        let input = r#"{"schema":"nvuu-compat-profile/2",
            "loader_verdicts":["HANDOFF-OUT: ss0=0x88888888 ss1=0x8"],
            "gpus":[{"device_id":"10de:2488","fields":{
                "0x823xxx amp/ada/gb SS0":{"value":2290649224},
                "0x823xxx amp/ada/gb SS1":{"value":8,"bucket":"PRIV_VIOLATION"},
                "FEAT 0x823820":{"value":8}}}]}"#;
        let u = load_compat_profile_v2(input).unwrap().unlock;
        assert_eq!(u.ss1, "");
        assert_eq!(u.status, "unknown");
        assert!(load_nvuu_unlock_v1(input, None).is_err());
        let chip_only = r#"{"schema":"nvuu-unlock/v1","gpus":[{"pci_id":"10de:2216","pmc_boot_0":"0xb72000a1"}]}"#;
        let only = load_nvuu_unlock_v1(chip_only, None).unwrap().unlock;
        assert!(only.evidence.is_none());
        assert_eq!(only.status, "unknown");
        let masked = r#"{"schema":"nvuu-unlock/v1","gpus":[{"pci_id":"10de:2216","feat_plm":"0xffffffff","ss0":"0x88888888","ss1":"0x00000008","readout1":"0x08000000","status":"unlocked"}]}"#;
        assert_eq!(
            load_nvuu_unlock_v1(masked, None).unwrap().unlock.status,
            "unlocked"
        );
    }

    #[test]
    fn compute_verification_requires_a_positive_signal_and_supported_die() {
        let gpu = |arch: &str| GPU {
            arch: arch.into(),
            ..GPU::default()
        };
        let test = |arch: &str, bar, active, stock, fp16, fp32| {
            let bench = Bench {
                fp16_tflops: fp16,
                fp32_tflops: fp32,
                ..Bench::default()
            };
            derive_compute_verified(&gpu(arch), bar, active, stock, Some(&bench))
        };
        for u in [
            test("gp104", 4096, None, None, 10.0, 10.0),
            test("tu116", 256, Some(12), Some(11), 10.0, 10.0),
            test("ga104", 256, None, None, 28.0, 10.0),
            test("ad107", 256, None, None, 30.0, 10.0),
        ] {
            assert_eq!(u.evidence.as_deref(), Some("compute_verified"));
            assert_eq!(u.status, "unlocked");
        }
        for u in [
            derive_compute_verified(&gpu("gp104"), 4096, None, None, None),
            derive_compute_verified(&gpu("tu116"), 256, Some(12), Some(11), None),
            test("gp104", 256, Some(10), Some(10), 10.0, 10.0),
            test("tu116", 256, Some(11), Some(11), 10.0, 10.0),
            test("gv100", 16384, Some(80), Some(80), 30.0, 15.0),
            test("ga100", 16384, Some(54), Some(54), 78.0, 19.5),
            test("gh100", 65536, Some(66), Some(66), 134.0, 67.0),
            test("gb100", 65536, None, None, 100.0, 50.0),
            test("gb203", 8192, Some(12), Some(11), 30.0, 10.0),
            test("ga104", 16384, Some(34), Some(34), 56.0, 29.0),
            test("ga104", 4095, Some(12), None, 27.9, 10.0),
            test("ga104", 256, Some(12), Some(0), 50.0, 0.0),
        ] {
            assert_eq!(u.status, "unknown");
            assert!(u.evidence.is_none());
        }
    }

    #[test]
    fn short_bdf_matches_full_live_bdf() {
        let short = r#"{"schema":"nvuu-unlock/v1","gpus":[{
            "pci_id":"10de:2216","bdf":"01:00.0","feat_plm":"0xffffffff",
            "ss0":"0x88888888","ss1":"0x00000008","readout1":"0x00000000"
        }]}"#;
        let full = short.replace("01:00.0", "0000:01:00.0");
        assert_eq!(
            load_nvuu_unlock_v1_for_bdf(short, "0000:01:00.0")
                .unwrap()
                .unlock
                .status,
            "unlocked"
        );
        assert_eq!(
            load_nvuu_unlock_v1_for_bdf(&full, "01:00.0")
                .unwrap()
                .unlock
                .status,
            "unlocked"
        );
        assert!(load_nvuu_unlock_v1_for_bdf(short, "0000:02:00.0").is_err());
    }

    #[test]
    fn ssdiag_missing_feat_plm_fails_closed_while_compat_profile_documents_omission() {
        let no_plm = r#"{"schema":"nvuu-unlock/v1","gpus":[{
            "pci_id":"10de:2216","ss0":"0x88888888","ss1":"0x00000008","readout1":"0x00000000"
        }]}"#;
        let u = load_nvuu_unlock_v1(no_plm, None).unwrap().unlock;
        assert_eq!(u.status, "partial");
        assert_eq!(u.evidence.as_deref(), Some("register_verified"));

        let compat_bad_plm = r#"{"schema":"nvuu-compat-profile/2","gpus":[{
            "device_id":"10de:2488","fields":{
                "0x823xxx amp/ada/gb SS0":{"value":2290649224},
                "0x823xxx amp/ada/gb SS1":{"value":8},
                "0x823xxx amp/ada/gb PLM":{"value":4294967183}
            }}]}"#;
        assert_eq!(
            load_compat_profile_v2(compat_bad_plm)
                .unwrap()
                .unlock
                .status,
            "partial"
        );
    }

    #[test]
    fn identifies_volta_hopper_ga100_and_datacenter_blackwell_dies() {
        for (pci, want) in [
            ("10de:1db1", "gv100"),
            ("10de:20b0", "ga100"),
            ("10de:2330", "gh100"),
            ("10de:2335", "gh100"),
            ("10de:2901", "gb100"),
            ("10de:3182", "blackwell"),
        ] {
            assert_eq!(pci_arch(pci), want, "for {pci}");
        }
        assert!(arch_compatible("ampere", "ga102"));
        assert!(!arch_compatible("ga102", "ad102"));
        assert_eq!(prefer_specific_arch("ampere", "ga102"), "ga102");
        assert_eq!(prefer_specific_arch("ga102", "ampere"), "ga102");
        assert!(is_blackwell(&GPU {
            pci_id: "10de:2901".into(),
            ..GPU::default()
        }));
    }
}
