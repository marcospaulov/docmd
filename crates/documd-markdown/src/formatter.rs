//! Profile-aware Markdown renderer turning a `documd_core::Document` into traceable Markdown.

use std::fmt::Write;

use documd_core::{
    ConversionConfig, Document, DocumentElement, DocumentRenderer, List, ListKind, OutputProfile,
    Page, PageClassification, RenderError, Table,
};

use crate::normalizer::{normalize_inline_text, normalize_text};
use crate::profile::apply_profile;
use crate::reconstructor::reconstruct_document;

/// Default Markdown formatter for `DocuMD`.
///
/// Runs structural reconstruction (headings, paragraphs, lists), applies output-profile
/// normalization (`standard`, `ai-ready`, `compact`), and renders traceable Markdown with
/// YAML frontmatter and original 1-based PDF page markers (`<!-- Page: N -->`).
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
        let mut structured = reconstruct_document(document);
        apply_profile(&mut structured, config.profile);

        let mut out = String::with_capacity(estimate_markdown_capacity(&structured));

        if config.include_frontmatter {
            write_frontmatter(&mut out, &structured, config);
        }

        for page in &structured.pages {
            render_page(&mut out, page, config);
        }

        Ok(normalize_text(&out))
    }
}

fn estimate_markdown_capacity(document: &Document) -> usize {
    let mut cap = 256_usize;
    for page in &document.pages {
        cap += 24;
        for element in &page.elements {
            cap += match element {
                DocumentElement::Heading(h) => h.text.len() + 10,
                DocumentElement::Paragraph(p) => p.text.len() + 4,
                DocumentElement::List(list) => list
                    .items
                    .iter()
                    .map(|item| item.text.len() + usize::from(item.depth) * 2 + 6)
                    .sum(),
                DocumentElement::Table(table) => {
                    let header_bytes: usize = table.headers.iter().map(|c| c.len() + 4).sum();
                    let row_bytes: usize = table
                        .rows
                        .iter()
                        .flat_map(|row| row.iter())
                        .map(|c| c.len() + 4)
                        .sum();
                    header_bytes + row_bytes + 32
                }
                DocumentElement::Image(img) => {
                    img.alt_text.as_deref().map_or(16, |alt| alt.len() + 8)
                }
            };
        }
    }
    cap
}

fn render_page(out: &mut String, page: &Page, config: &ConversionConfig) {
    if config.include_page_markers {
        let _ = writeln!(out, "<!-- Page: {} -->\n", page.number);
    }

    let mut rendered_textual = false;
    for element in &page.elements {
        if !matches!(element, DocumentElement::Image(_)) {
            rendered_textual = true;
        }
        render_element(out, element, config.profile);
    }

    if !rendered_textual {
        render_non_text_page_notice(out, page, config.profile);
    }
}

fn render_non_text_page_notice(out: &mut String, page: &Page, profile: OutputProfile) {
    match page.classification {
        PageClassification::Scanned => match profile {
            OutputProfile::Standard => {
                let _ = writeln!(
                    out,
                    "> [Page {}: scanned content requires OCR; run with `--ocr auto`]\n",
                    page.number
                );
            }
            OutputProfile::AiReady => {
                let _ = writeln!(
                    out,
                    "> [Page {}: scanned content requires OCR]\n",
                    page.number
                );
            }
            OutputProfile::Compact => {
                let _ = writeln!(
                    out,
                    "<!-- Page {}: scanned content requires OCR -->\n",
                    page.number
                );
            }
        },
        PageClassification::Empty if page.elements.is_empty() => {
            if profile == OutputProfile::Standard {
                let _ = writeln!(out, "<!-- Empty page -->\n");
            }
        }
        PageClassification::TextBased | PageClassification::Empty => {}
    }
}

fn write_frontmatter(out: &mut String, document: &Document, config: &ConversionConfig) {
    let title = infer_title(document);
    let source = document
        .metadata
        .source_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let author = document
        .metadata
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let page_count = document.metadata.page_count.max(document.pages.len());

    let _ = writeln!(out, "---");
    let _ = writeln!(out, "title: \"{}\"", escape_yaml(title));
    if let Some(author) = author {
        let _ = writeln!(out, "author: \"{}\"", escape_yaml(author));
    }
    if let Some(source) = source {
        let _ = writeln!(out, "source: \"{}\"", escape_yaml(source));
    }
    let _ = writeln!(out, "pages: {page_count}");
    let _ = writeln!(out, "classification: \"{}\"", document.classification);
    let _ = writeln!(out, "converter: \"documd\"");
    let _ = writeln!(out, "profile: \"{}\"", config.profile);
    let _ = writeln!(out, "---\n");
}

