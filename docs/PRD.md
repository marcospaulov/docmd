# DocuMD — Product Requirements Document (PRD)

**Version:** 1.0  
**Status:** MVP defined  
**Language:** Rust  
**Interface:** CLI  
**Platforms:** Windows and Linux  
**License:** MIT (proposed)

## 1. Product overview

DocuMD is a local-first command-line tool written in Rust that converts PDF documents into structured, AI-ready Markdown.

The project is intended to make study materials—especially public-service examination notices, textbooks, legislation, and course handouts—easier to process, search, and provide to AI tools.

### Product principles

- **Local-first:** documents are processed locally; no external service is required for the standard conversion path.
- **Fast by default:** avoid expensive processing when it is unnecessary.
- **Accuracy over speed:** do not silently discard meaningful content to improve performance.
- **Modular architecture:** PDF extraction engines must be replaceable.
- **AI-ready output:** generate clean, structured Markdown with traceable page references.

## 2. Problem statement

Study materials are commonly distributed as PDFs. Directly processing those files can be inconvenient because they may contain multiple columns, complex layouts, tables, scanned pages, repeated headers and footers, and inconsistent text ordering.

Converting PDFs to Markdown can make content easier to inspect and reuse. However, Markdown alone does not guarantee fewer tokens: the main benefits come from removing noise, preserving useful structure, and allowing downstream tools to select relevant sections.

## 3. Goals

1. Convert PDF documents to Markdown.
2. Preserve page references and the original reading order where possible.
3. Reconstruct headings, paragraphs, and lists.
4. Detect scanned or mixed-content PDFs.
5. Support optional, selective OCR.
6. Process files locally.
7. Support individual and batch conversion.
8. Avoid unnecessary repeated work through a cache.
9. Provide benchmarks for speed, memory use, and output quality.
10. Support Windows and Linux.

### Out of scope for the MVP

- GUI or web application.
- Cloud processing or hosted APIs.
- Built-in LLM integration.
- Full RAG system or vector database.
- Advanced image understanding.
- Guaranteed perfect reconstruction of every PDF layout.
- Custom PDF parser implemented from scratch.

## 4. Target users and use cases

### Primary user

A student preparing for public-service examinations who needs to convert large collections of PDF study materials into clean Markdown for reading, searching, and AI-assisted study.

### Main use cases

- Convert one PDF to Markdown.
- Convert a directory of PDFs.
- Inspect a PDF before conversion.
- Convert text-based PDFs without OCR.
- Enable OCR for scanned pages when required.
- Preserve page references to verify extracted information against the source.
- Generate an AI-ready version with normalized structure and reduced noise.

## 5. MVP scope and priorities

| ID | Requirement | Priority |
|---|---|---|
| FR-01 | Convert a PDF to Markdown | P0 |
| FR-02 | Classify text-based, scanned, and mixed PDFs | P0 |
| FR-03 | Preserve page references | P0 |
| FR-04 | Reconstruct headings and paragraphs | P0 |
| FR-05 | Normalize extracted text | P0 |
| FR-06 | Provide a `convert` command | P0 |
| FR-07 | Provide an `inspect` command | P0 |
| FR-08 | Detect repeated headers and footers | P1 |
| FR-09 | Process directories in batch | P1 |
| FR-10 | Support optional selective OCR | P1 |
| FR-11 | Cache completed conversions | P1 |
| FR-12 | Preserve lists | P1 |
| FR-13 | Improve table reconstruction | P1 |
| FR-14 | Generate conversion reports | P2 |
| FR-15 | Extract images and assets | P2 |
| FR-16 | Generate chunks for RAG workflows | P2 |

P0 requirements define the first usable version. P1 requirements are the next major iteration. P2 requirements are future enhancements.

## 6. Functional requirements

### 6.1 PDF input and validation

The application must:

- Accept a PDF file path.
- Verify that the file exists and can be read.
- Reject unsupported or invalid input with a useful error.
- Avoid overwriting output unless the user explicitly requests it.
- Support paths containing spaces and non-ASCII characters on Windows and Linux.

### 6.2 PDF classification

The application should classify pages as:

- Text-based: text can be extracted directly.
- Scanned: page content is primarily an image and requires OCR for text extraction.
- Mixed: the document contains both extractable text and scanned pages.

Classification should be performed before OCR so that OCR is not run unnecessarily.

### 6.3 Text extraction

The extraction layer should retrieve available text and layout information, including coordinates and font information where supported by the selected engine.

### 6.4 Structure reconstruction

The reconstruction layer should identify and represent:

- Headings and subheadings.
- Paragraphs.
- Lists.
- Page boundaries.
- Tables where supported.
- Repeated headers and footers.

Heuristics must avoid removing legitimate content merely because it appears frequently.

### 6.5 OCR

OCR is optional and disabled by default.

When enabled in automatic mode, only pages classified as requiring OCR should be sent to the OCR backend. The OCR engine must be behind an internal abstraction so that its implementation can be replaced.

### 6.6 Markdown output

The output should:

