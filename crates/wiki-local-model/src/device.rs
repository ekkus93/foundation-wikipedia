//! Which phones may run an on-device model (ADR 0011 qualified-device
//! thresholds). The app reports memory and storage; the CPU is checked here.

use crate::catalog::ModelSpec;

/// What the app knows about the phone right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceFacts {
    /// The app runs as arm64-v8a.
    pub arm64: bool,
    /// The CPU has the ARMv8.2 dot-product instructions.
    pub dot_product: bool,
    /// Total memory the system reports, in bytes.
    pub total_ram: u64,
    /// Memory available now, in bytes.
    pub available_ram: u64,
    /// Free space where models are stored, in bytes.
    pub free_storage: u64,
    /// The phone is throttling hard to cool down (Android thermal status
    /// "severe" or worse): an answer would crawl and heat it further.
    pub too_hot: bool,
}

/// Android's `PowerManager.THERMAL_STATUS_SEVERE`: from here on the
/// platform throttles heavily, so on-device answers wait (LOCAL-003).
pub const ANDROID_THERMAL_SEVERE: u32 = 3;

impl DeviceFacts {
    /// The CPU facts of the device this code runs on, with the memory,
    /// storage and temperature the app measured.
    pub fn this_device(
        total_ram: u64,
        available_ram: u64,
        free_storage: u64,
        too_hot: bool,
    ) -> Self {
        Self {
            arm64: cfg!(target_arch = "aarch64"),
            dot_product: cpu_has_dot_product(),
            total_ram,
            available_ram,
            free_storage,
            too_hot,
        }
    }
}

#[cfg(target_arch = "aarch64")]
fn cpu_has_dot_product() -> bool {
    std::arch::is_aarch64_feature_detected!("dotprod")
}

#[cfg(not(target_arch = "aarch64"))]
fn cpu_has_dot_product() -> bool {
    false
}

/// Why a model cannot be used on this phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unqualified {
    /// Not an arm64 phone.
    NotArm64,
    /// No ARMv8.2 dot-product instructions: answers would take far too long.
    NoDotProduct,
    /// The phone has less memory than the model needs.
    TooLittleMemory { needed: u64 },
    /// Not enough memory is free right now to load the model.
    TooLittleFreeMemory { needed: u64 },
    /// Not enough free storage to download it.
    TooLittleStorage { needed: u64 },
    /// The phone is too hot to answer now; it can once it cools down.
    TooHot,
}

/// Free storage needed to download `spec` with `already` bytes of it on
/// disk: the rest of the file plus 10%.
pub fn storage_needed(spec: &ModelSpec, already: u64) -> u64 {
    let rest = spec.bytes.saturating_sub(already);
    rest.saturating_add(spec.bytes / 10)
}

fn phone_problems(spec: &ModelSpec, facts: &DeviceFacts) -> Vec<Unqualified> {
    let mut problems = Vec::new();
    if !facts.arm64 {
        problems.push(Unqualified::NotArm64);
    } else if !facts.dot_product {
        problems.push(Unqualified::NoDotProduct);
    }
    if facts.total_ram < spec.min_total_ram {
        problems.push(Unqualified::TooLittleMemory {
            needed: spec.min_total_ram,
        });
    }
    problems
}

/// Whether `spec` may be downloaded: the phone qualifies and has the
/// storage. `already` is how much of it is downloaded.
pub fn check_download(spec: &ModelSpec, facts: &DeviceFacts, already: u64) -> Vec<Unqualified> {
    let mut problems = phone_problems(spec, facts);
    let needed = storage_needed(spec, already);
    if facts.free_storage < needed {
        problems.push(Unqualified::TooLittleStorage { needed });
    }
    problems
}

/// Whether `spec` may be loaded now: the phone qualifies, enough memory
/// is free and it is not too hot.
pub fn check_load(spec: &ModelSpec, facts: &DeviceFacts) -> Vec<Unqualified> {
    let mut problems = phone_problems(spec, facts);
    if facts.available_ram < spec.min_available_ram {
        problems.push(Unqualified::TooLittleFreeMemory {
            needed: spec.min_available_ram,
        });
    }
    problems.extend(check_answer(facts));
    problems
}

/// Whether an already loaded model may answer now: not while the phone is
/// too hot.
pub fn check_answer(facts: &DeviceFacts) -> Option<Unqualified> {
    facts.too_hot.then_some(Unqualified::TooHot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{QWEN35_0_8B, QWEN35_2B};

    const GIB: u64 = 1024 * 1024 * 1024;

    /// The owner's Galaxy A54 as Android reports it.
    fn a54() -> DeviceFacts {
        DeviceFacts {
            arm64: true,
            dot_product: true,
            total_ram: 5_600_000_000,
            available_ram: 2 * GIB,
            free_storage: 20 * GIB,
            too_hot: false,
        }
    }

    #[test]
    fn the_a54_qualifies_for_the_default_model_but_not_the_2b() {
        assert!(check_download(&QWEN35_0_8B, &a54(), 0).is_empty());
        assert!(check_load(&QWEN35_0_8B, &a54()).is_empty());
        assert_eq!(
            check_download(&QWEN35_2B, &a54(), 0),
            vec![Unqualified::TooLittleMemory {
                needed: QWEN35_2B.min_total_ram
            }]
        );
    }

    #[test]
    fn a_phone_without_dot_product_or_arm64_is_refused() {
        let old = DeviceFacts {
            dot_product: false,
            ..a54()
        };
        assert_eq!(
            check_download(&QWEN35_0_8B, &old, 0),
            vec![Unqualified::NoDotProduct]
        );
        let emulator = DeviceFacts {
            arm64: false,
            dot_product: false,
            ..a54()
        };
        assert_eq!(
            check_load(&QWEN35_0_8B, &emulator),
            vec![Unqualified::NotArm64]
        );
    }

    #[test]
    fn storage_counts_what_is_already_downloaded_plus_ten_percent() {
        let spec = &QWEN35_0_8B;
        assert_eq!(storage_needed(spec, 0), spec.bytes + spec.bytes / 10);
        assert_eq!(storage_needed(spec, spec.bytes), spec.bytes / 10);
        let tight = DeviceFacts {
            free_storage: spec.bytes,
            ..a54()
        };
        assert_eq!(
            check_download(spec, &tight, 0),
            vec![Unqualified::TooLittleStorage {
                needed: spec.bytes + spec.bytes / 10
            }]
        );
        assert!(check_download(spec, &tight, spec.bytes / 2).is_empty());
    }

    #[test]
    fn a_hot_phone_waits_but_keeps_its_model() {
        let hot = DeviceFacts {
            too_hot: true,
            ..a54()
        };
        assert!(check_download(&QWEN35_0_8B, &hot, 0).is_empty());
        assert_eq!(check_load(&QWEN35_0_8B, &hot), vec![Unqualified::TooHot]);
        assert_eq!(check_answer(&hot), Some(Unqualified::TooHot));
        assert_eq!(check_answer(&a54()), None);
    }

    #[test]
    fn loading_needs_free_memory_now() {
        let busy = DeviceFacts {
            available_ram: GIB / 2,
            ..a54()
        };
        assert!(check_download(&QWEN35_0_8B, &busy, 0).is_empty());
        assert_eq!(
            check_load(&QWEN35_0_8B, &busy),
            vec![Unqualified::TooLittleFreeMemory { needed: GIB }]
        );
    }
}
