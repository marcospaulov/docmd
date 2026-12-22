# ADR-005: Traceable Markdown Output with Profiles

- **Status:** Accepted
- **Date:** 2026-12-21

## Context

Users studying for exams or feeding documents to AI tools need both faithful source traceability (original page numbers) and configurable noise reduction without silently losing information.

## Decision

Emit Markdown with YAML frontmatter metadata (`title`, `source`, `pages`, `converter`, `profile`) and explicit HTML comment page markers (`<!-- Page: N -->`) referring to the original 1-based PDF page numbers. Support `standard` (default), `ai-ready`, and `compact` output profiles.

## Consequences

- Every extracted passage remains verifiable against the original PDF page.
- Downstream AI tools and chunkers can split or cite by original page markers reliably.
