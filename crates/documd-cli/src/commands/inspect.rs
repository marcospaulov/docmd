//! Handler for `documd inspect`.

use std::fmt::Write;
use std::path::Path;

use documd_core::{DocuMdError, InspectionReport, PdfExtractor, RenderError};
use documd_pdf::{PdfInspectorExtractor, validate_pdf_input};

use crate::args::InspectArgs;

/// Validates the input PDF, inspects every page, and writes a human or JSON report to `stdout`.
pub fn run(args: &InspectArgs) -> Result<(), DocuMdError> {
    validate_pdf_input(&args.input)?;

    let report = PdfInspectorExtractor::new().inspect(&args.input)?;

    if args.json {
        let json =
            serde_json::to_string_pretty(&report).map_err(|err| RenderError::FormattingFailed {
                message: format!("failed to serialize inspection report as JSON: {err}"),
            })?;
        println!("{json}");
    } else {
        print!("{}", format_human_report(&report, &args.input));
    }

    Ok(())
}

/// Formats an [`InspectionReport`] into a grep-friendly, non-decorative summary.
fn format_human_report(report: &InspectionReport, input: &Path) -> String {
    let mut out = String::new();
    let display_path = input.display();

    let _ = writeln!(out, "File: {display_path}");
    if let Some(title) = report.metadata.title.as_deref() {
        let _ = writeln!(out, "Title: {title}");
    }
    if let Some(author) = report.metadata.author.as_deref() {
        let _ = writeln!(out, "Author: {author}");
    }
    let _ = writeln!(out, "Engine: {}", report.engine);
    let _ = writeln!(out, "Classification: {}", report.classification);
    let _ = writeln!(
        out,
        "Pages: {} total ({} text-based, {} scanned, {} empty)",
        report.metadata.page_count, report.text_pages, report.scanned_pages, report.empty_pages
    );

    if !report.pages.is_empty() {
        let _ = writeln!(out, "\nPages detail:");
        for page in &report.pages {
            let ocr_status = if page.needs_ocr { "yes" } else { "no" };
            let _ = write!(
                out,
                "  page {}: {} | chars={} | ocr={ocr_status}",
                page.number, page.classification, page.char_count
            );
            if !page.ocr_reasons.is_empty() {
                let _ = write!(out, " ({})", page.ocr_reasons.join(", "));
            }
            out.push('\n');
        }
    }

    let next_cmd = if report.scanned_pages > 0 {
        format!("documd convert \"{display_path}\" --ocr auto")
    } else {
        format!("documd convert \"{display_path}\"")
    };
    let _ = writeln!(out, "\nNext step: {next_cmd}");

    out
}

#[cfg(test)]
mod tests {
    use documd_core::{
        DocumentClassification, DocumentMetadata, PageClassification, PageInspection, PageNumber,
    };

    use super::*;

    #[test]
    fn human_report_recommends_auto_ocr_for_mixed_documents()
    -> Result<(), Box<dyn std::error::Error>> {
        let report = InspectionReport {
            metadata: DocumentMetadata {
                title: Some("Mixed Guide".to_owned()),
                author: Some("Author".to_owned()),
                page_count: 2,
                source_name: Some("mixed.pdf".to_owned()),
            },
            classification: DocumentClassification::Mixed,
            engine: "pdf-inspector".to_owned(),
            text_pages: 1,
            scanned_pages: 1,
            empty_pages: 0,
            pages: vec![
                PageInspection {
                    number: PageNumber::new(1)?,
                    classification: PageClassification::TextBased,
                    char_count: 250,
                    needs_ocr: false,
                    ocr_reasons: Vec::new(),
                },
                PageInspection {
                    number: PageNumber::new(2)?,
                    classification: PageClassification::Scanned,
                    char_count: 0,
                    needs_ocr: true,
                    ocr_reasons: vec!["scanned".to_owned()],
                },
            ],
        };

        let rendered = format_human_report(&report, Path::new("mixed.pdf"));
        assert!(rendered.contains("Classification: mixed"));
        assert!(rendered.contains("Pages: 2 total (1 text-based, 1 scanned, 0 empty)"));
        assert!(rendered.contains("page 1: text-based | chars=250 | ocr=no"));
        assert!(rendered.contains("page 2: scanned | chars=0 | ocr=yes (scanned)"));
        assert!(rendered.contains("documd convert \"mixed.pdf\" --ocr auto"));
        Ok(())
    }
}
