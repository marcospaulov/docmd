//! Spatial layout segmentation and multi-column reading order reconstruction.
//!
//! Operates strictly on positioned [`documd_core::Paragraph`] spans using 1D horizontal gutter
//! projection (XY-cut band segmentation) to separate full-width elements from multi-column or
//! tabular regions without interleaving side-by-side columns.

use documd_core::{BoundingBox, ElementProvenance, Paragraph};

use crate::normalizer::normalize_inline_text;

const SAME_LINE_Y_FACTOR: f32 = 0.45;
const SAME_LINE_MAX_GAP_FACTOR: f32 = 2.0;
const MIN_COLUMN_GUTTER_PT: f32 = 6.0;
const MAX_BRIDGE_VERTICAL_GAP_FACTOR: f32 = 3.5;
const MAX_TAIL_VERTICAL_GAP_FACTOR: f32 = 2.4;
const COLUMN_CONTAINMENT_TOLERANCE_PT: f32 = 4.0;

/// A single visual text line or horizontal segment assembled from adjacent spans on one baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// Normalized inline text content of this segment.
    pub text: String,
    /// Merged page, bounding box, and typography provenance.
    pub provenance: ElementProvenance,
    /// `true` when this segment shares a horizontal row with another segment outside a detected
    /// multi-column or table region (preventing single-row side-by-side labels from becoming
    /// false headings).
    pub shares_visual_row: bool,
}

impl TextLine {
    /// Returns this segment's valid positive font size or `fallback`.
    pub fn font_size_or(&self, fallback: f32) -> f32 {
        valid_font_size(self.provenance.font_size).unwrap_or(fallback)
    }
}

/// One horizontal baseline containing one or more left-to-right text segments.
#[derive(Debug, Clone, PartialEq)]
pub struct VisualRow {
    /// Representative baseline vertical coordinate (PDF points, larger = nearer top).
    pub y: f32,
    /// Horizontally separated segments on this baseline, sorted left-to-right.
    pub segments: Vec<TextLine>,
}

/// Horizontal extent (`[left, right]`) of a detected column band in PDF points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnBand {
    /// Left horizontal coordinate (`min x`).
    pub left: f32,
    /// Right horizontal coordinate (`max (x + width)`).
    pub right: f32,
}

impl ColumnBand {
    /// Horizontal center of this column band.
    pub fn center(self) -> f32 {
        f32::midpoint(self.left, self.right)
    }

    /// Horizontal width of this column band.
    pub fn width(self) -> f32 {
        (self.right - self.left).max(0.0)
    }
}

/// A contiguous vertical band containing two or more spatially separated columns.
#[derive(Debug, Clone, PartialEq)]
pub struct MultiColumnRegion {
    /// Visual rows inside this region, ordered top-to-bottom.
    pub rows: Vec<VisualRow>,
    /// Disjoint horizontal column intervals, ordered left-to-right.
    pub columns: Vec<ColumnBand>,
}

/// Ordered spatial region produced by [`segment_page_layout`].
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutRegion {
    /// Single-column top-to-bottom reading flow.
    SingleFlow(Vec<TextLine>),
    /// Multi-column region that may represent either a structured table or multi-column prose.
    MultiColumn(MultiColumnRegion),
}

/// Groups raw [`Paragraph`] spans from one page into ordered [`LayoutRegion`]s.
///
/// Positioned spans are sorted top-to-bottom and left-to-right, assembled into visual rows, and
/// segmented into full-width single-flow bands vs. multi-column bands via horizontal gutter
/// projection. Unpositioned spans (lacking bounding boxes) are preserved in original order.
pub fn segment_page_layout(spans: &[&Paragraph], body_font_size: f32) -> Vec<LayoutRegion> {
    let mut positioned: Vec<TextLine> = Vec::new();
    let mut unpositioned: Vec<TextLine> = Vec::new();

    for span in spans {
        let text = normalize_inline_text(&span.text);
        if text.is_empty() {
            continue;
        }
        let line = TextLine {
            text,
            provenance: span.provenance,
            shares_visual_row: false,
        };
        if has_valid_bbox(line.provenance.bbox) {
            positioned.push(line);
        } else {
            unpositioned.push(line);
        }
    }

    let mut regions = Vec::new();
    if !positioned.is_empty() {
        let rows = assemble_visual_rows(positioned, body_font_size);
        segment_rows_into_regions(&rows, body_font_size, &mut regions);
    }

    if !unpositioned.is_empty() {
        regions.push(LayoutRegion::SingleFlow(unpositioned));
    }

    regions
}

