//! Spatial grid table detection and reconstruction from multi-column regions.
//!
//! Distinguishes structured tables (2+ aligned columns with short/tabular cells, optional header
//! rows, and grid spacing) from multi-column prose (continuous wrapped sentences, hyphenated
//! line breaks, and independent column subheadings) using only engine-independent
//! [`documd_core`] spatial and typographic metadata.

use documd_core::{BoundingBox, ElementProvenance, Table};

use crate::normalizer::join_wrapped_lines;
use crate::reading_order::{MultiColumnRegion, TextLine, assign_column_index};

const WRAPPED_CELL_MAX_DY_FACTOR: f32 = 1.45;
const HEADING_FONT_RATIO: f32 = 1.15;
const GENEROUS_ROW_GAP_FACTOR: f32 = 1.65;
const TIGHT_PROSE_GAP_FACTOR: f32 = 1.55;

/// Attempts to classify a [`MultiColumnRegion`] as a structured table and reconstruct it into a
/// [`documd_core::Table`].
///
/// Returns `None` when the region exhibits multi-column prose characteristics (such as cross-row
/// sentence wrapping, hyphenation, or wide running paragraphs) so the caller can fall back to
/// sequential column reading order.
pub fn try_reconstruct_table(region: &MultiColumnRegion, body_font_size: f32) -> Option<Table> {
    let col_count = region.columns.len();
    if col_count < 2 || region.rows.len() < 2 {
        return None;
    }

    let raw_rows = build_grid_rows(region);
    let multi_filled_rows = raw_rows.iter().filter(|r| r.filled_count() >= 2).count();
    if multi_filled_rows < 2 {
        return None;
    }

    let collapsed_rows = collapse_wrapped_cell_rows(raw_rows, body_font_size);
    if collapsed_rows.len() < 2 {
        return None;
    }

    if !is_tabular_grid(&collapsed_rows, col_count, body_font_size) {
        return None;
    }

    let provenance = compute_table_provenance(region)?;
    let first_row_is_header = is_likely_header_row(&collapsed_rows, col_count);

    let (headers, data_rows) = if first_row_is_header {
        let headers = row_texts(&collapsed_rows[0]);
        let rows = collapsed_rows[1..].iter().map(row_texts).collect();
        (headers, rows)
    } else {
        let rows = collapsed_rows.iter().map(row_texts).collect();
        (Vec::new(), rows)
    };

    Some(Table {
        headers,
        rows: data_rows,
        provenance,
    })
}

#[derive(Debug, Clone)]
struct GridCell {
    text: String,
    font_size: Option<f32>,
    is_bold: Option<bool>,
}

#[derive(Debug, Clone)]
struct GridRow {
    y: f32,
    cells: Vec<Option<GridCell>>,
}

impl GridRow {
    fn filled_count(&self) -> usize {
        self.cells.iter().filter(|c| c.is_some()).count()
    }

    fn avg_font_size(&self, fallback: f32) -> f32 {
        let mut sum = 0.0_f32;
        let mut count = 0_u32;
        for cell in self.cells.iter().flatten() {
            if let Some(size) = cell.font_size
                && size.is_finite()
                && size > 0.0
            {
                sum += size;
                count += 1;
            }
        }
        if count == 0 {
            fallback
        } else {
            #[expect(
                clippy::cast_precision_loss,
                reason = "row column count is small and exact in f32"
            )]
            let avg = sum / (count as f32);
            avg
        }
    }

    fn bold_ratio(&self) -> f32 {
        let mut bold = 0_u32;
        let mut total = 0_u32;
        for cell in self.cells.iter().flatten() {
            total += 1;
            if cell.is_bold == Some(true) {
                bold += 1;
            }
        }
        if total == 0 {
            0.0
        } else {
            #[expect(
                clippy::cast_precision_loss,
                reason = "row column count is small and exact in f32"
            )]
            let ratio = (bold as f32) / (total as f32);
            ratio
        }
    }
}

