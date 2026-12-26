//! `pdf-inspector` extraction engine adapter implementing [`documd_core::PdfExtractor`].
//!
//! All `pdf_inspector` types remain private to this module so downstream crates
//! depend exclusively on `documd_core` domain models.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use documd_core::{
    BoundingBox, Document, DocumentElement, DocumentMetadata, ElementProvenance, ExtractionError,
    Image, InspectionReport, Page, PageClassification, PageDiagnostic, PageInspection, PageNumber,
    Paragraph, PdfExtractor,
};
use pdf_inspector::types::{ItemType, TextItem};
use pdf_inspector::{
    DetectionConfig, OCR_REASON_NO_TEXT, OCR_REASON_SCANNED, PdfError, PdfOptions,
    PdfProcessResult, PdfType, ProcessMode, ScanStrategy,
};
use tracing::debug;

use crate::classifier::classify_document;

const ENGINE_NAME: &str = "pdf-inspector";
const ENGINE_VERSION: &str = "1.27";

/// PDF extraction and inspection adapter backed by `pdf-inspector`.
#[derive(Debug, Default, Clone, Copy)]
pub struct PdfInspectorExtractor;

impl PdfInspectorExtractor {
    /// Creates a new [`PdfInspectorExtractor`].
    pub const fn new() -> Self {
        Self
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct PageStats {
    char_count: usize,
    has_image: bool,
}

impl PdfExtractor for PdfInspectorExtractor {
    fn engine_name(&self) -> &'static str {
        ENGINE_NAME
    }

    fn engine_version(&self) -> &'static str {
        ENGINE_VERSION
    }

    fn inspect(&self, input: &Path) -> Result<InspectionReport, ExtractionError> {
        let bytes = read_pdf_bytes(input)?;
        let analysis = analyze_pdf(input, &bytes)?;

        let metadata = build_metadata(input, &analysis);
        let ocr_pages: HashSet<u32> = analysis.pages_needing_ocr.iter().copied().collect();
        let mut ocr_reasons = build_ocr_reasons_map(analysis.ocr_reasons_by_page);

        let page_count_usize = usize::try_from(analysis.page_count).unwrap_or(0);
        let all_pages_scanned = is_fully_scanned(
            analysis.pdf_type,
            analysis.page_count,
            &ocr_pages,
            &ocr_reasons,
        );
        let stats_by_page = if all_pages_scanned {
            vec![
                PageStats {
                    char_count: 0,
                    has_image: true,
                };
                page_count_usize
            ]
        } else {
            let items = extract_positioned_items(input, &bytes)?;
            collect_page_stats(&items, page_count_usize)
        };

        let mut pages = Vec::with_capacity(page_count_usize);
        let mut page_classifications = Vec::with_capacity(page_count_usize);
        let mut text_pages = 0_usize;
        let mut scanned_pages = 0_usize;
        let mut empty_pages = 0_usize;

        for raw_page in 1..=analysis.page_count {
            let number = page_number_from_u32(raw_page)?;
            let page_idx = usize::try_from(raw_page - 1).unwrap_or(usize::MAX);
            let stats = stats_by_page.get(page_idx).copied().unwrap_or_default();
            let flagged_for_ocr = ocr_pages.contains(&raw_page);
            let mut reasons = ocr_reasons.remove(&raw_page).unwrap_or_default();

            let (classification, needs_ocr) =
                classify_page(stats.char_count, stats.has_image, flagged_for_ocr, &reasons);
            if !needs_ocr {
                reasons.clear();
            }

            match classification {
                PageClassification::TextBased => text_pages += 1,
                PageClassification::Scanned => scanned_pages += 1,
                PageClassification::Empty => empty_pages += 1,
            }

            page_classifications.push(classification);
            pages.push(PageInspection {
                number,
                classification,
                char_count: stats.char_count,
                needs_ocr,
                ocr_reasons: reasons,
            });
        }

        let classification = classify_document(&page_classifications);
        debug!(
            path = %input.display(),
            engine = ENGINE_NAME,
            pages = analysis.page_count,
            %classification,
            text_pages,
            scanned_pages,
            empty_pages,
            "PDF inspection completed"
        );

        Ok(InspectionReport {
            metadata,
            classification,
            engine: ENGINE_NAME.to_owned(),
            text_pages,
            scanned_pages,
            empty_pages,
            pages,
        })
    }

