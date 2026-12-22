//! Core domain models, configuration, error types, and processing contracts for `DocuMD`.
//!
//! This crate is intentionally independent of any specific PDF engine, OCR runtime,
//! or command-line interface framework.

pub mod config;
pub mod document;
pub mod error;
pub mod extractor;
pub mod pipeline;

pub use config::{ConversionConfig, OcrMode, OutputProfile};
pub use document::{
    BoundingBox, Document, DocumentClassification, DocumentElement, DocumentMetadata,
    ElementProvenance, Heading, HeadingLevel, Image, InspectionReport, List, ListItem, ListKind,
    Page, PageClassification, PageDiagnostic, PageInspection, PageNumber, Paragraph, Table,
};
pub use error::{DocuMdError, ExtractionError, OcrError, RenderError, ValidationError};
pub use extractor::{DocumentRenderer, OcrEngine, PdfExtractor};
pub use pipeline::{ConversionOutput, ConversionPipeline};
