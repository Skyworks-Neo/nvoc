//! VBIOS 镜像差分工装（debug，read-only）。
//!
//! 整镜像 override debug 的核心诉求：**全量差分**。现场故障（2026-12-10
//! T10）是 `--mode file` 写入的字节与 `--mode patch` 的片段效果不一致，
//! 但 `--mode file` 的失败不可见——必须把注册表里的 `vbios` 值 / `Session`
//! 回显 / 工具预期镜像都 dump 成文件，逐字节对齐，并让每个差异直接落到
//! PCIR/NPDS 镜像和校验字节上。本模块只做纯函数：给定左右两份字节，
//! 输出连续差异 run、镜像链（偏移/类型/加性校验）与 SHA256。

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

use crate::vbios::image_chain::scan_images;

/// 每 run 最多输出的十六进制字节数（run 仍报告完整长度）。
const MAX_RUN_HEX: usize = 64;

/// 一份镜像链里的单个 PCIR/NPDS 镜像。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageSpan {
    /// 排序后的序号（0 = 链首）。
    pub index: usize,
    pub start: usize,
    pub end: usize,
    /// "PCIR" 或 "NPDS"。
    pub kind: &'static str,
    /// PCIR code type / NPDS 类型字节。
    pub image_type: u8,
    /// 镜像加性校验（全部字节和 mod 256 == 0）。
    pub checksum_ok: bool,
}

/// 一段连续差异。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ByteRun {
    pub offset: usize,
    pub len: usize,
    /// 左侧差异字节（最多 [`MAX_RUN_HEX`] 字节）；左侧较短/缺失时为空。
    pub left_hex: String,
    /// 右侧差异字节（最多 [`MAX_RUN_HEX`] 字节）；右侧较短/缺失时为空。
    pub right_hex: String,
    pub hex_truncated: bool,
    /// 差异起点落在左侧哪个镜像（`ImageSpan::index`）。
    pub left_image: Option<usize>,
    /// 差异起点落在右侧哪个镜像。
    pub right_image: Option<usize>,
    /// 差异覆盖左侧某镜像的末字节（校验字节）。
    pub left_checksum_byte: bool,
    /// 差异覆盖右侧某镜像的末字节。
    pub right_checksum_byte: bool,
}

/// 两份镜像的完整差分。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageDiff {
    pub left_len: usize,
    pub right_len: usize,
    pub left_sha256: String,
    pub right_sha256: String,
    pub common_prefix_len: usize,
    pub common_suffix_len: usize,
    pub left_images: Vec<ImageSpan>,
    pub right_images: Vec<ImageSpan>,
    /// 记录下来的差异 run（最多 `max_runs` 条）。
    pub runs: Vec<ByteRun>,
    /// 实际差异 run 总数（可能大于 `runs.len()`）。
    pub runs_total: usize,
}

/// SHA256 小写十六进制。
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// 枚举镜像链（PCIR + NPDS，按偏移排序）及每镜像校验状态。
pub fn image_spans(data: &[u8]) -> Vec<ImageSpan> {
    let (pci, npds, _) = scan_images(data);
    let mut images: Vec<_> = pci.iter().chain(npds.iter()).collect();
    images.sort_by_key(|im| im.start);
    images
        .into_iter()
        .enumerate()
        .map(|(index, im)| ImageSpan {
            index,
            start: im.start,
            end: im.end,
            kind: match im.kind {
                crate::vbios::image_chain::ImageKind::Pcir => "PCIR",
                crate::vbios::image_chain::ImageKind::Npds => "NPDS",
            },
            image_type: im.image_type,
            checksum_ok: im.end <= data.len()
                && data[im.start..im.end]
                    .iter()
                    .fold(0u8, |a, &x| a.wrapping_add(x))
                    == 0,
        })
        .collect()
}

