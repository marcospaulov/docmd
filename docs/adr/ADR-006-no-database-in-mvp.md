# ADR-006: JSON Manifest Cache Without Database in MVP

- **Status:** Accepted
- **Date:** 2026-12-21

## Context

Batch conversion needs to skip unchanged PDFs safely, invalidating whenever the input document, DocuMD version, extractor version, output profile, or relevant conversion options change.

## Decision

Store conversion cache metadata as a local JSON manifest (`.documd/manifest.json`) keyed by SHA-256 content hash and conversion parameters. Do not introduce an embedded or external database in the MVP.

## Consequences

- Zero database runtime/schema overhead; human-inspectable cache state.
- Manifest never stores sensitive document body text.
- Can be upgraded later if large-scale indexing needs emerge.
