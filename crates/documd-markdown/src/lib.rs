//! Structural reconstruction, text normalization, and Markdown generation for `DocuMD`.

pub mod boilerplate;
pub mod formatter;
pub mod normalizer;
pub mod profile;
pub mod reading_order;
pub mod reconstructor;
pub mod table;

pub use boilerplate::{
    BoilerplatePattern, BoilerplateReport, BoilerplateZone, MatchReason, detect_headers_footers,
    strip_headers_footers,
};
pub use formatter::MarkdownFormatter;
pub use normalizer::{join_wrapped_lines, normalize_inline_text, normalize_text};
pub use profile::apply_profile;
pub use reading_order::{
    ColumnBand, LayoutRegion, MultiColumnRegion, TextLine, VisualRow, order_columns_reading_order,
    segment_page_layout,
};
pub use reconstructor::reconstruct_document;
pub use table::try_reconstruct_table;
