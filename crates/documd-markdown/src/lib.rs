//! Structural reconstruction, text normalization, and Markdown generation for `DocuMD`.

pub mod formatter;
pub mod normalizer;

pub use formatter::MarkdownFormatter;
pub use normalizer::normalize_text;
