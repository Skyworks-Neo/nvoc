//! Linux GSP vBIOS override payload 构建器（B′ 车道，2026-11-29）。
//!
//! GSP-RM 的 override 接收端语义（stock `GSP_ARGUMENTS_CACHED.vbiosOverrideArgs`
//! 消费方；与 nvidia-linux-vbios-vix-loader 的 `kgspVbiosOverrideFindLegacy`
//! 同判据）：
//!
//! - payload 内**恰一**张合法 legacy 镜像（55AA + PCIR code type 0、PCI ID
//!   匹配、镜像加性 checksum == 0）——多张或零张 → GSP 整体拒收回落 stock
//! - GSP 固件从 legacy 镜像起点读到 payload 末尾（reportedly 512 KiB 量级；
//!   Turing `gsp_tu10x.bin` 静态分析 + loader Ampere/Ada 容量审计）
//!
//! **数值安全 clamp 一律不做**（用户裁定 2026-11-29：专业超频，GSP 接受能
//! 驱动起来就放行；GSP 拒收 = 回落 stock = 安全失败）。本模块的全部预检
//! 都降级为 warning（进 notes），只保留**变换**（first-bank 裁切 / FF 尾
//! 修剪 / checksum 兜底修复——它们只提高 GSP 接受率）与**格式/编码约束**
//! （u16/u32 编码域不可表示 → 变换无法进行才报错）。`transform=false`
//! （预构建 `--payload` 通道）字节原样直通，只出对账 warning。

use super::families::{self, Family};
use super::image_chain::{self, RomImage};

/// GSP 固件 vBIOS staging 接收端的报告上限（Turing 静态分析 + loader 容量
/// 审计；**仅作 warning 基准，不拦截**——不同代际/固件版本可能不同）。
pub const GSP_RECEIVE_LIMIT: usize = 512 * 1024;

/// GSP 解析器视角下的一张 legacy 镜像候选（55AA + PCIR code type 0）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyImage {
    /// 镜像起点（55AA）。
    pub offset: usize,
    /// PCIR 声明的镜像长度（512 的倍数）。
    pub length: usize,
    pub vendor: u16,
    pub device: u16,
    /// 整镜像加性 checksum == 0（GSP 硬判据）。
    pub checksum_ok: bool,
}

/// 镜像字节加性和（u8 环）。
fn image_checksum(data: &[u8], off: usize, len: usize) -> u8 {
    data[off..off + len]
        .iter()
        .fold(0u8, |a, &x| a.wrapping_add(x))
}

/// 枚举 dump 里全部 legacy 镜像候选（含 checksum 未过的——GSP 解析器对任何
/// 形状合法的候选都做 ID 硬匹配 + checksum 判定，一张坏候选就整体拒收，
/// 所以裁切边界必须看全部候选而不是只看"合法"的）。
pub fn legacy_images(data: &[u8]) -> Vec<LegacyImage> {
    let (pci, _npds, _issues) = image_chain::scan_images(data);
    pci.iter()
        .filter(|i| i.is_legacy())
        .filter(|i| i.start + i.size <= data.len())
        .map(|i| LegacyImage {
            offset: i.start,
            length: i.size,
            vendor: i.vendor,
            device: i.device,
            checksum_ok: image_checksum(data, i.start, i.size) == 0,
        })
        .collect()
}

/// payload 构建结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payload {
    pub bytes: Vec<u8>,
    /// legacy 镜像在 payload 内的起点（GSP 从这里读到末尾；无镜像时 0）。
    pub legacy_offset: usize,
    /// legacy 镜像声明长度（无镜像时 0）。
    pub legacy_length: usize,
    pub vendor: u16,
    pub device: u16,
    /// 被裁掉的第二 bank 起点（原 dump 内偏移；单 bank/直通时 None）。
    pub cut_at: Option<usize>,
    /// 尾部擦除填充（超出最后一张镜像声明边界的字节）修剪量。
    pub tail_trimmed: usize,
    /// 是否兜底修复过 legacy checksum（上游补丁管线漏修时）。
    pub checksum_repaired: bool,
    /// relocation 变换后的新总长（None = 未触发）。
    pub relocated_to: Option<usize>,
    /// 预构建直通（`--payload` 通道：字节原样，只对账）。
    pub shipped_raw: bool,
    /// 全部预检警告（GSP 拒收点——拒绝 = 回落 stock = 安全失败，放行）。
    pub warnings: Vec<String>,
}

