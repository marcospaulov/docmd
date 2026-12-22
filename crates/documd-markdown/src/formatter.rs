//! Markdown renderer turning a `documd_core::Document` into traceable Markdown.

use std::fmt::Write;

use documd_core::{
    ConversionConfig, Document, DocumentElement, DocumentRenderer, ListKind, RenderError, Table,
};

use crate::normalizer::normalize_text;

/// Default Markdown formatter for `DocuMD`.
#[derive(Debug, Default, Clone, Copy)]
pub struct MarkdownFormatter;

impl MarkdownFormatter {
    /// Creates a new [`MarkdownFormatter`].
    pub const fn new() -> Self {
        Self
    }
}

impl DocumentRenderer for MarkdownFormatter {
    fn render(
        &self,
        document: &Document,
        config: &ConversionConfig,
    ) -> Result<String, RenderError> {
        let mut out = String::new();

        if config.include_frontmatter {
            write_frontmatter(&mut out, document, config);
        }

        for page in &document.pages {
            if config.include_page_markers {
                let _ = writeln!(out, "<!-- Page: {} -->\n", page.number);
            }

            for element in &page.elements {
                render_element(&mut out, element);
            }
        }

        Ok(normalize_text(&out))
    }
}

fn write_frontmatter(out: &mut String, document: &Document, config: &ConversionConfig) {
    let title = document
        .metadata
        .title
        .as_deref()
        .or(document.metadata.source_name.as_deref())
        .unwrap_or("Untitled Document");
    let source = document.metadata.source_name.as_deref().unwrap_or("");

    let _ = writeln!(out, "---");
    let _ = writeln!(out, "title: \"{}\"", escape_yaml(title));
    if !source.is_empty() {
        let _ = writeln!(out, "source: \"{}\"", escape_yaml(source));
    }
    let _ = writeln!(out, "pages: {}", document.metadata.page_count);
    let _ = writeln!(out, "converter: \"documd\"");
    let _ = writeln!(out, "profile: \"{}\"", config.profile);
    let _ = writeln!(out, "---\n");
}

fn escape_yaml(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn render_element(out: &mut String, element: &DocumentElement) {
    match element {
        DocumentElement::Heading(heading) => {
            let hashes = "#".repeat(usize::from(heading.level.as_u8()));
            let _ = writeln!(out, "{hashes} {}\n", heading.text.trim());
        }
        DocumentElement::Paragraph(paragraph) => {
            let text = paragraph.text.trim();
            if !text.is_empty() {
                let _ = writeln!(out, "{text}\n");
            }
        }
        DocumentElement::List(list) => {
            for (idx, item) in list.items.iter().enumerate() {
                let indent = "  ".repeat(usize::from(item.depth));
                match list.kind {
                    ListKind::Unordered => {
                        let _ = writeln!(out, "{indent}- {}", item.text.trim());
                    }
                    ListKind::Ordered => {
                        let _ = writeln!(out, "{indent}{}. {}", idx + 1, item.text.trim());
                    }
                }
            }
            out.push('\n');
        }
        DocumentElement::Table(table) => {
            render_table(out, table);
            out.push('\n');
        }
        DocumentElement::Image(image) => {
            let alt = image.alt_text.as_deref().unwrap_or("image");
            let _ = writeln!(out, "![{alt}]()\n");
        }
    }
}

fn render_table(out: &mut String, table: &Table) {
    if !table.headers.is_empty() {
        let _ = writeln!(out, "| {} |", table.headers.join(" | "));
        let separator = vec!["---"; table.headers.len()].join(" | ");
        let _ = writeln!(out, "| {separator} |");
    }
    for row in &table.rows {
        let _ = writeln!(out, "| {} |", row.join(" | "));
    }
}

#[cfg(test)]
mod tests {
    use documd_core::{
        DocumentClassification, DocumentMetadata, ElementProvenance, Heading, HeadingLevel,
        OutputProfile, Page, PageClassification, PageNumber, Paragraph,
    };

    use super::*;

    #[test]
    fn renders_frontmatter_page_markers_and_elements() -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let p2 = PageNumber::new(2)?;
        let mut doc = Document::new(
            DocumentMetadata {
                title: Some("Edital Nacional".to_owned()),
                author: None,
                page_count: 2,
                source_name: Some("edital.pdf".to_owned()),
            },
            DocumentClassification::TextBased,
        );
        doc.pages.push(Page {
            number: p1,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::TextBased,
            elements: vec![
                DocumentElement::Heading(Heading {
                    level: HeadingLevel::H1,
                    text: "Disposicoes Preliminares".to_owned(),
                    provenance: ElementProvenance::new(p1),
                }),
                DocumentElement::Paragraph(Paragraph {
                    text: "Primeiro paragrafo.".to_owned(),
                    provenance: ElementProvenance::new(p1),
                }),
            ],
        });
        doc.pages.push(Page {
            number: p2,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::TextBased,
            elements: vec![DocumentElement::Paragraph(Paragraph {
                text: "Segunda pagina.".to_owned(),
                provenance: ElementProvenance::new(p2),
            })],
        });

        let config = ConversionConfig {
            profile: OutputProfile::AiReady,
            ..ConversionConfig::default()
        };

        let md = MarkdownFormatter::new().render(&doc, &config)?;
        assert!(md.contains("title: \"Edital Nacional\""));
        assert!(md.contains("profile: \"ai-ready\""));
        assert!(md.contains("<!-- Page: 1 -->"));
        assert!(md.contains("# Disposicoes Preliminares"));
        assert!(md.contains("<!-- Page: 2 -->"));
        assert!(md.contains("Segunda pagina."));
        Ok(())
    }
}
