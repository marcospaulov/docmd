//! Structural reconstruction, text normalization, and Markdown generation for `DocuMD`.

pub mod formatter;
pub mod normalizer;
pub mod profile;
pub mod reconstructor;

pub use formatter::MarkdownFormatter;
pub use normalizer::{join_wrapped_lines, normalize_inline_text, normalize_text};
pub use profile::apply_profile;
pub use reconstructor::reconstruct_document;
