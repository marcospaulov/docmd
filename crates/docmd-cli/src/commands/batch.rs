//! Handler for `docmd batch` with controlled concurrency, SHA-256 caching, and progress reporting.

use std::fmt::Write as _;
use std::io::IsTerminal;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use docmd_core::{
    CacheFingerprint, CacheManifest, ConversionConfig, DocMdError, DocumentClassification,
    LEGACY_MANIFEST_DIR_NAME, MANIFEST_DIR_NAME, ManifestEntry, OcrEngine, OcrMode, OutputProfile,
    PageDiagnostic, PdfExtractor, RenderError, ValidationError, normalize_relative_path,
    sha256_bytes, sha256_file,
};
use docmd_pdf::validate_pdf_input;
use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use walkdir::{DirEntry, WalkDir};

use crate::args::{BatchArgs, resolve_ocr_lang};
use crate::output::write_file_atomically;
use crate::pipeline::{ActivePipeline, build_pipeline};

const DEFAULT_OCR_MAX_WORKERS: usize = 2;

/// Outcome status for an individual PDF file processed during `docmd batch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BatchFileStatus {
    /// File was converted and written to disk.
    Converted,
    /// File matched `.docmd/manifest.json` and its on-disk output hash, so it was skipped.
    Cached,
    /// Dry-run determined this file would be converted on a real run.
    WouldConvert,
    /// File failed validation, extraction, OCR, or output write.
    Failed,
}

/// Per-file result entry embedded in [`BatchSummary`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchFileResult {
    /// Normalized relative path to the source PDF inside `input_dir`.
    pub input: String,
    /// Normalized relative path to the target Markdown file inside `output_dir`.
    pub output: String,
    /// Outcome status for this file.
    pub status: BatchFileStatus,
    /// Source PDF classification when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification: Option<DocumentClassification>,
    /// Page count when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<usize>,
    /// Number of pages processed via OCR.
    pub ocr_pages: usize,
    /// Markdown byte length when converted or served from cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_written: Option<usize>,
    /// Non-fatal per-page diagnostics produced during conversion.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<PageDiagnostic>,
    /// Error message when `status == BatchFileStatus::Failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Machine-readable batch conversion summary emitted by `docmd batch --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchSummary {
    /// Source directory path.
    pub input_dir: String,
    /// Destination directory path.
    pub output_dir: String,
    /// Extraction engine identifier.
    pub engine: String,
    /// Markdown output profile applied.
    pub profile: OutputProfile,
    /// OCR policy applied.
    pub ocr: OcrMode,
    /// Whether `--dry-run` prevented writing any files.
    pub dry_run: bool,
    /// Whether SHA-256 manifest caching was enabled.
    pub cache_enabled: bool,
    /// Effective worker thread count used for this batch run.
    pub jobs: usize,
    /// Total PDF files discovered.
    pub total: usize,
    /// Count of files converted in this run.
    pub converted: usize,
    /// Count of files skipped due to a valid SHA-256 cache hit.
    pub cached: usize,
    /// Count of files that would be converted (only non-zero under `--dry-run`).
    pub would_convert: usize,
    /// Count of files that failed.
    pub failed: usize,
    /// Path to `.docmd/manifest.json` when written or updated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_path: Option<String>,
    /// Deterministic per-file results ordered by relative input path.
    pub files: Vec<BatchFileResult>,
}

#[derive(Debug, Clone)]
struct DiscoveredPdf {
    source_path: PathBuf,
    source_key: String,
    output_path: PathBuf,
    output_key: String,
}

struct WorkerOutcome {
    result: BatchFileResult,
    manifest_entry: Option<ManifestEntry>,
}

struct BatchContext<'a> {
    pipeline: &'a ActivePipeline,
    config: &'a ConversionConfig,
    existing_manifest: &'a CacheManifest,
    cache_enabled: bool,
    dry_run: bool,
}

