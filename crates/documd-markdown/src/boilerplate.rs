//! Multi-signal detection and removal of repeated page headers and footers.
//!
//! Follows the PRD structural guardrail that frequency alone must never remove legitimate body
//! content. A candidate line is classified as running boilerplate only when multiple independent
//! signals agree:
//! - Page-edge margin region (top or bottom band, never mid-page body content)
//! - Non-heading typography (never larger than body text)
//! - Vertical alignment consistency across pages
//! - Cross-page repetition with verbatim identity or a varying page-number stamp

use std::collections::{HashMap, HashSet};

use documd_core::{BoundingBox, Document, DocumentElement, Page, PageNumber, Paragraph};
use tracing::debug;

use crate::normalizer::normalize_inline_text;

const DEFAULT_BODY_FONT_SIZE: f32 = 11.0;
const TOP_MARGIN_RATIO: f32 = 0.88;
const BOTTOM_MARGIN_RATIO: f32 = 0.12;
const EXTREME_TOP_MARGIN_RATIO: f32 = 0.92;
const EXTREME_BOTTOM_MARGIN_RATIO: f32 = 0.08;
const MARGIN_PREFILTER_PAD_PT: f32 = 20.0;
const MAX_EDGE_LINES: usize = 2;
const SAME_LINE_Y_FACTOR: f32 = 0.45;
const MAX_VERTICAL_DRIFT_PT: f32 = 14.0;
const Y_BAND_STEP_PT: f32 = 12.0;
const HEADING_FONT_RATIO: f32 = 1.12;
const MAX_BOILERPLATE_FONT_RATIO: f32 = 1.05;
const SMALLER_FONT_DELTA_PT: f32 = 0.5;
const MAX_BOILERPLATE_CHARS: usize = 160;
const MAX_VERBATIM_EXTREME_CHARS: usize = 120;

/// Position of a detected repeating boilerplate element on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoilerplateZone {
    /// Running header near the top page edge.
    Header,
    /// Running footer near the bottom page edge.
    Footer,
}

/// Reason a repeated candidate passed the multi-signal boilerplate check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MatchReason {
    /// Identical text repeated across pages in the same margin band.
    Verbatim,
    /// Text matching a canonical page-number stamp whose number varies across pages.
    PageNumberPattern,
}

/// Summary of one detected header or footer pattern for traceability and testing.
#[derive(Debug, Clone, PartialEq)]
pub struct BoilerplatePattern {
    /// Whether this pattern is a running header or footer.
    pub zone: BoilerplateZone,
    /// Normalized template string (with `<page>` replacing page-number stamps).
    pub template: String,
    /// Primary matching rationale.
    pub reason: MatchReason,
    /// Number of distinct pages on which this pattern appeared.
    pub page_count: usize,
    /// 1-based page numbers where occurrences were detected.
    pub pages: Vec<PageNumber>,
}

/// Full result of running [`detect_headers_footers`] on a [`Document`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoilerplateReport {
    /// Detected running header and footer patterns.
    pub patterns: Vec<BoilerplatePattern>,
    /// Element indices to filter out, keyed by 1-based page number.
    flagged_indices: HashMap<PageNumber, HashSet<usize>>,
}

impl BoilerplateReport {
    /// Returns `true` if no repeated headers or footers were detected.
    pub fn is_empty(&self) -> bool {
        self.patterns.is_empty()
    }

    /// Returns `true` if the element at `element_index` on `page` was flagged as boilerplate.
    pub fn is_flagged(&self, page: PageNumber, element_index: usize) -> bool {
        self.flagged_indices
            .get(&page)
            .is_some_and(|indices| indices.contains(&element_index))
    }

    /// Total number of individual element spans flagged across all pages.
    pub fn flagged_element_count(&self) -> usize {
        self.flagged_indices.values().map(HashSet::len).sum()
    }
}

