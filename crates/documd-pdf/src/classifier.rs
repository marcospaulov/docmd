//! Document-level classification from per-page classifications.

use documd_core::{DocumentClassification, PageClassification};

/// Computes the overall [`DocumentClassification`] from individual page classifications.
pub fn classify_document(pages: &[PageClassification]) -> DocumentClassification {
    let mut has_text = false;
    let mut has_scanned = false;

    for page in pages {
        match page {
            PageClassification::TextBased => has_text = true,
            PageClassification::Scanned => has_scanned = true,
            PageClassification::Empty => {}
        }
    }

    match (has_text, has_scanned) {
        (true, false) => DocumentClassification::TextBased,
        (false, true) => DocumentClassification::Scanned,
        (true, true) => DocumentClassification::Mixed,
        (false, false) => DocumentClassification::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_all_text_pages_as_text_based() {
        let pages = [
            PageClassification::TextBased,
            PageClassification::Empty,
            PageClassification::TextBased,
        ];
        assert_eq!(classify_document(&pages), DocumentClassification::TextBased);
    }

    #[test]
    fn classifies_scanned_only_as_scanned() {
        let pages = [PageClassification::Scanned, PageClassification::Scanned];
        assert_eq!(classify_document(&pages), DocumentClassification::Scanned);
    }

    #[test]
    fn classifies_text_and_scanned_as_mixed() {
        let pages = [PageClassification::TextBased, PageClassification::Scanned];
        assert_eq!(classify_document(&pages), DocumentClassification::Mixed);
    }

    #[test]
    fn classifies_empty_slice_as_unknown() {
        assert_eq!(classify_document(&[]), DocumentClassification::Unknown);
    }
}