/// Partitions a [`MultiColumnRegion`] into sequential column reading streams (column 0 top-to-bottom,
/// then column 1 top-to-bottom, etc.).
///
/// Each returned `Vec<TextLine>` is an independent column stream with `shares_visual_row = false`
/// so column-local headings, paragraphs, and lists reconstruct cleanly without cross-column
/// interference.
pub fn order_columns_reading_order(region: &MultiColumnRegion) -> Vec<Vec<TextLine>> {
    let col_count = region.columns.len();
    if col_count == 0 {
        return Vec::new();
    }

    let mut columns: Vec<Vec<TextLine>> = vec![Vec::new(); col_count];

    for row in &region.rows {
        for segment in &row.segments {
            let col_idx = assign_column_index(segment, &region.columns);
            let mut item = segment.clone();
            item.shares_visual_row = false;
            columns[col_idx].push(item);
        }
    }

    columns.retain(|col| !col.is_empty());
    columns
}

/// Finds the column index that best contains `segment` by horizontal overlap (falling back to
/// nearest column center).
pub fn assign_column_index(segment: &TextLine, columns: &[ColumnBand]) -> usize {
    let Some(bbox) = segment.provenance.bbox else {
        return 0;
    };
    let seg_left = bbox.x;
    let seg_right = bbox.x + bbox.width.max(0.0);
    let seg_center = f32::midpoint(seg_left, seg_right);

    let mut best_overlap_idx = None;
    let mut best_overlap = 0.0_f32;
    for (idx, col) in columns.iter().enumerate() {
        let overlap = (seg_right.min(col.right) - seg_left.max(col.left)).max(0.0);
        if overlap > best_overlap {
            best_overlap = overlap;
            best_overlap_idx = Some(idx);
        }
    }

    if let Some(idx) = best_overlap_idx {
        return idx;
    }

    columns
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (seg_center - a.center())
                .abs()
                .total_cmp(&(seg_center - b.center()).abs())
        })
        .map_or(0, |(idx, _)| idx)
}

fn assemble_visual_rows(mut items: Vec<TextLine>, body_font_size: f32) -> Vec<VisualRow> {
    items.sort_by(|a, b| {
        let Some(box_a) = a.provenance.bbox else {
            return std::cmp::Ordering::Equal;
        };
        let Some(box_b) = b.provenance.bbox else {
            return std::cmp::Ordering::Equal;
        };
        box_b
            .y
            .total_cmp(&box_a.y)
            .then_with(|| box_a.x.total_cmp(&box_b.x))
    });

    let mut raw_rows: Vec<Vec<TextLine>> = Vec::new();
    for item in items {
        let Some(curr_box) = item.provenance.bbox else {
            continue;
        };
        let curr_size = item.font_size_or(body_font_size);

        let same_row = raw_rows.last().is_some_and(|row| {
            let Some(anchor_box) = row[0].provenance.bbox else {
                return false;
            };
            let anchor_size = row[0].font_size_or(body_font_size);
            let tolerance = anchor_size.max(curr_size) * SAME_LINE_Y_FACTOR;
            (anchor_box.y - curr_box.y).abs() <= tolerance
        });

        if same_row {
            if let Some(last_row) = raw_rows.last_mut() {
                last_row.push(item);
            }
        } else {
            raw_rows.push(vec![item]);
        }
    }

    let mut visual_rows = Vec::with_capacity(raw_rows.len());
    for mut row_items in raw_rows {
        row_items.sort_by(|a, b| {
            let ax = a.provenance.bbox.map_or(0.0, |bb| bb.x);
            let bx = b.provenance.bbox.map_or(0.0, |bb| bb.x);
            ax.total_cmp(&bx)
        });

        let mut segments: Vec<TextLine> = Vec::with_capacity(row_items.len());
        for item in row_items {
            if let Some(prev) = segments.last_mut()
                && let (Some(prev_box), Some(curr_box)) =
                    (prev.provenance.bbox, item.provenance.bbox)
            {
                let ref_size = prev.font_size_or(item.font_size_or(body_font_size));
                let gap = curr_box.x - (prev_box.x + prev_box.width);
                if curr_box.x >= prev_box.x && gap < ref_size * SAME_LINE_MAX_GAP_FACTOR {
                    merge_segment_into_line(prev, &item, prev_box, curr_box);
                    continue;
                }
            }
            segments.push(item);
        }

        if let Some(first_y) = segments
            .first()
            .and_then(|s| s.provenance.bbox.map(|bb| bb.y))
        {
            visual_rows.push(VisualRow {
                y: first_y,
                segments,
            });
        }
    }

    visual_rows
}

