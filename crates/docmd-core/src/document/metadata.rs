//! Document-level metadata extracted from a PDF.

use serde::{Deserialize, Serialize};

/// Descriptive metadata about a source PDF document.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentMetadata {
    /// Document title from PDF metadata or inferred from the document.
    pub title: Option<String>,
    /// Document author from PDF metadata, if present.
    pub author: Option<String>,
    /// Total number of pages in the source PDF.
    pub page_count: usize,
    /// Original file name (without parent directory path) when known.
    pub source_name: Option<String>,
}