/// Validates batch arguments, discovers PDFs, runs concurrent conversion with SHA-256 caching,
/// persists `.docmd/manifest.json`, and prints a human or JSON summary.
pub fn run(args: &BatchArgs, quiet: bool) -> Result<(), DocMdError> {
    validate_batch_args(args)?;

    let config = ConversionConfig {
        profile: args.profile.into(),
        ocr: args.ocr.into(),
        ocr_lang: resolve_ocr_lang(args.ocr_lang.as_deref()),
        include_frontmatter: !args.markdown.no_frontmatter,
        include_page_markers: !args.markdown.no_page_markers,
        overwrite: args.overwrite,
    };

    let pipeline = build_pipeline();
    let jobs = resolve_worker_count(args.jobs, config.ocr, pipeline.ocr().max_concurrency());
    let cache_enabled = !args.flags.no_cache;
    let dry_run = args.flags.dry_run;
    let manifest_path = CacheManifest::default_path(&args.output);

    let existing_manifest =
        load_manifest_if_enabled(&manifest_path, cache_enabled, args.json, quiet);
    let discovered = discover_pdf_files(&args.input_dir, &args.output, !args.flags.no_recursive)?;
    info!(
        input_dir = %args.input_dir.display(),
        output_dir = %args.output.display(),
        files = discovered.len(),
        jobs,
        cache_enabled,
        dry_run,
        "starting batch processing"
    );

    let context = BatchContext {
        pipeline: &pipeline,
        config: &config,
        existing_manifest: &existing_manifest,
        cache_enabled,
        dry_run,
    };
    let outcomes = execute_batch_pool(&discovered, &context, jobs, args.json || quiet || dry_run)?;
    let summary = finalize_batch(
        args,
        &pipeline,
        &config,
        existing_manifest,
        &manifest_path,
        jobs,
        outcomes,
    )?;

    if args.json {
        print_json_summary(&summary)?;
    } else {
        emit_file_messages_to_stderr(&summary.files, quiet);
        print!("{}", format_human_summary(&summary));
    }

    if summary.failed > 0 {
        return Err(DocMdError::BatchFailed {
            failed: summary.failed,
            total: summary.total,
        });
    }

    Ok(())
}

fn load_manifest_if_enabled(
    manifest_path: &Path,
    cache_enabled: bool,
    json_mode: bool,
    quiet: bool,
) -> CacheManifest {
    if !cache_enabled {
        return CacheManifest::new();
    }
    let (manifest, warning) = CacheManifest::load_or_empty(manifest_path);
    if let Some(warning) = warning {
        warn!("{warning}");
        if !json_mode && !quiet {
            eprintln!("warning: {warning}");
        }
    }
    manifest
}

fn execute_batch_pool(
    discovered: &[DiscoveredPdf],
    context: &BatchContext<'_>,
    jobs: usize,
    hide_progress: bool,
) -> Result<Vec<WorkerOutcome>, DocMdError> {
    let progress = build_progress_bar(discovered.len(), hide_progress);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(jobs)
        .build()
        .map_err(|err| RenderError::FormattingFailed {
            message: format!("failed to initialize batch worker pool: {err}"),
        })?;

    let outcomes: Vec<WorkerOutcome> = pool.install(|| {
        discovered
            .par_iter()
            .map(|item| {
                let outcome = process_single_pdf(item, context);
                progress.inc(1);
                outcome
            })
            .collect()
    });

    progress.finish_and_clear();
    Ok(outcomes)
}

fn finalize_batch(
    args: &BatchArgs,
    pipeline: &ActivePipeline,
    config: &ConversionConfig,
    mut manifest: CacheManifest,
    manifest_path: &Path,
    jobs: usize,
    outcomes: Vec<WorkerOutcome>,
) -> Result<BatchSummary, DocMdError> {
    let cache_enabled = !args.flags.no_cache;
    let dry_run = args.flags.dry_run;
    let mut files = Vec::with_capacity(outcomes.len());
    let mut converted = 0_usize;
    let mut cached = 0_usize;
    let mut would_convert = 0_usize;
    let mut failed = 0_usize;

    for outcome in outcomes {
        match outcome.result.status {
            BatchFileStatus::Converted => converted += 1,
            BatchFileStatus::Cached => cached += 1,
            BatchFileStatus::WouldConvert => would_convert += 1,
            BatchFileStatus::Failed => failed += 1,
        }
        if let Some(entry) = outcome.manifest_entry {
            manifest.upsert(entry);
        }
        files.push(outcome.result);
    }

    let written_manifest_path = if !dry_run && cache_enabled && (converted > 0 || cached > 0) {
        let json = manifest.to_json_pretty()?;
        write_file_atomically(manifest_path, json.as_bytes())?;
        Some(manifest_path.display().to_string())
    } else {
        None
    };

    Ok(BatchSummary {
        input_dir: args.input_dir.display().to_string(),
        output_dir: args.output.display().to_string(),
        engine: pipeline.extractor().engine_name().to_owned(),
        profile: config.profile,
        ocr: config.ocr,
        dry_run,
        cache_enabled,
        jobs,
        total: files.len(),
        converted,
        cached,
        would_convert,
        failed,
        manifest_path: written_manifest_path,
        files,
    })
}

