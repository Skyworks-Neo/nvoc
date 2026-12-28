//! open-gpu-kernel-modules 的 GSP vBIOS override 补丁器（B′ 车道，
//! 2026-11-29）。
//!
//! 事实基础（对照 stock 620.70.06 + nvidia-linux-vbios-vix-loader）：
//! NVIDIA stock 半成品——GSP 固件消费端（`GSP_ARGUMENTS_CACHED.vbiosOverrideArgs`，
//! gsp_init_args.h）+ `NVreg_RegistryBinaryFilePerDevice` 加载端（probe 期
//! request_firmware）都在，开源树缺的只是把 registry 镜像搬进 boot args 的
//! ~100 行：内部方法 `gpuReadVbiosOverrideRegkeys()` 只剩
//! `return NV_ERR_NOT_SUPPORTED;` 空桩（g_gpu_nvoc.h）。本模块按**锚点插入**
//! 补齐——锚点集对 615.71.09（199 行原生 patch）与 620.70.06（本地 stock
//! 克隆逐行核实）双版本成立，缺失即 fail-closed（报不支持的驱动版本）。
//!
//! 插入内容（vbios_override_image.h / HELPERS / 各插入块）逐字取自
//! Panchovix/nvidia-linux-vbios-vix-loader `patches/615-vbios-override-per-gpu.patch`
//! （MIT；pantsoftime 原始 vbios_override patch + loader 发行，THIRD_PARTY
//! 见该仓）。EOL 自适应（本地 Windows 克隆 CRLF、Linux 侧 LF 均可）。
//!
//! 幂等：逐编辑点做位置级"已插入"检测，重跑不会双插；首改前把 4 个被改
//! 文件备份到树内 `.nvoc-vbios-orig/`（已有备份不覆盖，保留最早原件）。

use std::path::{Path, PathBuf};

use crate::error::Error;

// ── 补丁内容（逐字取自 615 patch，MIT）─────────────────────────────────

/// 新文件 `src/nvidia/inc/kernel/gpu/gsp/vbios_override_image.h`：
/// 纯有界解析器（0x200 步进扫 55AA → PCIR → PCI ID → checksum==0 → 恰一），
/// GSP boot-args 填充与内核模块共用。
pub const VBIOS_OVERRIDE_IMAGE_H: &str = r#"/* SPDX-License-Identifier: MIT */
#ifndef VBIOS_OVERRIDE_IMAGE_H
#define VBIOS_OVERRIDE_IMAGE_H

#include "nvtypes.h"

#define NV_VBIOS_OVERRIDE_MODE_KEY    "RmLinuxVbiosOverride"
#define NV_VBIOS_OVERRIDE_SIZE_KEY    "RmLinuxVbiosOverrideSize"
#define NV_VBIOS_OVERRIDE_IMAGE_KEY   "RmLinuxVbiosOverrideImage"
#define NV_VBIOS_OVERRIDE_DISABLE_KEY "RmLinuxVbiosOverrideDisable"
#define NV_VBIOS_OVERRIDE_MAX_SIZE    (4U * 1024U * 1024U)

/* Pure, bounded parser, also compiled by the userspace regression harness.
 * pciId is the PCI configuration dword: device in bits 31:16, vendor in 15:0.
 * A full dump must contain exactly one legacy image, for this physical GPU.
 */
static inline NvBool
kgspVbiosOverrideFindLegacy(const NvU8 *image, NvU32 size,
                          NvU32 pciId, NvU32 *offset)
{
    NvU32 off, found = 0, selected = 0;

    if (image == 0 || offset == 0 || size < 0x200 ||
        size > NV_VBIOS_OVERRIDE_MAX_SIZE)
        return NV_FALSE;

    for (off = 0; off <= size - 0x200; off += 0x200)
    {
        NvU32 pcir, relative, length, id, j;
        NvU8 checksum = 0;

        if (image[off] != 0x55 || image[off + 1] != 0xAA)
            continue;
        relative = image[off + 0x18] | ((NvU32)image[off + 0x19] << 8);
        if (relative > size - off - 0x18)
            continue;
        pcir = off + relative;
        if (image[pcir] != 'P' || image[pcir + 1] != 'C' ||
            image[pcir + 2] != 'I' || image[pcir + 3] != 'R' ||
            image[pcir + 0x14] != 0)
            continue;

        id = image[pcir + 4] | ((NvU32)image[pcir + 5] << 8) |
             ((NvU32)image[pcir + 6] << 16) | ((NvU32)image[pcir + 7] << 24);
        length = (image[pcir + 0x10] | ((NvU32)image[pcir + 0x11] << 8)) * 512U;
        if (id != pciId || length == 0 || length > size - off ||
            relative > length || length - relative < 0x18)
            return NV_FALSE;
        for (j = 0; j < length; j++)
            checksum = (NvU8)(checksum + image[off + j]);
        if (checksum != 0 || ++found != 1)
            return NV_FALSE;
        selected = off;
    }
    if (found != 1)
        return NV_FALSE;
    *offset = selected;
    return NV_TRUE;
}

