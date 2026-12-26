//! Structural reconstruction transforming raw extracted spans into headings, paragraphs, and lists.
//!
//! Operates strictly on engine-independent [`documd_core`] domain models so reconstruction logic
//! stays decoupled from any specific PDF extraction engine.

use std::collections::HashMap;

use documd_core::{
    BoundingBox, Document, DocumentElement, ElementProvenance, Heading, HeadingLevel, List,
    ListItem, ListKind, Page, Paragraph,
};

use crate::normalizer::{join_wrapped_lines, normalize_inline_text};

const DEFAULT_BODY_FONT_SIZE: f32 = 11.0;
const HEADING_SIZE_RATIO: f32 = 1.12;
const SAME_LINE_Y_FACTOR: f32 = 0.45;
const SAME_LINE_MAX_GAP_FACTOR: f32 = 2.5;
const PARAGRAPH_LINE_GAP_FACTOR: f32 = 1.65;
const HEADING_LINE_GAP_FACTOR: f32 = 1.5;
const LIST_INDENT_STEP_PT: f32 = 14.0;
const MAX_LIST_DEPTH: u8 = 6;

/// Reconstructs headings, paragraphs, and lists across all pages of an extracted [`Document`].
///
/// Pre-structured elements (`Heading`, `List`, `Table`, `Image`) are preserved as-is, while
/// raw `Paragraph` spans with spatial/font provenance are grouped into semantic blocks.
pub fn reconstruct_document(document: &Document) -> Document {
    let typography = DocumentTypography::analyze(document);
    let pages = document
        .pages
        .iter()
        .map(|page| reconstruct_page(page, &typography))
        .collect();

    Document {
        metadata: document.metadata.clone(),
        classification: document.classification,
        pages,
        diagnostics: document.diagnostics.clone(),
    }
}

/// Document-wide font statistics used to keep heading levels consistent across pages.
#[derive(Debug, Clone)]
struct DocumentTypography {
    body_font_size: f32,
    /// Distinct heading font-size buckets (half-point units), sorted descending.
    heading_tiers: Vec<i32>,
}

impl DocumentTypography {
    fn analyze(document: &Document) -> Self {
        let mut char_weight_by_bucket: HashMap<i32, usize> = HashMap::new();
        let mut heading_candidate_buckets: HashMap<i32, usize> = HashMap::new();

        for page in &document.pages {
            for element in &page.elements {
                let DocumentElement::Paragraph(paragraph) = element else {
                    continue;
                };
                let Some(size) = valid_font_size(paragraph.provenance.font_size) else {
                    continue;
                };
                let trimmed = paragraph.text.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let bucket = font_size_bucket(size);
                let chars = trimmed.chars().count();
                *char_weight_by_bucket.entry(bucket).or_insert(0) += chars;
                if chars <= 180 {
                    *heading_candidate_buckets.entry(bucket).or_insert(0) += 1;
                }
            }
        }

        let body_bucket = char_weight_by_bucket
            .iter()
            .max_by(|(bucket_a, weight_a), (bucket_b, weight_b)| {
                weight_a.cmp(weight_b).then_with(|| bucket_b.cmp(bucket_a))
            })
            .map(|(&bucket, _)| bucket);

        let body_font_size = body_bucket.map_or(DEFAULT_BODY_FONT_SIZE, bucket_to_font_size);
        let min_heading_size = body_font_size * HEADING_SIZE_RATIO;

        let mut heading_tiers: Vec<i32> = heading_candidate_buckets
            .into_keys()
            .filter(|&bucket| bucket_to_font_size(bucket) >= min_heading_size)
            .collect();
        heading_tiers.sort_unstable_by(|a, b| b.cmp(a));

        Self {
            body_font_size,
            heading_tiers,
        }
    }