/// Detects repeated running headers and footers across a multi-page [`Document`].
///
/// Documents with fewer than two pages containing positioned text return an empty report.
pub fn detect_headers_footers(document: &Document) -> BoilerplateReport {
    let positioned_pages = count_positioned_text_pages(document);
    if positioned_pages < 2 {
        return BoilerplateReport::default();
    }

    let body_font_size = estimate_body_font_size(document);
    let doc_reference_height = estimate_document_reference_height(document);
    if doc_reference_height <= 0.0 {
        return BoilerplateReport::default();
    }

    let mut groups: HashMap<CandidateGroupKey, Vec<MarginCandidate>> = HashMap::new();

    for page in &document.pages {
        let effective_height = effective_page_height(page, doc_reference_height);
        if effective_height <= 0.0 {
            continue;
        }
        let candidates = extract_page_margin_candidates(page, body_font_size, effective_height);
        for candidate in candidates {
            let key = CandidateGroupKey {
                zone: candidate.zone,
                y_band: quantize_y_band(candidate.y),
                template: candidate.template.clone(),
            };
            groups.entry(key).or_default().push(candidate);
        }
    }

    let mut report = BoilerplateReport::default();

    for (key, occurrences) in groups {
        let Some(reason) =
            evaluate_candidate_group(&key, &occurrences, positioned_pages, body_font_size)
        else {
            continue;
        };

        let mut pages: Vec<PageNumber> = occurrences.iter().map(|occ| occ.page).collect();
        pages.sort_unstable();
        pages.dedup();

        for occ in &occurrences {
            let entry = report.flagged_indices.entry(occ.page).or_default();
            for &idx in &occ.element_indices {
                entry.insert(idx);
            }
        }

        debug!(
            zone = ?key.zone,
            template = %key.template,
            reason = ?reason,
            pages = pages.len(),
            total_text_pages = positioned_pages,
            "detected repeated page boilerplate"
        );

        report.patterns.push(BoilerplatePattern {
            zone: key.zone,
            template: key.template,
            reason,
            page_count: pages.len(),
            pages,
        });
    }

    report.patterns.sort_by(|a, b| {
        a.zone
            .as_sort_key()
            .cmp(&b.zone.as_sort_key())
            .then_with(|| a.template.cmp(&b.template))
    });

    report
}

/// Returns a copy of `document` with all boilerplate elements identified in `report` removed.
///
/// Original pages and page numbers are always preserved so no page is ever silently dropped.
pub fn strip_headers_footers(document: &Document, report: &BoilerplateReport) -> Document {
    if report.is_empty() {
        return document.clone();
    }

    let pages = document
        .pages
        .iter()
        .map(|page| {
            let Some(flagged) = report.flagged_indices.get(&page.number) else {
                return page.clone();
            };

            let elements = page
                .elements
                .iter()
                .enumerate()
                .filter(|(idx, _)| !flagged.contains(idx))
                .map(|(_, elem)| elem.clone())
                .collect();

            Page {
                number: page.number,
                width: page.width,
                height: page.height,
                classification: page.classification,
                elements,
            }
        })
        .collect();

    Document {
        metadata: document.metadata.clone(),
        classification: document.classification,
        pages,
        diagnostics: document.diagnostics.clone(),
    }
}

