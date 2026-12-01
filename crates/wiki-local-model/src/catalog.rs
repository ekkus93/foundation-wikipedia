//! The on-device chat models the apps offer (ADR 0011), pinned in the app.
//!
//! Each entry names one exact file: its download URL at a fixed repository
//! commit, its size and SHA-256. The file is trusted only because its bytes
//! match these values, never because of where it came from, and only files
//! tested against the apps' own llama.cpp build (`third_party/llama-cpp-sys-2`)
//! are listed. Adding or changing a model is a code change with its own
//! measurement.

/// How a model expects a conversation to be written out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptFormat {
    /// ChatML (`<|im_start|>role ... <|im_end|>`), with Qwen's empty
    /// `<think>` block so the model answers without a reasoning phase.
    ChatMlNoThinking,
}

/// One downloadable model file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSpec {
    /// Stable identifier used in storage and settings.
    pub id: &'static str,
    /// Name shown to the user.
    pub name: &'static str,
    /// The only URL it is downloaded from.
    pub url: &'static str,
    /// Where the file comes from, for the About and licence screens.
    pub source: &'static str,
    /// Exact size in bytes.
    pub bytes: u64,
    /// Lowercase hex SHA-256 of the exact file.
    pub sha256: &'static str,
    /// SPDX licence of the model weights.
    pub license: &'static str,
    pub license_url: &'static str,
    /// Least total memory the phone must report (ADR 0011 thresholds).
    pub min_total_ram: u64,
    /// Least memory that must be available when the model is loaded.
    pub min_available_ram: u64,
    /// Context the apps run it with.
    pub context_tokens: u32,
    pub prompt_format: PromptFormat,
    /// The model offered first; the others are optional upgrades.
    pub default: bool,
}

const GIB: u64 = 1024 * 1024 * 1024;

/// Android reports less than the RAM a phone is sold with (the kernel and
/// firmware keep some): a "6 GB" phone such as the Galaxy A54 reports about
/// 5.3 GiB, an "8 GB" phone about 7.2 GiB.
pub const SIX_GB_CLASS: u64 = 5 * GIB;
pub const EIGHT_GB_CLASS: u64 = 7 * GIB;

/// Qwen3.5-0.8B, Q4_0: the default on-device model.
pub const QWEN35_0_8B: ModelSpec = ModelSpec {
    id: "qwen3.5-0.8b-q4_0",
    name: "Qwen3.5 0.8B",
    url: "https://huggingface.co/ggml-org/Qwen3.5-0.8B-GGUF/resolve/1c0b5292de5ccd62235595d1557c0d70d46c3d9d/Qwen3.5-0.8B-Q4_0.gguf",
    source: "ggml-org/Qwen3.5-0.8B-GGUF @ 1c0b5292 (Qwen3.5-0.8B by the Qwen team)",
    bytes: 563_036_064,
    sha256: "57d1997790d1744fba5b40a7317df71ea5e2acee28c47e78f0cce39c0703f8cf",
    license: "Apache-2.0",
    license_url: "https://www.apache.org/licenses/LICENSE-2.0",
    min_total_ram: SIX_GB_CLASS,
    min_available_ram: GIB,
    context_tokens: 4096,
    prompt_format: PromptFormat::ChatMlNoThinking,
    default: true,
};

/// Qwen3.5-2B, Q4_0: better answers, slower; 8 GB phones only.
pub const QWEN35_2B: ModelSpec = ModelSpec {
    id: "qwen3.5-2b-q4_0",
    name: "Qwen3.5 2B",
    url: "https://huggingface.co/unsloth/Qwen3.5-2B-GGUF/resolve/f6d5376be1edb4d416d56da11e5397a961aca8ae/Qwen3.5-2B-Q4_0.gguf",
    source: "unsloth/Qwen3.5-2B-GGUF @ f6d5376b (Qwen3.5-2B by the Qwen team)",
    bytes: 1_214_873_856,
    sha256: "cd70221bebaee0503e0f6717e174250cd7825aa88438b3aabec9ad55731d9bb1",
    license: "Apache-2.0",
    license_url: "https://www.apache.org/licenses/LICENSE-2.0",
    min_total_ram: EIGHT_GB_CLASS,
    min_available_ram: 2 * GIB,
    context_tokens: 4096,
    prompt_format: PromptFormat::ChatMlNoThinking,
    default: false,
};

/// Every model the apps offer, default first.
pub const MODELS: &[ModelSpec] = &[QWEN35_0_8B, QWEN35_2B];

/// The listed model with this identifier.
pub fn find(id: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().find(|spec| spec.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_model_is_pinned_to_one_exact_file() {
        assert_eq!(MODELS.iter().filter(|spec| spec.default).count(), 1);
        assert!(MODELS[0].default);
        for spec in MODELS {
            assert_eq!(find(spec.id), Some(spec));
            assert!(spec.url.starts_with("https://huggingface.co/"));
            // A fixed 40-hex commit, never a branch that can move.
            let commit = spec.url.split("/resolve/").nth(1).unwrap();
            let commit = commit.split('/').next().unwrap();
            assert_eq!(commit.len(), 40);
            assert!(commit.bytes().all(|b| b.is_ascii_hexdigit()));
            assert_eq!(spec.sha256.len(), 64);
            assert!(spec
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
            assert!(spec.bytes > 0);
            assert!(spec
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b)));
        }
        assert_eq!(find("qwen3.5-9b"), None);
    }
}