    fn classify_heading(&self, line: &TextLine) -> Option<HeadingLevel> {
        if line.shares_visual_row {
            return None;
        }

        let char_count = line.text.chars().count();
        if char_count == 0 || char_count > 180 {
            return None;
        }

        let font_size = valid_font_size(line.provenance.font_size)?;
        let min_size_heading = self.body_font_size * HEADING_SIZE_RATIO;

        if font_size >= min_size_heading {
            // Avoid classifying long body sentences that happen to be larger as headings.
            if char_count > 80 && line.text.ends_with('.') {
                return None;
            }
            return Some(self.level_for_font_size(font_size));
        }

        // Bold standalone short lines at body font size can act as subheadings.
        let is_body_bold_heading = line.provenance.is_bold == Some(true)
            && font_size >= self.body_font_size * 0.95
            && char_count <= 100
            && !ends_with_body_punctuation(&line.text)
            && parse_list_marker(&line.text).is_none()
            && !starts_with_legal_clause(&line.text);

        if is_body_bold_heading {
            let depth = (self.heading_tiers.len() + 1).clamp(1, 6);
            return Some(level_from_rank(depth));
        }

        None
    }

    fn level_for_font_size(&self, size: f32) -> HeadingLevel {
        let target = font_size_bucket(size);
        let index = self
            .heading_tiers
            .iter()
            .enumerate()
            .min_by_key(|(_, tier)| (target - **tier).abs())
            .map_or(0, |(idx, _)| idx);

        level_from_rank(index + 1)
    }
}

fn reconstruct_page(page: &Page, typography: &DocumentTypography) -> Page {
    let mut reconstructed = Vec::with_capacity(page.elements.len());
    let mut pending_spans: Vec<&Paragraph> = Vec::new();

    for element in &page.elements {
        match element {
            DocumentElement::Paragraph(paragraph) => pending_spans.push(paragraph),
            other => {
                if !pending_spans.is_empty() {
                    reconstruct_paragraph_run(&pending_spans, typography, &mut reconstructed);
                    pending_spans.clear();
                }
                reconstructed.push(other.clone());
            }
        }
    }

    if !pending_spans.is_empty() {
        reconstruct_paragraph_run(&pending_spans, typography, &mut reconstructed);
    }

    Page {
        number: page.number,
        width: page.width,
        height: page.height,
        classification: page.classification,
        elements: reconstructed,
    }
}

/// A single visual text line assembled from one or more adjacent spans on the same baseline.
#[derive(Debug, Clone)]
struct TextLine {
    text: String,
    provenance: ElementProvenance,
    shares_visual_row: bool,
}

impl TextLine {
    fn font_size_or(&self, fallback: f32) -> f32 {
        valid_font_size(self.provenance.font_size).unwrap_or(fallback)
    }
}

fn reconstruct_paragraph_run(
    spans: &[&Paragraph],
    typography: &DocumentTypography,
    out: &mut Vec<DocumentElement>,
) {
    let lines = assemble_lines(spans, typography.body_font_size);
    let mut state = BlockBuilder::None;

    for line in lines {
        if let Some(level) = typography.classify_heading(&line) {
            state.push_heading(level, line, out);
            continue;
        }

        if let Some(marker) = parse_list_marker(&line.text) {
            state.push_list_item(marker, line, out);
            continue;
        }

        state.push_body_line(line, typography.body_font_size, out);
    }

    state.flush(out);
}

fn assemble_lines(spans: &[&Paragraph], body_font_size: f32) -> Vec<TextLine> {
    let mut lines: Vec<TextLine> = Vec::with_capacity(spans.len());

    for span in spans {
        let text = normalize_inline_text(&span.text);
        if text.is_empty() {
            continue;
        }

        let current = TextLine {
            text,
            provenance: span.provenance,
            shares_visual_row: false,
        };

        if let Some(prev) = lines.last_mut()
            && let (Some(prev_box), Some(curr_box)) =
                (prev.provenance.bbox, current.provenance.bbox)
        {
            let ref_size = prev.font_size_or(current.font_size_or(body_font_size));
            let same_baseline = (prev_box.y - curr_box.y).abs() <= ref_size * SAME_LINE_Y_FACTOR;

            if same_baseline {
                let gap = curr_box.x - (prev_box.x + prev_box.width);
                let mergeable_horizontal =
                    curr_box.x >= prev_box.x && gap < ref_size * SAME_LINE_MAX_GAP_FACTOR;

                if mergeable_horizontal {
                    merge_span_into_line(prev, &current, prev_box, curr_box);
                    continue;
                }

                // Separate visual items on the same horizontal row (e.g., table cells or columns).
                prev.shares_visual_row = true;
                let mut separate = current;
                separate.shares_visual_row = true;
                lines.push(separate);
                continue;
            }
        }

        lines.push(current);
    }

    lines
}