/// 逐字节比较两份镜像；`max_runs` 限制记录的 run 数（0 = 不限）。
pub fn diff_images(left: &[u8], right: &[u8], max_runs: usize) -> ImageDiff {
    let left_images = image_spans(left);
    let right_images = image_spans(right);
    let common_prefix_len = left
        .iter()
        .zip(right.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let common_suffix_len = left
        .iter()
        .rev()
        .zip(right.iter().rev())
        .take_while(|(a, b)| a == b)
        .take(
            left.len()
                .min(right.len())
                .saturating_sub(common_prefix_len),
        )
        .count();

    let max_len = left.len().max(right.len());
    let mut runs = Vec::new();
    let mut runs_total = 0usize;
    let mut index = 0usize;
    while index < max_len {
        let differs = match (left.get(index), right.get(index)) {
            (Some(a), Some(b)) => a != b,
            (None, None) => false,
            _ => true,
        };
        if !differs {
            index += 1;
            continue;
        }
        let start = index;
        while index < max_len {
            let differs = match (left.get(index), right.get(index)) {
                (Some(a), Some(b)) => a != b,
                (None, None) => false,
                _ => true,
            };
            if !differs {
                break;
            }
            index += 1;
        }
        runs_total += 1;
        if max_runs != 0 && runs.len() >= max_runs {
            continue;
        }
        let end = index;
        let left_bytes = left.get(start..end.min(left.len())).unwrap_or(&[]);
        let right_bytes = right.get(start..end.min(right.len())).unwrap_or(&[]);
        let hex_truncated = left_bytes.len() > MAX_RUN_HEX || right_bytes.len() > MAX_RUN_HEX;
        runs.push(ByteRun {
            offset: start,
            len: end - start,
            left_hex: hex_prefix(left_bytes),
            right_hex: hex_prefix(right_bytes),
            hex_truncated,
            left_image: image_at(&left_images, start),
            right_image: image_at(&right_images, start),
            left_checksum_byte: touches_checksum(&left_images, start, end - start),
            right_checksum_byte: touches_checksum(&right_images, start, end - start),
        });
    }

    ImageDiff {
        left_len: left.len(),
        right_len: right.len(),
        left_sha256: sha256_hex(left),
        right_sha256: sha256_hex(right),
        common_prefix_len,
        common_suffix_len,
        left_images,
        right_images,
        runs,
        runs_total,
    }
}

fn hex_prefix(bytes: &[u8]) -> String {
    let take = bytes.len().min(MAX_RUN_HEX);
    let mut out = String::with_capacity(take * 2);
    for byte in &bytes[..take] {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn image_at(images: &[ImageSpan], offset: usize) -> Option<usize> {
    images
        .iter()
        .find(|im| im.start <= offset && offset < im.end)
        .map(|im| im.index)
}

fn touches_checksum(images: &[ImageSpan], offset: usize, len: usize) -> bool {
    let end = offset.saturating_add(len);
    images.iter().any(|im| {
        let checksum = im.end.saturating_sub(1);
        offset <= checksum && checksum < end
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn diff_reports_runs_and_tail() {
        let left = [0u8, 1, 2, 3, 4];
        let right = [0u8, 9, 2, 8, 4, 5];
        let diff = diff_images(&left, &right, 0);
        assert_eq!(diff.left_len, 5);
        assert_eq!(diff.right_len, 6);
        assert_eq!(diff.common_prefix_len, 1);
        assert_eq!(diff.common_suffix_len, 0);
        assert_eq!(diff.runs_total, 3);
        assert_eq!(diff.runs[0].offset, 1);
        assert_eq!(diff.runs[0].len, 1);
        assert_eq!(diff.runs[0].left_hex, "01");
        assert_eq!(diff.runs[0].right_hex, "09");
        assert_eq!(diff.runs[1].offset, 3);
        assert_eq!(diff.runs[2].offset, 5);
        assert_eq!(diff.runs[2].left_hex, "");
        assert_eq!(diff.runs[2].right_hex, "05");
    }

    #[test]
    fn max_runs_truncates_recording_but_not_count() {
        let left = [0u8; 8];
        let right = [1u8; 8];
        let diff = diff_images(&left, &right, 1);
        assert_eq!(diff.runs_total, 1); // one contiguous run
        assert_eq!(diff.runs.len(), 1);
        let alternating = [0u8, 0, 1, 1, 0, 0];
        let alternating2 = [1u8, 0, 0, 1, 1, 0];
        let diff = diff_images(&alternating, &alternating2, 1);
        assert_eq!(diff.runs_total, 3);
        assert_eq!(diff.runs.len(), 1);
    }

    #[test]
    fn image_span_checksum_and_run_annotation() {
        let mut img = vec![0u8; 0x400];
        img[0..2].copy_from_slice(&[0x55, 0xAA]);
        img[0x18..0x1A].copy_from_slice(&0x40u16.to_le_bytes());
        img[0x40..0x44].copy_from_slice(b"PCIR");
        img[0x46..0x48].copy_from_slice(&0x1234u16.to_le_bytes());
        img[0x4A..0x4C].copy_from_slice(&0x18u16.to_le_bytes());
        img[0x50..0x52].copy_from_slice(&2u16.to_le_bytes()); // 2 × 512B
        img[0x54] = 0;
        let spans = image_spans(&img);
        assert_eq!(spans.len(), 1);
        assert!(!spans[0].checksum_ok);
        img[0x3FF] = 0;
        let sum = img.iter().fold(0u8, |a, &x| a.wrapping_add(x));
        img[0x3FF] = sum.wrapping_neg();
        let spans = image_spans(&img);
        assert!(spans[0].checksum_ok);

        let mut changed = img.clone();
        changed[0x100] ^= 0xFF;
        let diff = diff_images(&img, &changed, 0);
        assert_eq!(diff.runs_total, 1);
        assert_eq!(diff.runs[0].left_image, Some(0));
        assert_eq!(diff.runs[0].right_image, Some(0));
        assert!(!diff.runs[0].left_checksum_byte);

        let diff = diff_images(&img, &[0u8; 0x400], 0);
        assert!(diff.runs.iter().any(|r| r.left_checksum_byte));
    }
}