fn validate_batch_args(args: &BatchArgs) -> Result<(), ValidationError> {
    if !args.input_dir.exists() {
        return Err(ValidationError::InputNotFound {
            path: args.input_dir.clone(),
        });
    }
    if !args.input_dir.is_dir() {
        return Err(ValidationError::NotADirectory {
            path: args.input_dir.clone(),
        });
    }
    if args.output.exists() && !args.output.is_dir() {
        return Err(ValidationError::NotADirectory {
            path: args.output.clone(),
        });
    }
    if args.jobs == Some(0) {
        return Err(ValidationError::InvalidConcurrency);
    }
    Ok(())
}

fn resolve_worker_count(
    requested: Option<usize>,
    ocr_mode: OcrMode,
    ocr_cap: Option<usize>,
) -> usize {
    let available = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);

    if ocr_mode == OcrMode::Off {
        return requested.unwrap_or(available).max(1);
    }

    let default_workers = ocr_cap.unwrap_or(DEFAULT_OCR_MAX_WORKERS).min(available);
    let base = requested.unwrap_or(default_workers).max(1);

    match ocr_cap {
        Some(cap) if base > cap => {
            let clamped = cap.max(1);
            info!(
                requested = base,
                clamped, "capping batch concurrency to OCR backend safety limit"
            );
            clamped
        }
        _ => base,
    }
}

fn discover_pdf_files(
    input_dir: &Path,
    output_dir: &Path,
    recursive: bool,
) -> Result<Vec<DiscoveredPdf>, DocMdError> {
    let mut walker = WalkDir::new(input_dir);
    if !recursive {
        walker = walker.max_depth(1);
    }

    let mut discovered = Vec::new();
    for entry in walker.into_iter().filter_entry(|e| !is_manifest_dir(e)) {
        let entry = entry.map_err(|err| {
            let path = err.path().unwrap_or(input_dir).to_path_buf();
            let io_err = err
                .into_io_error()
                .unwrap_or_else(|| std::io::Error::other("directory traversal failed"));
            DocMdError::Io {
                path,
                source: io_err,
            }
        })?;

        if !entry.file_type().is_file() {
            continue;
        }

        let source_path = entry.into_path();
        let is_pdf = source_path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
        if !is_pdf {
            continue;
        }

        let rel_source = source_path
            .strip_prefix(input_dir)
            .unwrap_or(&source_path)
            .to_path_buf();
        let rel_output = rel_source.with_extension("md");
        let output_path = output_dir.join(&rel_output);

        discovered.push(DiscoveredPdf {
            source_path,
            source_key: normalize_relative_path(&rel_source),
            output_path,
            output_key: normalize_relative_path(&rel_output),
        });
    }

    discovered.sort_by(|a, b| a.source_key.cmp(&b.source_key));
    Ok(discovered)
}

fn is_manifest_dir(entry: &DirEntry) -> bool {
    entry.file_type().is_dir()
        && (entry.file_name() == MANIFEST_DIR_NAME || entry.file_name() == LEGACY_MANIFEST_DIR_NAME)
}

fn build_progress_bar(total: usize, hide: bool) -> ProgressBar {
    if hide || total == 0 || !std::io::stderr().is_terminal() {
        return ProgressBar::with_draw_target(Some(total as u64), ProgressDrawTarget::hidden());
    }

    let pb = ProgressBar::with_draw_target(Some(total as u64), ProgressDrawTarget::stderr());
    if let Ok(style) =
        ProgressStyle::with_template("[{elapsed_precise}] [{bar:32.cyan/blue}] {pos}/{len} PDFs")
    {
        pb.set_style(style.progress_chars("=> "));
    }
    pb
}

