//! High-level conversion pipeline orchestrating extraction, optional selective OCR, and rendering.

use std::path::Path;

use tracing::{debug, info};

use crate::config::{ConversionConfig, OcrMode};
use crate::document::{Document, DocumentElement, PageClassification, PageDiagnostic, PageNumber};
use crate::error::{DocuMdError, OcrError};
use crate::extractor::{DocumentRenderer, NoOcrEngine, OcrEngine, PdfExtractor};

/// Output produced by running [`ConversionPipeline::convert`].
#[derive(Debug, Clone, PartialEq)]
pub struct ConversionOutput {
    /// Extracted engine-independent document model (with OCR-enriched pages when applied).
    pub document: Document,
    /// Rendered Markdown string.
    pub markdown: String,
    /// Engine identifier used for extraction.
    pub engine: String,
    /// Version identifier of the extraction engine.
    pub engine_version: String,
    /// OCR backend identifier when OCR was invoked on at least one page.
    pub ocr_backend: Option<String>,
    /// 1-based page numbers processed through the OCR backend.
    pub ocr_pages: Vec<PageNumber>,
}

/// Orchestrates PDF extraction, optional selective OCR, and Markdown rendering via injected traits.
pub struct ConversionPipeline<E, R, O = NoOcrEngine> {
    extractor: E,
    renderer: R,
    ocr: O,
}

impl<E, R> ConversionPipeline<E, R, NoOcrEngine>
where
    E: PdfExtractor,
    R: DocumentRenderer,
{
    /// Creates a new pipeline using the supplied extractor and renderer with OCR disabled.
    pub const fn new(extractor: E, renderer: R) -> Self {
        Self {
            extractor,
            renderer,
            ocr: NoOcrEngine,
        }
    }
}

