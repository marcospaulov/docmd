//! Core domain models, configuration, error types, and processing contracts for `DocMD`.
//!
//! This crate is intentionally independent of any specific PDF engine, OCR runtime,
//! or command-line interface framework.

pub mod cache;
pub mod config;
pub mod document;
pub mod error;
pub mod extractor;
pub mod pipeline;

pub use cache::{
    CacheFingerprint, CacheManifest, LEGACY_MANIFEST_DIR_NAME, MANIFEST_DIR_NAME,
    MANIFEST_FILE_NAME, MANIFEST_SCHEMA_VERSION, ManifestEntry, normalize_relative_path,
    sha256_bytes, sha256_file,
};
pub use config::{ConversionConfig, OcrMode, OutputProfile};
pub use document::{
    BoundingBox, Document, DocumentClassification, DocumentElement, DocumentMetadata,
    ElementProvenance, Heading, HeadingLevel, Image, InspectionReport, List, ListItem, ListKind,
    Page, PageClassification, PageDiagnostic, PageInspection, PageNumber, Paragraph, Table,
};
pub use error::{DocMdError, ExtractionError, OcrError, RenderError, ValidationError};
pub use extractor::{DocumentRenderer, NoOcrEngine, OcrEngine, PdfExtractor};
pub use pipeline::{ConversionOutput, ConversionPipeline};
