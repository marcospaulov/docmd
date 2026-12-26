//! Engine-independent traits for PDF extraction, optional OCR, and Markdown rendering.

use std::path::Path;

use crate::config::ConversionConfig;
use crate::document::{Document, InspectionReport, Page, PageNumber};
use crate::error::{ExtractionError, OcrError, RenderError};

/// Contract implemented by replaceable PDF extraction backends (e.g. `pdf-inspector`, `pdfmd`).
pub trait PdfExtractor {
    /// Returns the stable identifier of the underlying engine (e.g. `"pdf-inspector"`).
    fn engine_name(&self) -> &'static str;

    /// Returns the version identifier of the extraction engine/adapter used for cache keys.
    fn engine_version(&self) -> &'static str {
        "unknown"
    }

    /// Inspects a PDF file and classifies its pages without running full conversion or OCR.
    ///
    /// # Errors
    ///
    /// Returns an [`ExtractionError`] if the PDF cannot be opened or inspected.
    fn inspect(&self, input: &Path) -> Result<InspectionReport, ExtractionError>;

    /// Extracts pages, elements, and metadata from a PDF file into the core domain model.
    ///
    /// # Errors
    ///
    /// Returns an [`ExtractionError`] if the PDF cannot be read or parsed.
    fn extract(&self, input: &Path) -> Result<Document, ExtractionError>;
}

/// Contract implemented by optional OCR backends.
pub trait OcrEngine {
    /// Returns the stable identifier of the OCR backend.
    fn backend_name(&self) -> &'static str;

    /// Returns `true` when this backend is enabled and capable of performing OCR.
    fn is_available(&self) -> bool {
        true
    }

    /// Optional upper bound on safe concurrent page/document OCR calls for this backend.
    ///
    /// `None` means no backend-specific limit beyond the caller's worker pool.
    fn max_concurrency(&self) -> Option<usize> {
        None
    }

    /// Performs OCR on a specific 1-based page of a PDF file using the backend's default language.
    ///
    /// # Errors
    ///
    /// Returns an [`OcrError`] if OCR is unavailable or fails on the page.
    fn recognize_page(&self, input: &Path, page: PageNumber) -> Result<Page, OcrError>;

    /// Performs OCR on a specific 1-based page with an optional language override (e.g. `"por+eng"`).
    ///
    /// Backends that do not support per-call language selection inherit this default delegation.
    ///
    /// # Errors
    ///
    /// Returns an [`OcrError`] if OCR is unavailable or fails on the page.
    fn recognize_page_with_lang(
        &self,
        input: &Path,
        page: PageNumber,
        _lang: Option<&str>,
    ) -> Result<Page, OcrError> {
        self.recognize_page(input, page)
    }
}

/// Default no-op OCR backend used when OCR is disabled or not compiled in.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoOcrEngine;

impl OcrEngine for NoOcrEngine {
    fn backend_name(&self) -> &'static str {
        "none"
    }

    fn is_available(&self) -> bool {
        false
    }

    fn recognize_page(&self, _input: &Path, _page: PageNumber) -> Result<Page, OcrError> {
        Err(OcrError::NotEnabled)
    }
}

/// Contract implemented by Markdown transformation and rendering layers.
pub trait DocumentRenderer {
    /// Renders an extracted [`Document`] into Markdown according to `config`.
    ///
    /// # Errors
    ///
    /// Returns a [`RenderError`] if formatting fails.
    fn render(&self, document: &Document, config: &ConversionConfig)
    -> Result<String, RenderError>;
}
