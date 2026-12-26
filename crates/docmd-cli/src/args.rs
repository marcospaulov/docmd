//! Command-line argument definitions using `clap` derive macros.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use docmd_core::{OcrMode, OutputProfile};
use tracing::warn;

/// Local-first PDF to structured, AI-ready Markdown converter.
#[derive(Debug, Parser)]
#[command(
    name = "docmd",
    version,
    about = "Convert PDF study materials into structured, traceable, AI-ready Markdown locally",
    arg_required_else_help = true,
    after_help = "Examples:\n  docmd inspect edital.pdf\n  docmd inspect edital.pdf --json\n  docmd convert edital.pdf -o ./output --profile ai-ready\n  docmd batch ./documents -o ./markdown --dry-run"
)]
pub struct Cli {
    /// Increase log verbosity (-v for info, -vv for debug). Logs always write to stderr.
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    pub verbose: u8,

    /// Suppress non-error log output.
    #[arg(short, long, global = true, conflicts_with = "verbose")]
    pub quiet: bool,

    /// Subcommand to execute.
    #[command(subcommand)]
    pub command: Command,
}

/// Top-level CLI subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Convert a single PDF file to Markdown.
    Convert(ConvertArgs),

    /// Inspect a PDF file and classify its pages before conversion.
    Inspect(InspectArgs),

    /// Convert a directory of PDF files in batch.
    Batch(BatchArgs),

    /// Print the application version.
    Version,
}

/// CLI value enum mirroring [`OutputProfile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliProfile {
    /// Preserve meaningful content and document structure.
    Standard,
    /// Normalize structure and remove high-confidence repeated noise.
    AiReady,
    /// Produce a concise representation without discarding substantive information.
    Compact,
}

impl From<CliProfile> for OutputProfile {
    fn from(value: CliProfile) -> Self {
        match value {
            CliProfile::Standard => Self::Standard,
            CliProfile::AiReady => Self::AiReady,
            CliProfile::Compact => Self::Compact,
        }
    }
}

/// CLI value enum mirroring [`OcrMode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliOcrMode {
    /// Disable OCR (default).
    Off,
    /// Run OCR selectively only on pages classified as scanned.
    Auto,
    /// Force OCR on every page.
    Force,
}

impl From<CliOcrMode> for OcrMode {
    fn from(value: CliOcrMode) -> Self {
        match value {
            CliOcrMode::Off => Self::Off,
            CliOcrMode::Auto => Self::Auto,
            CliOcrMode::Force => Self::Force,
        }
    }
}

/// Shared Markdown emission flags for conversion commands.
#[derive(Debug, Args)]
pub struct MarkdownFlags {
    /// Omit YAML frontmatter metadata from generated Markdown.
    #[arg(long)]
    pub no_frontmatter: bool,

    /// Omit `<!-- Page: N -->` markers from generated Markdown.
    #[arg(long)]
    pub no_page_markers: bool,
}

/// Arguments for `docmd convert`.
#[derive(Debug, Args)]
#[command(
    after_help = "Examples:\n  docmd convert edital.pdf\n  docmd convert edital.pdf -o ./output --profile ai-ready\n  docmd convert edital.pdf -o - --profile compact\n  docmd convert edital.pdf --ocr auto --ocr-lang por+eng\n  docmd convert edital.pdf -o edital.md --overwrite --json"
)]
pub struct ConvertArgs {
    /// Path to the source PDF file.
    pub input: PathBuf,

    /// Output file path, directory path, or '-' for stdout (defaults to current directory).
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Markdown output profile.
    #[arg(long, value_enum, default_value_t = CliProfile::Standard)]
    pub profile: CliProfile,

    /// Optional OCR mode.
    #[arg(long, value_enum, default_value_t = CliOcrMode::Off)]
    pub ocr: CliOcrMode,

    /// OCR language code(s) passed to the OCR backend (e.g. 'eng', 'por+eng').
    #[arg(long, env = "DOCMD_OCR_LANG")]
    pub ocr_lang: Option<String>,

    /// Markdown formatting options.
    #[command(flatten)]
    pub markdown: MarkdownFlags,

    /// Allow replacing an existing output file.
    #[arg(long)]
    pub overwrite: bool,

    /// Emit machine-readable JSON conversion summary to stdout.
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `docmd inspect`.
#[derive(Debug, Args)]
#[command(after_help = "Examples:\n  docmd inspect edital.pdf\n  docmd inspect edital.pdf --json")]
pub struct InspectArgs {
    /// Path to the PDF file to inspect.
    pub input: PathBuf,

    /// Emit inspection report as JSON to stdout.
    #[arg(long)]
    pub json: bool,
}

/// Execution behavior flags for `docmd batch`.
#[derive(Debug, Args)]
pub struct BatchFlags {
    /// Only inspect PDFs directly inside `INPUT_DIR` without descending into subdirectories.
    #[arg(long)]
    pub no_recursive: bool,

    /// Ignore existing `.docmd/manifest.json` cache entries and force reconversion.
    #[arg(long)]
    pub no_cache: bool,

    /// Preview which files would be converted or skipped without writing any files.
    #[arg(long)]
    pub dry_run: bool,
}

/// Arguments for `docmd batch`.
#[derive(Debug, Args)]
#[command(
    after_help = "Examples:\n  docmd batch ./documents -o ./markdown\n  docmd batch ./documents -o ./markdown --profile ai-ready --jobs 4\n  docmd batch ./documents -o ./markdown --ocr auto --ocr-lang por+eng\n  docmd batch ./documents -o ./markdown --dry-run --json\n  docmd batch ./documents -o ./markdown --no-cache --overwrite"
)]
pub struct BatchArgs {
    /// Source directory containing PDF files.
    pub input_dir: PathBuf,

