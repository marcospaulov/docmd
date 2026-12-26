//! Feature-gated conversion pipeline factory for `docmd-cli`.
//!
//! When built with default features, `docmd-ocr` is not linked and [`NoOcrEngine`] is used.
//! When built with `--features ocr`, [`docmd_ocr::TesseractOcrEngine`] is wired in so
//! `--ocr auto` and `--ocr force` invoke local selective OCR.

use docmd_core::ConversionPipeline;
use docmd_markdown::MarkdownFormatter;
use docmd_pdf::PdfInspectorExtractor;

/// Active OCR engine type selected at compile time via Cargo feature flags.
#[cfg(feature = "ocr")]
pub type ActiveOcrEngine = docmd_ocr::TesseractOcrEngine;

/// Active OCR engine type selected at compile time via Cargo feature flags.
#[cfg(not(feature = "ocr"))]
pub type ActiveOcrEngine = docmd_core::NoOcrEngine;

/// Concrete conversion pipeline used by `docmd-cli` subcommands.
pub type ActivePipeline =
    ConversionPipeline<PdfInspectorExtractor, MarkdownFormatter, ActiveOcrEngine>;

/// Builds the active conversion pipeline using the compile-time selected OCR backend.
#[cfg(feature = "ocr")]
pub fn build_pipeline() -> ActivePipeline {
    ConversionPipeline::with_ocr(
        PdfInspectorExtractor::new(),
        MarkdownFormatter::new(),
        docmd_ocr::TesseractOcrEngine::from_env(),
    )
}

/// Builds the active conversion pipeline with OCR disabled.
#[cfg(not(feature = "ocr"))]
pub const fn build_pipeline() -> ActivePipeline {
    ConversionPipeline::new(PdfInspectorExtractor::new(), MarkdownFormatter::new())
}