    fn extract(&self, input: &Path) -> Result<Document, ExtractionError> {
        let bytes = read_pdf_bytes(input)?;
        let analysis = analyze_pdf(input, &bytes)?;
        let items = extract_positioned_items(input, &bytes)?;

        let metadata = build_metadata(input, &analysis);
        let ocr_pages: HashSet<u32> = analysis.pages_needing_ocr.iter().copied().collect();
        let mut ocr_reasons = build_ocr_reasons_map(analysis.ocr_reasons_by_page);
        let has_encoding_issues =
            analysis.has_encoding_issues || detect_item_encoding_issues(&items);

        let page_count_usize = usize::try_from(analysis.page_count).unwrap_or(0);
        let mut items_by_page = group_items_by_page(items, page_count_usize);

        let mut pages = Vec::with_capacity(page_count_usize);
        let mut page_classifications = Vec::with_capacity(page_count_usize);
        let mut diagnostics = Vec::new();

        for raw_page in 1..=analysis.page_count {
            let number = page_number_from_u32(raw_page)?;
            let page_idx = usize::try_from(raw_page - 1).unwrap_or(usize::MAX);
            let page_items = items_by_page
                .get_mut(page_idx)
                .map(std::mem::take)
                .unwrap_or_default();
            let stats = compute_stats(&page_items);
            let (width, height) = estimate_page_bounds(&page_items);
            let flagged_for_ocr = ocr_pages.contains(&raw_page);
            let reasons = ocr_reasons.remove(&raw_page).unwrap_or_default();

            let (classification, needs_ocr) =
                classify_page(stats.char_count, stats.has_image, flagged_for_ocr, &reasons);

            if needs_ocr {
                diagnostics.push(PageDiagnostic {
                    page: number,
                    message: format_ocr_diagnostic(&reasons),
                });
            }

            let elements = page_items
                .iter()
                .filter_map(|item| item_to_element(number, item))
                .collect();

            page_classifications.push(classification);
            pages.push(Page {
                number,
                width,
                height,
                classification,
                elements,
            });
        }

        if has_encoding_issues
            && analysis.page_count > 0
            && let Ok(first_page) = PageNumber::new(1)
        {
            diagnostics.push(PageDiagnostic {
                page: first_page,
                message: "PDF font encoding issues detected; verify extracted text or enable OCR"
                    .to_owned(),
            });
        }

        let classification = classify_document(&page_classifications);
        debug!(
            path = %input.display(),
            engine = ENGINE_NAME,
            pages = pages.len(),
            diagnostics = diagnostics.len(),
            %classification,
            "PDF extraction completed"
        );

        let mut document = Document::new(metadata, classification);
        document.pages = pages;
        document.diagnostics = diagnostics;
        Ok(document)
    }
}

fn read_pdf_bytes(input: &Path) -> Result<Vec<u8>, ExtractionError> {
    std::fs::read(input).map_err(|err| ExtractionError::ReadFailed {
        path: input.to_path_buf(),
        message: err.to_string(),
    })
}

fn analyze_pdf(input: &Path, bytes: &[u8]) -> Result<PdfProcessResult, ExtractionError> {
    // Use `DetectOnly` with full-document scanning so we obtain metadata and per-page OCR
    // diagnostics cheaply without paying for pdf-inspector's redundant text/layout pass before
    // `extract_text_with_positions_mem`.
    let detection = DetectionConfig {
        strategy: ScanStrategy::Full,
        ..DetectionConfig::default()
    };
    let options = PdfOptions::new()
        .mode(ProcessMode::DetectOnly)
        .detection(detection);

    pdf_inspector::process_pdf_mem_with_options(bytes, options)
        .map_err(|err| map_pdf_error(input, err))
}