impl BoilerplateZone {
    const fn as_sort_key(self) -> u8 {
        match self {
            Self::Header => 0,
            Self::Footer => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CandidateGroupKey {
    zone: BoilerplateZone,
    y_band: i32,
    template: String,
}

#[derive(Debug, Clone)]
struct MarginLine {
    text: String,
    y: f32,
    font_size: Option<f32>,
    element_indices: Vec<usize>,
}

#[derive(Debug, Clone)]
struct MarginCandidate {
    page: PageNumber,
    zone: BoilerplateZone,
    y: f32,
    effective_height: f32,
    font_size: Option<f32>,
    raw_lower: String,
    template: String,
    page_number_stamp: Option<u32>,
    element_indices: Vec<usize>,
}

fn count_positioned_text_pages(document: &Document) -> usize {
    document
        .pages
        .iter()
        .filter(|page| {
            page.elements.iter().any(|elem| {
                matches!(
                    elem,
                    DocumentElement::Paragraph(p)
                        if p.provenance.bbox.is_some() && !p.text.trim().is_empty()
                )
            })
        })
        .count()
}

fn estimate_body_font_size(document: &Document) -> f32 {
    let mut char_weight_by_bucket: HashMap<i32, usize> = HashMap::new();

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
            *char_weight_by_bucket.entry(bucket).or_insert(0) += trimmed.chars().count();
        }
    }

    char_weight_by_bucket
        .iter()
        .max_by(|(bucket_a, weight_a), (bucket_b, weight_b)| {
            weight_a.cmp(weight_b).then_with(|| bucket_b.cmp(bucket_a))
        })
        .map_or(DEFAULT_BODY_FONT_SIZE, |(&bucket, _)| {
            bucket_to_font_size(bucket)
        })
}

fn estimate_document_reference_height(document: &Document) -> f32 {
    let mut max_height = 0.0_f32;
    for page in &document.pages {
        max_height = max_height.max(observed_page_height(page));
    }
    max_height
}

fn observed_page_height(page: &Page) -> f32 {
    let mut height = if page.height.is_finite() && page.height > 0.0 {
        page.height
    } else {
        0.0
    };
    for element in &page.elements {
        if let Some(bbox) = element.provenance().bbox
            && bbox.y.is_finite()
            && bbox.height.is_finite()
        {
            height = height.max((bbox.y + bbox.height).max(0.0));
        }
    }
    height
}

fn effective_page_height(page: &Page, doc_reference_height: f32) -> f32 {
    observed_page_height(page).max(doc_reference_height)
}

fn extract_page_margin_candidates(
    page: &Page,
    body_font_size: f32,
    effective_height: f32,
) -> Vec<MarginCandidate> {
    let visual_lines = assemble_page_visual_lines(page, body_font_size, effective_height);
    if visual_lines.is_empty() {
        return Vec::new();
    }

    let mut candidates = Vec::new();

    // Scan top edge downwards (at most `MAX_EDGE_LINES`); stop as soon as body/heading text begins.
    for line in visual_lines.iter().take(MAX_EDGE_LINES) {
        let ratio = line.y / effective_height;
        if ratio < TOP_MARGIN_RATIO || !is_eligible_margin_line(line, body_font_size) {
            break;
        }
        if let Some(candidate) =
            build_candidate(page.number, BoilerplateZone::Header, line, effective_height)
        {
            candidates.push(candidate);
        }
    }

    // Scan bottom edge upwards (at most `MAX_EDGE_LINES`); stop as soon as body content begins.
    for line in visual_lines.iter().rev().take(MAX_EDGE_LINES) {
        let ratio = line.y / effective_height;
        if ratio > BOTTOM_MARGIN_RATIO || !is_eligible_margin_line(line, body_font_size) {
            break;
        }
        if let Some(candidate) =
            build_candidate(page.number, BoilerplateZone::Footer, line, effective_height)
        {
            candidates.push(candidate);
        }
    }

    candidates
}

fn assemble_page_visual_lines(
    page: &Page,
    body_font_size: f32,
    effective_height: f32,
) -> Vec<MarginLine> {
    // Only spans near the top or bottom page edges can ever participate in running header/footer
    // lines; pre-filtering skips ~85-95% of mid-page body spans before sorting and normalization.
    let top_cutoff = effective_height * TOP_MARGIN_RATIO - MARGIN_PREFILTER_PAD_PT;
    let bottom_cutoff = effective_height * BOTTOM_MARGIN_RATIO + MARGIN_PREFILTER_PAD_PT;

    let mut positioned: Vec<(usize, &Paragraph, BoundingBox)> = page
        .elements
        .iter()
        .enumerate()
        .filter_map(|(idx, elem)| match elem {
            DocumentElement::Paragraph(paragraph) => {
                let bbox = paragraph.provenance.bbox?;
                if !bbox.x.is_finite() || !bbox.y.is_finite() {
                    return None;
                }
                if bbox.y < top_cutoff && bbox.y > bottom_cutoff {
                    return None;
                }
                Some((idx, paragraph, bbox))
            }
            _ => None,
        })
        .collect();

    if positioned.is_empty() {
        return Vec::new();
    }

    // Sort top-to-bottom (`y` descending), then left-to-right (`x` ascending).
    positioned
        .sort_by(|(_, _, a), (_, _, b)| b.y.total_cmp(&a.y).then_with(|| a.x.total_cmp(&b.x)));

    let mut rows: Vec<Vec<(usize, &Paragraph, BoundingBox)>> = Vec::new();
    for item in positioned {
        let ref_size = valid_font_size(item.1.provenance.font_size).unwrap_or(body_font_size);
        let fits_last_row = rows.last().is_some_and(|row| {
            let anchor_y = row[0].2.y;
            let anchor_size =
                valid_font_size(row[0].1.provenance.font_size).unwrap_or(body_font_size);
            let tolerance = anchor_size.max(ref_size) * SAME_LINE_Y_FACTOR;
            (anchor_y - item.2.y).abs() <= tolerance
        });

        if fits_last_row {
            if let Some(last_row) = rows.last_mut() {
                last_row.push(item);
            }
        } else {
            rows.push(vec![item]);
        }
    }

    let mut lines = Vec::with_capacity(rows.len());
    for mut row in rows {
        row.sort_by(|(_, _, a), (_, _, b)| a.x.total_cmp(&b.x));

        let mut text = String::new();
        let mut max_font: Option<f32> = None;
        let mut y_sum = 0.0_f32;
        let mut count = 0_u32;
        let mut indices = Vec::with_capacity(row.len());

        for (idx, paragraph, bbox) in row {
            let normalized = normalize_inline_text(&paragraph.text);
            if normalized.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&normalized);
            indices.push(idx);
            y_sum += bbox.y;
            count += 1;
            if let Some(size) = valid_font_size(paragraph.provenance.font_size) {
                max_font = Some(max_font.map_or(size, |prev| prev.max(size)));
            }
        }

        if count > 0 {
            #[expect(
                clippy::cast_precision_loss,
                reason = "visual row span count is tiny and exact in f32"
            )]
            let avg_y = y_sum / (count as f32);
            lines.push(MarginLine {
                text,
                y: avg_y,
                font_size: max_font,
                element_indices: indices,
            });
        }
    }

    lines
}