fn build_grid_rows(region: &MultiColumnRegion) -> Vec<GridRow> {
    let col_count = region.columns.len();
    let mut rows = Vec::with_capacity(region.rows.len());

    for visual_row in &region.rows {
        let mut cells: Vec<Option<GridCell>> = vec![None; col_count];
        for segment in &visual_row.segments {
            let col_idx = assign_column_index(segment, &region.columns);
            merge_into_cell(&mut cells[col_idx], segment);
        }
        rows.push(GridRow {
            y: visual_row.y,
            cells,
        });
    }

    rows
}

fn merge_into_cell(slot: &mut Option<GridCell>, segment: &TextLine) {
    match slot {
        Some(existing) => {
            if !existing.text.ends_with(' ') && !segment.text.starts_with(' ') {
                existing.text.push(' ');
            }
            existing.text.push_str(&segment.text);
            existing.is_bold = match (existing.is_bold, segment.provenance.is_bold) {
                (Some(a), Some(b)) => Some(a && b),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            if let (Some(a), Some(b)) = (existing.font_size, segment.provenance.font_size) {
                existing.font_size = Some(a.max(b));
            }
        }
        None => {
            *slot = Some(GridCell {
                text: segment.text.clone(),
                font_size: segment.provenance.font_size,
                is_bold: segment.provenance.is_bold,
            });
        }
    }
}

/// Merges single-cell wrapped continuation lines into the immediately preceding table row when
/// vertical spacing is tighter than standard row spacing and typography matches.
fn collapse_wrapped_cell_rows(rows: Vec<GridRow>, body_font_size: f32) -> Vec<GridRow> {
    if rows.len() < 3 {
        return rows;
    }

    let typical_multi_dy = median_multi_row_gap(&rows);
    let mut collapsed: Vec<GridRow> = Vec::with_capacity(rows.len());

    for row in rows {
        let should_merge_into_prev = if let Some(prev) = collapsed.last() {
            can_merge_wrapped_row(prev, &row, body_font_size, typical_multi_dy)
        } else {
            false
        };

        if should_merge_into_prev && let Some(prev) = collapsed.last_mut() {
            for (prev_slot, curr_slot) in prev.cells.iter_mut().zip(row.cells) {
                if let (Some(prev_cell), Some(curr_cell)) = (prev_slot, curr_slot) {
                    prev_cell.text = join_wrapped_lines(&prev_cell.text, &curr_cell.text);
                }
            }
            continue;
        }

        collapsed.push(row);
    }

    collapsed
}

fn can_merge_wrapped_row(
    prev: &GridRow,
    curr: &GridRow,
    body_font_size: f32,
    typical_multi_dy: Option<f32>,
) -> bool {
    if curr.filled_count() != 1 || prev.filled_count() < 2 {
        return false;
    }

    // Do not merge a regular continuation line into a bold header row.
    if prev.bold_ratio() >= 0.75 && curr.bold_ratio() < 0.5 {
        return false;
    }

    let dy = prev.y - curr.y;
    let ref_size = prev.avg_font_size(body_font_size);
    if dy <= 0.0 || dy > ref_size * WRAPPED_CELL_MAX_DY_FACTOR {
        return false;
    }

    // If normal table rows are noticeably farther apart, tight spacing confirms a wrapped cell.
    if let Some(typical_dy) = typical_multi_dy
        && dy >= typical_dy * 0.85
    {
        return false;
    }

    // The single filled cell must align under an already-populated cell in `prev`.
    curr.cells
        .iter()
        .enumerate()
        .find_map(|(idx, slot)| slot.as_ref().map(|cell| (idx, cell)))
        .is_some_and(|(idx, curr_cell)| {
            prev.cells[idx].as_ref().is_some_and(|prev_cell| {
                !is_tabular_value(&curr_cell.text) && !prev_cell.text.is_empty()
            })
        })
}

fn median_multi_row_gap(rows: &[GridRow]) -> Option<f32> {
    let mut gaps: Vec<f32> = Vec::new();
    let mut prev_multi_y: Option<f32> = None;

    for row in rows {
        if row.filled_count() >= 2 {
            if let Some(py) = prev_multi_y {
                let dy = py - row.y;
                if dy > 0.0 {
                    gaps.push(dy);
                }
            }
            prev_multi_y = Some(row.y);
        }
    }

    median_f32(&mut gaps)
}

fn is_tabular_grid(rows: &[GridRow], col_count: usize, body_font_size: f32) -> bool {
    // 1. Prose vetoes: reject multi-column running prose immediately.
    if has_vertical_hyphen_wrap(rows, col_count) {
        return false;
    }

    let (continuation_pairs, eligible_pairs) = count_prose_continuations(rows, col_count);
    if continuation_pairs >= 2 {
        return false;
    }
    if eligible_pairs > 0 {
        #[expect(
            clippy::cast_precision_loss,
            reason = "small pair counts fit comfortably in f32"
        )]
        let continuation_ratio = (continuation_pairs as f32) / (eligible_pairs as f32);
        if continuation_ratio >= 0.30 {
            return false;
        }
    }

    let body_rows = if rows.len() >= 2 { &rows[1..] } else { rows };
    let has_tabular_col = (0..col_count).any(|col| is_tabular_value_column(body_rows, col));
    let has_bold_header = rows[0].bold_ratio() >= 0.50 && average_bold_ratio(body_rows) < 0.35;

    let ref_size = average_row_font_size(body_rows, body_font_size);
    let median_dy = median_all_row_gaps(rows);
    let generous_row_spacing = median_dy.is_some_and(|dy| dy >= ref_size * GENEROUS_ROW_GAP_FACTOR);
    let tight_prose_spacing = median_dy.is_some_and(|dy| dy <= ref_size * TIGHT_PROSE_GAP_FACTOR);

    let row0_is_heading_sized = rows[0].avg_font_size(ref_size) >= ref_size * HEADING_FONT_RATIO;
    let body_avg_words_per_col = average_words_per_column(body_rows, col_count);
    let all_cols_long_prose = body_avg_words_per_col.iter().all(|&avg| avg >= 4.0);

    // Reject side-by-side column subheadings (e.g. 13pt bold) above wide prose paragraphs.
    if row0_is_heading_sized && all_cols_long_prose && !has_tabular_col {
        return false;
    }

    // Reject 2-column prose blocks with long lines, tight leading, and no tabular values.
    if col_count == 2
        && body_avg_words_per_col.iter().all(|&avg| avg >= 4.5)
        && tight_prose_spacing
        && !has_tabular_col
    {
        return false;
    }

    // 2. Positive tabular grid criteria.
    let fill_ratio = grid_fill_ratio(rows, col_count);
    let multi_row_ratio = multi_cell_row_ratio(rows);
    let median_words = median_cell_word_count(rows);
    let short_atomic_cells = if col_count >= 3 {
        median_words <= 4.0
    } else {
        median_words <= 3.0
    };

    if col_count >= 3 {
        if fill_ratio < 0.50 || multi_row_ratio < 0.60 {
            return false;
        }
        return short_atomic_cells || has_tabular_col || has_bold_header || generous_row_spacing;
    }

    // Strict criteria for 2-column tables to avoid false positives on 2-column handouts.
    if fill_ratio < 0.65 || multi_row_ratio < 0.70 {
        return false;
    }

    (has_tabular_col && (short_atomic_cells || has_bold_header || generous_row_spacing))
        || (has_bold_header && short_atomic_cells && !row0_is_heading_sized)
        || (short_atomic_cells && generous_row_spacing)
}

