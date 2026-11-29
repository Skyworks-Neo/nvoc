//! Linux GSP vBIOS override payload 构建器（B′ 车道，2026-11-29）。
//!
//! GSP-RM 的 override 接收端语义（stock `GSP_ARGUMENTS_CACHED.vbiosOverrideArgs`
//! 消费方；与 nvidia-linux-vbios-vix-loader 的 `kgspVbiosOverrideFindLegacy`
//! 同判据）：
//!
//! - payload 内**恰一**张合法 legacy 镜像（55AA + PCIR code type 0、PCI ID
//!   匹配、镜像加性 checksum == 0）——多张或零张 → 整体拒收回落 stock
//! - GSP 固件从 legacy 镜像起点读到 payload 末尾，上限 512 KiB（Turing
//!   `gsp_tu10x.bin` 静态分析 + loader Ampere/Ada 容量审计同限）
//! - Windows 的 offset-fragment（`romOverrideNN`）语义在 Linux **不可表达**：
//!   本模块把「dump + 离线补丁」折叠成全镜像 payload——first-bank 裁切 +
//!   尾部擦除填充修剪，等价 vix `loader.bin`（保守并集语义）
//!
//! 全部 fail-closed：形状不认识/ID 不一致/族越界/超限就报错，不猜。

use super::families::{self, Family};
use super::image_chain::{self, RomImage};
use crate::error::Error;

/// GSP 固件从 legacy 镜像起点到 payload 末尾的接收上限（512 KiB）。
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
    /// legacy 镜像在 payload 内的起点（GSP 从这里读到末尾）。
    pub legacy_offset: usize,
    pub legacy_length: usize,
    pub vendor: u16,
    pub device: u16,
    /// 被裁掉的第二 bank 起点（原 dump 内偏移；单 bank 时 None）。
    pub cut_at: Option<usize>,
    /// 尾部擦除填充（超出最后一张镜像声明边界的字节）修剪量。
    pub tail_trimmed: usize,
    /// 是否兜底修复过 legacy checksum（上游补丁管线漏修时）。
    pub checksum_repaired: bool,
}

/// 架构门：GSP override 只覆盖 Turing/Ampere/Ada/GB20x——Pascal 及更早无
/// GSP-RM 车道（真刷 flash 是唯一路），未知 PCI ID 一并拒绝（fail-closed）。
fn family_gate(data: &[u8], device: u16) -> Result<(), Error> {
    let versions = families::scan_bios_versions(data);
    let refs: Vec<&str> = versions.iter().map(String::as_str).collect();
    let arch = families::architecture(device, &refs);
    if matches!(
        arch.family,
        Some(Family::Turing | Family::Ampere | Family::Ada | Family::BlackwellGb20x)
    ) {
        return Ok(());
    }
    Err(Error::from(format!(
        "vbios payload: PCI device 10de:{device:04x} is outside the GSP override scope \
         (family {:?}) — Pascal and older GPUs have no GSP-RM lane, flash is the only path",
        arch.family.map(|f| f.name()).unwrap_or("unknown")
    )))
}

