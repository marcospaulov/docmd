# ADR-001: CLI as Primary Interface

- **Status:** Accepted
- **Date:** 2026-12-21

## Context

DocMD targets students and developers who need fast, repeatable local conversion of PDF study materials—both interactively and in scripted or AI-assisted workflows.

## Decision

Provide a command-line interface (`docmd`) as the primary user interface while keeping all conversion, extraction, and formatting logic inside reusable library crates (`docmd-core`, `docmd-pdf`, `docmd-markdown`, `docmd-ocr`).

## Consequences

- Zero GUI/web maintenance overhead during the MVP.
- Straightforward automation, batch processing, and machine-readable (`--json`) inspection.
- Any future GUI, TUI, or MCP wrapper can reuse the library crates directly without duplicating business logic.