fn merge_span_into_line(
    target: &mut TextLine,
    addition: &TextLine,
    target_box: BoundingBox,
    addition_box: BoundingBox,
) {
    if !target.text.ends_with(' ') && !addition.text.starts_with(' ') {
        target.text.push(' ');
    }
    target.text.push_str(&addition.text);

    let left = target_box.x.min(addition_box.x);
    let right = (target_box.x + target_box.width).max(addition_box.x + addition_box.width);
    let top = target_box.y.max(addition_box.y);
    let height = target_box.height.max(addition_box.height);

    target.provenance.bbox = Some(BoundingBox {
        x: left,
        y: top,
        width: (right - left).max(0.0),
        height,
    });

    // Only keep `is_bold = Some(true)` if the entire assembled line is bold.
    target.provenance.is_bold = match (target.provenance.is_bold, addition.provenance.is_bold) {
        (Some(a), Some(b)) => Some(a && b),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };

    if let (Some(a), Some(b)) = (target.provenance.font_size, addition.provenance.font_size) {
        target.provenance.font_size = Some(a.max(b));
    }
}

enum BlockBuilder {
    None,
    Heading {
        heading: Heading,
        last_line: TextLine,
    },
    Paragraph {
        paragraph: Paragraph,
        last_line: TextLine,
    },
    List {
        list: List,
        base_x: Option<f32>,
        last_line: TextLine,
    },
}

impl BlockBuilder {
    fn flush(&mut self, out: &mut Vec<DocumentElement>) {
        match std::mem::replace(self, Self::None) {
            Self::None => {}
            Self::Heading { heading, .. } => out.push(DocumentElement::Heading(heading)),
            Self::Paragraph { paragraph, .. } => out.push(DocumentElement::Paragraph(paragraph)),
            Self::List { list, .. } => out.push(DocumentElement::List(list)),
        }
    }

    fn push_heading(
        &mut self,
        level: HeadingLevel,
        line: TextLine,
        out: &mut Vec<DocumentElement>,
    ) {
        if let Self::Heading { heading, last_line } = self
            && heading.level == level
            && should_merge_heading_line(last_line, &line)
        {
            heading.text = join_wrapped_lines(&heading.text, &line.text);
            *last_line = line;
            return;
        }

        self.flush(out);
        let heading = Heading {
            level,
            text: line.text.clone(),
            provenance: line.provenance,
        };
        *self = Self::Heading {
            heading,
            last_line: line,
        };
    }

    fn push_list_item(
        &mut self,
        marker: ParsedListMarker,
        line: TextLine,
        out: &mut Vec<DocumentElement>,
    ) {
        if let Self::List {
            list,
            base_x,
            last_line,
        } = self
            && list.kind == marker.kind
        {
            let depth = compute_list_depth(*base_x, line.provenance.bbox);
            list.items.push(ListItem {
                text: marker.item_text,
                depth,
            });
            *last_line = line;
            return;
        }

        self.flush(out);
        let base_x = line.provenance.bbox.map(|b| b.x);
        let list = List {
            kind: marker.kind,
            items: vec![ListItem {
                text: marker.item_text,
                depth: 0,
            }],
            provenance: line.provenance,
        };
        *self = Self::List {
            list,
            base_x,
            last_line: line,
        };
    }

