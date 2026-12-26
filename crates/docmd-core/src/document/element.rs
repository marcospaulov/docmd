//! Structural document elements and element provenance.

use serde::{Deserialize, Serialize};

use crate::document::page::{BoundingBox, PageNumber};

/// Source traceability metadata attached to every document element.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ElementProvenance {
    /// 1-based page number in the original PDF.
    pub page: PageNumber,
    /// Optional bounding box when supplied by the extraction engine.
    pub bbox: Option<BoundingBox>,
    /// Optional font size in PDF points when supplied by the extraction engine.
    pub font_size: Option<f32>,
    /// Optional bold font indicator when supplied by the extraction engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_bold: Option<bool>,
    /// Optional italic font indicator when supplied by the extraction engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_italic: Option<bool>,
}

impl ElementProvenance {
    /// Creates provenance referencing an original page without positional metadata.
    pub const fn new(page: PageNumber) -> Self {
        Self {
            page,
            bbox: None,
            font_size: None,
            is_bold: None,
            is_italic: None,
        }
    }
}

/// Semantic heading level (`H1` through `H6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum HeadingLevel {
    /// Top-level heading (`#`).
    H1 = 1,
    /// Second-level heading (`##`).
    H2 = 2,
    /// Third-level heading (`###`).
    H3 = 3,
    /// Fourth-level heading (`####`).
    H4 = 4,
    /// Fifth-level heading (`#####`).
    H5 = 5,
    /// Sixth-level heading (`######`).
    H6 = 6,
}

impl HeadingLevel {
    /// Returns the numeric heading depth in `1..=6`.
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Section or document heading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Heading {
    /// Semantic heading depth.
    pub level: HeadingLevel,
    /// Heading text content.
    pub text: String,
    /// Original page and spatial provenance.
    pub provenance: ElementProvenance,
}

/// Body text paragraph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paragraph {
    /// Paragraph text content.
    pub text: String,
    /// Original page and spatial provenance.
    pub provenance: ElementProvenance,
}

/// List ordering style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ListKind {
    /// Bullet / unordered list.
    Unordered,
    /// Numbered / ordered list.
    Ordered,
}

/// Single entry inside a [`List`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListItem {
    /// Item text content.
    pub text: String,
    /// Zero-based nesting depth.
    pub depth: u8,
}

/// Ordered or unordered list block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct List {
    /// Ordered or unordered style.
    pub kind: ListKind,
    /// Items belonging to the list.
    pub items: Vec<ListItem>,
    /// Original page and spatial provenance.
    pub provenance: ElementProvenance,
}

/// Tabular block with optional header row and body rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Table {
    /// Column headers, if detected.
    pub headers: Vec<String>,
    /// Data rows.
    pub rows: Vec<Vec<String>>,
    /// Original page and spatial provenance.
    pub provenance: ElementProvenance,
}

/// Image reference extracted or noted on a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Image {
    /// Optional caption or alt text.
    pub alt_text: Option<String>,
    /// Original page and spatial provenance.
    pub provenance: ElementProvenance,
}

/// Engine-independent structural element inside a [`crate::Page`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum DocumentElement {
    /// Section heading.
    Heading(Heading),
    /// Text paragraph.
    Paragraph(Paragraph),
    /// Bullet or numbered list.
    List(List),
    /// Structured table.
    Table(Table),
    /// Image reference.
    Image(Image),
}

impl DocumentElement {
    /// Returns the provenance associated with this element.
    pub const fn provenance(&self) -> ElementProvenance {
        match self {
            Self::Heading(h) => h.provenance,
            Self::Paragraph(p) => p.provenance,
            Self::List(l) => l.provenance,
            Self::Table(t) => t.provenance,
            Self::Image(i) => i.provenance,
        }
    }
}
