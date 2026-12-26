//! Page model, 1-based page numbers, and spatial bounding boxes.

use std::fmt;
use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

use crate::document::{DocumentElement, PageClassification};
use crate::error::ValidationError;

/// Validated 1-based PDF page number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PageNumber(NonZeroUsize);

impl PageNumber {
    /// Creates a 1-based [`PageNumber`].
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::InvalidPageNumber`] if `number == 0`.
    pub fn new(number: usize) -> Result<Self, ValidationError> {
        NonZeroUsize::new(number)
            .map(Self)
            .ok_or(ValidationError::InvalidPageNumber)
    }

    /// Returns the underlying 1-based `usize` value.
    pub const fn get(self) -> usize {
        self.0.get()
    }
}

impl fmt::Display for PageNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Axis-aligned bounding box in PDF points relative to the page coordinate space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    /// Left horizontal coordinate.
    pub x: f32,
    /// Top or baseline vertical coordinate.
    pub y: f32,
    /// Width of the box.
    pub width: f32,
    /// Height of the box.
    pub height: f32,
}

/// A single page extracted from a PDF document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    /// 1-based original PDF page number.
    pub number: PageNumber,
    /// Page width in PDF points.
    pub width: f32,
    /// Page height in PDF points.
    pub height: f32,
    /// Classification of this page.
    pub classification: PageClassification,
    /// Ordered structural elements extracted from this page.
    pub elements: Vec<DocumentElement>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_number_rejects_zero() {
        let result = PageNumber::new(0);
        assert!(matches!(result, Err(ValidationError::InvalidPageNumber)));
    }

    #[test]
    fn page_number_accepts_positive_values() -> Result<(), ValidationError> {
        let page = PageNumber::new(42)?;
        assert_eq!(page.get(), 42);
        assert_eq!(page.to_string(), "42");
        Ok(())
    }
}
