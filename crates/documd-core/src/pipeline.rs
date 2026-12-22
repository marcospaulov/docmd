//! High-level conversion pipeline orchestrating extraction and rendering.

use std::path::Path;

use tracing::{debug, info};

use crate::config::ConversionConfig;
use crate::document::Document;
use crate::error::DocuMdError;
use crate::extractor::{DocumentRenderer, PdfExtractor};

/// Output produced by running [`ConversionPipeline::convert`].
#[derive(Debug, Clone, PartialEq)]
pub struct ConversionOutput {
    /// Extracted engine-independent document model.
    pub document: Document,
    /// Rendered Markdown string.
    pub markdown: String,
    /// Engine identifier used for extraction.
    pub engine: String,
}

/// Orchestrates PDF extraction and Markdown rendering via injected traits.
pub struct ConversionPipeline<E, R> {
    extractor: E,
    renderer: R,
}

impl<E, R> ConversionPipeline<E, R>
where
    E: PdfExtractor,
    R: DocumentRenderer,
{
    /// Creates a new pipeline using the supplied extractor and renderer.
    pub const fn new(extractor: E, renderer: R) -> Self {
        Self {
            extractor,
            renderer,
        }
    }

    /// Runs extraction and Markdown generation for a single PDF input path.
    ///
    /// # Errors
    ///
    /// Returns [`DocuMdError`] if extraction or Markdown rendering fails.
    pub fn convert(
        &self,
        input: &Path,
        config: &ConversionConfig,
    ) -> Result<ConversionOutput, DocuMdError> {
        let engine = self.extractor.engine_name();
        info!(path = %input.display(), engine, profile = %config.profile, "starting conversion");

        let document = self.extractor.extract(input)?;
        debug!(
            pages = document.page_count(),
            diagnostics = document.diagnostics.len(),
            "extraction finished"
        );

        let markdown = self.renderer.render(&document, config)?;

        Ok(ConversionOutput {
            document,
            markdown,
            engine: engine.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{
        DocumentClassification, DocumentElement, DocumentMetadata, ElementProvenance,
        InspectionReport, Page, PageClassification, PageNumber, Paragraph,
    };
    use crate::error::{ExtractionError, RenderError};

    struct StubExtractor;

    impl PdfExtractor for StubExtractor {
        fn engine_name(&self) -> &'static str {
            "stub-extractor"
        }

        fn inspect(&self, _input: &Path) -> Result<InspectionReport, ExtractionError> {
            Ok(InspectionReport {
                metadata: DocumentMetadata::default(),
                classification: DocumentClassification::TextBased,
                engine: self.engine_name().to_owned(),
                text_pages: 1,
                scanned_pages: 0,
                empty_pages: 0,
                pages: Vec::new(),
            })
        }

        fn extract(&self, _input: &Path) -> Result<Document, ExtractionError> {
            let page_one = PageNumber::new(1).map_err(|err| ExtractionError::EngineFailed {
                engine: self.engine_name().to_owned(),
                message: err.to_string(),
            })?;
            let mut doc = Document::new(
                DocumentMetadata {
                    title: Some("Sample".to_owned()),
                    author: None,
                    page_count: 1,
                    source_name: Some("sample.pdf".to_owned()),
                },
                DocumentClassification::TextBased,
            );
            doc.pages.push(Page {
                number: page_one,
                width: 595.0,
                height: 842.0,
                classification: PageClassification::TextBased,
                elements: vec![DocumentElement::Paragraph(Paragraph {
                    text: "Hello DocuMD".to_owned(),
                    provenance: ElementProvenance::new(page_one),
                })],
            });
            Ok(doc)
        }
    }

    struct StubRenderer;

    impl DocumentRenderer for StubRenderer {
        fn render(
            &self,
            document: &Document,
            _config: &ConversionConfig,
        ) -> Result<String, RenderError> {
            use std::fmt::Write;

            let mut out = String::new();
            for page in &document.pages {
                let _ = writeln!(out, "<!-- Page: {} -->", page.number);
                for element in &page.elements {
                    if let DocumentElement::Paragraph(paragraph) = element {
                        out.push_str(&paragraph.text);
                        out.push('\n');
                    }
                }
            }
            Ok(out)
        }
    }

    #[test]
    fn pipeline_orchestrates_extractor_and_renderer() -> Result<(), DocuMdError> {
        let pipeline = ConversionPipeline::new(StubExtractor, StubRenderer);
        let output = pipeline.convert(Path::new("sample.pdf"), &ConversionConfig::default())?;

        assert_eq!(output.engine, "stub-extractor");
        assert_eq!(output.document.page_count(), 1);
        assert!(output.markdown.contains("<!-- Page: 1 -->"));
        assert!(output.markdown.contains("Hello DocuMD"));
        Ok(())
    }
}
