//! Replaceable PDF extraction engine adapters.
//!
//! Concrete engine adapters live in submodules here so engine-specific types
//! never leak into `documd-core` or `documd-markdown`.

pub mod pdf_inspector;

pub use pdf_inspector::PdfInspectorExtractor;