#endif
"#;

/// `_kgspVbiosOverrideFree`/`_kgspVbiosOverridePrepare`：probe 期已被
/// RegistryBinaryFilePerDevice 读进 registry 的镜像 → sysmem memdesc →
/// `pGspArgs->vbiosOverrideArgs`（插入在 kgspAllocBootArgsCommon 定义前）。
pub const KERNEL_GSP_HELPERS: &str = r#"static void
_kgspVbiosOverrideFree(KernelGsp *pKernelGsp)
{
    if (pKernelGsp->pVbiosOverrideDescriptor != NULL)
    {
        memdescFree(pKernelGsp->pVbiosOverrideDescriptor);
        memdescDestroy(pKernelGsp->pVbiosOverrideDescriptor);
        pKernelGsp->pVbiosOverrideDescriptor = NULL;
    }
    pKernelGsp->vbiosOverrideSize = 0;
}

/* RegistryBinaryFilePerDevice has already read the file during Linux probe.
 * Read only this GPU's registry in this path; no request_firmware under RM locks.
 * The host-only binary entry remains available for a later GSP reinitialization.
 */
static void
_kgspVbiosOverridePrepare(OBJGPU *pGpu, KernelGsp *pKernelGsp, NvU64 memdescFlags)
{
    NvU32 mode = 0, disabled = 0, size = 0, actualSize, skip = 0;
    NvU8 *image = NULL;
    NvU64 allocSize;
    NvP64 va = NvP64_NULL, priv = NvP64_NULL;
    NV_STATUS status = NV_OK;
    const char *stage = "mode-check";

    _kgspVbiosOverrideFree(pKernelGsp);
    if ((osReadRegistryDword(NULL, NV_VBIOS_OVERRIDE_DISABLE_KEY, &disabled) == NV_OK) && disabled)
        return;
    if (osReadRegistryDword(pGpu, NV_VBIOS_OVERRIDE_MODE_KEY, &mode) != NV_OK || mode == 0)
        return;
    if (mode != 2)
    {
        status = NV_ERR_INVALID_ARGUMENT;
        goto done;
    }
    /* Upstream reference chip scope (M4): Turing/Ampere/Ada/Blackwell chips
     * follow the GSP boot-args/registry staging model; only Turing 2080 Ti has
     * live evidence, so siblings are accepted by the model and fail closed
     * (NV_ERR_NOT_SUPPORTED -> stock) when the staged override is rejected.
     * Anything outside this list fails closed with a visible rejected log. */
    stage = "chip-scope";
    if (!(IsTU102(pGpu) || IsTU104(pGpu) || IsTU106(pGpu) || IsTU116(pGpu) ||
          IsTU117(pGpu) ||
          IsGA100(pGpu) || IsGA102(pGpu) || IsGA103(pGpu) || IsGA104(pGpu) ||
          IsGA106(pGpu) || IsGA107(pGpu) || IsAD102(pGpu) ||
          IsAD103(pGpu) || IsAD104(pGpu) || IsAD106(pGpu) ||
          IsAD107(pGpu) || IsGB202(pGpu) || IsGB203(pGpu) ||
          IsGB205(pGpu) || IsGB206(pGpu) || IsGB207(pGpu)))
    {
        status = NV_ERR_NOT_SUPPORTED;
        goto done;
    }
    stage = "request-size";
    if (osReadRegistryDword(pGpu, NV_VBIOS_OVERRIDE_SIZE_KEY, &size) != NV_OK ||
        size < 0x200 || size > NV_VBIOS_OVERRIDE_MAX_SIZE)
    {
        status = NV_ERR_INVALID_ARGUMENT;
        goto done;
    }

    stage = "image-allocation";
    image = portMemAllocNonPaged(size);
    if (image == NULL)
    {
        status = NV_ERR_NO_MEMORY;
        goto done;
    }
    stage = "registry-image";
    actualSize = size;
    status = osReadRegistryBinary(pGpu, NV_VBIOS_OVERRIDE_IMAGE_KEY, image, &actualSize);
    if (status != NV_OK)
        goto done;
    stage = "image-validation";
    if (actualSize != size ||
        !kgspVbiosOverrideFindLegacy(image, size, pGpu->idInfo.PCIDeviceID, &skip))
    {
        status = NV_ERR_INVALID_DATA;
        goto done;
    }

    stage = "descriptor-create";
    allocSize = NV_ALIGN_UP64((NvU64)(size - skip), RM_PAGE_SIZE);
    status = memdescCreate(&pKernelGsp->pVbiosOverrideDescriptor, pGpu,
                           allocSize, RM_PAGE_SIZE, NV_TRUE, ADDR_SYSMEM,
                           NV_MEMORY_UNCACHED, memdescFlags);
    if (status != NV_OK)
    {
        pKernelGsp->pVbiosOverrideDescriptor = NULL;
        goto done;
    }
    stage = "descriptor-allocation";
    memdescTagAlloc(status, NV_FB_ALLOC_RM_INTERNAL_OWNER_BOOTLOADER_ARGS,
                    pKernelGsp->pVbiosOverrideDescriptor);
    if (status != NV_OK)
    {
        memdescDestroy(pKernelGsp->pVbiosOverrideDescriptor);
        pKernelGsp->pVbiosOverrideDescriptor = NULL;
        goto done;
    }
    stage = "descriptor-contiguity";
    if (!memdescCheckContiguity(pKernelGsp->pVbiosOverrideDescriptor, AT_GPU))
    {
        status = NV_ERR_MEMORY_ERROR;
        goto done;
    }
    stage = "descriptor-map";
    status = memdescMap(pKernelGsp->pVbiosOverrideDescriptor, 0, allocSize,
                        NV_TRUE, NV_PROTECT_READ_WRITE, &va, &priv);
    if (status != NV_OK)
        goto done;
    portMemSet(NvP64_VALUE(va), 0, allocSize);
    portMemCopy(NvP64_VALUE(va), allocSize, image + skip, size - skip);
    memdescUnmap(pKernelGsp->pVbiosOverrideDescriptor, NV_TRUE, va, priv);
    pKernelGsp->vbiosOverrideSize = size - skip;
    /* portDbgPrintf routes to nv_printf(0xFFFFFFFF, ...) and reaches dmesg
     * even in release builds where NV_PRINTF(LEVEL_WARNING) is filtered by
     * nvDbg_PrintMsg (debuglevel_min = LEVEL_ERROR). */
    portDbgPrintf(
        "NVRM: vbios_override: GPU %04x:%02x:%02x selected: %u bytes from offset 0x%x staged for GSP\n",
        gpuGetDomain(pGpu), gpuGetBus(pGpu), gpuGetDevice(pGpu), size - skip, skip);

done:
    portMemFree(image);
    if (status != NV_OK)
    {
        _kgspVbiosOverrideFree(pKernelGsp);
        portDbgPrintf(
            "NVRM: vbios_override: GPU %04x:%02x:%02x rejected override at %s (0x%x); using stock VBIOS\n",
            gpuGetDomain(pGpu), gpuGetBus(pGpu), gpuGetDevice(pGpu), stage, status);
    }
}