fn process_single_pdf(item: &DiscoveredPdf, ctx: &BatchContext<'_>) -> WorkerOutcome {
    let source_sha256 = match sha256_file(&item.source_path) {
        Ok(hash) => hash,
        Err(err) => return failed_outcome(item, err.to_string()),
    };

    let fingerprint = build_fingerprint(source_sha256, ctx.pipeline, ctx.config);

    if ctx.cache_enabled {
        match ctx
            .existing_manifest
            .validate_hit(&item.source_key, &fingerprint, &item.output_path)
        {
            Ok(Some(hit)) => {
                return WorkerOutcome {
                    result: BatchFileResult {
                        input: item.source_key.clone(),
                        output: item.output_key.clone(),
                        status: BatchFileStatus::Cached,
                        classification: Some(hit.classification),
                        pages: Some(hit.pages),
                        ocr_pages: hit.ocr_pages,
                        bytes_written: Some(hit.output_bytes),
                        diagnostics: Vec::new(),
                        error: None,
                    },
                    manifest_entry: None,
                };
            }
            Ok(None) => {}
            Err(err) => return failed_outcome(item, err.to_string()),
        }
    }

    if item.output_path.exists() && !ctx.config.overwrite {
        let err = ValidationError::OutputAlreadyExists {
            path: item.output_path.clone(),
        };
        return failed_outcome(item, err.to_string());
    }

    if let Err(err) = validate_pdf_input(&item.source_path) {
        return failed_outcome(item, err.to_string());
    }

    if ctx.dry_run {
        return WorkerOutcome {
            result: BatchFileResult {
                input: item.source_key.clone(),
                output: item.output_key.clone(),
                status: BatchFileStatus::WouldConvert,
                classification: None,
                pages: None,
                ocr_pages: 0,
                bytes_written: None,
                diagnostics: Vec::new(),
                error: None,
            },
            manifest_entry: None,
        };
    }

    let output = match ctx.pipeline.convert(&item.source_path, ctx.config) {
        Ok(output) => output,
        Err(err) => return failed_outcome(item, err.to_string()),
    };

    let md_bytes = output.markdown.as_bytes();
    if let Err(err) = write_file_atomically(&item.output_path, md_bytes) {
        return failed_outcome(item, err.to_string());
    }

    let pages = output.document.page_count();
    let ocr_pages = output.ocr_pages.len();
    let classification = output.document.classification;
    let output_bytes = md_bytes.len();
    let entry = ManifestEntry {
        source_path: item.source_key.clone(),
        output_path: item.output_key.clone(),
        fingerprint,
        output_sha256: sha256_bytes(md_bytes),
        output_bytes,
        pages,
        ocr_pages,
        classification,
    };

    WorkerOutcome {
        result: BatchFileResult {
            input: item.source_key.clone(),
            output: item.output_key.clone(),
            status: BatchFileStatus::Converted,
            classification: Some(classification),
            pages: Some(pages),
            ocr_pages,
            bytes_written: Some(output_bytes),
            diagnostics: output.document.diagnostics,
            error: None,
        },
        manifest_entry: Some(entry),
    }
}

fn build_fingerprint(
    source_sha256: String,
    pipeline: &ActivePipeline,
    config: &ConversionConfig,
) -> CacheFingerprint {
    let (ocr_backend, ocr_lang) = if config.ocr == OcrMode::Off {
        (None, None)
    } else {
        (
            Some(pipeline.ocr().backend_name().to_owned()),
            config.ocr_lang.clone(),
        )
    };

    CacheFingerprint {
        source_sha256,
        docmd_version: env!("CARGO_PKG_VERSION").to_owned(),
        engine: pipeline.extractor().engine_name().to_owned(),
        engine_version: pipeline.extractor().engine_version().to_owned(),
        profile: config.profile,
        ocr: config.ocr,
        ocr_backend,
        ocr_lang,
        include_frontmatter: config.include_frontmatter,
        include_page_markers: config.include_page_markers,
    }
}

fn failed_outcome(item: &DiscoveredPdf, message: String) -> WorkerOutcome {
    WorkerOutcome {
        result: BatchFileResult {
            input: item.source_key.clone(),
            output: item.output_key.clone(),
            status: BatchFileStatus::Failed,
            classification: None,
            pages: None,
            ocr_pages: 0,
            bytes_written: None,
            diagnostics: Vec::new(),
            error: Some(message),
        },
        manifest_entry: None,
    }
}

