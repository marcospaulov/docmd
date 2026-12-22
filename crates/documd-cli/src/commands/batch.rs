//! Handler for `documd batch`.

use documd_core::{DocuMdError, ExtractionError, ValidationError};

use crate::args::BatchArgs;

/// Validates the input directory and runs batch conversion (scheduled for M4).
pub fn run(args: &BatchArgs) -> Result<(), DocuMdError> {
    if !args.input_dir.exists() {
        return Err(ValidationError::InputNotFound {
            path: args.input_dir.clone(),
        }
        .into());
    }

    Err(ExtractionError::EngineUnavailable {
        engine: "batch-runner".to_owned(),
        reason: "Batch processing is scheduled for M4".to_owned(),
    }
    .into())
}