"#;

// ── 补丁器 ──────────────────────────────────────────────────────────────

/// 补丁结果报告。
#[derive(Debug, Clone, Default)]
pub struct PatchReport {
    /// version.mk 的 NVIDIA_VERSION。
    pub driver_version: String,
    /// 进入时补丁已存在（重跑/幂等路径）。
    pub already_patched: bool,
    /// 实际落盘的编辑点（label 列表；已存在的编辑不计入）。
    pub edits: Vec<String>,
    /// 首改前备份的原件路径。
    pub backups: Vec<PathBuf>,
}

/// 源树内的改动文件相对路径。
const GSP_C: &str = "src/nvidia/src/kernel/gpu/gsp/kernel_gsp.c";
const GSP_NVOC_H: &str = "src/nvidia/generated/g_kernel_gsp_nvoc.h";
const REGISTRY_C: &str = "src/nvidia/arch/nvalloc/unix/src/registry.c";
const NV_C: &str = "kernel-open/nvidia/nv.c";
const OVERRIDE_H: &str = "src/nvidia/inc/kernel/gpu/gsp/vbios_override_image.h";

/// 读 version.mk 的 NVIDIA_VERSION（驱动版本探测）。
pub fn probe_driver_version(tree: &Path) -> Result<String, Error> {
    let mk = std::fs::read_to_string(tree.join("version.mk"))
        .map_err(|e| Error::from(format!("module patch: cannot read version.mk ({e})")))?;
    for line in mk.lines() {
        if let Some(v) = line.trim().strip_prefix("NVIDIA_VERSION = ") {
            let v = v.trim();
            if !v.is_empty() {
                return Ok(v.to_string());
            }
        }
    }
    Err(Error::from(
        "module patch: version.mk has no NVIDIA_VERSION line — not an \
         open-gpu-kernel-modules tree",
    ))
}