fn emit_file_messages_to_stderr(files: &[BatchFileResult], quiet: bool) {
    for file in files {
        if !quiet {
            for diag in &file.diagnostics {
                eprintln!(
                    "warning: {} (page {}): {}",
                    file.input, diag.page, diag.message
                );
            }
        }
        if let Some(ref error) = file.error {
            eprintln!("error: {}: {error}", file.input);
        }
    }
}

fn print_json_summary(summary: &BatchSummary) -> Result<(), DocMdError> {
    let json =
        serde_json::to_string_pretty(summary).map_err(|err| RenderError::FormattingFailed {
            message: format!("failed to serialize batch summary as JSON: {err}"),
        })?;
    println!("{json}");
    Ok(())
}

fn format_human_summary(summary: &BatchSummary) -> String {
    let mut out = String::new();
    let mode_label = if summary.dry_run {
        "Batch dry-run"
    } else {
        "Batch conversion"
    };
    let _ = writeln!(
        out,
        "{mode_label}: {} -> {}",
        summary.input_dir, summary.output_dir
    );
    let _ = writeln!(
        out,
        "Engine: {} | Profile: {} | OCR: {} | Jobs: {} | Cache: {}",
        summary.engine,
        summary.profile,
        summary.ocr,
        summary.jobs,
        if summary.cache_enabled { "on" } else { "off" }
    );
    let _ = writeln!(
        out,
        "Files: {} total ({} converted, {} cached, {} would-convert, {} failed)",
        summary.total, summary.converted, summary.cached, summary.would_convert, summary.failed
    );
    if let Some(ref manifest) = summary.manifest_path {
        let _ = writeln!(out, "Manifest: {manifest}");
    }
    for file in &summary.files {
        let status = match file.status {
            BatchFileStatus::Converted => "converted",
            BatchFileStatus::Cached => "cached",
            BatchFileStatus::WouldConvert => "would-convert",
            BatchFileStatus::Failed => "failed",
        };
        let _ = writeln!(out, "  [{status}] {} -> {}", file.input, file.output);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static BATCH_TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> Result<PathBuf, std::io::Error> {
        let seq = BATCH_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "docmd_batch_unit_{label}_{}_{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    #[test]
    fn resolve_worker_count_respects_ocr_backend_cap() {
        assert_eq!(resolve_worker_count(Some(8), OcrMode::Off, Some(2)), 8);
        assert_eq!(resolve_worker_count(Some(8), OcrMode::Auto, Some(2)), 2);
        assert_eq!(resolve_worker_count(Some(1), OcrMode::Force, Some(2)), 1);
    }

    #[test]
    fn discover_pdf_files_sorts_recursively_and_skips_manifest_dir()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_dir("discover")?;
        let nested = root.join("direito");
        let manifest_dir = root.join(MANIFEST_DIR_NAME);
        let legacy_manifest_dir = root.join(LEGACY_MANIFEST_DIR_NAME);
        fs::create_dir_all(&nested)?;
        fs::create_dir_all(&manifest_dir)?;
        fs::create_dir_all(&legacy_manifest_dir)?;

        fs::write(root.join("b.pdf"), b"%PDF-1.4")?;
        fs::write(root.join("notes.txt"), b"ignore")?;
        fs::write(nested.join("a.PDF"), b"%PDF-1.4")?;
        fs::write(manifest_dir.join("ignored.pdf"), b"%PDF-1.4")?;
        fs::write(legacy_manifest_dir.join("legacy-ignored.pdf"), b"%PDF-1.4")?;

        let out_dir = root.join("out");
        let recursive = discover_pdf_files(&root, &out_dir, true)?;
        let keys: Vec<&str> = recursive.iter().map(|f| f.source_key.as_str()).collect();
        assert_eq!(keys, vec!["b.pdf", "direito/a.PDF"]);

        let flat = discover_pdf_files(&root, &out_dir, false)?;
        let flat_keys: Vec<&str> = flat.iter().map(|f| f.source_key.as_str()).collect();
        assert_eq!(flat_keys, vec!["b.pdf"]);

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }
}
