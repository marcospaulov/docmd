# ADR-002: Hybrid PDF Extraction

- **Status:** Accepted
- **Date:** 2026-12-21

## Context

Implementing a full PDF parser from scratch (handling streams, CMap font decoding, encodings, compression filters, and object graphs) is high-risk and out of scope for the MVP. Conversely, relying blindly on a single engine's Markdown output would limit DocMD's control over study-material structure and boilerplate removal.

## Decision

Adopt a hybrid strategy:
1. Reuse an existing Rust PDF extraction engine behind an internal adapter in `docmd-pdf`.
2. Map extracted data into DocMD's engine-independent domain model in `docmd-core`.
3. Implement DocMD-specific structural reconstruction, header/footer detection, and Markdown formatting in `docmd-markdown`.
4. Evaluate `pdf-inspector` as the initial extraction engine through a proof of concept before locking in M1 traits.

## Consequences

- Extraction engines can be swapped or benchmarked (`pdf-inspector`, `pdfmd`, etc.) with localized changes.
- Structural quality and Markdown consistency stay under DocMD's direct control.