/// 补丁是否已存在（新头文件在 + kernel_gsp.c 已 include）。
pub fn is_patched(tree: &Path) -> bool {
    tree.join(OVERRIDE_H).is_file()
        && std::fs::read_to_string(tree.join(GSP_C))
            .map(|s| s.contains("vbios_override_image.h"))
            .unwrap_or(false)
}

/// EOL 自适应的一处文本（CRLF 检出 / LF 检出均可）。
struct Source {
    text: String,
    crlf: bool,
}

impl Source {
    fn load(tree: &Path, rel: &str) -> Result<Source, Error> {
        let bytes = std::fs::read(tree.join(rel))
            .map_err(|e| Error::from(format!("module patch: cannot read {rel} ({e})")))?;
        let text = String::from_utf8(bytes)
            .map_err(|_| Error::from(format!("module patch: {rel} is not UTF-8")))?;
        Ok(Source {
            crlf: text.contains("\r\n"),
            text,
        })
    }

    fn pat(&self, pattern: &str) -> String {
        if self.crlf {
            pattern.replace('\n', "\r\n")
        } else {
            pattern.to_string()
        }
    }

    fn save(&self, tree: &Path, rel: &str) -> Result<(), Error> {
        std::fs::write(tree.join(rel), &self.text)
            .map_err(|e| Error::from(format!("module patch: cannot write {rel} ({e})")))
    }

    /// 锚点全局恰一 → 在其后插入 `insert`；插入点已带该内容则跳过。
    /// 返回是否落了编辑。
    fn insert_after(
        &mut self,
        anchor: &str,
        insert: &str,
        label: &str,
        rel: &str,
    ) -> Result<bool, Error> {
        let anchor = self.pat(anchor);
        let insert = self.pat(insert);
        let hits = self.text.matches(&anchor).count();
        if hits == 0 {
            return Err(Error::from(format!(
                "module patch: anchor for {label:?} not found in {rel} — \
                 unsupported driver version"
            )));
        }
        if hits > 1 {
            return Err(Error::from(format!(
                "module patch: anchor for {label:?} is ambiguous in {rel} ({hits} hits)"
            )));
        }
        let pos = self.text.find(&anchor).expect("checked") + anchor.len();
        if self.text[pos..].starts_with(&insert) {
            return Ok(false);
        }
        self.text.insert_str(pos, &insert);
        Ok(true)
    }

    /// 锚点全局恰一 → 在其前插入 `insert`；插入点已带该内容则跳过。
    fn insert_before(
        &mut self,
        anchor: &str,
        insert: &str,
        label: &str,
        rel: &str,
    ) -> Result<bool, Error> {
        let anchor = self.pat(anchor);
        let insert = self.pat(insert);
        let hits = self.text.matches(&anchor).count();
        if hits != 1 {
            return Err(Error::from(format!(
                "module patch: anchor for {label:?} {} in {rel} — unsupported driver version",
                if hits == 0 {
                    "not found"
                } else {
                    "is ambiguous"
                }
            )));
        }
        let pos = self.text.find(&anchor).expect("checked");
        if pos >= insert.len() && self.text[..pos].ends_with(&insert) {
            return Ok(false);
        }
        self.text.insert_str(pos, &insert);
        Ok(true)
    }