fn is_eligible_margin_line(line: &MarginLine, body_font_size: f32) -> bool {
    let char_count = line.text.chars().count();
    if char_count == 0 || char_count > MAX_BOILERPLATE_CHARS {
        return false;
    }

    if let Some(size) = line.font_size {
        if size >= body_font_size * HEADING_FONT_RATIO {
            return false;
        }
        if size > body_font_size * MAX_BOILERPLATE_FONT_RATIO {
            return false;
        }
    }

    !starts_with_structural_prefix(&line.text)
}

fn build_candidate(
    page: PageNumber,
    zone: BoilerplateZone,
    line: &MarginLine,
    effective_height: f32,
) -> Option<MarginCandidate> {
    let raw_lower = line.text.to_lowercase();
    let (template, stamp_number) = normalize_page_number_stamp(&raw_lower);

    if template.is_empty() {
        return None;
    }

    Some(MarginCandidate {
        page,
        zone,
        y: line.y,
        effective_height,
        font_size: line.font_size,
        raw_lower,
        template,
        page_number_stamp: stamp_number,
        element_indices: line.element_indices.clone(),
    })
}

fn evaluate_candidate_group(
    key: &CandidateGroupKey,
    occurrences: &[MarginCandidate],
    total_text_pages: usize,
    body_font_size: f32,
) -> Option<MatchReason> {
    let distinct_pages: HashSet<PageNumber> = occurrences.iter().map(|occ| occ.page).collect();
    let page_hits = distinct_pages.len();
    if page_hits < 2 {
        return None;
    }

    // Check vertical consistency across pages.
    let (min_y, max_y) = occurrences
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), occ| {
            (lo.min(occ.y), hi.max(occ.y))
        });
    if max_y - min_y > MAX_VERTICAL_DRIFT_PT {
        return None;
    }

    // Cross-page coverage requirement.
    #[expect(
        clippy::cast_precision_loss,
        reason = "document page counts fit comfortably within exact f32 mantissa"
    )]
    let coverage = (page_hits as f32) / (total_text_pages as f32);
    let passes_frequency = if total_text_pages == 2 {
        page_hits == 2
    } else {
        page_hits >= 3 || coverage >= 0.50
    };
    if !passes_frequency {
        return None;
    }

    // Evaluate typography and margin extremity corroboration signals.
    let font_sizes: Vec<f32> = occurrences.iter().filter_map(|occ| occ.font_size).collect();
    let has_smaller_font = !font_sizes.is_empty()
        && font_sizes
            .iter()
            .all(|&size| size <= body_font_size - SMALLER_FONT_DELTA_PT);

    let is_extreme_margin = occurrences.iter().all(|occ| {
        let ratio = occ.y / occ.effective_height;
        match key.zone {
            BoilerplateZone::Header => ratio >= EXTREME_TOP_MARGIN_RATIO,
            BoilerplateZone::Footer => ratio <= EXTREME_BOTTOM_MARGIN_RATIO,
        }
    });

    // Distinguish verbatim matches from varying page-number stamp matches.
    let first_raw = &occurrences[0].raw_lower;
    let is_verbatim = occurrences.iter().all(|occ| occ.raw_lower == *first_raw);

    let distinct_stamp_numbers: HashSet<u32> = occurrences
        .iter()
        .filter_map(|occ| occ.page_number_stamp)
        .collect();
    let has_varying_page_stamp = distinct_stamp_numbers.len() >= 2;

    if has_varying_page_stamp {
        // Guard against prose sentences accidentally matching a page-number stamp.
        let looks_like_prose = occurrences
            .iter()
            .any(|occ| is_prose_sentence(&occ.raw_lower));
        if looks_like_prose && !has_smaller_font {
            return None;
        }
        return Some(MatchReason::PageNumberPattern);
    }

    if is_verbatim {
        let short_enough = first_raw.chars().count() <= MAX_VERBATIM_EXTREME_CHARS;
        let looks_like_prose = is_prose_sentence(first_raw);

        if has_smaller_font && (!looks_like_prose || is_extreme_margin) {
            return Some(MatchReason::Verbatim);
        }
        if is_extreme_margin && short_enough && !looks_like_prose && coverage >= 0.60 {
            return Some(MatchReason::Verbatim);
        }
    }

    None
}

