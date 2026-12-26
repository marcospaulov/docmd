//! Engine-independent document domain model.

pub mod element;
pub mod metadata;
pub mod page;

use std::fmt;

use serde::{Deserialize, Serialize};

pub use element::{
    DocumentElement, ElementProvenance, Heading, HeadingLevel, Image, List, ListItem, ListKind,
    Paragraph, Table,
};
pub use metadata::DocumentMetadata;
pub use page::{BoundingBox, Page, PageNumber};

/// High-level classification of an entire PDF document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DocumentClassification {
    /// All non-empty pages have extractable native text.
    TextBased,
    /// Pages are image-based and require OCR to extract text.
    Scanned,
    /// Document contains both native-text pages and scanned pages.
    Mixed,
    /// Document has no pages or could not be classified.
    Unknown,
}

impl fmt::Display for DocumentClassification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TextBased => f.write_str("text-based"),
            Self::Scanned => f.write_str("scanned"),
            Self::Mixed => f.write_str("mixed"),
            Self::Unknown => f.write_str("unknown"),
        }
    }
}

/// Classification of an individual PDF page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageClassification {
    /// Page contains directly extractable native text.
    TextBased,
    /// Page appears scanned / image-based and needs OCR.
    Scanned,
    /// Page has no extractable text or image content.
    Empty,
}

impl fmt::Display for PageClassification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TextBased => f.write_str("text-based"),
            Self::Scanned => f.write_str("scanned"),
            Self::Empty => f.write_str("empty"),
        }
    }
}

/// Diagnostic warning attached to a specific page to avoid silent data loss.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageDiagnostic {
    /// 1-based PDF page number.
    pub page: PageNumber,
    /// Human-readable description of the issue.
    pub message: String,
}

/// Lightweight per-page summary produced by `inspect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageInspection {
    /// 1-based original PDF page number.
    pub number: PageNumber,
    /// Classification for this page.
    pub classification: PageClassification,
    /// Count of extracted characters on this page.
    pub char_count: usize,
    /// Whether this page requires OCR to extract readable text.
    pub needs_ocr: bool,
    /// Machine-readable reasons explaining why OCR is needed, when reported by the engine.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ocr_reasons: Vec<String>,
}

/// Result of inspecting a PDF prior to conversion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectionReport {
    /// Document metadata discovered during inspection.
    pub metadata: DocumentMetadata,
    /// Overall classification across all pages.
    pub classification: DocumentClassification,
    /// Name of the extraction engine that produced this report.
    pub engine: String,
    /// Total count of pages classified as text-based.
    pub text_pages: usize,
    /// Total count of pages classified as scanned.
    pub scanned_pages: usize,
    /// Total count of pages classified as empty.
    pub empty_pages: usize,
    /// Per-page inspection details.
    pub pages: Vec<PageInspection>,
}

/// Complete engine-independent representation of an extracted PDF document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// Document-level metadata.
    pub metadata: DocumentMetadata,
    /// Overall classification of the source PDF.
    pub classification: DocumentClassification,
    /// Ordered pages retaining original PDF page numbers.
    pub pages: Vec<Page>,
    /// Non-fatal diagnostics encountered during extraction (e.g. skipped scanned pages).
    pub diagnostics: Vec<PageDiagnostic>,
}

impl Document {
    /// Creates an empty document with the provided metadata and classification.
    pub fn new(metadata: DocumentMetadata, classification: DocumentClassification) -> Self {
        Self {
            metadata,
            classification,
            pages: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    /// Returns the number of pages stored in this document.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_roundtrips_via_serde_json() -> Result<(), Box<dyn std::error::Error>> {
        let page_one = PageNumber::new(1)?;
        let mut doc = Document::new(
            DocumentMetadata {
                title: Some("Edital Concurso".to_owned()),
                author: Some("Banca".to_owned()),
                page_count: 1,
                source_name: Some("edital.pdf".to_owned()),
            },
            DocumentClassification::TextBased,
        );
        doc.pages.push(Page {
            number: page_one,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::TextBased,
            elements: vec![
                DocumentElement::Heading(Heading {
                    level: HeadingLevel::H1,
                    text: "Disposicoes Preliminares".to_owned(),
                    provenance: ElementProvenance::new(page_one),
                }),
                DocumentElement::Paragraph(Paragraph {
                    text: "Conteudo do edital.".to_owned(),
                    provenance: ElementProvenance::new(page_one),
                }),
            ],
        });

        let json = serde_json::to_string(&doc)?;
        let decoded: Document = serde_json::from_str(&json)?;
        assert_eq!(decoded, doc);
        Ok(())
    }

    #[test]
    fn classifications_display_in_kebab_case() {
        assert_eq!(DocumentClassification::TextBased.to_string(), "text-based");
        assert_eq!(DocumentClassification::Scanned.to_string(), "scanned");
        assert_eq!(DocumentClassification::Mixed.to_string(), "mixed");
        assert_eq!(DocumentClassification::Unknown.to_string(), "unknown");
        assert_eq!(PageClassification::TextBased.to_string(), "text-based");
        assert_eq!(PageClassification::Scanned.to_string(), "scanned");
        assert_eq!(PageClassification::Empty.to_string(), "empty");
    }

    #[test]
    fn page_inspection_omits_empty_ocr_reasons_in_json() -> Result<(), Box<dyn std::error::Error>> {
        let page = PageInspection {
            number: PageNumber::new(1)?,
            classification: PageClassification::TextBased,
            char_count: 42,
            needs_ocr: false,
            ocr_reasons: Vec::new(),
        };
        let json = serde_json::to_string(&page)?;
        assert!(!json.contains("ocr_reasons"));
        let decoded: PageInspection = serde_json::from_str(&json)?;
        assert_eq!(decoded, page);
        Ok(())
    }
}
