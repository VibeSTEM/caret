//! Auto 线程档位使用与宿主 CPU 对应的内置基准预设，再由进程预算与用户覆盖裁剪。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use serde::Deserialize;
use std::num::NonZeroU32;
use std::sync::OnceLock;

/// 单次整篇排版在不同 CPU 架构上的默认自动线程上限。
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CpuThreadPreset {
    pub full_layout_workers: NonZeroU32,
}

const AMD: &str = include_str!("cpu_presets/amd.json");
const INTEL: &str = include_str!("cpu_presets/intel.json");
const APPLE: &str = include_str!("cpu_presets/apple.json");

/// 返回当前主机的内置 Auto 线程预设；实际执行时仍受进程可用额度约束。
pub fn cpu_thread_preset() -> &'static CpuThreadPreset {
    static PRESET: OnceLock<CpuThreadPreset> = OnceLock::new();
    PRESET.get_or_init(|| {
        let raw = match cpu_layout_profile() {
            "apple_silicon" => APPLE,
            "intel" => INTEL,
            _ => AMD,
        };
        serde_json::from_str(raw)
            .unwrap_or_else(|error| panic!("invalid built-in CPU thread preset: {error}"))
    })
}

fn select_cpu_profile(apple: bool, miri: bool, intel: bool, amd: bool) -> &'static str {
    if apple {
        "apple_silicon"
    } else if miri {
        "generic"
    } else if intel {
        "intel"
    } else if amd {
        "amd"
    } else {
        "generic"
    }
}

/// 返回 Auto 预设所使用的宿主类别；未知硬件使用 generic 默认档。
pub fn cpu_layout_profile() -> &'static str {
    let apple = cfg!(all(target_vendor = "apple", target_arch = "aarch64"));
    if apple || cfg!(miri) {
        return select_cpu_profile(apple, cfg!(miri), false, false);
    }
    select_cpu_profile(false, false, intel_cpu(), amd_cpu())
}

/// 进程内可用于整篇排版的逻辑 CPU 预算：`max(1, N - 1)`，为 GUI 线程保留至少 1 核；WASM 固定为 1。
pub fn process_layout_worker_budget() -> usize {
    #[cfg(target_arch = "wasm32")]
    {
        1
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1)
            .saturating_sub(1)
            .max(1)
    }
}

/// 解析最终生效的整篇排版工作线程数。
///
/// - `None`（Auto）：取宿主内置预设与进程总预算的较小值；
/// - `Some(n)`（自定义）：裁剪到 `1..=process_layout_worker_budget()`。
pub fn resolve_layout_workers(override_workers: Option<usize>) -> usize {
    let budget = process_layout_worker_budget();
    match override_workers {
        Some(requested) => requested.clamp(1, budget),
        None => (cpu_thread_preset().full_layout_workers.get() as usize).clamp(1, budget),
    }
}

#[cfg(target_arch = "x86")]
use std::arch::x86::__cpuid;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::__cpuid;

fn intel_cpu() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        let vendor = __cpuid(0);
        vendor.ebx.to_le_bytes() == *b"Genu"
            && vendor.edx.to_le_bytes() == *b"ineI"
            && vendor.ecx.to_le_bytes() == *b"ntel"
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}

fn amd_cpu() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        let vendor = __cpuid(0);
        vendor.ebx.to_le_bytes() == *b"Auth"
            && vendor.edx.to_le_bytes() == *b"enti"
            && vendor.ecx.to_le_bytes() == *b"cAMD"
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_profile_unknown_and_miri_use_generic() {
        assert_eq!(select_cpu_profile(false, false, false, false), "generic");
        assert_eq!(select_cpu_profile(false, true, true, true), "generic");
        assert_eq!(select_cpu_profile(false, false, false, true), "amd");
        assert_eq!(select_cpu_profile(false, false, true, false), "intel");
        assert_eq!(
            select_cpu_profile(true, true, false, false),
            "apple_silicon"
        );
    }

    #[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
    #[test]
    fn apple_silicon_uses_measured_auto_preset() {
        assert_eq!(cpu_thread_preset().full_layout_workers.get(), 4);
    }

    #[test]
    fn bundled_presets_deserialize_and_stay_within_reasonable_bounds()
    -> Result<(), serde_json::Error> {
        for raw in [AMD, INTEL, APPLE] {
            let preset: CpuThreadPreset = serde_json::from_str(raw)?;
            assert!((1..=8).contains(&preset.full_layout_workers.get()));
        }
        Ok(())
    }

    #[test]
    fn resolve_layout_workers_respects_budget_and_override_bounds() {
        let budget = process_layout_worker_budget();
        assert_eq!(resolve_layout_workers(Some(0)), 1);
        assert_eq!(resolve_layout_workers(Some(1)), 1);
        assert_eq!(resolve_layout_workers(Some(usize::MAX)), budget);
        let auto = resolve_layout_workers(None);
        assert!(auto >= 1 && auto <= budget);
    }
}
