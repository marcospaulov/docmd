//! Handler for `docmd convert`.

use std::fmt::Write;
use std::path::Path;

use docmd_core::{
    ConversionConfig, ConversionOutput, DocMdError, DocumentClassification, OutputProfile,
    PageDiagnostic, RenderError, ValidationError,
};
use docmd_pdf::validate_pdf_input;
use serde::{Deserialize, Serialize};

use crate::args::{ConvertArgs, resolve_ocr_lang};
use crate::output::{OutputDestination, resolve_output_destination, write_file_atomically};
use crate::pipeline::build_pipeline;

/// Machine-readable conversion summary emitted by `docmd convert --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversionSummary {
    /// Input PDF path.
    pub input: String,
    /// Output file path or `"stdout"`.
    pub output: String,
    /// PDF extraction engine identifier.
    pub engine: String,
    /// Markdown profile applied.
    pub profile: OutputProfile,
    /// Document classification.
    pub classification: DocumentClassification,
    /// Total pages processed.
    pub pages: usize,
    /// OCR backend identifier when selective or forced OCR ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocr_backend: Option<String>,
    /// Number of pages processed via OCR.
    pub ocr_pages: usize,
    /// Rendered Markdown byte length.
    pub bytes_written: usize,
    /// Non-fatal per-page diagnostics (e.g. scanned pages requiring OCR).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<PageDiagnostic>,
    /// Embedded Markdown content when `--output -` is combined with `--json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
}

/// Validates input/output guards, executes the conversion pipeline, and writes Markdown output.
pub fn run(args: &ConvertArgs) -> Result<(), DocMdError> {
    validate_pdf_input(&args.input)?;

    let destination = resolve_output_destination(&args.input, args.output.as_deref());
    if let OutputDestination::File(ref path) = destination
        && path.exists()
        && !args.overwrite
    {
        return Err(ValidationError::OutputAlreadyExists { path: path.clone() }.into());
    }

    let config = ConversionConfig {
        profile: args.profile.into(),
        ocr: args.ocr.into(),
        ocr_lang: resolve_ocr_lang(args.ocr_lang.as_deref()),
        include_frontmatter: !args.markdown.no_frontmatter,
        include_page_markers: !args.markdown.no_page_markers,
        overwrite: args.overwrite,
    };

    let pipeline = build_pipeline();
    let output = pipeline.convert(&args.input, &config)?;

    emit_diagnostics_to_stderr(&output.document.diagnostics, args.json);
    deliver_output(&args.input, &destination, &output, &config, args.json)
}

fn emit_diagnostics_to_stderr(diagnostics: &[PageDiagnostic], json_mode: bool) {
    if json_mode {
        return;
    }
    for diag in diagnostics {
        eprintln!("warning: page {}: {}", diag.page, diag.message);
    }
}

fn deliver_output(
    input: &Path,
    destination: &OutputDestination,
    output: &ConversionOutput,
    config: &ConversionConfig,
    json_mode: bool,
) -> Result<(), DocMdError> {
    match destination {
        OutputDestination::Stdout => {
            if json_mode {
                let summary = build_summary(
                    input,
                    "stdout".to_owned(),
                    output,
                    config.profile,
                    Some(output.markdown.clone()),
                );
                print_json_summary(&summary)?;
            } else {
                print!("{}", output.markdown);
            }
        }
        OutputDestination::File(path) => {
            write_file_atomically(path, output.markdown.as_bytes())?;
            if json_mode {
                let summary = build_summary(
                    input,
                    path.display().to_string(),
                    output,
                    config.profile,
                    None,
                );
                print_json_summary(&summary)?;
            } else {
                print!(
                    "{}",
                    format_human_summary(input, path, output, config.profile)
                );
            }
        }
    }

    Ok(())
}

fn build_summary(
    input: &Path,
    output_label: String,
    output: &ConversionOutput,
    profile: OutputProfile,
    markdown: Option<String>,
) -> ConversionSummary {
    ConversionSummary {
        input: input.display().to_string(),
        output: output_label,
        engine: output.engine.clone(),
        profile,
        classification: output.document.classification,
        pages: output.document.page_count(),
        ocr_backend: output.ocr_backend.clone(),
        ocr_pages: output.ocr_pages.len(),
        bytes_written: output.markdown.len(),
        diagnostics: output.document.diagnostics.clone(),
        markdown,
    }
}

fn print_json_summary(summary: &ConversionSummary) -> Result<(), DocMdError> {
    let json =
        serde_json::to_string_pretty(summary).map_err(|err| RenderError::FormattingFailed {
            message: format!("failed to serialize conversion summary as JSON: {err}"),
        })?;
    println!("{json}");
    Ok(())
}

fn format_human_summary(
    input: &Path,
    output_path: &Path,
    output: &ConversionOutput,
    profile: OutputProfile,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Converted: {} -> {}",
        input.display(),
        output_path.display()
    );
    let _ = writeln!(out, "Engine: {}", output.engine);
    let _ = writeln!(out, "Profile: {profile}");
    let _ = writeln!(out, "Classification: {}", output.document.classification);
    let _ = writeln!(out, "Pages: {}", output.document.page_count());
    if let Some(ref backend) = output.ocr_backend {
        let _ = writeln!(out, "OCR: {backend} ({} page(s))", output.ocr_pages.len());
    }
    let _ = writeln!(out, "Diagnostics: {}", output.document.diagnostics.len());
    out
}