fn has_vertical_hyphen_wrap(rows: &[GridRow], col_count: usize) -> bool {
    for col in 0..col_count {
        for pair in rows.windows(2) {
            let (Some(prev), Some(next)) = (&pair[0].cells[col], &pair[1].cells[col]) else {
                continue;
            };
            let prev_trimmed = prev.text.trim_end();
            let next_trimmed = next.text.trim_start();
            if let Some(stem) = prev_trimmed.strip_suffix('-')
                && stem.chars().next_back().is_some_and(char::is_alphabetic)
                && next_trimmed.chars().next().is_some_and(char::is_lowercase)
            {
                return true;
            }
        }
    }
    false
}

fn count_prose_continuations(rows: &[GridRow], col_count: usize) -> (usize, usize) {
    let start_row = usize::from(rows.len() > 2);
    let slice = &rows[start_row..];
    let mut continuations = 0_usize;
    let mut eligible = 0_usize;

    for col in 0..col_count {
        for pair in slice.windows(2) {
            let (Some(prev), Some(next)) = (&pair[0].cells[col], &pair[1].cells[col]) else {
                continue;
            };
            eligible += 1;

            let prev_trimmed = prev.text.trim_end();
            let next_trimmed = next.text.trim_start();
            let prev_words = prev_trimmed.split_whitespace().count();
            let ends_sentence = prev_trimmed.ends_with('.')
                || prev_trimmed.ends_with('?')
                || prev_trimmed.ends_with('!')
                || prev_trimmed.ends_with(':');
            let starts_lower = next_trimmed.chars().next().is_some_and(char::is_lowercase);

            if prev_words >= 4 && !ends_sentence && starts_lower {
                continuations += 1;
            }
        }
    }

    (continuations, eligible)
}