/// Normalizes canonical page-number stamps into `<page>` and returns the extracted page number.
///
/// Only recognizes structured page stamps (standalone page numbers, or stamps at the start/end
/// of a line or following a separator like `-`, `|`, `/`, `:`, `•`), deliberately ignoring
/// ordinary prose references such as `"pertence a pagina 1 do material"`.
fn normalize_page_number_stamp(lower: &str) -> (String, Option<u32>) {
    let trimmed = lower.trim();
    if let Some(num) = parse_standalone_page_token(trimmed) {
        return ("<page>".to_owned(), Some(num));
    }

    // Check if the tail or head around a boilerplate separator (` - `, ` | `, ` • `, ` – `, ` — `)
    // is a canonical page stamp (e.g. `material de estudo - pagina 1 de 4`).
    // Exclude `" / "` here so fractions like `1 / 3` are parsed whole by `strip_trailing_page_stamp`.
    for sep in [" - ", " – ", " — ", " | ", " • "] {
        if let Some((prefix, suffix)) = trimmed.rsplit_once(sep)
            && let Some(num) = parse_standalone_page_token(suffix.trim())
        {
            let prefix_clean = prefix.trim();
            if !prefix_clean.is_empty() {
                return (format!("{prefix_clean}{sep}<page>"), Some(num));
            }
        }
        if let Some((prefix, suffix)) = trimmed.split_once(sep)
            && let Some(num) = parse_standalone_page_token(prefix.trim())
        {
            let suffix_clean = suffix.trim();
            if !suffix_clean.is_empty() {
                return (format!("<page>{sep}{suffix_clean}"), Some(num));
            }
        }
    }

    // Check trailing whitespace-separated page stamp (e.g. `apostila direito pagina 1 de 4` or
    // `apostila direito 1/4`).
    if let Some((prefix, num)) = strip_trailing_page_stamp(trimmed) {
        if prefix.is_empty() {
            return ("<page>".to_owned(), Some(num));
        }
        return (format!("{prefix} <page>"), Some(num));
    }

    (trimmed.to_owned(), None)
}

fn parse_standalone_page_token(segment: &str) -> Option<u32> {
    let cleaned = segment
        .trim()
        .trim_matches(|c: char| matches!(c, '-' | '–' | '—' | '[' | ']' | '(' | ')' | '|'))
        .trim();
    if cleaned.is_empty() {
        return None;
    }

    // Pure decimal page number: `1`, `12`, `- 3 -`, `[4]`.
    if let Some(num) = parse_page_uint(cleaned) {
        return Some(num);
    }

    // Labeled page stamp: `pagina 1`, `pagina 1 de 4`, `página 2/10`, `page 3 of 12`, `pag. 5`, `p. 7`.
    for label in [
        "pagina ", "página ", "pag. ", "pág. ", "pag ", "pág ", "p. ", "page ", "pg. ", "pg ",
        "fl. ", "fls. ", "folha ",
    ] {
        if let Some(rest) = cleaned.strip_prefix(label) {
            return parse_number_or_fraction(rest.trim());
        }
    }

    // Unlabeled fraction: `1 / 4`, `1/4`, `1 de 4`, `1 of 4`.
    parse_fraction_only(cleaned)
}

