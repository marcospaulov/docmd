//! Optional selective OCR backend abstraction for `DocuMD`.
//!
//! OCR is disabled by default and isolated in this crate so standard conversions
//! never pull heavy model runtimes.

use std::path::Path;

use documd_core::{OcrEngine, OcrError, Page, PageNumber};

/// Placeholder OCR backend used when no concrete OCR runtime is configured.
#[derive(Debug, Default, Clone, Copy)]
pub struct DisabledOcrEngine;

impl OcrEngine for DisabledOcrEngine {
    fn backend_name(&self) -> &'static str {
        "disabled"
    }

    fn is_available(&self) -> bool {
        false
    }

    fn recognize_page(&self, _input: &Path, _page: PageNumber) -> Result<Page, OcrError> {
        Err(OcrError::NotEnabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_ocr_engine_returns_not_enabled() -> Result<(), Box<dyn std::error::Error>> {
        let engine = DisabledOcrEngine;
        let page = PageNumber::new(1)?;
        let result = engine.recognize_page(Path::new("scanned.pdf"), page);
        assert!(matches!(result, Err(OcrError::NotEnabled)));
        Ok(())
    }
}