fn is_tabular_value_column(body_rows: &[GridRow], col: usize) -> bool {
    let mut total = 0_usize;
    let mut tabular = 0_usize;

    for row in body_rows {
        if let Some(cell) = &row.cells[col] {
            total += 1;
            if is_tabular_value(&cell.text) {
                tabular += 1;
            }
        }
    }

    if total == 0 {
        return false;
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "row counts are small enough for f32 ratio check"
    )]
    let ratio = (tabular as f32) / (total as f32);
    ratio >= 0.60
}

fn is_tabular_value(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.split_whitespace().count() > 3 {
        return false;
    }

    // Currency values (`R$ 12.500,00`, `$45.00`, `US$ 10`, `€ 20`).
    if (trimmed.starts_with("R$")
        || trimmed.starts_with('$')
        || trimmed.starts_with("US$")
        || trimmed.starts_with('€'))
        && trimmed.chars().any(|c| c.is_ascii_digit())
    {
        return true;
    }

    // Pure numeric, percentage, date, time, or ratio token (`15`, `8.500,00`, `45%`, `12/05/2026`, `14:30`).
    let digit_count = trimmed.chars().filter(char::is_ascii_digit).count();
    if digit_count > 0 {
        let non_numeric_symbols = trimmed
            .chars()
            .filter(|c| {
                !c.is_ascii_digit()
                    && !matches!(c, '.' | ',' | '/' | '-' | ':' | '%' | '+' | ' ' | '(' | ')')
            })
            .count();
        if non_numeric_symbols == 0 {
            return true;
        }
    }

    // Short status/code tokens (e.g. `SIM`, `NAO`, `OK`, `A1`, `TI-01`).
    let char_count = trimmed.chars().count();
    char_count <= 6
        && !trimmed.contains(' ')
        && trimmed
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-' || c == '_')
        && trimmed.chars().any(|c| c.is_ascii_alphanumeric())
}

fn is_likely_header_row(rows: &[GridRow], col_count: usize) -> bool {
    let first = &rows[0];
    let body = &rows[1..];

    // 1. Bold header row over non-bold data rows.
    if first.bold_ratio() >= 0.50 && average_bold_ratio(body) < 0.35 {
        return true;
    }

    // 2. Row 0 contains non-tabular labels while at least one column below contains tabular values.
    let first_has_no_tabular = first
        .cells
        .iter()
        .flatten()
        .all(|c| !is_tabular_value(&c.text));
    let body_has_tabular_col = (0..col_count).any(|col| is_tabular_value_column(body, col));
    if first_has_no_tabular && body_has_tabular_col && first.filled_count() >= 2 {
        return true;
    }

    // 3. Larger font size on row 0 than body rows.
    let body_size = average_row_font_size(body, 11.0);
    first.avg_font_size(body_size) >= body_size + 0.5
}