fn segment_rows_into_regions(rows: &[VisualRow], body_font_size: f32, out: &mut Vec<LayoutRegion>) {
    let mut single_flow: Vec<TextLine> = Vec::new();
    let mut idx = 0_usize;

    while idx < rows.len() {
        if rows[idx].segments.len() < 2 {
            single_flow.extend(rows[idx].segments.iter().cloned());
            idx += 1;
            continue;
        }

        let (end, columns) = find_multi_column_window(rows, idx, body_font_size);
        let window = &rows[idx..end];
        let multi_row_count = window.iter().filter(|r| r.segments.len() >= 2).count();

        if multi_row_count >= 2 && columns.len() >= 2 {
            flush_single_flow(&mut single_flow, out);
            out.push(LayoutRegion::MultiColumn(MultiColumnRegion {
                rows: window.to_vec(),
                columns,
            }));
            idx = end;
        } else {
            // Single isolated multi-segment row (not a multi-column region or table).
            for seg in &rows[idx].segments {
                let mut marked = seg.clone();
                marked.shares_visual_row = true;
                single_flow.push(marked);
            }
            idx += 1;
        }
    }

    flush_single_flow(&mut single_flow, out);
}

fn find_multi_column_window(
    rows: &[VisualRow],
    start: usize,
    body_font_size: f32,
) -> (usize, Vec<ColumnBand>) {
    let mut end = start + 1;
    let mut current_columns = project_columns(&rows[start..end], MIN_COLUMN_GUTTER_PT);
    if current_columns.len() < 2 {
        return (end, current_columns);
    }

    let max_bridge_gap = body_font_size * MAX_BRIDGE_VERTICAL_GAP_FACTOR;
    let max_tail_gap = body_font_size * MAX_TAIL_VERTICAL_GAP_FACTOR;
    let mut j = end;

    while j < rows.len() {
        let prev_y = rows[j - 1].y;
        let dy = prev_y - rows[j].y;
        if dy < 0.0 || dy > max_bridge_gap {
            break;
        }

        if rows[j].segments.len() >= 2 {
            let candidate_cols =
                merge_row_into_columns(&current_columns, &rows[j], MIN_COLUMN_GUTTER_PT);
            if candidate_cols.len() >= 2 {
                current_columns = candidate_cols;
                end = j + 1;
                j += 1;
                continue;
            }
            break;
        }

        // Single-segment row: only absorb if it fits strictly inside one existing column band
        // (never crosses a gutter) and either bridges to another multi-segment row or forms a
        // tightly spaced unequal-column tail.
        let seg = &rows[j].segments[0];
        if !fits_strictly_inside_one_column(seg, &current_columns) {
            break;
        }

        let merged_with_single =
            merge_row_into_columns(&current_columns, &rows[j], MIN_COLUMN_GUTTER_PT);
        let has_later_multi_row =
            lookahead_has_compatible_multi_row(rows, j + 1, &merged_with_single, max_bridge_gap);

        if has_later_multi_row || dy <= max_tail_gap {
            current_columns = merged_with_single;
            end = j + 1;
            j += 1;
            continue;
        }

        break;
    }

    (end, current_columns)
}

fn lookahead_has_compatible_multi_row(
    rows: &[VisualRow],
    from: usize,
    columns: &[ColumnBand],
    max_gap: f32,
) -> bool {
    let mut k = from;
    // Allow at most two consecutive sparse/wrapped single-segment bridge rows inside a table or
    // column section before requiring another multi-segment row.
    let mut single_streak = 1_usize;
    let mut projected = columns.to_vec();

    while k < rows.len() && single_streak <= 2 {
        let dy = rows[k - 1].y - rows[k].y;
        if dy < 0.0 || dy > max_gap {
            return false;
        }
        if rows[k].segments.len() >= 2 {
            return merge_row_into_columns(&projected, &rows[k], MIN_COLUMN_GUTTER_PT).len() >= 2;
        }
        if !fits_strictly_inside_one_column(&rows[k].segments[0], &projected) {
            return false;
        }
        projected = merge_row_into_columns(&projected, &rows[k], MIN_COLUMN_GUTTER_PT);
        single_streak += 1;
        k += 1;
    }

    false
}