/// 从 vBIOS dump 构建 GSP override payload：
///
/// 1. 枚举 legacy 镜像候选；PCI ID 全体一致 + `expected` 对账 + 族门
/// 2. ≥2 张（双 bank dump）→ 裁到第二张的起点（first-bank，vix `loader.bin`）
/// 3. 尾部修剪：裁到最后一张镜像的声明边界（FF 擦除填充丢弃）
/// 4. 重验"恰一"；legacy checksum 兜底修复
/// 5. `sent = len - legacy_offset` 超 512 KiB → 报错（Ampere/Ada 需要
///    representation 裁切——丢 EFI 镜像重组链，尚未实装）
pub fn build_payload(dump: &[u8], expected: Option<(u16, u16)>) -> Result<Payload, Error> {
    let images = legacy_images(dump);
    let first = images.first().ok_or_else(|| {
        Error::from(
            "vbios payload: no legacy image (55AA + PCIR code type 0) in the dump — \
             a full two-bank flash dump should carry two, an erased one none",
        )
    })?;
    let (vendor, device) = (first.vendor, first.device);
    for img in &images {
        if (img.vendor, img.device) != (vendor, device) {
            return Err(Error::from(format!(
                "vbios payload: legacy image at {:#x} has PCI ID {vendor:04x}:{device:04x} \
                 but the one at {:#x} has {:04x}:{:04x} — GSP hard-matches every candidate \
                 and would refuse the whole payload",
                first.offset, img.offset, img.vendor, img.device
            )));
        }
    }
    if let Some((ev, ed)) = expected
        && (vendor, device) != (ev, ed)
    {
        return Err(Error::from(format!(
            "vbios payload: dump legacy image is {vendor:04x}:{device:04x} but the target \
             device is {ev:04x}:{ed:04x} — GSP matches PCI ID at GSP-RM boot"
        )));
    }
    family_gate(dump, device)?;

    let cut = images
        .get(1)
        .map(|second| second.offset)
        .unwrap_or(dump.len());
    let cut_at = (cut < dump.len()).then_some(cut);
    let mut bytes = dump[..cut].to_vec();

    // 尾部修剪：保留到最后一张镜像的声明边界（PCIR/NPDS 都算），之后的
    // FF 擦除填充丢弃。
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
    let img = re.first().ok_or_else(|| {
        Error::from("vbios payload: after the first-bank cut no legacy image remains (internal)")
    })?;
    if re.len() != 1 {
        return Err(Error::from(format!(
            "vbios payload: {} legacy images remain after the cut at {:#x} — refusing",
            re.len(),
            cut
        )));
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
    if sent > GSP_RECEIVE_LIMIT {
        return Err(Error::from(format!(
            "vbios payload: {sent} bytes from the legacy image exceed the GSP receiver's \
             512 KiB limit — this image needs the relocated representation (drop the EFI \
             image / trim to the last data image, the vix `normalize --representation` \
             lane; not implemented yet). Turing single-bank images fit as-is"
        )));
    }

    Ok(Payload {
        bytes,
        legacy_offset: img.offset,
        legacy_length: img.length,
        vendor,
        device,
        cut_at,
        tail_trimmed,
        checksum_repaired,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vbios::image_chain::testutil::push_image;

    /// 双 bank 合成 dump：bank0 = legacy + NPDS 数据镜像，bank1 = legacy 副本。
    #[test]
    fn two_bank_cut_keeps_exactly_one() {
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        push_image(&mut dump, [0x55, 0xAA], 0xE0, 0x1F08, false, 0x18, None);
        dump.resize(dump.len() + 0x400, 0xFF); // bank0 尾部擦除填充
        let bank1 = dump.len();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        assert_eq!(legacy_images(&dump).len(), 2);

        let p = build_payload(&dump, None).expect("cut to first bank");
        assert_eq!(p.legacy_offset, 0);
        assert_eq!(p.vendor, 0x10DE);
        assert_eq!(p.device, 0x1F08);
        assert_eq!(p.cut_at, Some(bank1));
        assert!(p.tail_trimmed > 0, "bank0 padding beyond the data image");
        let re = legacy_images(&p.bytes);
        assert_eq!(re.len(), 1);
        assert!(re[0].checksum_ok, "cut payload must checksum clean");
        assert!(p.bytes.len() - p.legacy_offset <= GSP_RECEIVE_LIMIT);
    }

    /// 第二 bank PCI ID 不同 → GSP 会整体拒收，构建器先行拒绝。
    #[test]
    fn mismatched_second_bank_id_refused() {
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F82, false, 0x18, None);
        let err = build_payload(&dump, None).unwrap_err();
        assert!(err.to_string().contains("hard-matches"));
    }

    /// expected 对账：目标卡 PCI ID 与 dump 不符 → 拒绝。
    #[test]
    fn expected_pci_id_mismatch_refused() {
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        let err = build_payload(&dump, Some((0x10DE, 0x2504))).unwrap_err();
        assert!(err.to_string().contains("target device"));
    }

    /// checksum 兜底：镜像内容被补丁管线弄坏后构建器修复并标记。
    #[test]
    fn checksum_repair_fallback() {
        let mut dump = Vec::new();
        push_image(&mut dump, [0x55, 0xAA], 0, 0x1F08, false, 0x18, None);
        dump[0x100] ^= 0xFF;
        let p = build_payload(&dump, None).expect("repair");
        assert!(p.checksum_repaired);
        assert!(legacy_images(&p.bytes)[0].checksum_ok);
    }

    /// 真 fixture：TU106（1.rom）/GB206（GB206.rom）——已裁切则恰一且不超限，
    /// 超 512 KiB 则必须给出 representation 提示；Pascal（P104.rom）必须拒。
    #[test]
    fn real_fixtures() {
        for (name, path) in [("tu106", "../1.rom"), ("gb206", "../GB206.rom")] {
            let Ok(d) = std::fs::read(path) else {
                eprintln!("skip: {path} not present");
                continue;
            };
            match build_payload(&d, None) {
                Ok(p) => {
                    let sent = p.bytes.len() - p.legacy_offset;
                    assert!(
                        sent <= GSP_RECEIVE_LIMIT,
                        "{name}: sent {sent} bytes over the GSP 512 KiB limit"
                    );
                    assert!(legacy_images(&p.bytes).len() == 1);
                    println!(
                        "{name}: legacy at {:#x}, payload {} bytes (sent {sent}, cut {:?}, trimmed {})",
                        p.legacy_offset,
                        p.bytes.len(),
                        p.cut_at,
                        p.tail_trimmed
                    );
                }
                Err(e) => {
                    assert!(
                        e.to_string().contains("512 KiB"),
                        "{name}: unexpected error {e}"
                    );
                    println!("{name}: over-limit (representation lane needed): {e}");
                }
            }
        }
        if let Ok(d) = std::fs::read("../P104.rom") {
            let err = build_payload(&d, None).unwrap_err();
            assert!(err.to_string().contains("no GSP-RM lane"));
            println!("p104: refused as expected: {err}");
        }
    }
}