fn row_texts(row: &GridRow) -> Vec<String> {
    row.cells
        .iter()
        .map(|slot| slot.as_ref().map_or_else(String::new, |c| c.text.clone()))
        .collect()
}

fn average_bold_ratio(rows: &[GridRow]) -> f32 {
    if rows.is_empty() {
        return 0.0;
    }
    let sum: f32 = rows.iter().map(GridRow::bold_ratio).sum();
    #[expect(
        clippy::cast_precision_loss,
        reason = "table row count fits comfortably in f32"
    )]
    let avg = sum / (rows.len() as f32);
    avg
}

fn average_row_font_size(rows: &[GridRow], fallback: f32) -> f32 {
    if rows.is_empty() {
        return fallback;
    }
    let sum: f32 = rows.iter().map(|r| r.avg_font_size(fallback)).sum();
    #[expect(
        clippy::cast_precision_loss,
        reason = "table row count fits comfortably in f32"
    )]
    let avg = sum / (rows.len() as f32);
    avg
}

fn average_words_per_column(rows: &[GridRow], col_count: usize) -> Vec<f32> {
    let mut averages = Vec::with_capacity(col_count);
    for col in 0..col_count {
        let mut word_sum = 0_usize;
        let mut cell_count = 0_usize;
        for row in rows {
            if let Some(cell) = &row.cells[col] {
                word_sum += cell.text.split_whitespace().count();
                cell_count += 1;
            }
        }
        if cell_count == 0 {
            averages.push(0.0);
        } else {
            #[expect(
                clippy::cast_precision_loss,
                reason = "word counts per column are small enough for f32 averages"
            )]
            let avg = (word_sum as f32) / (cell_count as f32);
            averages.push(avg);
        }
    }
    averages
}

fn median_cell_word_count(rows: &[GridRow]) -> f32 {
    let mut counts: Vec<f32> = Vec::new();
    for row in rows {
        for cell in row.cells.iter().flatten() {
            #[expect(
                clippy::cast_precision_loss,
                reason = "single cell word count is tiny and exact in f32"
            )]
            let words = cell.text.split_whitespace().count() as f32;
            counts.push(words);
        }
    }
    median_f32(&mut counts).unwrap_or(0.0)
}

fn median_all_row_gaps(rows: &[GridRow]) -> Option<f32> {
    let mut gaps: Vec<f32> = rows
        .windows(2)
        .map(|w| w[0].y - w[1].y)
        .filter(|&dy| dy > 0.0)
        .collect();
    median_f32(&mut gaps)
}

fn grid_fill_ratio(rows: &[GridRow], col_count: usize) -> f32 {
    let total_slots = rows.len() * col_count;
    if total_slots == 0 {
        return 0.0;
    }
    let filled: usize = rows.iter().map(GridRow::filled_count).sum();
    #[expect(
        clippy::cast_precision_loss,
        reason = "table cell counts are small enough for f32 ratio check"
    )]
    let ratio = (filled as f32) / (total_slots as f32);
    ratio
}

fn multi_cell_row_ratio(rows: &[GridRow]) -> f32 {
    if rows.is_empty() {
        return 0.0;
    }
    let multi = rows.iter().filter(|r| r.filled_count() >= 2).count();
    #[expect(
        clippy::cast_precision_loss,
        reason = "table row counts are small enough for f32 ratio check"
    )]
    let ratio = (multi as f32) / (rows.len() as f32);
    ratio
}

fn median_f32(values: &mut [f32]) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f32::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        Some(values[mid])
    } else {
        Some(f32::midpoint(values[mid - 1], values[mid]))
    }
}

