# PoC Report: PDF Extraction Engine Evaluation (PRD Section 22)

**Date:** 2026-12-21  
**Platform:** Windows x86_64 (`stable-x86_64-pc-windows-msvc`, `rustc 1.100.1`)  
**Candidates evaluated:** `pdf-inspector v1.27.2` (MIT) vs. `pdfmd v0.5.0` (MIT)  
**Reproducible command:** `cargo run -p documd-pdf --example poc_eval`

## 1. Build & Dependency Footprint

| Criterion | `pdf-inspector v1.27.2` | `pdfmd v0.5.0` |
| :--- | :--- | :--- |
| License | MIT | MIT |
| MSRV | Rust 1.88 | Rust 1.85+ |
| Native C/C++ deps | None (pure Rust) | None (pure Rust, zero deps) |
| Encrypted PDF support | Yes (`PdfOptions::password`) | No (returns error) |
| Public positioned spans API | Yes (`TextItem` with `x`, `y`, `width`, `height`, `rotation`, `font`, `font_size`, `page`, `is_bold`, `is_italic`, `font_weight`) | No (only final Markdown string + `empty_pages` + images) |
| Per-page OCR diagnostics | Yes (`pages_needing_ocr`, `ocr_reasons_by_page`, `has_encoding_issues`, `cmap_gaps`) | Partial (`empty_pages` only) |
| Metadata dictionary (`Title`, `Author`, etc.) | Yes | No |

## 2. Empirical Results on Synthetic Fixtures (`tests/fixtures/`)

| Fixture | `pdf-inspector` Classification | `pdf-inspector` OCR Pages | `pdf-inspector` Positioned Items | Observed Behavior (`pdf-inspector` vs. `pdfmd`) |
| :--- | :--- | :--- | :--- | :--- |
| `simple-text.pdf` | `TextBased` (1.00) | `[]` | 16 items | Both extracted headings, paragraphs, and lists cleanly; `pdf-inspector` stripped spaces around `-` in heading (`Constitucional-Resumo`). |
| `multi-column.pdf` | `TextBased` (1.00) | `[]` | 15 items | **`pdf-inspector`'s built-in Markdown interleaved both columns on the same line.** `pdfmd` separated Column 1 before Column 2 cleanly. `pdf-inspector`'s raw `TextItem`s retain exact `(x, y)` coordinates needed for DocuMD's own column sorter. |
| `legal-document.pdf` | `TextBased` (1.00) | `[]` | 12 items | **`pdf-inspector`'s built-in Markdown merged `Art. 1.`, `Paragrafo unico.`, `Art. 2.`, and `I -`..`III -` into a single paragraph** and collapsed spaces around `-`. `pdfmd` preserved paragraph breaks between articles. |
| `tables.pdf` | `TextBased` (1.00), `pages_with_tables: [1]` | `[]` | 14 items | Both reconstructed the 3-column GFM table accurately. `pdf-inspector` also flagged `LayoutComplexity.pages_with_tables = [1]`. |
| `headers-footers.pdf` | `TextBased` (1.00) | `[]` | 20 items | `pdf-inspector` kept repeated running header (`y=812`, `size=9.0`) and footer (`y=32`, `size=9.0`). `pdfmd` stripped the top header automatically but kept the footer. |
| `scanned.pdf` | `Scanned` (0.95) | `[1, 2]` (`["scanned"]`) | 2 image items | `pdf-inspector` accurately classified `Scanned` with per-page `ocr_reasons`. `pdfmd` reported `empty_pages=[1, 2]`. |
| `mixed-content.pdf` | `Mixed` (0.70) | `[2]` (`["scanned"]`) | 4 items | **`pdf-inspector` accurately classified `Mixed` and isolated page 2 only for selective OCR**, extracting page 1 text cleanly. |

## 3. Decision

**Adopt `pdf-inspector v1.27.2` as DocuMD's primary M1 extraction engine behind `documd-pdf/src/adapter/`, strictly following ADR-002's hybrid strategy:**

1. Use `pdf-inspector` for fast document/page classification (`TextBased`/`Scanned`/`Mixed`), selective OCR routing (`pages_needing_ocr`, `ocr_reasons_by_page`, `has_encoding_issues`), PDF metadata, and low-level spatial extraction (`extract_text_with_positions`, `PdfRect`, `PdfLine`).
2. **Do not** rely blindly on `pdf-inspector`'s built-in Markdown output—our PoC proved it interleaves narrow multi-column handouts, merges Brazilian legal structure (`Art.`, `§`, `I -`), strips spaces around dashes, and lacks `<!-- Page: N -->` provenance markers.
3. Build DocuMD's structural reconstruction in `documd-markdown` over `documd-core` domain types fed by positioned `TextItem`s, using `pdfmd` as an ongoing dev-only benchmark/regression reference.
