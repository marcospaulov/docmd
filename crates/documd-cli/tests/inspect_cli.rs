//! End-to-end CLI tests for `documd inspect`.

use std::path::PathBuf;
use std::process::Command;

use documd_core::{DocumentClassification, InspectionReport, PageClassification};

fn documd_bin() -> &'static str {
    env!("CARGO_BIN_EXE_documd")
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

#[test]
fn inspect_text_pdf_outputs_human_summary_to_stdout() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(documd_bin())
        .args(["inspect"])
        .arg(fixture_path("simple-text.pdf"))
        .output()?;

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout)?;
    let stderr = String::from_utf8(output.stderr)?;

    assert_eq!(stderr, "");
    assert!(stdout.contains("Engine: pdf-inspector"));
    assert!(stdout.contains("Classification: text-based"));
    assert!(stdout.contains("Pages: 2 total (2 text-based, 0 scanned, 0 empty)"));
    assert!(stdout.contains("page 1: text-based"));
    assert!(stdout.contains("page 2: text-based"));
    assert!(!stdout.contains("--ocr auto"));
    Ok(())
}

#[test]
fn inspect_mixed_pdf_with_json_flag_emits_valid_report() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(documd_bin())
        .args(["inspect", "--json"])
        .arg(fixture_path("mixed-content.pdf"))
        .output()?;

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout)?;
    let stderr = String::from_utf8(output.stderr)?;

    assert_eq!(stderr, "");
    let report: InspectionReport = serde_json::from_str(&stdout)?;
    assert_eq!(report.engine, "pdf-inspector");
    assert_eq!(report.classification, DocumentClassification::Mixed);
    assert_eq!(report.text_pages, 1);
    assert_eq!(report.scanned_pages, 1);
    assert_eq!(report.pages.len(), 2);
    assert_eq!(
        report.pages[0].classification,
        PageClassification::TextBased
    );
    assert!(!report.pages[0].needs_ocr);
    assert_eq!(report.pages[1].classification, PageClassification::Scanned);
    assert!(report.pages[1].needs_ocr);
    assert!(report.pages[1].ocr_reasons.iter().any(|r| r == "scanned"));
    Ok(())
}

#[test]
fn inspect_scanned_pdf_recommends_auto_ocr() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(documd_bin())
        .args(["inspect"])
        .arg(fixture_path("scanned.pdf"))
        .output()?;

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout)?;
    assert!(stdout.contains("Classification: scanned"));
    assert!(stdout.contains("ocr=yes (scanned)"));
    assert!(stdout.contains("--ocr auto"));
    Ok(())
}

#[test]
fn inspect_missing_file_exits_with_code_2_and_writes_to_stderr()
-> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(documd_bin())
        .args(["inspect", "does-not-exist-documd.pdf"])
        .output()?;

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, b"");
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("error:"));
    assert!(stderr.contains("does not exist"));
    Ok(())
}

#[test]
fn inspect_invalid_pdf_header_exits_with_code_2() -> Result<(), Box<dyn std::error::Error>> {
    let temp_path = std::env::temp_dir().join("documd_cli_invalid_header_test.pdf");
    std::fs::write(&temp_path, b"plain text, not a pdf")?;

    let output = Command::new(documd_bin())
        .args(["inspect"])
        .arg(&temp_path)
        .output();
    let _ = std::fs::remove_file(&temp_path);

    let output = output?;
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, b"");
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("not a valid PDF"));
    Ok(())
}