    /// 函数定义（`def_pat` 全局恰一）后第一个 `)\n{\n` 之后插入；已带则跳过。
    fn insert_after_fn_open_brace(
        &mut self,
        def_pat: &str,
        insert: &str,
        label: &str,
        rel: &str,
    ) -> Result<bool, Error> {
        let def_pat = self.pat(def_pat);
        let brace = self.pat(")\n{\n");
        let hits = self.text.matches(&def_pat).count();
        if hits != 1 {
            return Err(Error::from(format!(
                "module patch: definition anchor for {label:?} {} in {rel} — \
                 unsupported driver version",
                if hits == 0 {
                    "not found"
                } else {
                    "is ambiguous"
                }
            )));
        }
        let def_start = self.text.find(&def_pat).expect("checked");
        let brace_pos = self.text[def_start..].find(&brace).ok_or_else(|| {
            Error::from(format!(
                "module patch: no opening brace after {label:?} in {rel}"
            ))
        })? + def_start
            + brace.len();
        let insert = self.pat(insert);
        if self.text[brace_pos..].starts_with(&insert) {
            return Ok(false);
        }
        self.text.insert_str(brace_pos, &insert);
        Ok(true)
    }
}

/// 备份一个待改文件到 `tree/.nvoc-vbios-orig/`（已存在不覆盖）。
fn backup(tree: &Path, rel: &str, backups: &mut Vec<PathBuf>) -> Result<(), Error> {
    let dst = tree.join(".nvoc-vbios-orig").join(rel);
    if dst.is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(dst.parent().expect("has parent"))
        .map_err(|e| Error::from(format!("module patch: cannot create backup dir ({e})")))?;
    std::fs::copy(tree.join(rel), &dst)
        .map_err(|e| Error::from(format!("module patch: cannot back up {rel} ({e})")))?;
    backups.push(dst);
    Ok(())
}