/// Incrementally merges one [`VisualRow`]'s segment intervals into an already-sorted, disjoint
/// list of [`ColumnBand`]s, preserving exact equivalence with [`project_columns`] in O(C + S).
fn merge_row_into_columns(
    existing: &[ColumnBand],
    row: &VisualRow,
    min_gutter: f32,
) -> Vec<ColumnBand> {
    let mut intervals: Vec<(f32, f32)> = Vec::with_capacity(existing.len() + row.segments.len());
    for col in existing {
        intervals.push((col.left, col.right));
    }
    for seg in &row.segments {
        if let Some(bbox) = seg.provenance.bbox {
            intervals.push((bbox.x, bbox.x + bbox.width.max(0.0)));
        }
    }

    if intervals.is_empty() {
        return Vec::new();
    }

    intervals.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));

    let mut merged: Vec<ColumnBand> = Vec::with_capacity(intervals.len());
    for (left, right) in intervals {
        if let Some(last) = merged.last_mut()
            && left <= last.right + min_gutter
        {
            last.right = last.right.max(right);
            continue;
        }
        merged.push(ColumnBand { left, right });
    }

    merged
}

fn fits_strictly_inside_one_column(segment: &TextLine, columns: &[ColumnBand]) -> bool {
    let Some(bbox) = segment.provenance.bbox else {
        return false;
    };
    let seg_left = bbox.x;
    let seg_right = bbox.x + bbox.width.max(0.0);

    // Must not bridge across a gutter between two columns.
    let mut overlapping_cols = 0_usize;
    let mut contained_in_col = false;

    for col in columns {
        let expanded_left = col.left - COLUMN_CONTAINMENT_TOLERANCE_PT;
        let expanded_right = col.right + COLUMN_CONTAINMENT_TOLERANCE_PT;
        let overlaps = seg_right > expanded_left && seg_left < expanded_right;
        if overlaps {
            overlapping_cols += 1;
        }
        if seg_left >= expanded_left && seg_right <= expanded_right {
            contained_in_col = true;
        }
    }

    // Also allow a narrow segment starting at a column's left margin that doesn't enter any other
    // column (e.g., a slightly wider last line inside column 0 that stops before column 1).
    if overlapping_cols == 1 && contained_in_col {
        return true;
    }

    if overlapping_cols == 1 {
        let col_idx = assign_column_index(segment, columns);
        let next_col_left = columns.get(col_idx + 1).map(|c| c.left);
        let prev_col_right = col_idx
            .checked_sub(1)
            .and_then(|prev| columns.get(prev))
            .map(|c| c.right);

        let clear_of_next =
            next_col_left.is_none_or(|left| seg_right + MIN_COLUMN_GUTTER_PT <= left);
        let clear_of_prev =
            prev_col_right.is_none_or(|right| seg_left >= right + MIN_COLUMN_GUTTER_PT);

        return clear_of_next && clear_of_prev;
    }

    false
}

/// Computes disjoint horizontal column bands from a slice of [`VisualRow`]s via 1D interval
/// projection with `min_gutter` spacing.
pub fn project_columns(rows: &[VisualRow], min_gutter: f32) -> Vec<ColumnBand> {
    let mut intervals: Vec<(f32, f32)> = Vec::new();
    for row in rows {
        for seg in &row.segments {
            if let Some(bbox) = seg.provenance.bbox {
                let left = bbox.x;
                let right = bbox.x + bbox.width.max(0.0);
                intervals.push((left, right));
            }
        }
    }

    if intervals.is_empty() {
        return Vec::new();
    }

    intervals.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));

    let mut merged: Vec<ColumnBand> = Vec::new();
    for (left, right) in intervals {
        if let Some(last) = merged.last_mut()
            && left <= last.right + min_gutter
        {
            last.right = last.right.max(right);
            continue;
        }
        merged.push(ColumnBand { left, right });
    }

    merged
}

fn flush_single_flow(buffer: &mut Vec<TextLine>, out: &mut Vec<LayoutRegion>) {
    if !buffer.is_empty() {
        out.push(LayoutRegion::SingleFlow(std::mem::take(buffer)));
    }
}