fn infer_title(document: &Document) -> &str {
    if let Some(title) = document
        .metadata
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return title;
    }

    for page in &document.pages {
        for element in &page.elements {
            if let DocumentElement::Heading(heading) = element {
                let trimmed = heading.text.trim();
                if !trimmed.is_empty() {
                    return trimmed;
                }
            }
        }
    }

    document
        .metadata
        .source_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Untitled Document")
}

fn escape_yaml(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            c => escaped.push(c),
        }
    }
    escaped
}

fn render_element(out: &mut String, element: &DocumentElement, profile: OutputProfile) {
    match element {
        DocumentElement::Heading(heading) => {
            let text = normalize_inline_text(&heading.text);
            if !text.is_empty() {
                let hashes = "#".repeat(usize::from(heading.level.as_u8()));
                let _ = writeln!(out, "{hashes} {text}\n");
            }
        }
        DocumentElement::Paragraph(paragraph) => {
            let text = normalize_inline_text(&paragraph.text);
            if !text.is_empty() {
                let _ = writeln!(out, "{text}\n");
            }
        }
        DocumentElement::List(list) => {
            render_list(out, list);
            out.push('\n');
        }
        DocumentElement::Table(table) => {
            render_table(out, table, profile);
            out.push('\n');
        }
        DocumentElement::Image(image) => {
            let alt = image
                .alt_text
                .as_deref()
                .map(normalize_image_alt)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "image".to_owned());
            let _ = writeln!(out, "![{alt}]()\n");
        }
    }
}

fn render_list(out: &mut String, list: &List) {
    // Track independent counters per nesting depth so nested ordered lists restart at `1.`.
    let mut counters: Vec<usize> = Vec::new();
    let mut prev_depth: usize = 0;

    for item in &list.items {
        let text = normalize_inline_text(&item.text);
        if text.is_empty() {
            continue;
        }
        let depth = usize::from(item.depth);
        let indent = "  ".repeat(depth);

        match list.kind {
            ListKind::Unordered => {
                let _ = writeln!(out, "{indent}- {text}");
            }
            ListKind::Ordered => {
                if depth < prev_depth {
                    counters.truncate(depth + 1);
                }
                if counters.len() <= depth {
                    counters.resize(depth + 1, 0);
                }
                counters[depth] += 1;
                let number = counters[depth];
                let _ = writeln!(out, "{indent}{number}. {text}");
                prev_depth = depth;
            }
        }
    }
}

fn render_table(out: &mut String, table: &Table, profile: OutputProfile) {
    let col_count = table
        .headers
        .len()
        .max(table.rows.iter().map(Vec::len).max().unwrap_or(0));
    if col_count == 0 {
        return;
    }

    let compact = profile == OutputProfile::Compact;
    if !table.headers.is_empty() {
        write_table_row(out, &table.headers, col_count, compact);
        write_table_separator(out, col_count, compact);
    } else if !table.rows.is_empty() {
        // GFM tables require a header row and delimiter line for valid rendering.
        write_table_row(out, &[], col_count, compact);
        write_table_separator(out, col_count, compact);
    }

    for row in &table.rows {
        write_table_row(out, row, col_count, compact);
    }
}

fn write_table_row(out: &mut String, cells: &[String], col_count: usize, compact: bool) {
    out.push('|');
    for idx in 0..col_count {
        let cell = cells
            .get(idx)
            .map(|c| escape_table_cell(&normalize_inline_text(c)))
            .unwrap_or_default();
        if compact {
            let _ = write!(out, "{cell}|");
        } else {
            let _ = write!(out, " {cell} |");
        }
    }
    out.push('\n');
}

fn write_table_separator(out: &mut String, col_count: usize, compact: bool) {
    out.push('|');
    for _ in 0..col_count {
        if compact {
            out.push_str("---|");
        } else {
            out.push_str(" --- |");
        }
    }
    out.push('\n');
}

fn escape_table_cell(cell: &str) -> String {
    cell.replace('|', "\\|")
}

fn normalize_image_alt(raw: &str) -> String {
    let normalized = normalize_inline_text(raw);
    let unwrapped = normalized
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .map_or(normalized.as_str(), str::trim);
    unwrapped.replace('[', "\\[").replace(']', "\\]")
}

#[cfg(test)]
mod tests {
    use documd_core::{
        BoundingBox, DocumentClassification, DocumentMetadata, ElementProvenance, Heading,
        HeadingLevel, Image, ListItem, PageNumber, Paragraph,
    };

    use super::*;

