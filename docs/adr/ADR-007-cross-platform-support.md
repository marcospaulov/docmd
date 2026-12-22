# ADR-007: Cross-Platform Windows and Linux Support

- **Status:** Accepted
- **Date:** 2026-12-21

## Context

Target users run DocuMD on both Windows (especially students on personal laptops) and Linux (developers, servers, CI). Paths frequently contain spaces and Portuguese/non-ASCII characters.

## Decision

Support Windows (`x86_64`) and Linux (`x86_64`) as first-class platforms from M0, validated continuously via GitHub Actions CI. Use `std::path::Path`/`PathBuf`, avoid POSIX-only shell assumptions, and validate native/OCR dependencies separately per platform.

## Consequences

- Platform bugs (path separators, line endings, Unicode filenames, native toolchains) are caught early in CI.
- Release distribution covers both platforms cleanly.