fn strip_trailing_page_stamp(text: &str) -> Option<(&str, u32)> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.len() < 2 {
        return None;
    }

    // Try matching the last 1..=4 whitespace tokens as a labeled or fractional page stamp.
    for tail_len in (1..=4.min(tokens.len())).rev() {
        let tail_start = tokens.len() - tail_len;
        let tail = tokens[tail_start..].join(" ");
        let is_bare_single_number = tail_len == 1 && parse_page_uint(&tail).is_some();
        if is_bare_single_number {
            // Avoid stripping a bare trailing number inside an ordinary title/phrase unless
            // separated by a delimiter (handled above) or standalone.
            continue;
        }

        if let Some(num) = parse_standalone_page_token(&tail) {
            // Locate exact byte offset of `tail_start` in `text`.
            let prefix_words = &tokens[..tail_start];
            let prefix = if prefix_words.is_empty() {
                ""
            } else {
                let prefix_len = text.len() - tail.len();
                text[..prefix_len].trim_end()
            };
            return Some((prefix, num));
        }
    }

    None
}

fn parse_number_or_fraction(rest: &str) -> Option<u32> {
    parse_page_uint(rest).or_else(|| parse_fraction_only(rest))
}

fn parse_fraction_only(text: &str) -> Option<u32> {
    if let Some((left, right)) = text.split_once('/') {
        let a = parse_page_uint(left.trim())?;
        let b = parse_page_uint(right.trim())?;
        return (b >= a && b > 0).then_some(a);
    }

    for word in [" de ", " of "] {
        if let Some((left, right)) = text.split_once(word) {
            let a = parse_page_uint(left.trim())?;
            let b = parse_page_uint(right.trim())?;
            return (b >= a && b > 0).then_some(a);
        }
    }

    None
}

fn parse_page_uint(token: &str) -> Option<u32> {
    if token.is_empty() || token.len() > 5 || !token.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let val = token.parse::<u32>().ok()?;
    (val > 0).then_some(val)
}

fn is_prose_sentence(lower: &str) -> bool {
    let trimmed = lower.trim();
    let word_count = trimmed.split_whitespace().count();
    word_count >= 8 && trimmed.ends_with('.')
}

fn starts_with_structural_prefix(text: &str) -> bool {
    let trimmed = text.trim_start();
    trimmed.starts_with('§')
        || starts_with_ascii_ci(trimmed, "art.")
        || starts_with_ascii_ci(trimmed, "art ")
        || starts_with_ascii_ci(trimmed, "artigo ")
        || starts_with_ascii_ci(trimmed, "paragrafo ")
        || starts_with_unicode_ci(trimmed, "parágrafo ")
        || starts_with_ascii_ci(trimmed, "secao ")
        || starts_with_unicode_ci(trimmed, "seção ")
        || starts_with_ascii_ci(trimmed, "capitulo ")
        || starts_with_unicode_ci(trimmed, "capítulo ")
        || starts_with_ascii_ci(trimmed, "questao ")
        || starts_with_unicode_ci(trimmed, "questão ")
}

fn starts_with_ascii_ci(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn starts_with_unicode_ci(text: &str, lower_prefix: &str) -> bool {
    let mut text_chars = text.chars();
    for expected in lower_prefix.chars() {
        let Some(actual) = text_chars.next() else {
            return false;
        };
        let mut lower = actual.to_lowercase();
        if lower.next() != Some(expected) || lower.next().is_some() {
            return false;
        }
    }
    true
}

fn quantize_y_band(y: f32) -> i32 {
    let scaled = (y / Y_BAND_STEP_PT).round().clamp(-10_000.0, 10_000.0);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "clamped vertical band coordinate always fits in i32"
    )]
    let band = scaled as i32;
    band
}

fn valid_font_size(size: Option<f32>) -> Option<f32> {
    size.filter(|s| s.is_finite() && *s > 0.0)
}

