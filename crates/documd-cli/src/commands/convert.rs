//! Handler for `documd convert`.

use documd_core::{DocuMdError, ExtractionError};
use documd_pdf::validate_pdf_input;

use crate::args::ConvertArgs;

/// Validates the input PDF and runs conversion (M1/M2 will wire the validated PDF engine).
pub fn run(args: &ConvertArgs) -> Result<(), DocuMdError> {
    validate_pdf_input(&args.input)?;

    Err(ExtractionError::EngineUnavailable {
        engine: "pdf-inspector".to_owned(),
        reason: "PDF extraction adapter is scheduled for M1 after PoC validation".to_owned(),
    }
    .into())
}
