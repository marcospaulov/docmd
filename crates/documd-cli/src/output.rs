//! Exit code mapping and CLI output helpers.

use std::process::ExitCode;

use documd_core::DocuMdError;

/// Maps a [`DocuMdError`] to a stable CLI exit code (`2` for validation/usage, `1` for runtime).
pub fn exit_code_for_error(error: &DocuMdError) -> ExitCode {
    match error {
        DocuMdError::Validation(_) => ExitCode::from(2),
        DocuMdError::Extraction(_)
        | DocuMdError::Ocr(_)
        | DocuMdError::Render(_)
        | DocuMdError::Io { .. } => ExitCode::from(1),
    }
}
