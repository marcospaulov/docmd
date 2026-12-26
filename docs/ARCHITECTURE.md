# DocMD Architecture

## Overview

DocMD is structured as a multi-crate Cargo workspace so that PDF extraction, structural reconstruction, Markdown generation, optional OCR, and CLI presentation evolve independently with clean type boundaries.

## Crate Dependency Graph

```text
                  ┌─────────────┐
                  │  docmd-cli  │  (binary: `docmd`)
                  └──────┬──────┘
          ┌──────────────┼──────────────┬──────────────┐
          ▼              ▼              ▼              ▼
   ┌────────────┐ ┌──────────┐ ┌──────────────┐ ┌───────────┐
   │ docmd-core │ │docmd-pdf │ │docmd-markdown│ │ docmd-ocr │ (optional)
   └────────────┘ └────┬─────┘ └──────┬───────┘ └─────┬─────┘
                       └──────────────┴───────────────┘
                                      │
                                      ▼
                               ┌────────────┐
                               │ docmd-core │
                               └────────────┘
```

### Crate Responsibilities

| Crate | Purpose | External Coupling |
| :--- | :--- | :--- |
| `docmd-core` | Engine-independent domain model (`Document`, `Page`, `DocumentElement`, `BoundingBox`, `PageClassification`), conversion config, pipeline orchestration, traits (`PdfExtractor`, `OcrEngine`, `DocumentRenderer`), and typed errors. | Only `serde`, `thiserror`, `tracing`. Zero PDF/OCR/CLI crates. |
| `docmd-pdf` | PDF input validation, document/page classification, PDF engine adapters (initial candidate: `pdf-inspector`), and mapping raw spans/blocks into `docmd-core` types. | Wraps external PDF crate behind internal `adapter/` module. |
| `docmd-markdown` | Structure reconstruction, text normalization, heading/paragraph/list/table formatting, repeated header/footer filtering, and profile-aware Markdown emission (`standard`, `ai-ready`, `compact`). | Pure transformation over `docmd-core`. No PDF engine types. |
| `docmd-ocr` | Optional OCR trait implementation and page rendering integration. Disabled by default so standard builds stay lightweight. | Isolated behind Cargo feature flags. |
| `docmd-cli` | `clap`-based CLI (`convert`, `inspect`, `batch`, `version`), exit codes, `stdout`/`stderr` separation, `--json` output, and user-facing error reporting. | `clap`, `tracing-subscriber`, `serde_json`. |

## Conversion Pipeline

```text
PDF Path
  │
  ▼
1. Input Validation        (exists, readable, PDF magic bytes, output overwrite guard)
  │
  ▼
2. PDF Classification      (TextBased | Scanned | Mixed; per-page inspection)
  │
  ├── Text-based pages ──► Text & Layout Extraction (docmd-pdf)
  └── Scanned pages    ──► Optional Selective OCR   (docmd-ocr, only if --ocr auto|force)
  │
  ▼
3. Engine Adapter          (engine types -> docmd-core::Document with PageProvenance)
  │
  ▼
4. Structure & Normalize   (docmd-markdown: headings, paragraphs, lists, tables, boilerplate)
  │
  ▼
5. Render & Validate       (YAML frontmatter + <!-- Page: N --> markers + integrity checks)
  │
  ▼
6. Atomic Output           (Markdown file + .docmd/manifest.json)
```

## Key Invariants

1. **Traceable Provenance:** Every `Page` keeps its 1-based original PDF page number (`PageNumber`), and elements retain optional `BoundingBox` and `FontStyle` metadata whenever the engine supplies them.
2. **No Silent Page Loss:** Pages that fail extraction or require OCR when OCR is disabled are explicitly recorded in page diagnostics/warnings rather than silently dropped.
3. **Replaceable Engines:** Switching or benchmarking PDF engines (e.g., `pdf-inspector` vs. `pdfmd`) only touches `docmd-pdf/src/adapter/`.
4. **Cross-Platform Path Safety:** All path handling uses `std::path::Path` / `PathBuf` without assuming ASCII or Unix separators, tested on both Windows and Linux.
