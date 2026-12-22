# ADR-004: Cargo Workspace Architecture

- **Status:** Accepted
- **Date:** 2026-12-21

## Context

Combining PDF parsing, Markdown heuristics, optional OCR, and CLI parsing into a single crate makes dependency boundaries blurry and slows compile-test feedback loops.

## Decision

Organize DocuMD as a Cargo workspace with five focused crates:
- `documd-core`
- `documd-pdf`
- `documd-markdown`
- `documd-ocr`
- `documd-cli`

## Consequences

- Clean unidirectional dependency graph where `documd-core` stays free of PDF/OCR/CLI dependencies.
- Easier unit testing, incremental compilation, and independent feature gating for OCR.