    #[test]
    fn renders_frontmatter_page_markers_and_elements() -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let p2 = PageNumber::new(2)?;
        let mut doc = Document::new(
            DocumentMetadata {
                title: Some("Edital Nacional".to_owned()),
                author: Some("Banca".to_owned()),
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
        assert!(md.contains("author: \"Banca\""));
        assert!(md.contains("source: \"edital.pdf\""));
        assert!(md.contains("classification: \"text-based\""));
        assert!(md.contains("profile: \"ai-ready\""));
        assert!(md.contains("<!-- Page: 1 -->"));
        assert!(md.contains("# Disposicoes Preliminares"));
        assert!(md.contains("<!-- Page: 2 -->"));
        assert!(md.contains("Segunda pagina."));
        Ok(())
    }

    #[test]
    fn infers_title_from_first_heading_when_metadata_title_is_missing()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let mut doc = Document::new(
            DocumentMetadata {
                title: None,
                author: None,
                page_count: 1,
                source_name: Some("apostila.pdf".to_owned()),
            },
            DocumentClassification::TextBased,
        );
        doc.pages.push(Page {
            number: p1,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::TextBased,
            elements: vec![DocumentElement::Paragraph(Paragraph {
                text: "Direito Administrativo".to_owned(),
                provenance: ElementProvenance {
                    page: p1,
                    bbox: Some(BoundingBox {
                        x: 72.0,
                        y: 770.0,
                        width: 220.0,
                        height: 20.0,
                    }),
                    font_size: Some(20.0),
                    is_bold: Some(true),
                    is_italic: Some(false),
                },
            })],
        });

        let md = MarkdownFormatter::new().render(&doc, &ConversionConfig::default())?;
        assert!(md.contains("title: \"Direito Administrativo\""));
        assert!(md.contains("# Direito Administrativo"));
        Ok(())
    }

    #[test]
    fn preserves_scanned_pages_with_explicit_ocr_notice_per_profile()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let mut doc = Document::new(
            DocumentMetadata {
                title: Some("Anexo Escaneado".to_owned()),
                author: None,
                page_count: 1,
                source_name: Some("scan.pdf".to_owned()),
            },
            DocumentClassification::Scanned,
        );
        doc.pages.push(Page {
            number: p1,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::Scanned,
            elements: vec![DocumentElement::Image(Image {
                alt_text: None,
                provenance: ElementProvenance::new(p1),
            })],
        });

        let standard = MarkdownFormatter::new().render(&doc, &ConversionConfig::default())?;
        assert!(standard.contains("<!-- Page: 1 -->"));
        assert!(standard.contains("![image]()"));
        assert!(standard.contains("--ocr auto"));

        let ai_ready = MarkdownFormatter::new().render(
            &doc,
            &ConversionConfig {
                profile: OutputProfile::AiReady,
                ..ConversionConfig::default()
            },
        )?;
        assert!(ai_ready.contains("<!-- Page: 1 -->"));
        assert!(!ai_ready.contains("![image]()"));
        assert!(ai_ready.contains("> [Page 1: scanned content requires OCR]"));

        let compact = MarkdownFormatter::new().render(
            &doc,
            &ConversionConfig {
                profile: OutputProfile::Compact,
                ..ConversionConfig::default()
            },
        )?;
        assert!(compact.contains("<!-- Page 1: scanned content requires OCR -->"));
        Ok(())
    }

    #[test]
    fn renders_nested_ordered_lists_and_escapes_table_pipes()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let mut doc = Document::new(
            DocumentMetadata::default(),
            DocumentClassification::TextBased,
        );
        doc.pages.push(Page {
            number: p1,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::TextBased,
            elements: vec![
                DocumentElement::List(List {
                    kind: ListKind::Ordered,
                    items: vec![
                        ListItem {
                            text: "Item A".to_owned(),
                            depth: 0,
                        },
                        ListItem {
                            text: "Subitem 1".to_owned(),
                            depth: 1,
                        },
                        ListItem {
                            text: "Subitem 2".to_owned(),
                            depth: 1,
                        },
                        ListItem {
                            text: "Item B".to_owned(),
                            depth: 0,
                        },
                    ],
                    provenance: ElementProvenance::new(p1),
                }),
                DocumentElement::Table(Table {
                    headers: vec!["Regra".to_owned(), "Expressao".to_owned()],
                    rows: vec![vec!["OU".to_owned(), "A | B".to_owned()]],
                    provenance: ElementProvenance::new(p1),
                }),
            ],
        });

        let config = ConversionConfig {
            include_frontmatter: false,
            include_page_markers: false,
            profile: OutputProfile::Compact,
            ..ConversionConfig::default()
        };
        let md = MarkdownFormatter::new().render(&doc, &config)?;
        assert!(md.contains("1. Item A\n  1. Subitem 1\n  2. Subitem 2\n2. Item B\n"));
        assert!(md.contains("|Regra|Expressao|\n|---|---|\n|OU|A \\| B|\n"));
        Ok(())
    }
}
