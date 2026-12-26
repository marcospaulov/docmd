//! Command-line argument definitions using `clap` derive macros.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use documd_core::{OcrMode, OutputProfile};

/// Local-first PDF to structured, AI-ready Markdown converter.
#[derive(Debug, Parser)]
#[command(
    name = "documd",
    version,
    about = "Convert PDF study materials into structured, traceable, AI-ready Markdown locally",
    arg_required_else_help = true,
    after_help = "Examples:\n  documd inspect edital.pdf\n  documd inspect edital.pdf --json\n  documd convert edital.pdf -o ./output --profile ai-ready\n  documd batch ./documents -o ./markdown --dry-run"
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

/// Arguments for `documd convert`.
#[derive(Debug, Args)]
#[command(
    after_help = "Examples:\n  documd convert edital.pdf\n  documd convert edital.pdf -o ./output --profile ai-ready\n  documd convert edital.pdf -o - --profile compact\n  documd convert edital.pdf --ocr auto --ocr-lang por+eng\n  documd convert edital.pdf -o edital.md --overwrite --json"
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
    #[arg(long, env = "DOCUMD_OCR_LANG")]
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

/// Arguments for `documd inspect`.
#[derive(Debug, Args)]
#[command(
    after_help = "Examples:\n  documd inspect edital.pdf\n  documd inspect edital.pdf --json"
)]
pub struct InspectArgs {
    /// Path to the PDF file to inspect.
    pub input: PathBuf,

    /// Emit inspection report as JSON to stdout.
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `documd batch`.
#[derive(Debug, Args)]
#[command(
    after_help = "Examples:\n  documd batch ./documents -o ./markdown\n  documd batch ./documents -o ./markdown --profile ai-ready --dry-run"
)]
pub struct BatchArgs {
    /// Source directory containing PDF files.
    pub input_dir: PathBuf,

    /// Output directory for generated Markdown files.
    #[arg(short, long)]
    pub output: PathBuf,

    /// Markdown output profile.
    #[arg(long, value_enum, default_value_t = CliProfile::Standard)]
    pub profile: CliProfile,

    /// Optional OCR mode.
    #[arg(long, value_enum, default_value_t = CliOcrMode::Off)]
    pub ocr: CliOcrMode,

    /// Allow replacing existing output files.
    #[arg(long)]
    pub overwrite: bool,

    /// Preview which files would be converted without writing any files.
    #[arg(long)]
    pub dry_run: bool,

    /// Emit machine-readable JSON batch summary to stdout.
    #[arg(long)]
    pub json: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_convert_command_with_flags() -> Result<(), clap::Error> {
        let cli = Cli::try_parse_from([
            "documd",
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
        let cli = Cli::try_parse_from(["documd", "inspect", "edital.pdf", "--json"])?;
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
            "documd",
            "batch",
            "./documents",
            "-o",
            "./markdown",
            "--dry-run",
        ])?;
        match cli.command {
            Command::Batch(args) => {
                assert_eq!(args.input_dir, PathBuf::from("./documents"));
                assert_eq!(args.output, PathBuf::from("./markdown"));
                assert!(args.dry_run);
            }
            _ => panic!("expected batch command"),
        }
        Ok(())
    }
}
