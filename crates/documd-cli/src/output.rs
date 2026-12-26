//! Exit code mapping, destination resolution, and atomic file output helpers.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

use documd_core::DocuMdError;

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Resolved output destination for a converted Markdown document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputDestination {
    /// Write Markdown directly to `stdout`.
    Stdout,
    /// Write Markdown atomically to a file path on disk.
    File(PathBuf),
}

/// Maps a [`DocuMdError`] to a stable CLI exit code (`2` for validation/usage, `1` for runtime).
pub fn exit_code_for_error(error: &DocuMdError) -> ExitCode {
    match error {
        DocuMdError::Validation(_) => ExitCode::from(2),
        DocuMdError::Extraction(_)
        | DocuMdError::Ocr(_)
        | DocuMdError::Render(_)
        | DocuMdError::Io { .. }
        | DocuMdError::BatchFailed { .. } => ExitCode::from(1),
    }
}

/// Resolves the output destination from the source PDF path and optional `--output` argument.
pub fn resolve_output_destination(input: &Path, output: Option<&Path>) -> OutputDestination {
    let default_filename = default_markdown_filename(input);

    let Some(target) = output else {
        return OutputDestination::File(PathBuf::from(default_filename));
    };

    if target == Path::new("-") {
        return OutputDestination::Stdout;
    }

    let raw = target.to_string_lossy();
    let ends_with_separator = raw.ends_with('/') || raw.ends_with('\\');
    let treat_as_directory = target.is_dir()
        || ends_with_separator
        || (target.extension().is_none() && !target.is_file());

    if treat_as_directory {
        OutputDestination::File(target.join(default_filename))
    } else {
        OutputDestination::File(target.to_path_buf())
    }
}

fn default_markdown_filename(input: &Path) -> String {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "output".to_owned());
    format!("{stem}.md")
}

/// Writes `contents` to `destination` atomically using a sibling temporary file and rename.
///
/// Creates missing parent directories automatically and cleans up the temporary file on failure.
///
/// # Errors
///
/// Returns [`DocuMdError::Io`] if directory creation, file writing, syncing, or renaming fails.
pub fn write_file_atomically(destination: &Path, contents: &[u8]) -> Result<(), DocuMdError> {
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    fs::create_dir_all(parent).map_err(|source| DocuMdError::Io {
        path: parent.to_path_buf(),
        source,
    })?;

    let temp_path = build_sibling_temp_path(parent, destination);
    let write_result = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)?;
        file.write_all(contents)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(source) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(DocuMdError::Io {
            path: temp_path,
            source,
        });
    }

    if let Err(source) = fs::rename(&temp_path, destination) {
        let _ = fs::remove_file(&temp_path);
        return Err(DocuMdError::Io {
            path: destination.to_path_buf(),
            source,
        });
    }

    Ok(())
}

fn build_sibling_temp_path(parent: &Path, destination: &Path) -> PathBuf {
    let pid = std::process::id();
    let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = destination.file_name().map_or_else(
        || "output.md".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    parent.join(format!(".documd.tmp.{pid}.{seq}.{file_name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_stdout_when_dash_is_given() {
        let dest = resolve_output_destination(Path::new("edital.pdf"), Some(Path::new("-")));
        assert_eq!(dest, OutputDestination::Stdout);
    }

    #[test]
    fn resolves_default_filename_in_current_dir_when_output_omitted() {
        let dest = resolve_output_destination(Path::new("docs/edital.pdf"), None);
        assert_eq!(dest, OutputDestination::File(PathBuf::from("edital.md")));
    }

    #[test]
    fn resolves_directory_target_when_extension_is_omitted() {
        let dest = resolve_output_destination(
            Path::new("docs/edital.pdf"),
            Some(Path::new("./nonexistent-output-dir")),
        );
        assert_eq!(
            dest,
            OutputDestination::File(PathBuf::from("./nonexistent-output-dir").join("edital.md"))
        );
    }

    #[test]
    fn resolves_explicit_markdown_file_path() {
        let dest = resolve_output_destination(
            Path::new("docs/edital.pdf"),
            Some(Path::new("./custom/notes.md")),
        );
        assert_eq!(
            dest,
            OutputDestination::File(PathBuf::from("./custom/notes.md"))
        );
    }

    #[test]
    fn atomic_write_creates_and_replaces_target_cleanly() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp_dir =
            std::env::temp_dir().join(format!("documd_atomic_write_test_{}", std::process::id()));
        let target = temp_dir.join("nested").join("result.md");

        write_file_atomically(&target, b"first version\n")?;
        assert_eq!(fs::read_to_string(&target)?, "first version\n");

        write_file_atomically(&target, b"second version\n")?;
        assert_eq!(fs::read_to_string(&target)?, "second version\n");

        let _ = fs::remove_dir_all(&temp_dir);
        Ok(())
    }
}
