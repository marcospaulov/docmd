//! Typed error hierarchy for `DocuMD`.

use std::path::PathBuf;

use thiserror::Error;

/// Top-level error returned by `DocuMD` operations.
#[derive(Debug, Error)]
pub enum DocuMdError {
    /// Input or output validation failed before processing.
    #[error(transparent)]
    Validation(#[from] ValidationError),

    /// PDF inspection or text/layout extraction failed.
    #[error(transparent)]
    Extraction(#[from] ExtractionError),

    /// Optional OCR processing failed.
    #[error(transparent)]
    Ocr(#[from] OcrError),

    /// Structural reconstruction or Markdown rendering failed.
    #[error(transparent)]
    Render(#[from] RenderError),

    /// Filesystem I/O operation failed.
    #[error("I/O error for '{path}': {source}")]
    Io {
        /// Path associated with the I/O failure.
        path: PathBuf,
        /// Underlying OS I/O error.
        #[source]
        source: std::io::Error,
    },

    /// One or more files failed during batch processing.
    #[error("{failed} of {total} file(s) failed during batch conversion")]
    BatchFailed {
        /// Number of failed PDF conversions.
        failed: usize,
        /// Total number of discovered PDF files.
        total: usize,
    },
}

/// Errors produced while validating inputs, paths, or output guards.
#[derive(Debug, Error)]
pub enum ValidationError {
    /// The requested input file does not exist.
    #[error("input file does not exist: '{path}'")]
    InputNotFound {
        /// Missing file path.
        path: PathBuf,
    },

    /// The input path points to a directory rather than a regular file.
    #[error("input path is not a file: '{path}'")]
    NotAFile {
        /// Invalid file path.
        path: PathBuf,
    },

    /// A path expected to be a directory is not a directory.
    #[error("path is not a directory: '{path}'")]
    NotADirectory {
        /// Invalid directory path.
        path: PathBuf,
    },

    /// Requested batch worker count is invalid.
    #[error("invalid concurrency value: --jobs must be at least 1")]
    InvalidConcurrency,

    /// The input file does not start with a valid PDF header (`%PDF-`).
    #[error("file is not a valid PDF document: '{path}'")]
    InvalidPdfHeader {
        /// Invalid input file path.
        path: PathBuf,
    },

    /// The output path already exists and overwriting was not explicitly enabled.
    #[error("output file already exists: '{path}' (pass --overwrite to replace it)")]
    OutputAlreadyExists {
        /// Existing destination path.
        path: PathBuf,
    },

    /// A page number was invalid (page numbers are 1-based).
    #[error("invalid page number: page numbers must be >= 1")]
    InvalidPageNumber,
}

/// Errors produced by a PDF extraction engine or adapter.
#[derive(Debug, Error)]
pub enum ExtractionError {
    /// The underlying engine could not open or read the PDF.
    #[error("failed to read PDF '{path}': {message}")]
    ReadFailed {
        /// Input PDF path.
        path: PathBuf,
        /// Engine error description.
        message: String,
    },

    /// The PDF is encrypted or password-protected.
    #[error("PDF is encrypted and cannot be extracted without credentials: '{path}'")]
    EncryptedPdf {
        /// Input PDF path.
        path: PathBuf,
    },

    /// The extraction backend failed on a specific page or operation.
    #[error("extraction engine '{engine}' failed: {message}")]
    EngineFailed {
        /// Name of the extraction engine.
        engine: String,
        /// Diagnostic message.
        message: String,
    },

    /// The extraction adapter has not been configured or implemented yet.
    #[error("extraction engine '{engine}' is not available: {reason}")]
    EngineUnavailable {
        /// Name of the extraction engine.
        engine: String,
        /// Explanation of why the engine is unavailable.
        reason: String,
    },
}

/// Errors produced by an optional OCR backend.
#[derive(Debug, Error)]
pub enum OcrError {
    /// OCR was requested but no OCR backend is enabled in this build.
    #[error("OCR is not enabled in this build; rebuild with the 'ocr' feature or use --ocr off")]
    NotEnabled,

    /// An OCR backend is compiled in, but its runtime dependencies are missing or unusable.
    #[error("OCR backend '{backend}' is unavailable: {reason}")]
    BackendUnavailable {
        /// Identifier of the OCR backend.
        backend: String,
        /// Actionable explanation of what is missing and how to resolve it.
        reason: String,
    },

    /// The OCR backend failed while recognizing a page.
    #[error("OCR failed on page {page}: {message}")]
    RecognitionFailed {
        /// 1-based page number.
        page: usize,
        /// Underlying OCR diagnostic.
        message: String,
    },
}

/// Errors produced during structural reconstruction or Markdown rendering.
#[derive(Debug, Error)]
pub enum RenderError {
    /// Formatting failed due to invalid internal state.
    #[error("failed to render Markdown: {message}")]
    FormattingFailed {
        /// Diagnostic detail.
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_already_exists_mentions_overwrite_flag() {
        let err = ValidationError::OutputAlreadyExists {
            path: PathBuf::from("output/edital.md"),
        };
        let message = err.to_string();
        assert!(message.contains("--overwrite"));
        assert!(message.contains("edital.md"));
    }

    #[test]
    fn validation_error_converts_into_top_level_error() {
        let err: DocuMdError = ValidationError::InvalidPageNumber.into();
        assert!(err.to_string().contains("page numbers must be >= 1"));
    }
}