fn compute_table_provenance(region: &MultiColumnRegion) -> Option<ElementProvenance> {
    let first_seg = region.rows.first()?.segments.first()?;
    let page = first_seg.provenance.page;

    let mut min_x = f32::INFINITY;
    let mut max_right = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_top = f32::NEG_INFINITY;
    let mut any_bbox = false;

    for row in &region.rows {
        for seg in &row.segments {
            if let Some(bb) = seg.provenance.bbox {
                any_bbox = true;
                min_x = min_x.min(bb.x);
                max_right = max_right.max(bb.x + bb.width.max(0.0));
                min_y = min_y.min(bb.y);
                max_top = max_top.max(bb.y + bb.height.max(0.0));
            }
        }
    }

    let bbox = any_bbox.then_some(BoundingBox {
        x: min_x,
        y: max_top,
        width: (max_right - min_x).max(0.0),
        height: (max_top - min_y).max(0.0),
    });

    Some(ElementProvenance {
        page,
        bbox,
        font_size: first_seg.provenance.font_size,
        is_bold: None,
        is_italic: None,
    })
}

#[cfg(test)]
mod tests {
    use documd_core::{PageNumber, Paragraph};

    use crate::reading_order::{LayoutRegion, segment_page_layout};

    use super::*;

    fn make_para(page: PageNumber, x: f32, y: f32, size: f32, bold: bool, text: &str) -> Paragraph {
        let width = f32::from(u16::try_from(text.len()).unwrap_or(u16::MAX)) * (size * 0.5);
        Paragraph {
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
        }
    }

    #[test]
    fn reconstructs_three_column_table_with_bold_header() -> Result<(), Box<dyn std::error::Error>>
    {
        let p1 = PageNumber::new(1)?;
        let spans = [
            make_para(p1, 80.0, 703.0, 10.0, true, "Cargo"),
            make_para(p1, 240.0, 703.0, 10.0, true, "Vagas"),
            make_para(p1, 360.0, 703.0, 10.0, true, "Remuneracao"),
            make_para(p1, 80.0, 678.0, 10.0, false, "Analista de TI"),
            make_para(p1, 240.0, 678.0, 10.0, false, "15"),
            make_para(p1, 360.0, 678.0, 10.0, false, "R$ 12.500,00"),
            make_para(p1, 80.0, 653.0, 10.0, false, "Auditor Fiscal"),
            make_para(p1, 240.0, 653.0, 10.0, false, "8"),
            make_para(p1, 360.0, 653.0, 10.0, false, "R$ 21.000,00"),
            make_para(p1, 80.0, 628.0, 10.0, false, "Tecnico Judiciario"),
            make_para(p1, 240.0, 628.0, 10.0, false, "30"),
            make_para(p1, 360.0, 628.0, 10.0, false, "R$ 8.500,00"),
        ];
        let refs: Vec<&Paragraph> = spans.iter().collect();

        let regions = segment_page_layout(&refs, 10.0);
        assert_eq!(regions.len(), 1);
        let LayoutRegion::MultiColumn(multi) = &regions[0] else {
            panic!("expected multi-column grid region");
        };

        let table = try_reconstruct_table(multi, 10.0).expect("expected reconstructed table");
        assert_eq!(table.headers, vec!["Cargo", "Vagas", "Remuneracao"]);
        assert_eq!(table.rows.len(), 3);
        assert_eq!(table.rows[0], vec!["Analista de TI", "15", "R$ 12.500,00"]);
        assert_eq!(
            table.rows[2],
            vec!["Tecnico Judiciario", "30", "R$ 8.500,00"]
        );
        Ok(())
    }

    #[test]
    fn reconstructs_two_column_schedule_table_and_merges_wrapped_cell()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let spans = [
            make_para(p1, 72.0, 720.0, 10.0, true, "Etapa"),
            make_para(p1, 340.0, 720.0, 10.0, true, "Data"),
            make_para(p1, 72.0, 695.0, 10.0, false, "Inscricoes online"),
            make_para(p1, 340.0, 695.0, 10.0, false, "10/03/2026"),
            make_para(p1, 72.0, 670.0, 10.0, false, "Prova objetiva e"),
            make_para(p1, 340.0, 670.0, 10.0, false, "24/05/2026"),
            // Tightly spaced wrapped continuation line inside column 0 only.
            make_para(p1, 72.0, 658.0, 10.0, false, "discursiva"),
            make_para(p1, 72.0, 633.0, 10.0, false, "Resultado final"),
            make_para(p1, 340.0, 633.0, 10.0, false, "15/07/2026"),
        ];
        let refs: Vec<&Paragraph> = spans.iter().collect();

