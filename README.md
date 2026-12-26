# DocuMD

**DocuMD** is a local-first command-line tool written in Rust that converts PDF study materials—such as public-service examination notices, textbooks, legislation, and handouts—into structured, traceable, AI-ready Markdown.

## Principles

- **Local-first:** runs entirely on your machine with no external APIs required.
- **Fast by default:** classifies pages before invoking expensive work like OCR.
- **Accuracy over speed:** preserves original PDF page references (`<!-- Page: N -->`) and never silently drops pages.
- **Modular architecture:** PDF extraction engines live behind replaceable adapters in `documd-pdf`.
- **Cross-platform:** Windows and Linux support with Unicode and whitespace path safety.

## Workspace Layout

```text
crates/
├── documd-core/      # Engine-independent domain model, config, cache manifest, traits, errors
├── documd-pdf/       # PDF validation, classification, and replaceable engine adapters
├── documd-markdown/  # Boilerplate removal, reading order, tables, normalization, Markdown profiles
├── documd-ocr/       # Optional selective OCR backend (feature-gated: `--features ocr`)
└── documd-cli/       # `documd` CLI binary (clap)
benches/
├── conversion_pipeline.rs  # Criterion micro- and pipeline benchmarks
└── quality_report.rs       # Speed, peak memory, text recall, reading order & OCR routing report
scripts/
├── release-windows.ps1     # Local Windows release build, smoke check, `.zip` + `.sha256`
└── release-linux.sh        # Local Linux release build, smoke check, `.tar.gz` + `.sha256`
```

## Quick Start

### Build from Source

```bash
# Standard build (pure Rust, lightweight, no OCR runtime)
cargo build --release -p documd-cli

# Optional selective OCR support (requires local `tesseract` and `pdftoppm` on PATH)
cargo build --release -p documd-cli --features ocr
```

### CLI Usage

```bash
# Inspect a PDF before converting (human-readable or JSON)
documd inspect edital.pdf
documd inspect edital.pdf --json

# Convert a single PDF to Markdown (`standard`, `ai-ready`, or `compact`)
documd convert edital.pdf -o ./output --profile ai-ready
documd convert edital.pdf -o - --profile compact

# Selective OCR (only runs OCR on pages classified as scanned; requires `--features ocr`)
documd convert apostila-mista.pdf -o ./output --ocr auto --ocr-lang por+eng

# Convert an entire directory in parallel with SHA-256 caching (`.documd/manifest.json`)
documd batch ./documents -o ./markdown --profile ai-ready --jobs 4
documd batch ./documents -o ./markdown --dry-run --json
```

### Exit Codes

- `0`: success
- `1`: runtime, extraction, OCR, or batch failure
- `2`: CLI usage or input/output validation error (e.g. missing input or existing output without `--overwrite`)

## Verification & Benchmarks

```bash
# Local verification
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --workspace --features documd-cli/ocr

# Reproducible quality, memory, and throughput report
cargo run --release -p documd-cli --example quality_report
cargo run --release -p documd-cli --example quality_report -- --json

# Criterion statistical benchmarks
cargo bench --bench conversion_pipeline
```

See [docs/BENCHMARKS.md](docs/BENCHMARKS.md) for measured performance, memory, and quality results.

## Packaging Release Binaries

Local release scripts build stripped, LTO-optimized binaries (`[profile.release]`), run a smoke check, and emit versioned archives with SHA-256 checksums under `dist/`:

- **Windows (`x86_64-pc-windows-msvc`):**
  ```powershell
  .\scripts\release-windows.ps1
  .\scripts\release-windows.ps1 -WithOcr
  ```
- **Linux (`x86_64-unknown-linux-gnu`):**
  ```bash
  ./scripts/release-linux.sh
  ./scripts/release-linux.sh --with-ocr
  ```

## Documentation

- [Product Requirements Document (PRD)](docs/PRD.md)
- [Architecture Overview](docs/ARCHITECTURE.md)
- [Benchmarks & Performance Report](docs/BENCHMARKS.md)
- [PDF Engine PoC Report](docs/POC-PDF-ENGINE.md)
- [Architecture Decision Records (ADRs)](docs/adr/)
- [Changelog](CHANGELOG.md)

## License

MIT — see [LICENSE](LICENSE).