- Use consistent Markdown syntax.
- Preserve meaningful document hierarchy.
- Include source metadata when available.
- Include page markers.
- Avoid unnecessary whitespace and repeated boilerplate.
- Preserve information rather than aggressively shortening the source.

### 6.7 Batch processing

The batch command should process PDF files from a directory and write corresponding Markdown files to an output directory. Processing concurrency must respect the thread-safety guarantees of the PDF and OCR backends.

### 6.8 Cache

A cache entry should account for:

- Source document hash.
- DocuMD version.
- Extraction engine/version.
- Output profile.
- Relevant conversion options.

A JSON manifest is sufficient for the MVP. A database is not required.

## 7. Non-functional requirements

| Area | Requirement |
|---|---|
| Performance | Avoid OCR and other expensive work when unnecessary |
| Memory | Avoid loading unnecessary document data into memory |
| Portability | Support Windows and Linux |
| Privacy | Standard processing must work locally |
| Reliability | Report failures and avoid silent page loss |
| Concurrency | Parallelize only where backend safety permits |
| Testability | Unit, integration, and regression tests |
| Distribution | Provide release binaries for supported platforms |
| Maintainability | Keep extraction, reconstruction, formatting, and CLI concerns separate |

## 8. Architecture

Use a Cargo workspace with separate crates. The CLI should depend on the internal processing crates, while the core domain should not depend on a particular PDF engine.

```text
documd/
├── Cargo.toml
├── Cargo.lock
├── crates/
│   ├── documd-core/
│   ├── documd-pdf/
│   ├── documd-markdown/
│   ├── documd-cli/
│   └── documd-ocr/
├── docs/
│   ├── ARCHITECTURE.md
│   └── adr/
├── tests/
│   ├── fixtures/
│   └── integration/
└── benches/
```

## 9. Domain model

The core crate should expose engine-independent types (`Document`, `DocumentMetadata`, `Page`, `DocumentElement`, `PdfExtractor`). Each element retains source-page and positional information where the extraction engine provides it.

## 10. PDF engine strategy

Hybrid strategy:
- Reuse an existing Rust PDF extraction engine (`pdf-inspector` primary candidate, `pdfmd` comparison candidate).
- Implement DocuMD's own adapter and engine-independent document model.
- Implement custom structural reconstruction and Markdown normalization.
- Keep the extraction engine replaceable.

## 11. Dependencies

Add dependencies incrementally per milestone:
- M0: `clap`, `thiserror`, `serde`, `serde_json`, `tracing`, `tracing-subscriber`
- M1: `pdf-inspector` (pending PoC validation)
- M4: `rayon`, `indicatif`, `sha2`, `walkdir`
- M5: `criterion`

## 12. Conversion pipeline

```text
PDF Input -> Input Validation -> PDF Classification
  ├── Text-based pages -> Text Extraction
  └── Scanned pages    -> Optional OCR
-> Engine Adapter -> Core Document Model -> Structure Reconstruction
-> Content Normalization -> Markdown Generation -> Output Validation
-> Markdown + Manifest
```

## 13. Structural algorithms

Custom heuristics in `documd-markdown`: `HashMap` frequency analysis, `HashSet`, spatial sorting, clustering, sliding window, priority queue, graph relationships.

Header/footer detection must combine region position, normalized string similarity, frequency across pages, font, and page-number patterns — frequency alone must never remove content.

## 14. CLI specification

Commands: `convert`, `inspect`, `batch`, `version`.
Profiles: `standard` (default), `ai-ready`, `compact`.
OCR modes: `off` (default), `auto`, `force`.

## 15. Output format

YAML frontmatter (`title`, `source`, `pages`, `converter`, `profile`) + original PDF page markers (`<!-- Page: N -->`) + `.documd/manifest.json`.

## 16. Cache and manifest

SHA-256 content hash + DocuMD version + extractor identity/version + output profile + conversion options stored in JSON manifest.

## 17. Testing and benchmarks

Legal/self-created fixtures in `tests/fixtures/`, metrics for execution time, pages/sec, peak memory, text recall, reading order, token count, output size, and OCR coverage.

## 18. Milestones

- **M0:** Project Foundation
- **M1:** PDF Extraction
- **M2:** Markdown Generation
- **M3:** Structural Intelligence
- **M4:** OCR and Batch Processing
- **M5:** Performance and Release

## 19. Repository and local verification

Git/GitHub CI pipelines (`.github/workflows/*`) are intentionally excluded across all milestones. Verification (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo build --workspace --release`) is run locally.

## 20. Initial GitHub backlog

Issues #1–#17 mapped across M0–M5.

## 21. Architecture Decision Records

ADR-001 through ADR-007 stored in `docs/adr/`.

## 22. Immediate implementation plan

Validate `pdf-inspector` against five representative PDFs (simple text, multi-column, legal document, table-heavy, scanned/mixed), inspect extraction quality/coordinates/build footprint, compare with `pdfmd` where useful, and confirm the engine integration path before locking in M1 abstractions.