    fn push_body_line(
        &mut self,
        line: TextLine,
        body_font_size: f32,
        out: &mut Vec<DocumentElement>,
    ) {
        // Check if this line is a wrapped continuation of the current list item.
        if let Self::List {
            list, last_line, ..
        } = self
            && should_continue_list_item(last_line, &line, body_font_size)
            && let Some(item) = list.items.last_mut()
        {
            item.text = join_wrapped_lines(&item.text, &line.text);
            *last_line = line;
            return;
        }

        // Check if this line continues the current paragraph.
        if let Self::Paragraph {
            paragraph,
            last_line,
        } = self
            && should_merge_paragraph_line(last_line, &line, body_font_size)
        {
            paragraph.text = join_wrapped_lines(&paragraph.text, &line.text);
            *last_line = line;
            return;
        }

        self.flush(out);
        let paragraph = Paragraph {
            text: line.text.clone(),
            provenance: line.provenance,
        };
        *self = Self::Paragraph {
            paragraph,
            last_line: line,
        };
    }
}

fn should_merge_heading_line(prev: &TextLine, curr: &TextLine) -> bool {
    let (Some(prev_box), Some(curr_box)) = (prev.provenance.bbox, curr.provenance.bbox) else {
        return false;
    };
    let dy = prev_box.y - curr_box.y;
    let ref_size = prev.font_size_or(DEFAULT_BODY_FONT_SIZE);
    let same_margin = (curr_box.x - prev_box.x).abs() <= 20.0;

    dy > 0.0 && dy <= ref_size * HEADING_LINE_GAP_FACTOR && same_margin
}

fn should_continue_list_item(prev: &TextLine, curr: &TextLine, body_font_size: f32) -> bool {
    if prev.shares_visual_row || curr.shares_visual_row || starts_with_legal_clause(&curr.text) {
        return false;
    }
    let (Some(prev_box), Some(curr_box)) = (prev.provenance.bbox, curr.provenance.bbox) else {
        return false;
    };

    let ref_size = prev.font_size_or(body_font_size);
    let dy = prev_box.y - curr_box.y;
    let close_vertically = dy > 0.0 && dy <= ref_size * PARAGRAPH_LINE_GAP_FACTOR;
    let aligned_with_item = curr_box.x >= prev_box.x - 4.0 && curr_box.x <= prev_box.x + 36.0;
    let same_font =
        (prev.font_size_or(body_font_size) - curr.font_size_or(body_font_size)).abs() <= 1.0;

    close_vertically && aligned_with_item && same_font
}

fn should_merge_paragraph_line(prev: &TextLine, curr: &TextLine, body_font_size: f32) -> bool {
    if prev.shares_visual_row || curr.shares_visual_row {
        return false;
    }
    if starts_with_legal_clause(&curr.text) || prev.text.ends_with(':') {
        return false;
    }

    let (Some(prev_box), Some(curr_box)) = (prev.provenance.bbox, curr.provenance.bbox) else {
        return false;
    };

    let ref_size = prev.font_size_or(body_font_size);
    let dy = prev_box.y - curr_box.y;
    let close_vertically = dy > 0.0 && dy <= ref_size * PARAGRAPH_LINE_GAP_FACTOR;
    let same_font =
        (prev.font_size_or(body_font_size) - curr.font_size_or(body_font_size)).abs() <= 1.0;

    // A noticeably larger left indent signals a new indented paragraph; a small outdent occurs
    // when the second line returns from a first-line paragraph indent to the left margin.
    let horizontal_delta = curr_box.x - prev_box.x;
    let compatible_margin = (-24.0..=12.0).contains(&horizontal_delta);

    close_vertically && same_font && compatible_margin
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedListMarker {
    kind: ListKind,
    item_text: String,
}

fn parse_list_marker(text: &str) -> Option<ParsedListMarker> {
    let trimmed = text.trim();

    // 1. Standard unordered bullet markers.
    for prefix in ["- ", "* ", "• ", "◦ ", "▪ ", "▫ ", "‣ ", "– ", "— "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let item = rest.trim();
            if !item.is_empty() {
                return Some(ParsedListMarker {
                    kind: ListKind::Unordered,
                    item_text: item.to_owned(),
                });
            }
        }
    }

    // 2. Standard decimal ordered list markers (`1. `, `2) `).
    if let Some(item) = parse_decimal_ordered_marker(trimmed) {
        return Some(ParsedListMarker {
            kind: ListKind::Ordered,
            item_text: item.to_owned(),
        });
    }

    // 3. Legal Roman numeral incisos (`I - `, `II - `, `IV – `) and alphabetic alíneas (`a) `).
    // Preserve the original legal marker text so citations remain verifiable.
    if is_roman_inciso(trimmed) || is_alpha_alinea(trimmed) {
        return Some(ParsedListMarker {
            kind: ListKind::Unordered,
            item_text: trimmed.to_owned(),
        });
    }

    None
}

