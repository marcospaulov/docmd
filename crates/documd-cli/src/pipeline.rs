//! Feature-gated conversion pipeline factory for `documd-cli`.
//!
//! When built with default features, `documd-ocr` is not linked and [`NoOcrEngine`] is used.
//! When built with `--features ocr`, [`documd_ocr::TesseractOcrEngine`] is wired in so
//! `--ocr auto` and `--ocr force` invoke local selective OCR.

use documd_core::ConversionPipeline;
use documd_markdown::MarkdownFormatter;
use documd_pdf::PdfInspectorExtractor;

/// Active OCR engine type selected at compile time via Cargo feature flags.
#[cfg(feature = "ocr")]
pub type ActiveOcrEngine = documd_ocr::TesseractOcrEngine;

/// Active OCR engine type selected at compile time via Cargo feature flags.
#[cfg(not(feature = "ocr"))]
pub type ActiveOcrEngine = documd_core::NoOcrEngine;

/// Concrete conversion pipeline used by `documd-cli` subcommands.
pub type ActivePipeline =
    ConversionPipeline<PdfInspectorExtractor, MarkdownFormatter, ActiveOcrEngine>;

/// Builds the active conversion pipeline using the compile-time selected OCR backend.
#[cfg(feature = "ocr")]
pub fn build_pipeline() -> ActivePipeline {
    ConversionPipeline::with_ocr(
        PdfInspectorExtractor::new(),
        MarkdownFormatter::new(),
        documd_ocr::TesseractOcrEngine::from_env(),
    )
}

/// Builds the active conversion pipeline with OCR disabled.
#[cfg(not(feature = "ocr"))]
pub const fn build_pipeline() -> ActivePipeline {
    ConversionPipeline::new(PdfInspectorExtractor::new(), MarkdownFormatter::new())
}