/// 架构门（警告化）：GSP override 只覆盖 Turing/Ampere/Ada/GB20x——Pascal
/// 及更早无 GSP-RM（payload 对驱动惰性）、Hopper/数据中心 Blackwell 明确
/// 排除、未知 PCI ID 一并警告。
fn family_note(data: &[u8], device: u16) -> Option<String> {
    let versions = families::scan_bios_versions(data);
    let refs: Vec<&str> = versions.iter().map(String::as_str).collect();
    let arch = families::architecture(device, &refs);
    let reason = match arch.family {
        Some(Family::Turing | Family::Ampere | Family::Ada | Family::BlackwellGb20x) => {
            return None;
        }
        Some(Family::ExcludedHopper) => {
            "Hopper/data-center GPUs are excluded from the GSP vBIOS override lane; flash is the only path"
        }
        Some(Family::Excluded) => {
            "data-center Blackwell GPUs are excluded from the GSP vBIOS override lane; flash is the only path"
        }
        None => {
            "Pascal and older GPUs have no GSP-RM lane (the payload is inert); flash is the only path"
        }
    };
    Some(format!(
        "PCI device 10de:{device:04x} is outside the GSP override scope (family {}) — {reason}",
        arch.family.map(|f| f.name()).unwrap_or("unknown")
    ))
}

/// relocation 变换：GSP 表寻址走逻辑视图（legacy 镜像后跟连续 E0 数据
/// 镜像，EFI 跳过）。stock bank 里 EFI 横在 legacy 与首张 E0 之间——丢掉
/// EFI 并把 E0 拼到 legacy 之后，逻辑视图 bias=0 不变、镜像内零字节改动、
/// 无指针移动（vix ampere/ada-relocated 同款）。宽松几何路径：legacy 结束
/// 处至多一张 EFI → 其后连续 E0 run；形状不符不动并出 warning，不拦截。
fn try_relocate(bytes: &mut Vec<u8>, legacy: &LegacyImage, warnings: &mut Vec<String>) -> bool {
    let (pci, npds, _) = image_chain::scan_images(bytes);
    let legacy_end = legacy.offset + legacy.length;
    let efi = pci.iter().find(|i| i.is_efi() && i.start == legacy_end);
    let mut cursor = match &efi {
        Some(e) => e.end,
        None => {
            // 已是 legacy+E0 连续形态：不移动任何东西。
            return false;
        }
    };
    let mut ext: Vec<&RomImage> = Vec::new();
    while let Some(i) = npds
        .iter()
        .find(|i| i.image_type == 0xE0 && i.start == cursor && i.end <= bytes.len())
    {
        ext.push(i);
        cursor = i.end;
    }
    if ext.is_empty() {
        warnings.push(
            "relocation: no contiguous E0 data run after the EFI image — shipping \
             un-relocated"
                .to_string(),
        );
        return false;
    }
    let mut out = bytes[..legacy_end].to_vec();
    for e in &ext {
        out.extend_from_slice(&bytes[e.start..e.end]);
    }
    warnings.push(format!(
        "relocation: dropped the EFI image ({} bytes) and moved {} E0 image(s) ({}) \
         to sit contiguously after the legacy image",
        efi.unwrap().size,
        ext.len(),
        ext.iter().map(|e| e.size).sum::<usize>()
    ));
    *bytes = out;
    true
}