fn parse_decimal_ordered_marker(text: &str) -> Option<&str> {
    let digit_count = text.bytes().take_while(u8::is_ascii_digit).count();
    if digit_count == 0 || digit_count > 3 {
        return None;
    }

    let after_digits = &text[digit_count..];
    let rest = after_digits
        .strip_prefix(". ")
        .or_else(|| after_digits.strip_prefix(") "))?;
    let trimmed = rest.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn is_roman_inciso(text: &str) -> bool {
    let Some((numeral, rest)) = text
        .split_once(" - ")
        .or_else(|| text.split_once(" – "))
        .or_else(|| text.split_once(" — "))
    else {
        return false;
    };

    !numeral.is_empty()
        && numeral.len() <= 7
        && !rest.trim().is_empty()
        && numeral
            .bytes()
            .all(|b| matches!(b, b'I' | b'V' | b'X' | b'L' | b'C'))
}

fn is_alpha_alinea(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 4
        && bytes[0].is_ascii_lowercase()
        && bytes[1] == b')'
        && bytes[2] == b' '
        && !text[3..].trim().is_empty()
}

fn starts_with_legal_clause(text: &str) -> bool {
    let trimmed = text.trim_start();
    let lower = trimmed.to_lowercase();

    lower.starts_with("art.")
        || lower.starts_with("art ")
        || lower.starts_with("artigo ")
        || lower.starts_with("paragrafo unico")
        || lower.starts_with("parágrafo único")
        || trimmed.starts_with('§')
}

fn ends_with_body_punctuation(text: &str) -> bool {
    text.ends_with('.') || text.ends_with(';') || text.ends_with(',') || text.ends_with(':')
}

fn compute_list_depth(base_x: Option<f32>, bbox: Option<BoundingBox>) -> u8 {
    let (Some(base), Some(current)) = (base_x, bbox) else {
        return 0;
    };
    let indent = (current.x - base).max(0.0);
    let mut depth = 0_u8;
    let mut threshold = LIST_INDENT_STEP_PT;
    while indent >= threshold && depth < MAX_LIST_DEPTH {
        depth += 1;
        threshold += LIST_INDENT_STEP_PT;
    }
    depth
}

fn valid_font_size(size: Option<f32>) -> Option<f32> {
    size.filter(|s| s.is_finite() && *s > 0.0)
}

fn font_size_bucket(size: f32) -> i32 {
    let scaled = (size * 2.0).round().clamp(1.0, 2000.0);
    // Bounded to [1.0, 2000.0], so truncation to i32 is lossless.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "clamped positive half-point font size always fits in i32"
    )]
    let bucket = scaled as i32;
    bucket
}

fn bucket_to_font_size(bucket: i32) -> f32 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "font size buckets are <= 2000 and representable exactly in f32"
    )]
    let size = (bucket as f32) / 2.0;
    size
}