fn font_size_bucket(size: f32) -> i32 {
    let scaled = (size * 2.0).round().clamp(1.0, 2000.0);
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

#[cfg(test)]
mod tests {
    use documd_core::{
        DocumentClassification, DocumentMetadata, ElementProvenance, PageClassification,
    };

    use super::*;

    fn span(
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

    fn make_four_page_header_footer_doc() -> Result<Document, Box<dyn std::error::Error>> {
        let mut doc = Document::new(
            DocumentMetadata {
                title: Some("Apostila".to_owned()),
                author: None,
                page_count: 4,
                source_name: Some("headers-footers.pdf".to_owned()),
            },
            DocumentClassification::TextBased,
        );

        for idx in 1..=4 {
            let p = PageNumber::new(idx)?;
            doc.pages.push(Page {
                number: p,
                width: 595.0,
                height: 821.0,
                classification: PageClassification::TextBased,
                elements: vec![
                    span(
                        p,
                        72.0,
                        812.0,
                        9.0,
                        false,
                        "EDITAL N. 01/2026 - CONCURSO PUBLICO NACIONAL",
                    ),
                    span(
                        p,
                        72.0,
                        740.0,
                        14.0,
                        true,
                        &format!("Secao {idx} - Conteudo Programatico"),
                    ),
                    span(
                        p,
                        72.0,
                        712.0,
                        11.0,
                        false,
                        &format!(
                            "Este paragrafo pertence exclusivamente a pagina {idx} do material de revisao."
                        ),
                    ),
                    span(
                        p,
                        72.0,
                        694.0,
                        11.0,
                        false,
                        &format!(
                            "Topico {idx}.1: Estudo dirigido com referencias rastreaveis por pagina."
                        ),
                    ),
                    span(
                        p,
                        72.0,
                        32.0,
                        9.0,
                        false,
                        &format!("Material de Estudo - Pagina {idx} de 4"),
                    ),
                ],
            });
        }

        Ok(doc)
    }

    #[test]
    fn detects_and_strips_repeated_header_and_numbered_footer_only()
    -> Result<(), Box<dyn std::error::Error>> {
        let doc = make_four_page_header_footer_doc()?;
        let report = detect_headers_footers(&doc);

        assert_eq!(report.patterns.len(), 2);
        assert_eq!(report.flagged_element_count(), 8);

        assert_eq!(report.patterns[0].zone, BoilerplateZone::Header);
        assert_eq!(report.patterns[0].reason, MatchReason::Verbatim);
        assert_eq!(report.patterns[0].page_count, 4);

        assert_eq!(report.patterns[1].zone, BoilerplateZone::Footer);
        assert_eq!(report.patterns[1].reason, MatchReason::PageNumberPattern);
        assert_eq!(report.patterns[1].template, "material de estudo - <page>");
        assert_eq!(report.patterns[1].page_count, 4);

        let cleaned = strip_headers_footers(&doc, &report);
        assert_eq!(cleaned.pages.len(), 4);
        for (i, page) in cleaned.pages.iter().enumerate() {
            assert_eq!(page.elements.len(), 3);
            let idx = i + 1;
            assert!(matches!(
                &page.elements[0],
                DocumentElement::Paragraph(p) if p.text == format!("Secao {idx} - Conteudo Programatico")
            ));
            assert!(matches!(
                &page.elements[1],
                DocumentElement::Paragraph(p) if p.text.contains("exclusivamente a pagina")
            ));
        }
        Ok(())
    }

    #[test]
    fn never_removes_frequent_body_text_regardless_of_repetition()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut doc = Document::new(
            DocumentMetadata::default(),
            DocumentClassification::TextBased,
        );

        for idx in 1..=5 {
            let p = PageNumber::new(idx)?;
            doc.pages.push(Page {
                number: p,
                width: 595.0,
                height: 842.0,
                classification: PageClassification::TextBased,
                elements: vec![
                    span(p, 72.0, 620.0, 11.0, false, "Paragrafo unico."),
                    span(p, 72.0, 500.0, 9.0, false, "OBSERVACAO IMPORTANTE"),
                    span(
                        p,
                        72.0,
                        420.0,
                        11.0,
                        false,
                        &format!("Conteudo da pagina {idx}."),
                    ),
                ],
            });
        }

        let report = detect_headers_footers(&doc);
        assert!(report.is_empty());
        assert_eq!(report.flagged_element_count(), 0);
        Ok(())
    }

    #[test]
    fn never_removes_single_page_header_or_footer() -> Result<(), Box<dyn std::error::Error>> {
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
                span(p1, 72.0, 812.0, 9.0, false, "Cabecalho Unico"),
                span(p1, 72.0, 700.0, 11.0, false, "Corpo do texto."),
                span(p1, 72.0, 32.0, 9.0, false, "Pagina 1 de 1"),
            ],
        });

        let report = detect_headers_footers(&doc);
        assert!(report.is_empty());
        Ok(())
    }

    #[test]
    fn detects_split_span_footer_and_bare_page_numbers() -> Result<(), Box<dyn std::error::Error>> {
        let mut doc = Document::new(
            DocumentMetadata::default(),
            DocumentClassification::TextBased,
        );

        for idx in 1..=3 {
            let p = PageNumber::new(idx)?;
            doc.pages.push(Page {
                number: p,
                width: 595.0,
                height: 842.0,
                classification: PageClassification::TextBased,
                elements: vec![
                    span(
                        p,
                        72.0,
                        700.0,
                        11.0,
                        false,
                        &format!("Texto da pagina {idx}."),
                    ),
                    span(p, 72.0, 36.0, 9.0, false, "Curso Preparatorio"),
                    span(p, 480.0, 36.0, 9.0, false, &format!("{idx} / 3")),
                ],
            });
        }

        let report = detect_headers_footers(&doc);
        assert_eq!(report.patterns.len(), 1);
        assert_eq!(report.patterns[0].zone, BoilerplateZone::Footer);
        assert_eq!(report.patterns[0].reason, MatchReason::PageNumberPattern);
        assert_eq!(report.flagged_element_count(), 6);

        let cleaned = strip_headers_footers(&doc, &report);
        for page in &cleaned.pages {
            assert_eq!(page.elements.len(), 1);
        }
        Ok(())
    }

    #[test]
    fn detects_standalone_numeric_footer_across_pages() -> Result<(), Box<dyn std::error::Error>> {
        let mut doc = Document::new(
            DocumentMetadata::default(),
            DocumentClassification::TextBased,
        );

        for idx in 1..=3 {
            let p = PageNumber::new(idx)?;
            doc.pages.push(Page {
                number: p,
                width: 595.0,
                height: 842.0,
                classification: PageClassification::TextBased,
                elements: vec![
                    span(
                        p,
                        72.0,
                        700.0,
                        11.0,
                        false,
                        &format!("Capitulo {idx} texto."),
                    ),
                    span(p, 290.0, 28.0, 10.0, false, &format!("- {idx} -")),
                ],
            });
        }

        let report = detect_headers_footers(&doc);
        assert_eq!(report.patterns.len(), 1);
        assert_eq!(report.patterns[0].template, "<page>");
        assert_eq!(report.flagged_element_count(), 3);
        Ok(())
    }

    #[test]
    fn preserves_sparse_last_page_body_using_document_reference_height()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut doc = Document::new(
            DocumentMetadata::default(),
            DocumentClassification::TextBased,
        );

        for idx in 1..=3 {
            let p = PageNumber::new(idx)?;
            let elements = if idx < 3 {
                vec![
                    span(p, 72.0, 812.0, 9.0, false, "Cabecalho Oficial"),
                    span(p, 72.0, 650.0, 11.0, false, "Texto normal da pagina."),
                ]
            } else {
                // Sparse page whose own max_y is only 520: must NOT mistake y=500 for top margin.
                vec![span(p, 72.0, 500.0, 9.0, false, "Cabecalho Oficial")]
            };
            doc.pages.push(Page {
                number: p,
                width: 595.0,
                height: if idx < 3 { 821.0 } else { 509.0 },
                classification: PageClassification::TextBased,
                elements,
            });
        }

        let report = detect_headers_footers(&doc);
        assert_eq!(report.patterns.len(), 1);
        assert_eq!(report.patterns[0].page_count, 2);
        assert!(!report.is_flagged(PageNumber::new(3)?, 0));
        Ok(())
    }

    #[test]
    fn page_stamp_normalizer_ignores_inline_prose_references() {
        let prose = "este paragrafo pertence exclusivamente a pagina 1 do material de revisao.";
        let (template, num) = normalize_page_number_stamp(prose);
        assert_eq!(template, prose);
        assert_eq!(num, None);

        let footer = "material de estudo - pagina 2 de 4";
        let (template, num) = normalize_page_number_stamp(footer);
        assert_eq!(template, "material de estudo - <page>");
        assert_eq!(num, Some(2));
    }
}
