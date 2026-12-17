use crate::capture::CropRect;
use serde::Serialize;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct WatchConfig {
    pub rect: CropRect,
    pub model: String,
    pub agent_model: Option<String>,
    pub errors_only: bool,
    pub last_pixel_hash: u64,
    pub last_ocr_text: String,
    pub last_diagnosed_ocr: String,
}

#[derive(Default)]
pub struct WatcherState {
    pub active: Mutex<Option<WatchConfig>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchStatus {
    pub active: bool,
    pub width: u32,
    pub height: u32,
    pub model: String,
    pub errors_only: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchAlert {
    pub session_id: String,
    pub summary: String,
}

pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Normalizes OCR text for diff comparison by trimming lines and collapsing whitespace.
pub fn normalize_ocr_for_diff(text: &str) -> String {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Returns lines present in `next` that were not in `prev`, preserving order.
pub fn extract_diff_lines(prev: &str, next: &str) -> String {
    use std::collections::HashSet;
    let prev_lines: HashSet<String> = normalize_ocr_for_diff(prev)
        .lines()
        .map(str::to_string)
        .collect();
    next.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| {
            let norm = line.split_whitespace().collect::<Vec<_>>().join(" ");
            !prev_lines.contains(&norm)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Returns true if OCR text contains common compiler, runtime, or test-failure markers.
pub fn looks_like_error(ocr_text: &str) -> bool {
    let lower = ocr_text.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "error",
        "panic",
        "exception",
        "failed",
        "traceback",
        "fatal",
        "segfault",
        "syntaxerror",
        "typeerror",
        "referenceerror",
        "exit code",
        "status: 1",
    ];
    PATTERNS.iter().any(|p| lower.contains(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_error_patterns() {
        assert!(looks_like_error("error[E0308]: mismatched types"));
        assert!(looks_like_error("thread 'main' panicked at src/main.rs:10"));
        assert!(looks_like_error("Test result: FAILED. 1 failed"));
        assert!(!looks_like_error("Build succeeded in 1.24s"));
    }

    #[test]
    fn hashes_pixel_buffers_deterministically() {
        assert_eq!(hash_bytes(&[1, 2, 3, 4]), hash_bytes(&[1, 2, 3, 4]));
        assert_ne!(hash_bytes(&[1, 2, 3, 4]), hash_bytes(&[1, 2, 3, 5]));
    }

    #[test]
    fn normalizes_and_extracts_diff_lines() {
        let prev = "  Compiling nio-lens v0.4.0\n  Finished dev  \n";
        let next =
            "Compiling   nio-lens   v0.4.0\nerror[E0425]: cannot find value `x`\nFinished dev";
        assert_eq!(
            normalize_ocr_for_diff(prev),
            "Compiling nio-lens v0.4.0\nFinished dev"
        );
        assert_eq!(
            extract_diff_lines(prev, next),
            "error[E0425]: cannot find value `x`"
        );
    }
}