/// 从 vBIOS dump 构建 GSP override payload。
///
/// - `transform=true`（dump + 补丁 → payload）：≥2 张 legacy 候选 → 裁到第二
///   张的起点（first-bank，vix `loader.bin`）→ 尾部修剪到最后一张镜像边界 →
///   legacy checksum 兜底修复。**全部预检只出 warning，不拦截**。
/// - `transform=false`（`--payload` 预构建直通）：字节原样，仅对账。
pub fn build_payload(dump: &[u8], expected: Option<(u16, u16)>, transform: bool) -> Payload {
    let mut warnings = Vec::new();
    let images = legacy_images(dump);
    let Some(first) = images.first() else {
        warnings.push(
            "no legacy image (55AA + PCIR code type 0) in the bytes — GSP will refuse \
             this payload and fall back to stock"
                .to_string(),
        );
        return Payload {
            bytes: dump.to_vec(),
            legacy_offset: 0,
            legacy_length: 0,
            vendor: 0,
            device: 0,
            cut_at: None,
            tail_trimmed: 0,
            checksum_repaired: false,
            relocated_to: None,
            shipped_raw: !transform,
            warnings,
        };
    };
    let (vendor, device) = (first.vendor, first.device);
    for img in &images {
        if (img.vendor, img.device) != (vendor, device) {
            warnings.push(format!(
                "legacy image at {:#x} has PCI ID {vendor:04x}:{device:04x} but the one \
                 at {:#x} has {:04x}:{:04x} — GSP hard-matches every candidate and \
                 would refuse the whole payload (stock fallback)",
                first.offset, img.offset, img.vendor, img.device
            ));
            break;
        }
    }
    if let Some((ev, ed)) = expected
        && (vendor, device) != (ev, ed)
    {
        warnings.push(format!(
            "payload legacy image is {vendor:04x}:{device:04x} but the target device is \
             {ev:04x}:{ed:04x} — GSP matches PCI ID at GSP-RM boot and will refuse \
             (stock fallback)"
        ));
    }
    if let Some(note) = family_note(dump, device) {
        warnings.push(note);
    }

    if !transform {
        return Payload {
            bytes: dump.to_vec(),
            legacy_offset: first.offset,
            legacy_length: first.length,
            vendor,
            device,
            cut_at: None,
            tail_trimmed: 0,
            checksum_repaired: false,
            relocated_to: None,
            shipped_raw: true,
            warnings,
        };
    }

    // 变换：first-bank 裁切 → 尾部修剪 → checksum 兜底。
    let cut = images
        .get(1)
        .map(|second| second.offset)
        .unwrap_or(dump.len());
    let cut_at = (cut < dump.len()).then_some(cut);
    let mut bytes = dump[..cut].to_vec();

    let mut tail_trimmed = 0usize;
    {
        let (pci, npds, _) = image_chain::scan_images(&bytes);
        let max_end: Option<usize> = pci
            .iter()
            .chain(npds.iter())
            .map(|i: &RomImage| i.end)
            .filter(|e| *e <= bytes.len())
            .max();
        if let Some(end) = max_end
            && end < bytes.len()
        {
            tail_trimmed = bytes.len() - end;
            bytes.truncate(end);
        }
    }

    let re = legacy_images(&bytes);
    match re.first() {
        None => {
            warnings.push(
                "after the first-bank cut no legacy image remains — shipping the raw \
                 dump unchanged (GSP will decide)"
                    .to_string(),
            );
            Payload {
                bytes: dump.to_vec(),
                legacy_offset: first.offset,
                legacy_length: first.length,
                vendor,
                device,
                cut_at,
                tail_trimmed,
                checksum_repaired: false,
                relocated_to: None,
                shipped_raw: false,
                warnings,
            }
        }
        Some(img) => {
            if re.len() != 1 {
                warnings.push(format!(
                    "{} legacy images remain after the cut at {:#x} — GSP would refuse \
                     the whole payload (stock fallback)",
                    re.len(),
                    cut
                ));
            }
            let mut checksum_repaired = false;
            if !img.checksum_ok {
                let last = img.offset + img.length - 1;
                let sum = bytes[img.offset..last]
                    .iter()
                    .fold(0u8, |a, &x| a.wrapping_add(x));
                bytes[last] = sum.wrapping_neg();
                checksum_repaired = true;
            }
            let sent = bytes.len() - img.offset;
            let mut relocated = 0usize;
            if sent > GSP_RECEIVE_LIMIT {
                // 超限 → 尝试 relocation 变换（Ampere/Ada/GB20x 的 stock bank
                // 里 EFI 镜像横在 legacy 与 E0 数据镜像之间；GSP 的逻辑视图
                // 是"legacy 后跟连续 E0、EFI 跳过"——丢 EFI + 裁到末张 E0 后
                // 逻辑视图 bias=0 不变，镜像内零字节改动。vix
                // ampere/ada-relocated 的同款变换）。
                if try_relocate(&mut bytes, img, &mut warnings) {
                    relocated = bytes.len();
                    warnings.push(format!(
                        "relocated: EFI image dropped and chain trimmed to the last E0 \
                         image — logical view unchanged at bias 0, sent now {} bytes",
                        bytes.len() - img.offset
                    ));
                }
            }
            let sent = bytes.len() - img.offset;
            if sent > GSP_RECEIVE_LIMIT {
                warnings.push(format!(
                    "{sent} bytes from the legacy image exceed the reported 512 KiB GSP \
                     receiver limit — shipping anyway (GSP refuses → stock fallback); \
                     no further shrink available without relocating"
                ));
            }
            Payload {
                bytes,
                legacy_offset: img.offset,
                legacy_length: img.length,
                vendor,
                device,
                cut_at,
                tail_trimmed,
                checksum_repaired,
                relocated_to: (relocated > 0).then_some(relocated),
                shipped_raw: false,
                warnings,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_chain::testutil::push_image;

    /// 双 bank 合成 dump：bank0 = legacy + 数据镜像 + FF 尾填充，bank1 = legacy 副本。
    #[test]
    fn two_bank_cut_keeps_exactly_one() {
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        push_image(&mut dump, [0x55, 0xAA], 0xE0, 0x1F08, false, 0x18, None);
        dump.resize(dump.len() + 0x400, 0xFF); // bank0 尾部擦除填充
        let bank1 = dump.len();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        assert_eq!(legacy_images(&dump).len(), 2);

        let p = build_payload(&dump, None, true);
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        assert_eq!(p.legacy_offset, 0);
        assert_eq!(p.vendor, 0x10DE);
        assert_eq!(p.device, 0x1F08);
        assert_eq!(p.cut_at, Some(bank1));
        assert!(p.tail_trimmed > 0, "bank0 padding beyond the data image");
        let re = legacy_images(&p.bytes);
        assert_eq!(re.len(), 1);
        assert!(re[0].checksum_ok, "cut payload must checksum clean");
        assert!(p.bytes.len() - p.legacy_offset <= GSP_RECEIVE_LIMIT);
        assert!(!p.shipped_raw);
    }

    /// 第二 bank PCI ID 不同 → 不再拦截（用户裁定），警告 + GSP 拒 → stock。
    #[test]
    fn mismatched_second_bank_id_is_a_warning() {
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F82, false, 0x18, None);
        let p = build_payload(&dump, None, true);
        assert!(
            p.warnings.iter().any(|w| w.contains("hard-matches")),
            "{:?}",
            p.warnings
        );
    }

    /// expected 对账：目标卡 PCI ID 与 dump 不符 → 警告（GSP 会拒 → stock）。
    #[test]
    fn expected_pci_id_mismatch_is_a_warning() {
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        let p = build_payload(&dump, Some((0x10DE, 0x2504)), true);
        assert!(
            p.warnings.iter().any(|w| w.contains("target device")),
            "{:?}",
            p.warnings
        );
    }

    /// checksum 兜底：镜像内容被补丁管线弄坏后构建器修复并标记。
    #[test]
    fn checksum_repair_fallback() {
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        dump[0x100] ^= 0xFF;
        let p = build_payload(&dump, None, true);
        assert!(p.checksum_repaired);
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        assert!(legacy_images(&p.bytes)[0].checksum_ok);
    }

    /// 预构建直通：字节原样（cut_at=None、不修复、shipped_raw）。
    #[test]
    fn prebuilt_passthrough_ships_raw() {
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F82, false, 0x18, None);
        let p = build_payload(&dump, None, false);
        assert!(p.shipped_raw);
        assert_eq!(
            p.bytes.len(),
            dump.len(),
            "raw passthrough must not transform"
        );
        assert_eq!(p.cut_at, None);
        assert!(!p.checksum_repaired);
    }

    /// 用户机目标卡真镜像 survey（A6000/3090 = GA102 Ampere、PRO 6000
    /// Blackwell = GB202——用 5090 ES 同核镜像代表）：对主仓 reverse/VBIOS
    /// 档案里的每张相关 dump 跑完整构建管线，量出 legacy 偏移 / 发送字节 /
    /// 裁切与 relocation 效果。档案不存在时整体跳过（CI/他机 no-op）。
    #[test]
    fn target_card_payload_survey() {
        let dirs = ["../../nvoc/reverse/VBIOS", "../reverse/VBIOS"];
        let Some(dir) = dirs
            .iter()
            .map(std::path::PathBuf::from)
            .find(|d| d.is_dir())
        else {
            eprintln!("skip: reverse/VBIOS archive not present");
            return;
        };
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|f| {
                let n = f.file_name().to_string_lossy().to_lowercase();
                n.ends_with(".rom")
                    && (n.contains("3090")
                        || n.contains("5090")
                        || n.contains("6000 ada")
                        || n.contains("5080")
                        || n.contains("5060")
                        || n.contains("4090")
                        || n.contains("4070"))
            })
            .map(|f| f.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        for name in &names {
            let Ok(d) = std::fs::read(dir.join(name)) else {
                continue;
            };
            let p = build_payload(&d, None, true);
            let sent = p.bytes.len() - p.legacy_offset;
            println!(
                "{:>62}: dump {:>9} → payload {:>9} (legacy @{:#x}, sent {:>7}, cut {:>8}, reloc {:>9}) {} warning(s)",
                name,
                d.len(),
                p.bytes.len(),
                p.legacy_offset,
                sent,
                p.cut_at.map(|c| format!("{c:#x}")).unwrap_or("none".into()),
                p.relocated_to.map(|r| r.to_string()).unwrap_or("no".into()),
                p.warnings.len()
            );
            for w in p.warnings.iter().take(2) {
                println!("{:>74}{}", "", w);
            }
        }
    }

    /// 真 fixture：TU106（1.rom）干净出 payload；GB206 超 512 KiB → 警告放行；
    /// P104（Pascal）→ 警告（车道惰性）。
    #[test]
    fn real_fixtures() {
        for (name, path) in [("tu106", "../1.rom"), ("gb206", "../GB206.rom")] {
            let Ok(d) = std::fs::read(path) else {
                eprintln!("skip: {path} not present");
                continue;
            };
            let p = build_payload(&d, None, true);
            assert!(
                !legacy_images(&p.bytes).is_empty(),
                "{name} lost its legacy image"
            );
            let sent = p.bytes.len() - p.legacy_offset;
            println!(
                "{name}: legacy at {:#x}, payload {} bytes (sent {sent}, cut {:?}, trimmed {}, {} warning(s))",
                p.legacy_offset,
                p.bytes.len(),
                p.cut_at,
                p.tail_trimmed,
                p.warnings.len()
            );
            for w in &p.warnings {
                println!("  warn: {w}");
            }
        }
        if let Ok(d) = std::fs::read("../P104.rom") {
            let p = build_payload(&d, None, true);
            assert!(
                p.warnings.iter().any(|w| w.contains("no GSP-RM lane")),
                "{:?}",
                p.warnings
            );
            println!("p104: warning-only as expected");
        }
    }
}