fn level_from_rank(rank: usize) -> HeadingLevel {
    match rank {
        0 | 1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

#[cfg(test)]
mod tests {
    use documd_core::{DocumentClassification, DocumentMetadata, PageClassification, PageNumber};

    use super::*;

    fn raw_span(
        page: PageNumber,
        x: f32,
        y: f32,
        size: f32,
        bold: bool,
        text: &str,
    ) -> DocumentElement {
        let width = f32::from(u16::try_from(text.len()).unwrap_or(u16::MAX)) * (size * 0.5);
        DocumentElement::Paragraph(Paragraph {
            text: text.to_owned(),
            provenance: ElementProvenance {
                page,
                bbox: Some(BoundingBox {
                    x,
                    y,
                    width,
                    height: size,
                }),
                font_size: Some(size),
                is_bold: Some(bold),
                is_italic: Some(false),
            },
        })
    }

    #[test]
    fn reconstructs_headings_and_dehyphenated_paragraphs_across_pages()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let p2 = PageNumber::new(2)?;
        let mut doc = Document::new(
            DocumentMetadata {
                title: Some("Guia".to_owned()),
                author: None,
                page_count: 2,
                source_name: Some("guia.pdf".to_owned()),
            },
            DocumentClassification::TextBased,
        );
        doc.pages.push(Page {
            number: p1,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::TextBased,
            elements: vec![
                raw_span(
                    p1,
                    72.0,
                    770.0,
                    20.0,
                    true,
                    "Direito Constitucional - Resumo",
                ),
                raw_span(p1, 72.0, 730.0, 14.0, true, "1. Principios Fundamentais"),
                raw_span(
                    p1,
                    72.0,
                    706.0,
                    11.0,
                    false,
                    "A Republica Federativa consti-",
                ),
                raw_span(
                    p1,
                    72.0,
                    690.0,
                    11.0,
                    false,
                    "tui-se em Estado Democratico.",
                ),
            ],
        });
        doc.pages.push(Page {
            number: p2,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::TextBased,
            elements: vec![raw_span(
                p2,
                72.0,
                770.0,
                14.0,
                true,
                "2. Objetivos Fundamentais",
            )],
        });

        let rebuilt = reconstruct_document(&doc);
        let page1 = &rebuilt.pages[0].elements;
        assert!(matches!(
            &page1[0],
            DocumentElement::Heading(h) if h.level == HeadingLevel::H1
                && h.text == "Direito Constitucional - Resumo"
        ));
        assert!(matches!(
            &page1[1],
            DocumentElement::Heading(h) if h.level == HeadingLevel::H2
                && h.text == "1. Principios Fundamentais"
        ));
        assert!(matches!(
            &page1[2],
            DocumentElement::Paragraph(p)
                if p.text == "A Republica Federativa constitui-se em Estado Democratico."
        ));

        // Page 2 heading keeps consistent H2 level from document-wide typography.
        assert!(matches!(
            &rebuilt.pages[1].elements[0],
            DocumentElement::Heading(h) if h.level == HeadingLevel::H2
        ));
        Ok(())
    }

    #[test]
    fn reconstructs_unordered_nested_and_ordered_lists() -> Result<(), Box<dyn std::error::Error>> {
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
                raw_span(p1, 88.0, 650.0, 11.0, false, "- Soberania"),
                raw_span(p1, 88.0, 634.0, 11.0, false, "- Cidadania"),
                raw_span(p1, 106.0, 618.0, 11.0, false, "- Subitem aninhado"),
                raw_span(
                    p1,
                    88.0,
                    580.0,
                    11.0,
                    false,
                    "1. Construir uma sociedade livre.",
                ),
                raw_span(
                    p1,
                    88.0,
                    564.0,
                    11.0,
                    false,
                    "2. Garantir o desenvolvimento.",
                ),
            ],
        });

        let rebuilt = reconstruct_document(&doc);
        let elems = &rebuilt.pages[0].elements;
        assert!(matches!(
            &elems[0],
            DocumentElement::List(list)
                if list.kind == ListKind::Unordered
                    && list.items.len() == 3
                    && list.items[0].text == "Soberania"
                    && list.items[0].depth == 0
                    && list.items[2].text == "Subitem aninhado"
                    && list.items[2].depth == 1
        ));
        assert!(matches!(
            &elems[1],
            DocumentElement::List(list)
                if list.kind == ListKind::Ordered && list.items.len() == 2
        ));
        Ok(())
    }

    #[test]
    fn preserves_legal_articles_and_incisos_without_merging()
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
                raw_span(p1, 72.0, 780.0, 16.0, true, "EDITAL N. 01/2026"),
                raw_span(p1, 72.0, 745.0, 13.0, true, "CAPITULO I - DISPOSICOES"),
                raw_span(p1, 72.0, 720.0, 11.0, false, "Art. 1. Primeiro artigo."),
                raw_span(p1, 72.0, 704.0, 11.0, false, "Paragrafo unico. Detalhe."),
                raw_span(p1, 72.0, 688.0, 11.0, false, "Art. 2. Requisitos:"),
                raw_span(
                    p1,
                    90.0,
                    672.0,
                    11.0,
                    false,
                    "I - nacionalidade brasileira;",
                ),
                raw_span(p1, 90.0, 656.0, 11.0, false, "II - direitos politicos."),
                raw_span(p1, 90.0, 636.0, 11.0, false, "a) preencher formulario;"),
                raw_span(p1, 90.0, 620.0, 11.0, false, "b) pagar a taxa."),
            ],
        });

        let rebuilt = reconstruct_document(&doc);
        let elems = &rebuilt.pages[0].elements;

        assert!(matches!(&elems[0], DocumentElement::Heading(h) if h.level == HeadingLevel::H1));
        assert!(matches!(&elems[1], DocumentElement::Heading(h) if h.level == HeadingLevel::H2));
        assert!(
            matches!(&elems[2], DocumentElement::Paragraph(p) if p.text.starts_with("Art. 1."))
        );
        assert!(
            matches!(&elems[3], DocumentElement::Paragraph(p) if p.text.starts_with("Paragrafo unico."))
        );
        assert!(
            matches!(&elems[4], DocumentElement::Paragraph(p) if p.text.starts_with("Art. 2."))
        );
        assert!(matches!(
            &elems[5],
            DocumentElement::List(list)
                if list.kind == ListKind::Unordered
                    && list.items.len() == 4
                    && list.items[0].text == "I - nacionalidade brasileira;"
                    && list.items[2].text == "a) preencher formulario;"
        ));
        Ok(())
    }

    #[test]
    fn merges_wrapped_list_item_continuations_and_ignores_row_shared_bold_headers()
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
                raw_span(p1, 80.0, 703.0, 10.0, true, "Cargo"),
                raw_span(p1, 240.0, 703.0, 10.0, true, "Vagas"),
                raw_span(p1, 88.0, 650.0, 11.0, false, "• Primeiro item muito"),
                raw_span(p1, 96.0, 634.0, 11.0, false, "longo que continua aqui."),
            ],
        });

        let rebuilt = reconstruct_document(&doc);
        let elems = &rebuilt.pages[0].elements;

        assert!(matches!(&elems[0], DocumentElement::Paragraph(p) if p.text == "Cargo"));
        assert!(matches!(&elems[1], DocumentElement::Paragraph(p) if p.text == "Vagas"));
        assert!(matches!(
            &elems[2],
            DocumentElement::List(list)
                if list.items.len() == 1
                    && list.items[0].text == "Primeiro item muito longo que continua aqui."
        ));
        Ok(())
    }

    #[test]
    fn preserves_unpositioned_paragraphs_without_spurious_merging()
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
                DocumentElement::Paragraph(Paragraph {
                    text: "Paragrafo um.".to_owned(),
                    provenance: ElementProvenance::new(p1),
                }),
                DocumentElement::Paragraph(Paragraph {
                    text: "Paragrafo dois.".to_owned(),
                    provenance: ElementProvenance::new(p1),
                }),
            ],
        });

        let rebuilt = reconstruct_document(&doc);
        assert_eq!(rebuilt.pages[0].elements.len(), 2);
        Ok(())
    }
}
