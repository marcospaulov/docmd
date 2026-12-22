//! Engine-independent traits for PDF extraction, optional OCR, and Markdown rendering.

use std::path::Path;

use crate::config::ConversionConfig;
use crate::document::{Document, InspectionReport, Page, PageNumber};
use crate::error::{ExtractionError, OcrError, RenderError};

/// Contract implemented by replaceable PDF extraction backends (e.g. `pdf-inspector`, `pdfmd`).
pub trait PdfExtractor {
    /// Returns the stable identifier of the underlying engine (e.g. `"pdf-inspector"`).
    fn engine_name(&self) -> &'static str;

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

    /// Performs OCR on a specific 1-based page of a PDF file.
    ///
    /// # Errors
    ///
    /// Returns an [`OcrError`] if OCR is unavailable or fails on the page.
    fn recognize_page(&self, input: &Path, page: PageNumber) -> Result<Page, OcrError>;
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
