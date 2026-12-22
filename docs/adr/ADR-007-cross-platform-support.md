# ADR-007: Cross-Platform Windows and Linux Support

- **Status:** Accepted
- **Date:** 2026-12-21

## Context

Target users run DocuMD on both Windows (especially students on personal laptops) and Linux (developers and servers). Paths frequently contain spaces and Portuguese/non-ASCII characters.

## Decision

Support Windows (`x86_64`) and Linux (`x86_64`) as first-class platforms from M0, validated locally across target environments (Git/GitHub CI pipelines are excluded from project milestones). Use `std::path::Path`/`PathBuf`, avoid POSIX-only shell assumptions, and validate native/OCR dependencies separately per platform.

## Consequences

- Platform bugs (path separators, line endings, Unicode filenames, native toolchains) are prevented by cross-platform Rust APIs and local validation.
- Release distribution covers both platforms cleanly.
