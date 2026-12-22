//! Handler for `documd inspect`.

use documd_core::{DocuMdError, ExtractionError};
use documd_pdf::validate_pdf_input;

use crate::args::InspectArgs;

/// Validates the input PDF and inspects its pages (M1 will wire the validated PDF engine).
pub fn run(args: &InspectArgs) -> Result<(), DocuMdError> {
    validate_pdf_input(&args.input)?;

    Err(ExtractionError::EngineUnavailable {
        engine: "pdf-inspector".to_owned(),
        reason: "PDF inspection adapter is scheduled for M1 after PoC validation".to_owned(),
    }
    .into())
}