        let regions = segment_page_layout(&refs, 10.0);
        let LayoutRegion::MultiColumn(multi) = &regions[0] else {
            panic!("expected multi-column grid region");
        };

        let table = try_reconstruct_table(multi, 10.0).expect("expected 2-column table");
        assert_eq!(table.headers, vec!["Etapa", "Data"]);
        assert_eq!(table.rows.len(), 3);
        assert_eq!(
            table.rows[1],
            vec!["Prova objetiva e discursiva", "24/05/2026"]
        );
        Ok(())
    }

    #[test]
    fn rejects_two_column_prose_even_with_aligned_bold_subheadings()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let spans = [
            make_para(p1, 56.0, 740.0, 13.0, true, "Coluna 1: Requisitos"),
            make_para(p1, 315.0, 740.0, 13.0, true, "Coluna 2: Atributos"),
            make_para(
                p1,
                56.0,
                720.0,
                10.0,
                false,
                "Os elementos do ato administrativo sao",
            ),
            make_para(
                p1,
                315.0,
                720.0,
                10.0,
                false,
                "Os atributos principais incluem a",
            ),
            make_para(
                p1,
                56.0,
                706.0,
                10.0,
                false,
                "competencia, finalidade, forma, motivo",
            ),
            make_para(
                p1,
                315.0,
                706.0,
                10.0,
                false,
                "presuncao de legitimidade, a imperativi-",
            ),
            make_para(
                p1,
                56.0,
                692.0,
                10.0,
                false,
                "e objeto. Cada requisito possui regras",
            ),
            make_para(
                p1,
                315.0,
                692.0,
                10.0,
                false,
                "dade, a autoexecutoriedade e a",
            ),
            make_para(
                p1,
                56.0,
                678.0,
                10.0,
                false,
                "proprias de validade e convalidacao.",
            ),
            make_para(
                p1,
                315.0,
                678.0,
                10.0,
                false,
                "tipicidade previstos pela doutrina.",
            ),
        ];
        let refs: Vec<&Paragraph> = spans.iter().collect();

        let regions = segment_page_layout(&refs, 10.0);
        let LayoutRegion::MultiColumn(multi) = &regions[0] else {
            panic!("expected multi-column region");
        };

        assert!(try_reconstruct_table(multi, 10.0).is_none());
        Ok(())
    }

    #[test]
    fn preserves_sparse_empty_cells_at_normal_row_spacing() -> Result<(), Box<dyn std::error::Error>>
    {
        let p1 = PageNumber::new(1)?;
        let spans = [
            make_para(p1, 80.0, 700.0, 10.0, true, "Disciplina"),
            make_para(p1, 240.0, 700.0, 10.0, true, "Peso"),
            make_para(p1, 340.0, 700.0, 10.0, true, "Obs"),
            make_para(p1, 80.0, 675.0, 10.0, false, "Portugues"),
            make_para(p1, 240.0, 675.0, 10.0, false, "2"),
            // Row 1 intentionally leaves `Obs` empty.
            make_para(p1, 80.0, 650.0, 10.0, false, "Informatica"),
            make_para(p1, 240.0, 650.0, 10.0, false, "3"),
            make_para(p1, 340.0, 650.0, 10.0, false, "Eliminatoria"),
        ];
        let refs: Vec<&Paragraph> = spans.iter().collect();

        let regions = segment_page_layout(&refs, 10.0);
        let LayoutRegion::MultiColumn(multi) = &regions[0] else {
            panic!("expected multi-column grid region");
        };

        let table = try_reconstruct_table(multi, 10.0).expect("expected sparse table");
        assert_eq!(table.headers, vec!["Disciplina", "Peso", "Obs"]);
        assert_eq!(table.rows[0], vec!["Portugues", "2", ""]);
        assert_eq!(table.rows[1], vec!["Informatica", "3", "Eliminatoria"]);
        Ok(())
    }
}