impl<E, R, O> ConversionPipeline<E, R, O>
where
    E: PdfExtractor,
    R: DocumentRenderer,
    O: OcrEngine,
{
    /// Creates a new pipeline with an explicit OCR backend.
    pub const fn with_ocr(extractor: E, renderer: R, ocr: O) -> Self {
        Self {
            extractor,
            renderer,
            ocr,
        }
    }

    /// Returns a reference to the configured PDF extractor.
    pub const fn extractor(&self) -> &E {
        &self.extractor
    }

    /// Returns a reference to the configured OCR engine.
    pub const fn ocr(&self) -> &O {
        &self.ocr
    }

    /// Runs extraction, optional selective OCR, and Markdown generation for a single PDF input.
    ///
    /// # Errors
    ///
    /// Returns [`DocuMdError`] if extraction, OCR (when invoked), or Markdown rendering fails.
    pub fn convert(
        &self,
        input: &Path,
        config: &ConversionConfig,
    ) -> Result<ConversionOutput, DocuMdError> {
        let engine = self.extractor.engine_name();
        let engine_version = self.extractor.engine_version();
        info!(
            path = %input.display(),
            engine,
            profile = %config.profile,
            ocr = %config.ocr,
            "starting conversion"
        );

        // Fail fast before running extraction when forced OCR is requested without an enabled engine.
        if config.ocr == OcrMode::Force && !self.ocr.is_available() {
            return Err(OcrError::NotEnabled.into());
        }

        let mut document = self.extractor.extract(input)?;
        debug!(
            pages = document.page_count(),
            diagnostics = document.diagnostics.len(),
            "extraction finished"
        );

        let (ocr_backend, ocr_pages) = self.apply_selective_ocr(input, &mut document, config)?;

        let markdown = self.renderer.render(&document, config)?;

        Ok(ConversionOutput {
            document,
            markdown,
            engine: engine.to_owned(),
            engine_version: engine_version.to_owned(),
            ocr_backend,
            ocr_pages,
        })
    }

    fn apply_selective_ocr(
        &self,
        input: &Path,
        document: &mut Document,
        config: &ConversionConfig,
    ) -> Result<(Option<String>, Vec<PageNumber>), DocuMdError> {
        let target_indices: Vec<usize> = match config.ocr {
            OcrMode::Off => Vec::new(),
            OcrMode::Auto => document
                .pages
                .iter()
                .enumerate()
                .filter_map(|(idx, page)| {
                    (page.classification == PageClassification::Scanned).then_some(idx)
                })
                .collect(),
            OcrMode::Force => (0..document.pages.len()).collect(),
        };

        if target_indices.is_empty() {
            return Ok((None, Vec::new()));
        }

        if !self.ocr.is_available() {
            return Err(OcrError::NotEnabled.into());
        }

        let backend_name = self.ocr.backend_name();
        let mut processed_pages = Vec::with_capacity(target_indices.len());

        for idx in target_indices {
            let page = &mut document.pages[idx];
            let page_number = page.number;

            debug!(
                path = %input.display(),
                page = page_number.get(),
                backend = backend_name,
                "running selective OCR on page"
            );

            let recognized = self.ocr.recognize_page_with_lang(
                input,
                page_number,
                config.ocr_lang.as_deref(),
            )?;

            if recognized.width > 0.0 {
                page.width = recognized.width;
            }
            if recognized.height > 0.0 {
                page.height = recognized.height;
            }

            let has_text = recognized
                .elements
                .iter()
                .any(|element| !matches!(element, DocumentElement::Image(_)));

            page.elements = recognized.elements;

            // Replace stale pre-OCR warnings for this page with accurate post-OCR status.
            document
                .diagnostics
                .retain(|diag| !(diag.page == page_number && diag.message.contains("OCR")));

            if !has_text {
                document.diagnostics.push(PageDiagnostic {
                    page: page_number,
                    message: format!("OCR backend '{backend_name}' produced no text on this page"),
                });
            }

            processed_pages.push(page_number);
        }

        Ok((Some(backend_name.to_owned()), processed_pages))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::document::{
        DocumentClassification, DocumentElement, DocumentMetadata, ElementProvenance,
        InspectionReport, Page, PageClassification, PageNumber, Paragraph,
    };
    use crate::error::{ExtractionError, RenderError};

    struct StubExtractor {
        mixed: bool,
    }

    impl PdfExtractor for StubExtractor {
        fn engine_name(&self) -> &'static str {
            "stub-extractor"
        }

        fn engine_version(&self) -> &'static str {
            "1.0.0"
        }

        fn inspect(&self, _input: &Path) -> Result<InspectionReport, ExtractionError> {
            Ok(InspectionReport {
                metadata: DocumentMetadata::default(),
                classification: if self.mixed {
                    DocumentClassification::Mixed
                } else {
                    DocumentClassification::TextBased
                },
                engine: self.engine_name().to_owned(),
                text_pages: 1,
                scanned_pages: usize::from(self.mixed),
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
                    page_count: if self.mixed { 2 } else { 1 },
                    source_name: Some("sample.pdf".to_owned()),
                },
                if self.mixed {
                    DocumentClassification::Mixed
                } else {
                    DocumentClassification::TextBased
                },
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
            if self.mixed {
                let page_two = PageNumber::new(2).map_err(|err| ExtractionError::EngineFailed {
                    engine: self.engine_name().to_owned(),
                    message: err.to_string(),
                })?;
                doc.pages.push(Page {
                    number: page_two,
                    width: 595.0,
                    height: 842.0,
                    classification: PageClassification::Scanned,
                    elements: Vec::new(),
                });
                doc.diagnostics.push(PageDiagnostic {
                    page: page_two,
                    message: "page requires OCR".to_owned(),
                });
            }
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

    struct RecordingOcrEngine {
        calls: Mutex<Vec<(usize, Option<String>)>>,
        empty_output: bool,
    }

    impl RecordingOcrEngine {
        fn new(empty_output: bool) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                empty_output,
            }
        }
    }

    impl OcrEngine for RecordingOcrEngine {
        fn backend_name(&self) -> &'static str {
            "recording-ocr"
        }

        fn recognize_page(&self, input: &Path, page: PageNumber) -> Result<Page, OcrError> {
            self.recognize_page_with_lang(input, page, None)
        }

        fn recognize_page_with_lang(
            &self,
            _input: &Path,
            page: PageNumber,
            lang: Option<&str>,
        ) -> Result<Page, OcrError> {
            self.calls
                .lock()
                .expect("test mutex poisoned")
                .push((page.get(), lang.map(ToOwned::to_owned)));

            let elements = if self.empty_output {
                Vec::new()
            } else {
                vec![DocumentElement::Paragraph(Paragraph {
                    text: format!("OCR text for page {}", page.get()),
                    provenance: ElementProvenance::new(page),
                })]
            };

            Ok(Page {
                number: page,
                width: 0.0,
                height: 0.0,
                classification: PageClassification::Scanned,
                elements,
            })
        }
    }

    #[test]
    fn pipeline_orchestrates_extractor_and_renderer() -> Result<(), DocuMdError> {
        let pipeline = ConversionPipeline::new(StubExtractor { mixed: false }, StubRenderer);
        let output = pipeline.convert(Path::new("sample.pdf"), &ConversionConfig::default())?;

        assert_eq!(output.engine, "stub-extractor");
        assert_eq!(output.engine_version, "1.0.0");
        assert_eq!(output.ocr_backend, None);
        assert_eq!(output.ocr_pages, []);
        assert_eq!(output.document.page_count(), 1);
        assert!(output.markdown.contains("<!-- Page: 1 -->"));
        assert!(output.markdown.contains("Hello DocuMD"));
        Ok(())
    }

    #[test]
    fn pipeline_auto_ocr_processes_only_scanned_pages_and_clears_stale_warning()
    -> Result<(), DocuMdError> {
        let ocr = RecordingOcrEngine::new(false);
        let pipeline =
            ConversionPipeline::with_ocr(StubExtractor { mixed: true }, StubRenderer, ocr);
        let config = ConversionConfig {
            ocr: OcrMode::Auto,
            ocr_lang: Some("por+eng".to_owned()),
            ..ConversionConfig::default()
        };

        let output = pipeline.convert(Path::new("mixed.pdf"), &config)?;

        let calls = pipeline.ocr().calls.lock().expect("test mutex poisoned");
        assert_eq!(*calls, vec![(2, Some("por+eng".to_owned()))]);
        assert_eq!(output.ocr_backend.as_deref(), Some("recording-ocr"));
        assert_eq!(output.ocr_pages.len(), 1);
        assert_eq!(output.ocr_pages[0].get(), 2);
        assert_eq!(output.document.diagnostics, []);
        assert!(output.markdown.contains("Hello DocuMD"));
        assert!(output.markdown.contains("OCR text for page 2"));
        Ok(())
    }

    #[test]
    fn pipeline_force_ocr_processes_every_page() -> Result<(), DocuMdError> {
        let ocr = RecordingOcrEngine::new(false);
        let pipeline =
            ConversionPipeline::with_ocr(StubExtractor { mixed: true }, StubRenderer, ocr);
        let config = ConversionConfig {
            ocr: OcrMode::Force,
            ..ConversionConfig::default()
        };

        let output = pipeline.convert(Path::new("mixed.pdf"), &config)?;

        let calls = pipeline.ocr().calls.lock().expect("test mutex poisoned");
        assert_eq!(*calls, vec![(1, None), (2, None)]);
        assert_eq!(output.ocr_pages.len(), 2);
        assert!(output.markdown.contains("OCR text for page 1"));
        assert!(output.markdown.contains("OCR text for page 2"));
        Ok(())
    }

    #[test]
    fn pipeline_records_diagnostic_when_ocr_produces_no_text() -> Result<(), DocuMdError> {
        let ocr = RecordingOcrEngine::new(true);
        let pipeline =
            ConversionPipeline::with_ocr(StubExtractor { mixed: true }, StubRenderer, ocr);
        let config = ConversionConfig {
            ocr: OcrMode::Auto,
            ..ConversionConfig::default()
        };

        let output = pipeline.convert(Path::new("mixed.pdf"), &config)?;

        assert_eq!(output.document.diagnostics.len(), 1);
        assert_eq!(output.document.diagnostics[0].page.get(), 2);
        assert!(
            output.document.diagnostics[0]
                .message
                .contains("produced no text")
        );
        Ok(())
    }

    #[test]
    fn pipeline_fails_when_ocr_needed_with_default_no_ocr_engine() {
        let pipeline = ConversionPipeline::new(StubExtractor { mixed: true }, StubRenderer);
        let auto_result = pipeline.convert(
            Path::new("mixed.pdf"),
            &ConversionConfig {
                ocr: OcrMode::Auto,
                ..ConversionConfig::default()
            },
        );
        assert!(matches!(
            auto_result,
            Err(DocuMdError::Ocr(OcrError::NotEnabled))
        ));

        let force_result = pipeline.convert(
            Path::new("mixed.pdf"),
            &ConversionConfig {
                ocr: OcrMode::Force,
                ..ConversionConfig::default()
            },
        );
        assert!(matches!(
            force_result,
            Err(DocuMdError::Ocr(OcrError::NotEnabled))
        ));
    }

    #[test]
    fn pipeline_auto_ocr_skips_ocr_completely_on_pure_text_pdf() -> Result<(), DocuMdError> {
        let pipeline = ConversionPipeline::new(StubExtractor { mixed: false }, StubRenderer);
        let output = pipeline.convert(
            Path::new("text.pdf"),
            &ConversionConfig {
                ocr: OcrMode::Auto,
                ..ConversionConfig::default()
            },
        )?;
        assert_eq!(output.ocr_backend, None);
        assert_eq!(output.ocr_pages, []);
        Ok(())
    }
}