/// 对 open-gpu-kernel-modules 源树应用 GSP vBIOS override 补丁（幂等）。
///
/// 编辑点（全部锚点 fail-closed；插入内容见上方常量，出处 = 615 patch）：
/// 1. 新建 `vbios_override_image.h`（GSP 解析器 + boot-args 共用）
/// 2. `g_kernel_gsp_nvoc.h`：KernelGsp 增 descriptor/size 两字段
/// 3. `kernel_gsp.c`：include、构造引擎 NULL 初始化、HELPERS、
///    `kgspAllocBootArgsCommon` 尾部 Prepare、bindata 块后 boot-args 填充、
///    `kgspFreeBootArgsCommon` 头部 Free
/// 4. `registry.c`：两处 registry 打包循环跳过 `RmLinuxVbiosOverrideImage`
///    （host-only 条目不进 GSP registry RPC）
/// 5. `nv.c`：`MODULE_INFO(vbios_override_per_gpu, "1")`（补丁模块判据）
pub fn apply_patch(tree: &Path) -> Result<PatchReport, Error> {
    let driver_version = probe_driver_version(tree)?;
    let mut report = PatchReport {
        driver_version: driver_version.clone(),
        already_patched: is_patched(tree),
        ..PatchReport::default()
    };

    let header_path = tree.join(OVERRIDE_H);
    if header_path.exists() {
        let existing = std::fs::read_to_string(&header_path)
            .map_err(|e| Error::from(format!("module patch: cannot read existing header ({e})")))?;
        if existing.trim() != VBIOS_OVERRIDE_IMAGE_H.trim() {
            return Err(Error::from(
                "module patch: vbios_override_image.h exists with unexpected content — \
                 refusing to touch a foreign tree state",
            ));
        }
    } else if let Some(parent) = header_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::from(format!("module patch: cannot create header dir ({e})")))?;
        std::fs::write(&header_path, VBIOS_OVERRIDE_IMAGE_H)
            .map_err(|e| Error::from(format!("module patch: cannot write header ({e})")))?;
        report
            .edits
            .push("create vbios_override_image.h".to_string());
    }

    // 4 个被改文件先备份（首次才落盘）。
    for rel in [GSP_NVOC_H, GSP_C, REGISTRY_C, NV_C] {
        backup(tree, rel, &mut report.backups)?;
    }

    // 2) KernelGsp 字段。
    {
        let mut s = Source::load(tree, GSP_NVOC_H)?;
        if s.insert_after(
            "    NvP64 pGspArgumentsMappingPriv;\n",
            "    // Host VBIOS override ownership is local to this KernelGsp instance.\n    \
             MEMORY_DESCRIPTOR *pVbiosOverrideDescriptor;\n    NvU64 vbiosOverrideSize;\n",
            "KernelGsp override fields",
            GSP_NVOC_H,
        )? {
            s.save(tree, GSP_NVOC_H)?;
            report.edits.push("g_kernel_gsp_nvoc.h fields".to_string());
        }
    }

    // 3) kernel_gsp.c：六处。
    {
        let mut s = Source::load(tree, GSP_C)?;

        // include（幂等哨兵 = include 行本身，配合 is_patched 判据）。
        if s.insert_after(
            "#include \"gpu/gsp/kernel_gsp.h\"\n",
            "#include \"gpu/gsp/vbios_override_image.h\"\n",
            "vbios_override_image.h include",
            GSP_C,
        )? {
            s.save(tree, GSP_C)?;
            report.edits.push("kernel_gsp.c include".to_string());
        }

        // kgspConstructEngine_IMPL：descriptor/size 归零初始化。
        if s.insert_after(
            "kgspConstructEngine_IMPL\n(\n    OBJGPU *pGpu,\n    KernelGsp *pKernelGsp,\n    \
             ENGDESCRIPTOR engDesc\n)\n{\n    NV_STATUS nvStatus = NV_OK;\n\n",
            "    pKernelGsp->pVbiosOverrideDescriptor = NULL;\n    \
             pKernelGsp->vbiosOverrideSize = 0;\n\n",
            "ConstructEngine NULL init",
            GSP_C,
        )? {
            s.save(tree, GSP_C)?;
            report
                .edits
                .push("kernel_gsp.c ConstructEngine init".to_string());
        }

        // HELPERS（_kgspVbiosOverrideFree/Prepare）插在 kgspAllocBootArgsCommon 前。
        if s.insert_before(
            "NV_STATUS\nkgspAllocBootArgsCommon\n(",
            KERNEL_GSP_HELPERS,
            "override helpers",
            GSP_C,
        )? {
            s.save(tree, GSP_C)?;
            report.edits.push("kernel_gsp.c helpers".to_string());
        }

        // kgspAllocBootArgsCommon 尾部：staging 进 boot args。
        if s.insert_before(
            "    return nvStatus;\n\nexit_cleanup:",
            "    _kgspVbiosOverridePrepare(pGpu, pKernelGsp, memdescFlags);\n",
            "AllocBootArgsCommon prepare call",
            GSP_C,
        )? {
            s.save(tree, GSP_C)?;
            report.edits.push("kernel_gsp.c prepare call".to_string());
        }

        // boot-args 填充：bindata 块后。
        if s.insert_after(
            "pGspArgs->bindataArgs.size = pKernelGsp->externalBindataSize;\n    }\n",
            "\n    // No global staging buffer: only this GPU's descriptor is exposed to GSP.\n    \
             if (pKernelGsp->pVbiosOverrideDescriptor != NULL)\n    {\n        \
             pGspArgs->vbiosOverrideArgs.pa =\n            \
             memdescGetPhysAddr(pKernelGsp->pVbiosOverrideDescriptor, AT_GPU, 0);\n        \
             pGspArgs->vbiosOverrideArgs.size = pKernelGsp->vbiosOverrideSize;\n    }\n",
            "boot args fill",
            GSP_C,
        )? {
            s.save(tree, GSP_C)?;
            report.edits.push("kernel_gsp.c boot args fill".to_string());
        }

        // kgspFreeBootArgsCommon 头部：Free。
        if s.insert_after_fn_open_brace(
            "kgspFreeBootArgsCommon\n(\n",
            "    _kgspVbiosOverrideFree(pKernelGsp);\n\n",
            "FreeBootArgsCommon free call",
            GSP_C,
        )? {
            s.save(tree, GSP_C)?;
            report.edits.push("kernel_gsp.c free call".to_string());
        }
    }

    // 4) registry.c：两处 host-only 跳过。
    {
        let mut s = Source::load(tree, REGISTRY_C)?;
        let skip1 = "        // Host staging data must not be copied into the GSP registry RPC.\n        \
                     if (portStringCompare(pRegEntry->regParmStr, \"RmLinuxVbiosOverrideImage\",\n                              \
                     sizeof(\"RmLinuxVbiosOverrideImage\")) == 0)\n        {\n            \
                     pRegEntry = pRegEntry->next;\n            continue;\n        }\n";
        let skip2 = "        // Keep the count and copy passes identical for this host-only entry.\n        \
                     if (portStringCompare(pRegEntry->regParmStr, \"RmLinuxVbiosOverrideImage\",\n                              \
                     sizeof(\"RmLinuxVbiosOverrideImage\")) == 0)\n        {\n            \
                     pRegEntry = pRegEntry->next;\n            continue;\n        }\n";
        let mut dirty = false;
        dirty |= s.insert_before(
            "        size += portStringLength(pRegEntry->regParmStr) + 1 + pRegEntry->len;\n",
            skip1,
            "registry pack skip",
            REGISTRY_C,
        )?;
        dirty |= s.insert_before(
            "        PACKED_REGISTRY_ENTRY *pEntry = &pRegTable->entries[entryIndex];\n",
            skip2,
            "registry copy skip",
            REGISTRY_C,
        )?;
        if dirty {
            s.save(tree, REGISTRY_C)?;
            report.edits.push("registry.c host-only skips".to_string());
        }
    }

    // 5) nv.c：模块判据。
    {
        let mut s = Source::load(tree, NV_C)?;
        if s.insert_after(
            "MODULE_VERSION(NV_VERSION_STRING);\n",
            "MODULE_INFO(vbios_override_per_gpu, \"1\");\n",
            "MODULE_INFO marker",
            NV_C,
        )? {
            s.save(tree, NV_C)?;
            report.edits.push("nv.c MODULE_INFO".to_string());
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 合成最小源树：只含各锚点上下文 → 补丁全命中 → 重跑幂等。
    #[test]
    fn synthetic_tree_roundtrip() {
        let root = std::env::temp_dir().join(format!(
            "nvoc-module-patch-test-{}-{}",
            std::process::id(),
            std::time::Instant::now().elapsed().as_nanos()
        ));
        for d in [
            "src/nvidia/inc/kernel/gpu/gsp",
            "src/nvidia/generated",
            "src/nvidia/src/kernel/gpu/gsp",
            "src/nvidia/arch/nvalloc/unix/src",
            "kernel-open/nvidia",
        ] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("version.mk"), "NVIDIA_VERSION = 620.70.06\n").unwrap();
        std::fs::write(
            root.join(GSP_NVOC_H),
            "struct KernelGsp {\n    NvP64 pGspArgumentsMappingPriv;\n    \
             MEMORY_DESCRIPTOR *pSysmemHeapDescriptor;\n};\n",
        )
        .unwrap();
        std::fs::write(
            root.join(GSP_C),
            "#include \"gpu/gsp/kernel_gsp.h\"\n#include \"gpu/falcon/kernel_falcon.h\"\n\n\
             NV_STATUS\nkgspConstructEngine_IMPL\n(\n    OBJGPU *pGpu,\n    \
             KernelGsp *pKernelGsp,\n    ENGDESCRIPTOR engDesc\n)\n{\n    \
             NV_STATUS nvStatus = NV_OK;\n\n    if (!IS_GSP_CLIENT(pGpu))\n        \
             return NV_ERR_NOT_SUPPORTED;\n    return nvStatus;\n}\n\n\
             NV_STATUS\nkgspAllocBootArgsCommon\n(\n    OBJGPU    *pGpu,\n    \
             KernelGsp *pKernelGsp,\n    NvU64      memdescFlags\n)\n{\n    \
             pGspArgs->bindataArgs.size = pKernelGsp->externalBindataSize;\n    }\n    \
             return nvStatus;\n\nexit_cleanup:\n    return nvStatus;\n}\n\nvoid\n\
             kgspFreeBootArgsCommon\n(\n    OBJGPU    *pGpu,\n    \
             KernelGsp *pKernelGsp\n)\n{\n    // release libos init argument resources\n}\n",
        )
        .unwrap();
        std::fs::write(
            root.join(REGISTRY_C),
            "while (1) {\n        size += portStringLength(pRegEntry->regParmStr) + 1 + \
             pRegEntry->len;\n}\n\nwhile (2) {\n        PACKED_REGISTRY_ENTRY *pEntry = \
             &pRegTable->entries[entryIndex];\n}\n",
        )
        .unwrap();
        std::fs::write(
            root.join(NV_C),
            "MODULE_INFO(supported, \"external\");\nMODULE_VERSION(NV_VERSION_STRING);\n",
        )
        .unwrap();

        let report = apply_patch(&root).expect("patch");
        assert_eq!(report.driver_version, "620.70.06");
        assert!(!report.already_patched);
        assert_eq!(report.edits.len(), 10, "all edits land: {report:?}");
        assert_eq!(report.backups.len(), 4);
        assert!(is_patched(&root));

        let gsp = std::fs::read_to_string(root.join(GSP_C)).unwrap();
        assert!(gsp.contains("#include \"gpu/gsp/vbios_override_image.h\""));
        assert!(gsp.contains("pVbiosOverrideDescriptor = NULL;"));
        assert!(gsp.contains("_kgspVbiosOverridePrepare(pGpu, pKernelGsp, memdescFlags);"));
        assert!(gsp.contains("pGspArgs->vbiosOverrideArgs.pa"));
        assert!(
            gsp.contains("portDbgPrintf("),
            "release-safe kernel logging"
        );
        assert!(gsp.contains("NVRM: vbios_override: GPU %04x:%02x:%02x selected"));
        assert!(gsp.contains("rejected override at %s (0x%x)"));
        assert!(gsp.contains("stage = \"image-validation\""));
        assert!(gsp.contains("stage = \"mode-check\""));
        assert!(gsp.contains("stage = \"chip-scope\""));
        assert!(gsp.contains("IsTU102(pGpu)") && gsp.contains("IsGB207(pGpu)"));
        assert!(gsp.contains("status = NV_ERR_NOT_SUPPORTED;"));
        assert!(
            !gsp.contains("NV_PRINTF(LEVEL_WARNING,\n        \"vbios_override"),
            "success log must not use NV_PRINTF(LEVEL_WARNING) (filtered in release)"
        );
        assert!(gsp.contains("kgspAllocBootArgsCommon"));
        let nvoc = std::fs::read_to_string(root.join(GSP_NVOC_H)).unwrap();
        assert!(nvoc.contains("MEMORY_DESCRIPTOR *pVbiosOverrideDescriptor;"));
        let reg = std::fs::read_to_string(root.join(REGISTRY_C)).unwrap();
        assert_eq!(
            reg.matches("RmLinuxVbiosOverrideImage").count(),
            4,
            "two skip blocks × two mentions"
        );
        let nv = std::fs::read_to_string(root.join(NV_C)).unwrap();
        assert!(nv.contains("MODULE_INFO(vbios_override_per_gpu, \"1\");"));

        // 重跑：幂等（无新编辑、备份不覆盖）。
        let again = apply_patch(&root).expect("re-patch");
        assert!(again.already_patched);
        assert!(again.edits.is_empty(), "no double inserts: {again:?}");
        assert!(again.backups.is_empty());

        // 幂等之外：锚缺失 = fail-closed。
        std::fs::write(root.join("version.mk"), "NVIDIA_VERSION = 999.99\n").unwrap();
        let broken = root.join(GSP_C);
        let original = std::fs::read_to_string(&broken).unwrap();
        std::fs::write(
            &broken,
            original.replace("kgspConstructEngine_IMPL\n(", "kgspConstructEngine_XX("),
        )
        .unwrap();
        let err = apply_patch(&root).unwrap_err();
        assert!(
            err.to_string().contains("unsupported driver version"),
            "{err}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// 真 620 克隆的 4 个文件拷进临时树逐字核锚（不改克隆本身）。
    #[test]
    fn real_620_files_anchor_clean() {
        // core crate cwd → 主仓 reverse/open-gpu-kernel-modules（存在才跑）。
        let candidates = ["../../nvoc/reverse/open-gpu-kernel-modules"];
        let src = candidates
            .iter()
            .map(PathBuf::from)
            .find(|p| p.join("version.mk").is_file());
        let Some(src) = src else {
            eprintln!("skip: stock open-gpu-kernel-modules clone not present");
            return;
        };
        let root = std::env::temp_dir().join(format!(
            "nvoc-module-patch-real-{}-{}",
            std::process::id(),
            std::time::Instant::now().elapsed().as_nanos()
        ));
        for rel in [GSP_NVOC_H, GSP_C, REGISTRY_C, NV_C] {
            let dst = root.join(rel);
            std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
            std::fs::copy(src.join(rel), &dst).unwrap();
        }
        std::fs::create_dir_all(root.join("src/nvidia/inc/kernel/gpu/gsp")).unwrap();
        std::fs::copy(src.join("version.mk"), root.join("version.mk")).unwrap();

        let report = apply_patch(&root).expect("real 620 anchors all hit");
        assert_eq!(report.driver_version, "620.70.06");
        assert_eq!(
            report.edits.len(),
            10,
            "every edit lands on real 620 sources: {report:?}"
        );
        assert!(is_patched(&root));
        let gsp = std::fs::read_to_string(root.join(GSP_C)).unwrap();
        assert!(gsp.contains("pGspArgs->vbiosOverrideArgs.size = pKernelGsp->vbiosOverrideSize;"));
        let _ = std::fs::remove_dir_all(root);
    }
}
