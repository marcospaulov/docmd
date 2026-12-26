# Changelog

All notable changes to `DocMD` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- **Project Rename (`DocuMD` → `DocMD`):** Renamed the project, workspace crates (`docmd-core`, `docmd-pdf`, `docmd-markdown`, `docmd-ocr`, `docmd-cli`), CLI binary (`docmd`), top-level error type (`DocMdError`), cache manifest directory (`.docmd/manifest.json`, with `docmd_version` fingerprint field and serde alias for `documd_version`), frontmatter converter identifier (`converter: "docmd"`), OCR environment variables (`DOCMD_*`), temporary file prefixes, release packaging scripts, and synthetic test fixtures.

### Deprecated

- Legacy `DOCUMD_OCR_LANG`, `DOCUMD_TESSERACT_BIN`, `DOCUMD_PDFTOPPM_BIN`, and `DOCUMD_OCR_DPI` environment variables remain accepted as deprecated fallbacks (with a warning) when their `DOCMD_*` equivalents are unset.

## [0.1.0] - 2026-12-26

### Added

- **Workspace & Core Domain Model (M0):** 5-crate Cargo workspace (`documd-core`, `documd-pdf`, `documd-markdown`, `documd-ocr`, `documd-cli`) with engine-independent domain types, typed `thiserror` errors, and strict crate boundaries.
- **PDF Extraction & Classification (M1):** Replaceable `pdf-inspector` adapter, PDF input validation, document/page classification (`text-based`, `scanned`, `mixed`, `empty`), and `documd inspect` (human + `--json`).
- **Markdown Generation & Profiles (M2):** Structural reconstruction of headings, wrapped/de-hyphenated paragraphs, unordered/ordered/nested lists, Brazilian legal structure (`Art.`, `Parágrafo único`, `§`, Roman incisos, alphabetic alíneas), YAML frontmatter, traceable `<!-- Page: N -->` markers, `standard` / `ai-ready` / `compact` profiles, and `documd convert` with atomic writes and overwrite protection.
- **Structural Intelligence (M3):** Multi-signal repeated header/footer detection and removal, XY-cut multi-column layout segmentation and reading-order reconstruction, spatial grid table detection and GFM rendering, and structural regression tests.
- **Optional Selective OCR & Batch Processing (M4):** Feature-gated `documd-ocr` backend (`--features ocr`, Tesseract + `pdftoppm`), selective `--ocr auto|force` routing with `--ocr-lang`, `documd batch` with controlled Rayon concurrency, progress bar on TTY `stderr`, `--dry-run`, and SHA-256 `.documd/manifest.json` caching.
- **Benchmarks, Optimization & Release Packaging (M5):** Reproducible Criterion benchmark suite (`benches/conversion_pipeline.rs`), speed/memory/quality report runner (`benches/quality_report.rs`), measured hot-path optimizations across `documd-pdf`, `documd-markdown`, and `documd-core` (2x+ end-to-end speedup on 40-page study PDFs), optimized `[profile.release]`, and Windows/Linux local release packaging scripts (`scripts/release-windows.ps1`, `scripts/release-linux.sh`).
