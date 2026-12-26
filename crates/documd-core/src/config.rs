//! Conversion configuration types shared across `DocuMD` crates.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Markdown output profile controlling normalization and noise filtering aggressiveness.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputProfile {
    /// Preserve meaningful content and document structure faithfully.
    #[default]
    Standard,
    /// Normalize structure and remove high-confidence repeated noise for AI consumption.
    AiReady,
    /// Produce a concise representation without discarding substantive information.
    Compact,
}

impl fmt::Display for OutputProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Standard => f.write_str("standard"),
            Self::AiReady => f.write_str("ai-ready"),
            Self::Compact => f.write_str("compact"),
        }
    }
}

/// Policy controlling whether and when OCR is invoked.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OcrMode {
    /// Never invoke OCR (default).
    #[default]
    Off,
    /// Invoke OCR selectively only on pages classified as scanned.
    Auto,
    /// Run OCR on all pages regardless of text-layer availability.
    Force,
}

impl fmt::Display for OcrMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off => f.write_str("off"),
            Self::Auto => f.write_str("auto"),
            Self::Force => f.write_str("force"),
        }
    }
}

/// Configuration controlling a single document conversion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversionConfig {
    /// Target Markdown profile.
    pub profile: OutputProfile,
    /// Selective OCR policy.
    pub ocr: OcrMode,
    /// Optional OCR language code(s) passed to the OCR backend (e.g. `"eng"`, `"por+eng"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocr_lang: Option<String>,
    /// Whether to include YAML frontmatter metadata at the top of the Markdown document.
    pub include_frontmatter: bool,
    /// Whether to emit `<!-- Page: N -->` markers referencing original PDF pages.
    pub include_page_markers: bool,
    /// Whether replacing an existing output file is permitted.
    pub overwrite: bool,
}

impl Default for ConversionConfig {
    fn default() -> Self {
        Self {
            profile: OutputProfile::Standard,
            ocr: OcrMode::Off,
            ocr_lang: None,
            include_frontmatter: true,
            include_page_markers: true,
            overwrite: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_uses_standard_profile_and_ocr_off() {
        let config = ConversionConfig::default();
        assert_eq!(config.profile, OutputProfile::Standard);
        assert_eq!(config.ocr, OcrMode::Off);
        assert!(config.include_frontmatter);
        assert!(config.include_page_markers);
        assert!(!config.overwrite);
    }

    #[test]
    fn profile_and_ocr_display_kebab_case() {
        assert_eq!(OutputProfile::Standard.to_string(), "standard");
        assert_eq!(OutputProfile::AiReady.to_string(), "ai-ready");
        assert_eq!(OutputProfile::Compact.to_string(), "compact");
        assert_eq!(OcrMode::Off.to_string(), "off");
        assert_eq!(OcrMode::Auto.to_string(), "auto");
        assert_eq!(OcrMode::Force.to_string(), "force");
    }
}