fn is_fully_scanned(
    pdf_type: PdfType,
    page_count: u32,
    ocr_pages: &HashSet<u32>,
    ocr_reasons: &HashMap<u32, Vec<String>>,
) -> bool {
    if !matches!(pdf_type, PdfType::Scanned | PdfType::ImageBased) || page_count == 0 {
        return false;
    }

    (1..=page_count).all(|page| {
        ocr_pages.contains(&page)
            && ocr_reasons
                .get(&page)
                .is_some_and(|reasons| reasons.iter().any(|r| r == OCR_REASON_SCANNED))
    })
}

fn detect_item_encoding_issues(items: &[TextItem]) -> bool {
    has_encoding_issues_in_text(
        items
            .iter()
            .filter(|item| !matches!(item.item_type, ItemType::Image))
            .map(|item| item.text.as_str()),
    )
}

fn has_encoding_issues_in_text<'a>(texts: impl Iterator<Item = &'a str>) -> bool {
    let mut total_chars = 0_usize;
    let mut suspect_chars = 0_usize;

    for text in texts {
        for ch in text.chars() {
            if ch == '\u{FFFD}' {
                return true;
            }
            if !ch.is_whitespace() {
                total_chars += 1;
                if ch.is_control() {
                    suspect_chars += 1;
                }
            }
        }
    }

    total_chars >= 20 && suspect_chars * 20 >= total_chars
}

fn extract_positioned_items(input: &Path, bytes: &[u8]) -> Result<Vec<TextItem>, ExtractionError> {
    pdf_inspector::extract_text_with_positions_mem(bytes).map_err(|err| map_pdf_error(input, err))
}

fn map_pdf_error(path: &Path, error: PdfError) -> ExtractionError {
    match error {
        PdfError::Encrypted => ExtractionError::EncryptedPdf {
            path: path.to_path_buf(),
        },
        PdfError::Io(io_err) => ExtractionError::ReadFailed {
            path: path.to_path_buf(),
            message: io_err.to_string(),
        },
        PdfError::NotAPdf(detail) => ExtractionError::ReadFailed {
            path: path.to_path_buf(),
            message: format!("not a valid PDF: {detail}"),
        },
        PdfError::InvalidStructure => ExtractionError::ReadFailed {
            path: path.to_path_buf(),
            message: "invalid PDF structure".to_owned(),
        },
        PdfError::Parse(message) => ExtractionError::EngineFailed {
            engine: ENGINE_NAME.to_owned(),
            message,
        },
    }
}

fn build_metadata(input: &Path, analysis: &PdfProcessResult) -> DocumentMetadata {
    DocumentMetadata {
        title: normalize_optional_str(analysis.title.as_deref()),
        author: normalize_optional_str(analysis.author.as_deref()),
        page_count: usize::try_from(analysis.page_count).unwrap_or(usize::MAX),
        source_name: input
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()),
    }
}

fn build_ocr_reasons_map(entries: Vec<pdf_inspector::PageOcrReasons>) -> HashMap<u32, Vec<String>> {
    entries
        .into_iter()
        .map(|entry| (entry.page, entry.reasons))
        .collect()
}

fn collect_page_stats(items: &[TextItem], page_count: usize) -> Vec<PageStats> {
    let mut stats_by_page = vec![PageStats::default(); page_count];
    for item in items {
        if let Some(page_idx) = item
            .page
            .checked_sub(1)
            .and_then(|p| usize::try_from(p).ok())
            && let Some(entry) = stats_by_page.get_mut(page_idx)
        {
            accumulate_item_stats(entry, item);
        }
    }
    stats_by_page
}

