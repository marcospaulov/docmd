//! Input PDF file validation before invoking expensive extraction work.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use docmd_core::{DocMdError, ValidationError};

const PDF_MAGIC: &[u8; 5] = b"%PDF-";

/// Verifies that `path` exists, is a regular file, and starts with a valid `%PDF-` header.
///
/// # Errors
///
/// Returns [`DocMdError::Validation`] if the file is missing, is a directory, or lacks a PDF
/// header, or [`DocMdError::Io`] if reading the file fails.
pub fn validate_pdf_input(path: &Path) -> Result<(), DocMdError> {
    if !path.exists() {
        return Err(ValidationError::InputNotFound {
            path: path.to_path_buf(),
        }
        .into());
    }

    if !path.is_file() {
        return Err(ValidationError::NotAFile {
            path: path.to_path_buf(),
        }
        .into());
    }

    let mut file = File::open(path).map_err(|source| DocMdError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    let mut header = [0_u8; 5];
    let bytes_read = file.read(&mut header).map_err(|source| DocMdError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    if bytes_read < PDF_MAGIC.len() || &header != PDF_MAGIC {
        return Err(ValidationError::InvalidPdfHeader {
            path: path.to_path_buf(),
        }
        .into());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_returns_input_not_found() {
        let missing = Path::new("nonexistent-file-for-docmd-test.pdf");
        let err = validate_pdf_input(missing);
        assert!(matches!(
            err,
            Err(DocMdError::Validation(
                ValidationError::InputNotFound { .. }
            ))
        ));
    }

    #[test]
    fn non_pdf_file_returns_invalid_header() -> Result<(), Box<dyn std::error::Error>> {
        let temp_path = std::env::temp_dir().join("docmd_invalid_header_test.pdf");
        std::fs::write(&temp_path, b"not a pdf file")?;
        let result = validate_pdf_input(&temp_path);
        let _ = std::fs::remove_file(&temp_path);

        assert!(matches!(
            result,
            Err(DocMdError::Validation(
                ValidationError::InvalidPdfHeader { .. }
            ))
        ));
        Ok(())
    }

    #[test]
    fn valid_pdf_header_passes_validation() -> Result<(), Box<dyn std::error::Error>> {
        let temp_path = std::env::temp_dir().join("docmd_valid_header_test.pdf");
        std::fs::write(&temp_path, b"%PDF-1.4\n%%EOF\n")?;
        let result = validate_pdf_input(&temp_path);
        let _ = std::fs::remove_file(&temp_path);

        assert!(result.is_ok());
        Ok(())
    }
}
