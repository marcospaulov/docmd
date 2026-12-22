# ADR-003: Optional Selective OCR

- **Status:** Accepted
- **Date:** 2026-12-21

## Context

Most digital study materials (editais, apostilas, legislation) contain native extractable text, while only some pages or documents are scanned images. Running OCR unconditionally is slow and requires heavy runtime dependencies.

## Decision

Keep OCR optional, disabled by default (`--ocr off`), and isolated inside `documd-ocr` behind Cargo feature flags and an internal trait abstraction. When enabled in `--ocr auto` mode, classify pages first and send only scanned/image-only pages to the OCR backend.

## Consequences

- Fast, lightweight default builds and executions for text-based PDFs.
- Predictable behavior and clear warnings when scanned pages are encountered with OCR disabled.
- OCR engines can be swapped without impacting the standard pipeline.
