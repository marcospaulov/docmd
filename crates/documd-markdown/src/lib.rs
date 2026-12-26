//! Structural reconstruction, text normalization, and Markdown generation for `DocuMD`.

pub mod boilerplate;
pub mod formatter;
pub mod normalizer;
pub mod profile;
pub mod reconstructor;

pub use boilerplate::{
    BoilerplatePattern, BoilerplateReport, BoilerplateZone, MatchReason, detect_headers_footers,
    strip_headers_footers,
};
pub use formatter::MarkdownFormatter;
pub use normalizer::{join_wrapped_lines, normalize_inline_text, normalize_text};
pub use profile::apply_profile;
pub use reconstructor::reconstruct_document;
