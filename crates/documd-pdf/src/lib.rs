//! PDF validation, classification, and replaceable extraction engine adapters.

pub mod adapter;
pub mod classifier;
pub mod validation;

pub use adapter::PdfInspectorExtractor;
pub use classifier::classify_document;
pub use validation::validate_pdf_input;