fn compute_stats(items: &[TextItem]) -> PageStats {
    let mut stats = PageStats::default();
    for item in items {
        accumulate_item_stats(&mut stats, item);
    }
    stats
}

fn accumulate_item_stats(stats: &mut PageStats, item: &TextItem) {
    match item.item_type {
        ItemType::Image => stats.has_image = true,
        ItemType::Text | ItemType::Link(_) | ItemType::FormField => {
            stats.char_count += item.text.trim().chars().count();
        }
    }
}

fn group_items_by_page(items: Vec<TextItem>, page_count: usize) -> Vec<Vec<TextItem>> {
    let mut grouped: Vec<Vec<TextItem>> = (0..page_count).map(|_| Vec::new()).collect();
    for item in items {
        if let Some(page_idx) = item
            .page
            .checked_sub(1)
            .and_then(|p| usize::try_from(p).ok())
            && let Some(bucket) = grouped.get_mut(page_idx)
        {
            bucket.push(item);
        }
    }
    grouped
}

fn estimate_page_bounds(items: &[TextItem]) -> (f32, f32) {
    let mut max_x = 0.0_f32;
    let mut max_y = 0.0_f32;
    for item in items {
        max_x = max_x.max((item.x + item.width).max(0.0));
        max_y = max_y.max((item.y + item.height).max(0.0));
    }
    (max_x, max_y)
}

fn classify_page(
    char_count: usize,
    has_image: bool,
    flagged_for_ocr: bool,
    ocr_reasons: &[String],
) -> (PageClassification, bool) {
    if flagged_for_ocr {
        let is_blank_only = !has_image
            && char_count == 0
            && ocr_reasons.len() == 1
            && ocr_reasons[0] == OCR_REASON_NO_TEXT;

        if is_blank_only {
            return (PageClassification::Empty, false);
        }
        return (PageClassification::Scanned, true);
    }

    if char_count > 0 {
        (PageClassification::TextBased, false)
    } else if has_image {
        (PageClassification::Scanned, true)
    } else {
        (PageClassification::Empty, false)
    }
}

fn format_ocr_diagnostic(reasons: &[String]) -> String {
    if reasons.is_empty() {
        "page requires OCR; enable selective OCR to extract text".to_owned()
    } else {
        format!(
            "page requires OCR (reasons: {}); enable selective OCR to extract text",
            reasons.join(", ")
        )
    }
}

fn item_to_element(page: PageNumber, item: &TextItem) -> Option<DocumentElement> {
    let bbox = Some(BoundingBox {
        x: item.x,
        y: item.y,
        width: item.width,
        height: item.height,
    });

    match item.item_type {
        ItemType::Image => Some(DocumentElement::Image(Image {
            alt_text: normalize_optional_str(Some(&item.text)),
            provenance: ElementProvenance {
                page,
                bbox,
                font_size: None,
                is_bold: None,
                is_italic: None,
            },
        })),
        ItemType::Text | ItemType::Link(_) | ItemType::FormField => {
            let trimmed = item.text.trim();
            if trimmed.is_empty() {
                return None;
            }
            let provenance = ElementProvenance {
                page,
                bbox,
                font_size: (item.font_size > 0.0).then_some(item.font_size),
                is_bold: Some(item.is_bold),
                is_italic: Some(item.is_italic),
            };
            Some(DocumentElement::Paragraph(Paragraph {
                text: trimmed.to_owned(),
                provenance,
            }))
        }
    }
}

fn normalize_optional_str(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(ToOwned::to_owned)
}

