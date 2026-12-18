use super::Error;
use super::target::gpu_id_from_nvml_device;
use ::nvapi::hi::Gpu;
use nvml_wrapper::Nvml;

/// GPU selection specification, independent of command dispatch.
pub struct GpuSelector(Option<Vec<String>>);

impl GpuSelector {
    /// Select all available GPUs.
    pub fn all() -> Self {
        Self(None)
    }

    /// Select GPUs by decimal or hex index / GPU id strings.
    pub fn from_specs(specs: impl IntoIterator<Item = String>) -> Self {
        Self(Some(specs.into_iter().collect()))
    }

    fn specs(&self) -> Option<&[String]> {
        self.0.as_deref()
    }
}

fn parse_gpu_id(raw: &str) -> Result<usize, Error> {
    let raw = raw.trim();

    if let Some(rest) = raw.strip_prefix("pu=").or_else(|| raw.strip_prefix("pu ")) {
        return Err(Error::Custom(format!(
            "invalid GPU id {:?} -- did you mean --gpu={}?",
            raw,
            rest.trim()
        )));
    }

    if !raw.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(Error::Custom(format!(
            "invalid GPU id {:?}: expected a decimal or hex (0x...) number",
            raw
        )));
    }

    let value = if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16)
            .map_err(|_| Error::Custom(format!("invalid hex GPU id {:?}", raw)))?
    } else {
        raw.parse::<u64>()
            .map_err(|_| Error::Custom(format!("invalid decimal GPU id {:?}", raw)))?
    };
    if value > u64::from(u32::MAX) {
        return Err(Error::Custom(format!(
            "GPU id {:?} is out of range (must fit in u32; larger selectors would alias after truncation)",
            raw
        )));
    }
    Ok(value as usize)
}

use std::sync::Once;

/// NVAPI 显式初始化的一次性闸门。模块级放置以便 [`nvapi_init_attempted`]
/// 在不触发初始化的前提下检查它是否已被消费（库路径覆盖的"太迟"判定）。
static NVAPI_INIT: Once = Once::new();

/// 是否已经尝试过 NVAPI 显式初始化（含首次 GPU 调用路径）。为 true 时
/// `NVOC_NVAPI_PATH` 覆盖不再生效——`prepare_nvapi` 只在 INIT 的第一次
/// `call_once` 里跑，之后改 env 不会被读到。
pub fn nvapi_init_attempted() -> bool {
    NVAPI_INIT.is_completed()
}

/// Explicitly initialize NVAPI exactly once before first use. nvapi-rs relies
/// on the driver's implicit initialization, which fails on some old/legacy
/// drivers where tools that call NvAPI_Initialize up front (MSI Afterburner,
/// the ref tool plugin) still work — so we call it explicitly, like they do.
/// Failure is non-fatal: enumeration proceeds via the implicit path, which is
/// enough on every modern driver.
fn ensure_nvapi_initialized() {
    NVAPI_INIT.call_once(|| {
        // 显式 NVOC_NVAPI_PATH 覆盖要先于任何库加载生效(Windows: 插入传统
        // 搜索序;Linux: SONAME 预加载,见 dll_path::prepare_nvapi 文档)。
        super::dll_path::prepare_nvapi();
        if let Err(e) = ::nvapi::hi::initialize() {
            // Display(非 Debug)——Debug 派生会丢掉 LibraryNotFound 上追加的
            // 真实 OS 错误(GetLastError/dlerror),那是 WOA/路径问题唯一的线索。
            eprintln!("warning: NvAPI_Initialize failed ({e}); continuing via implicit init");
        }
    });
}

pub fn get_sorted_gpus() -> ::nvapi::hi::Result<Vec<Gpu>> {
    ensure_nvapi_initialized();
    let mut gpus = Gpu::enumerate()?;
    gpus.sort_by_key(|g| g.id());
    Ok(gpus)
}

/// NVAPI interface version string (`NvAPI_GetInterfaceVersionString`, e.g.
/// "R580") — the driver-side API generation marker. Unlike the driver
/// version this identifies which NVAPI interface generation the loaded
/// driver exports, which is what gates the private/stamp-gated families,
/// so commands that probe capability surfaces should surface it alongside
/// their results. Process-global (not per-GPU).
pub fn nvapi_interface_version() -> Result<String, Error> {
    ensure_nvapi_initialized();
    ::nvapi::hi::interface_version().map_err(Error::from)
}
pub fn get_sorted_gpu_ids_nvml(nvml: &Nvml) -> Result<Vec<u32>, Error> {
    let count = nvml
        .device_count()
        .map_err(|e| Error::Custom(format!("NVML device_count failed: {:?}", e)))?;

    let mut gpu_ids = Vec::new();
    for i in 0..count {
        let device = nvml
            .device_by_index(i)
            .map_err(|e| Error::Custom(format!("NVML device_by_index({}) failed: {:?}", i, e)))?;
        gpu_ids.push(gpu_id_from_nvml_device(&device)?.0);
    }

    gpu_ids.sort_unstable();
    gpu_ids.dedup();
    Ok(gpu_ids)
}

pub fn select_gpu_ids(gpu_ids: &[u32], selector: &GpuSelector) -> Result<Vec<u32>, Error> {
    let selected = match selector.specs() {
        Some(specs) => {
            let inputs = specs
                .iter()
                .map(|s| parse_gpu_id(s.as_str()))
                .collect::<Result<Vec<_>, _>>()?;

            let mut selected = Vec::new();
            for input in inputs {
                if input < 256 {
                    let id = gpu_ids.get(input).ok_or_else(|| {
                        Error::Custom(format!(
                            "no GPU matches --gpu {}; use `nvoc list` to see available indices",
                            input
                        ))
                    })?;
                    selected.push(*id);
                    continue;
                }

                if let Some(&id) = gpu_ids.iter().find(|&&id| id as usize == input) {
                    selected.push(id);
                    continue;
                }

                let legacy = input
                    .checked_mul(256)
                    .and_then(|value| u32::try_from(value).ok());
                if let Some(legacy) = legacy
                    && let Some(&id) = gpu_ids.iter().find(|&&id| id == legacy)
                {
                    selected.push(id);
                    continue;
                }

                return Err(Error::Custom(format!(
                    "no GPU matches --gpu {}; use `nvoc list` to see available indices",
                    input
                )));
            }
            selected
        }
        None => gpu_ids.to_vec(),
    };

    if selected.is_empty() {
        Err(Error::DeviceNotFound)
    } else {
        Ok(selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_rejects_u64_overflow_and_legacy_alias() {
        let ids = [0xF0100];
        let overflow = GpuSelector::from_specs(["0x100000F01".to_string()]);
        let err = select_gpu_ids(&ids, &overflow).unwrap_err().to_string();
        assert!(err.contains("out of range"), "{err}");

        let exact = GpuSelector::from_specs(["0xF0100".to_string()]);
        assert_eq!(select_gpu_ids(&ids, &exact).unwrap(), vec![0xF0100]);

        // A legacy value whose *256 would overflow u32 must not alias.
        let legacy_alias = GpuSelector::from_specs(["0x1000000".to_string()]);
        assert!(select_gpu_ids(&ids, &legacy_alias).is_err());
        // Index selector still works.
        let index = GpuSelector::from_specs(["0".to_string()]);
        assert_eq!(select_gpu_ids(&ids, &index).unwrap(), vec![0xF0100]);
    }
}