fn merge_segment_into_line(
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

    // Only keep `is_bold = Some(true)` if the entire assembled segment is bold.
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

fn has_valid_bbox(bbox: Option<BoundingBox>) -> bool {
    bbox.is_some_and(|b| {
        b.x.is_finite() && b.y.is_finite() && b.width.is_finite() && b.height.is_finite()
    })
}

fn valid_font_size(size: Option<f32>) -> Option<f32> {
    size.filter(|s| s.is_finite() && *s > 0.0)
}

#[cfg(test)]
mod tests {
    use documd_core::PageNumber;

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
    fn separates_full_width_heading_from_two_column_body_and_orders_columns()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        // Deliberately interleaved row-by-row as pdf-inspector extracts them.
        let spans = [
            make_para(
                p1,
                72.0,
                780.0,
                18.0,
                true,
                "Atos Administrativos - Resumo em Colunas",
            ),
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
                "competencia, finalidade e forma.",
            ),
            make_para(
                p1,
                315.0,
                706.0,
                10.0,
                false,
                "presuncao de legitimidade e tipicidade.",
            ),
        ];
        let refs: Vec<&Paragraph> = spans.iter().collect();

        let regions = segment_page_layout(&refs, 10.0);
        assert_eq!(regions.len(), 2);

        let LayoutRegion::SingleFlow(header) = &regions[0] else {
            panic!("expected leading single-flow heading region");
        };
        assert_eq!(header.len(), 1);
        assert_eq!(header[0].text, "Atos Administrativos - Resumo em Colunas");

        let LayoutRegion::MultiColumn(multi) = &regions[1] else {
            panic!("expected two-column region");
        };
        assert_eq!(multi.columns.len(), 2);

        let ordered = order_columns_reading_order(multi);
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0][0].text, "Coluna 1: Requisitos");
        assert_eq!(ordered[0][2].text, "competencia, finalidade e forma.");
        assert_eq!(ordered[1][0].text, "Coluna 2: Atributos");
        assert_eq!(
            ordered[1][2].text,
            "presuncao de legitimidade e tipicidade."
        );
        assert!(!ordered[0][0].shares_visual_row);
        Ok(())
    }

    #[test]
    fn absorbs_unequal_left_column_tail_and_resumes_full_width_below()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let spans = [
            make_para(p1, 56.0, 740.0, 10.0, false, "Linha 1 coluna esquerda"),
            make_para(p1, 320.0, 740.0, 10.0, false, "Linha 1 coluna direita"),
            make_para(p1, 56.0, 726.0, 10.0, false, "Linha 2 coluna esquerda"),
            make_para(p1, 320.0, 726.0, 10.0, false, "Linha 2 coluna direita"),
            // Unequal tail in left column only.
            make_para(p1, 56.0, 712.0, 10.0, false, "Linha 3 somente esquerda"),
            // Full-width summary crossing the gutter below both columns.
            make_para(
                p1,
                56.0,
                670.0,
                11.0,
                false,
                "Conclusao em largura total que atravessa toda a pagina abaixo das duas colunas.",
            ),
        ];
        let refs: Vec<&Paragraph> = spans.iter().collect();

        let regions = segment_page_layout(&refs, 10.0);
        assert_eq!(regions.len(), 2);

        let LayoutRegion::MultiColumn(multi) = &regions[0] else {
            panic!("expected multi-column region first");
        };
        let ordered = order_columns_reading_order(multi);
        assert_eq!(ordered[0].len(), 3);
        assert_eq!(ordered[1].len(), 2);
        assert_eq!(ordered[0][2].text, "Linha 3 somente esquerda");

        let LayoutRegion::SingleFlow(footer) = &regions[1] else {
            panic!("expected full-width single-flow region below");
        };
        assert_eq!(footer.len(), 1);
        assert!(footer[0].text.starts_with("Conclusao em largura total"));
        Ok(())
    }

    #[test]
    fn isolates_single_two_segment_row_as_single_flow_with_shared_row_flag()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let spans = [
            make_para(p1, 80.0, 703.0, 10.0, true, "Cargo"),
            make_para(p1, 240.0, 703.0, 10.0, true, "Vagas"),
            make_para(p1, 88.0, 650.0, 11.0, false, "- Primeiro item"),
        ];
        let refs: Vec<&Paragraph> = spans.iter().collect();

        let regions = segment_page_layout(&refs, 11.0);
        assert_eq!(regions.len(), 1);
        let LayoutRegion::SingleFlow(lines) = &regions[0] else {
            panic!("expected single flow");
        };
        assert_eq!(lines.len(), 3);
        assert!(lines[0].shares_visual_row);
        assert!(lines[1].shares_visual_row);
        assert!(!lines[2].shares_visual_row);
        Ok(())
    }

    #[test]
    fn preserves_unpositioned_spans_in_original_order() -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let spans = [
            Paragraph {
                text: "Primeiro".to_owned(),
                provenance: ElementProvenance::new(p1),
            },
            Paragraph {
                text: "Segundo".to_owned(),
                provenance: ElementProvenance::new(p1),
            },
        ];
        let refs: Vec<&Paragraph> = spans.iter().collect();

        let regions = segment_page_layout(&refs, 11.0);
        assert_eq!(regions.len(), 1);
        let LayoutRegion::SingleFlow(lines) = &regions[0] else {
            panic!("expected single flow");
        };
        assert_eq!(lines[0].text, "Primeiro");
        assert_eq!(lines[1].text, "Segundo");
        Ok(())
    }
}