    /// Output directory for generated Markdown files and `.docmd/manifest.json`.
    #[arg(short, long)]
    pub output: PathBuf,

    /// Markdown output profile.
    #[arg(long, value_enum, default_value_t = CliProfile::Standard)]
    pub profile: CliProfile,

    /// Optional OCR mode.
    #[arg(long, value_enum, default_value_t = CliOcrMode::Off)]
    pub ocr: CliOcrMode,

    /// OCR language code(s) passed to the OCR backend (e.g. 'eng', 'por+eng').
    #[arg(long, env = "DOCMD_OCR_LANG")]
    pub ocr_lang: Option<String>,

    /// Markdown formatting options.
    #[command(flatten)]
    pub markdown: MarkdownFlags,

    /// Maximum parallel worker threads (defaults to available CPUs, bounded by OCR safety).
    #[arg(short, long)]
    pub jobs: Option<usize>,

    /// Batch traversal, caching, and dry-run flags.
    #[command(flatten)]
    pub flags: BatchFlags,

    /// Allow replacing existing output files when not satisfied by a valid cache hit.
    #[arg(long)]
    pub overwrite: bool,

    /// Emit machine-readable JSON batch summary to stdout.
    #[arg(long)]
    pub json: bool,
}

/// Resolves `--ocr-lang` / `DOCMD_OCR_LANG` with a deprecated fallback to `DOCUMD_OCR_LANG`.
pub fn resolve_ocr_lang(explicit: Option<&str>) -> Option<String> {
    resolve_ocr_lang_with(explicit, |name| std::env::var(name).ok())
}

fn resolve_ocr_lang_with<F>(explicit: Option<&str>, mut lookup: F) -> Option<String>
where
    F: FnMut(&str) -> Option<String>,
{
    if let Some(value) = explicit.map(str::trim).filter(|v| !v.is_empty()) {
        return Some(value.to_owned());
    }

    let legacy = lookup("DOCUMD_OCR_LANG")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())?;
    warn!(
        legacy = "DOCUMD_OCR_LANG",
        primary = "DOCMD_OCR_LANG",
        "environment variable 'DOCUMD_OCR_LANG' is deprecated; use 'DOCMD_OCR_LANG' instead"
    );
    Some(legacy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_convert_command_with_flags() -> Result<(), clap::Error> {
        let cli = Cli::try_parse_from([
            "docmd",
            "convert",
            "edital.pdf",
            "-o",
            "./output",
            "--profile",
            "ai-ready",
            "--ocr",
            "auto",
            "--overwrite",
        ])?;

        match cli.command {
            Command::Convert(args) => {
                assert_eq!(args.input, PathBuf::from("edital.pdf"));
                assert_eq!(args.output, Some(PathBuf::from("./output")));
                assert_eq!(OutputProfile::from(args.profile), OutputProfile::AiReady);
                assert_eq!(OcrMode::from(args.ocr), OcrMode::Auto);
                assert!(args.overwrite);
            }
            _ => panic!("expected convert command"),
        }
        Ok(())
    }

    #[test]
    fn parses_inspect_command_with_json_flag() -> Result<(), clap::Error> {
        let cli = Cli::try_parse_from(["docmd", "inspect", "edital.pdf", "--json"])?;
        match cli.command {
            Command::Inspect(args) => {
                assert_eq!(args.input, PathBuf::from("edital.pdf"));
                assert!(args.json);
            }
            _ => panic!("expected inspect command"),
        }
        Ok(())
    }

    #[test]
    fn parses_batch_command_with_dry_run() -> Result<(), clap::Error> {
        let cli = Cli::try_parse_from([
            "docmd",
            "batch",
            "./documents",
            "-o",
            "./markdown",
            "--jobs",
            "4",
            "--no-cache",
            "--no-recursive",
            "--ocr",
            "auto",
            "--ocr-lang",
            "por+eng",
            "--no-frontmatter",
            "--dry-run",
        ])?;
        match cli.command {
            Command::Batch(args) => {
                assert_eq!(args.input_dir, PathBuf::from("./documents"));
                assert_eq!(args.output, PathBuf::from("./markdown"));
                assert_eq!(args.jobs, Some(4));
                assert!(args.flags.no_cache);
                assert!(args.flags.no_recursive);
                assert_eq!(OcrMode::from(args.ocr), OcrMode::Auto);
                assert_eq!(args.ocr_lang.as_deref(), Some("por+eng"));
                assert!(args.markdown.no_frontmatter);
                assert!(args.flags.dry_run);
            }
            _ => panic!("expected batch command"),
        }
        Ok(())
    }

    #[test]
    fn resolve_ocr_lang_prefers_explicit_and_falls_back_to_legacy_env() {
        let explicit = resolve_ocr_lang_with(Some("por+eng"), |_| Some("eng".to_owned()));
        assert_eq!(explicit.as_deref(), Some("por+eng"));

        let fallback = resolve_ocr_lang_with(None, |name| {
            (name == "DOCUMD_OCR_LANG").then(|| "por".to_owned())
        });
        assert_eq!(fallback.as_deref(), Some("por"));

        let empty = resolve_ocr_lang_with(None, |_| Some("   ".to_owned()));
        assert_eq!(empty, None);
    }
}