fn page_number_from_u32(raw_page: u32) -> Result<PageNumber, ExtractionError> {
    let page_usize = usize::try_from(raw_page).map_err(|_| ExtractionError::EngineFailed {
        engine: ENGINE_NAME.to_owned(),
        message: format!("page number out of range: {raw_page}"),
    })?;

    PageNumber::new(page_usize).map_err(|err| ExtractionError::EngineFailed {
        engine: ENGINE_NAME.to_owned(),
        message: err.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use documd_core::DocumentClassification;

    use super::*;

    fn fixture_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(name)
    }

    #[test]
    fn classify_page_handles_blank_no_text_without_images_as_empty() {
        let reasons = vec![OCR_REASON_NO_TEXT.to_owned()];
        let (class, needs_ocr) = classify_page(0, false, true, &reasons);
        assert_eq!(class, PageClassification::Empty);
        assert!(!needs_ocr);
    }

    #[test]
    fn classify_page_marks_scanned_reason_as_needing_ocr() {
        let reasons = vec!["scanned".to_owned()];
        let (class, needs_ocr) = classify_page(0, true, true, &reasons);
        assert_eq!(class, PageClassification::Scanned);
        assert!(needs_ocr);
    }

    #[test]
    fn map_pdf_error_preserves_encrypted_variant() {
        let path = Path::new("secret.pdf");
        let err = map_pdf_error(path, PdfError::Encrypted);
        assert!(matches!(err, ExtractionError::EncryptedPdf { .. }));
    }

    #[test]
    fn inspect_simple_text_fixture_reports_text_based_pages()
    -> Result<(), Box<dyn std::error::Error>> {
        let extractor = PdfInspectorExtractor::new();
        let report = extractor.inspect(&fixture_path("simple-text.pdf"))?;

        assert_eq!(report.engine, "pdf-inspector");
        assert_eq!(report.classification, DocumentClassification::TextBased);
        assert_eq!(report.metadata.page_count, 2);
        assert_eq!(
            report.metadata.title.as_deref(),
            Some("Guia de Estudo - Direito Constitucional")
        );
        assert_eq!(
            report.metadata.source_name.as_deref(),
            Some("simple-text.pdf")
        );
        assert_eq!(report.text_pages, 2);
        assert_eq!(report.scanned_pages, 0);
        assert_eq!(report.empty_pages, 0);
        assert_eq!(report.pages.len(), 2);
        assert!(
            report
                .pages
                .iter()
                .all(|p| !p.needs_ocr && p.char_count > 100)
        );
        Ok(())
    }

    #[test]
    fn inspect_scanned_fixture_flags_all_pages_for_ocr() -> Result<(), Box<dyn std::error::Error>> {
        let extractor = PdfInspectorExtractor::new();
        let report = extractor.inspect(&fixture_path("scanned.pdf"))?;

        assert_eq!(report.classification, DocumentClassification::Scanned);
        assert_eq!(report.metadata.page_count, 2);
        assert_eq!(report.text_pages, 0);
        assert_eq!(report.scanned_pages, 2);
        assert_eq!(report.empty_pages, 0);
        assert!(
            report
                .pages
                .iter()
                .all(|p| p.needs_ocr && p.char_count == 0)
        );
        assert!(
            report
                .pages
                .iter()
                .all(|p| p.ocr_reasons.iter().any(|r| r == "scanned"))
        );
        Ok(())
    }

    #[test]
    fn inspect_mixed_content_fixture_isolates_scanned_page()
    -> Result<(), Box<dyn std::error::Error>> {
        let extractor = PdfInspectorExtractor::new();
        let report = extractor.inspect(&fixture_path("mixed-content.pdf"))?;

        assert_eq!(report.classification, DocumentClassification::Mixed);
        assert_eq!(report.metadata.page_count, 2);
        assert_eq!(report.text_pages, 1);
        assert_eq!(report.scanned_pages, 1);
        assert_eq!(report.pages[0].number.get(), 1);
        assert_eq!(
            report.pages[0].classification,
            PageClassification::TextBased
        );
        assert!(!report.pages[0].needs_ocr);
        assert!(report.pages[0].char_count > 50);
        assert_eq!(report.pages[1].number.get(), 2);
        assert_eq!(report.pages[1].classification, PageClassification::Scanned);
        assert!(report.pages[1].needs_ocr);
        assert_eq!(report.pages[1].char_count, 0);
        Ok(())
    }

    #[test]
    fn extract_preserves_spatial_provenance_and_all_pages() -> Result<(), Box<dyn std::error::Error>>
    {
        let extractor = PdfInspectorExtractor::new();
        let doc = extractor.extract(&fixture_path("multi-column.pdf"))?;

        assert_eq!(doc.classification, DocumentClassification::TextBased);
        assert_eq!(doc.page_count(), 1);
        assert_eq!(doc.diagnostics, []);

        let page = &doc.pages[0];
        assert_eq!(page.number.get(), 1);
        assert!(page.width > 400.0);
        assert!(page.height > 700.0);
        assert!(page.elements.len() >= 10);

        let first = page.elements[0].provenance();
        assert_eq!(first.page.get(), 1);
        assert!(first.bbox.is_some());
        assert!(first.font_size.is_some());
        assert!(first.is_bold.is_some());
        Ok(())
    }

    #[test]
    fn extract_mixed_content_records_diagnostic_without_dropping_scanned_page()
    -> Result<(), Box<dyn std::error::Error>> {
        let extractor = PdfInspectorExtractor::new();
        let doc = extractor.extract(&fixture_path("mixed-content.pdf"))?;

        assert_eq!(doc.classification, DocumentClassification::Mixed);
        assert_eq!(doc.page_count(), 2);
        assert_eq!(doc.pages[0].number.get(), 1);
        assert_eq!(doc.pages[1].number.get(), 2);
        assert_eq!(doc.pages[1].classification, PageClassification::Scanned);
        assert_eq!(doc.diagnostics.len(), 1);
        assert_eq!(doc.diagnostics[0].page.get(), 2);
        assert!(doc.diagnostics[0].message.contains("OCR"));
        Ok(())
    }

    #[test]
    fn inspect_handles_paths_with_spaces_and_unicode() -> Result<(), Box<dyn std::error::Error>> {
        let temp_dir = std::env::temp_dir().join("documd ação espaços test");
        std::fs::create_dir_all(&temp_dir)?;
        let temp_pdf = temp_dir.join("edital revisão 01.pdf");
        std::fs::copy(fixture_path("simple-text.pdf"), &temp_pdf)?;

        let result = PdfInspectorExtractor::new().inspect(&temp_pdf);
        let _ = std::fs::remove_file(&temp_pdf);
        let _ = std::fs::remove_dir(&temp_dir);

        let report = result?;
        assert_eq!(report.classification, DocumentClassification::TextBased);
        assert_eq!(
            report.metadata.source_name.as_deref(),
            Some("edital revisão 01.pdf")
        );
        Ok(())
    }

    #[test]
    fn inspect_all_remaining_text_fixtures_succeeds() -> Result<(), Box<dyn std::error::Error>> {
        let extractor = PdfInspectorExtractor::new();
        for (name, expected_pages) in [
            ("multi-column.pdf", 1),
            ("legal-document.pdf", 1),
            ("tables.pdf", 1),
            ("headers-footers.pdf", 4),
        ] {
            let report = extractor.inspect(&fixture_path(name))?;
            assert_eq!(report.classification, DocumentClassification::TextBased);
            assert_eq!(report.metadata.page_count, expected_pages);
            assert_eq!(report.text_pages, expected_pages);
            assert_eq!(report.scanned_pages, 0);
        }
        Ok(())
    }

    #[test]
    fn has_encoding_issues_flags_replacement_and_control_chars() {
        assert!(!has_encoding_issues_in_text(
            ["Direito Constitucional", "Administrativo"].into_iter()
        ));
        assert!(has_encoding_issues_in_text(
            ["Texto corrompido \u{FFFD}"].into_iter()
        ));
        assert!(has_encoding_issues_in_text(
            ["\u{0001}\u{0002}abcdefghijklmnopqrst"].into_iter()
        ));
    }
}
