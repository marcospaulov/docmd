# DocuMD

**DocuMD** is a local-first command-line tool written in Rust that converts PDF study materials—such as public-service examination notices, textbooks, legislation, and handouts—into structured, traceable, AI-ready Markdown.

## Principles

- **Local-first:** runs entirely on your machine with no external APIs required.
- **Fast by default:** classifies pages before invoking expensive work like OCR.
- **Accuracy over speed:** preserves original PDF page references (`<!-- Page: N -->`) and never silently drops pages.
- **Modular architecture:** PDF extraction engines live behind replaceable adapters in `documd-pdf`.
- **Cross-platform:** Windows and Linux support from day one.

## Workspace Layout

```text
crates/
├── documd-core/      # Engine-independent domain model, config, traits, errors
├── documd-pdf/       # PDF validation, classification, and engine adapters
├── documd-markdown/  # Structure reconstruction, normalization, and Markdown emission
├── documd-ocr/       # Optional selective OCR abstraction (feature-gated)
└── documd-cli/       # `documd` CLI binary (clap)
```

## Development Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p documd-cli -- --help
```

## Documentation

- [Product Requirements Document (PRD)](docs/PRD.md)
- [Architecture Overview](docs/ARCHITECTURE.md)
- [Architecture Decision Records (ADRs)](docs/adr/)

## License

MIT — see [LICENSE](LICENSE).
