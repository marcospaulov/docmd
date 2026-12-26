# DocMD

**Convert PDF documents into clean, structured Markdown — locally, accurately, and with Rust.**

[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](https://www.rust-lang.org)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platforms: Windows | Linux](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux-lightgrey.svg)](docs/adr/ADR-007-cross-platform-support.md)

DocMD is a local-first command-line tool written in Rust that converts PDF documents into structured, traceable, AI-ready Markdown without uploading files to external services.

---

## Overview

PDF files are built for fixed-page visual layout, not text reuse. Multi-column pages, wrapped lines, repeated headers and footers, tables, and mixed digital/scanned pages make raw PDF text difficult to read, search, or feed into downstream tools.

DocMD solves this locally on your machine:

- **Local-first by design:** All inspection, text extraction, structural reconstruction, caching, and optional OCR run offline on your system. No network calls or cloud APIs are used.
- **Traceable output:** Every converted page retains its 1-based source PDF reference (`<!-- Page: N -->`) and document metadata in YAML frontmatter, making it easy to verify extracted passages against the original file.
- **Built for real collections:** Inspect PDFs before converting, process entire directory trees in parallel with SHA-256 incremental caching, and tailor output density with Markdown profiles (`standard`, `ai-ready`, `compact`).
- **Practical for study, research, and AI workflows:** Originally designed around dense study materials—examination notices, legislation, textbooks, and handouts—it fits any workflow where clean, structured Markdown is easier to index, diff, or pass to LLMs than raw PDFs.

## Features

All features below are implemented in the current codebase (`v0.1.0`):

- **Pre-conversion PDF inspection (`inspect`):** Classifies documents (`text-based`, `scanned`, `mixed`, `unknown`) and individual pages (`text-based`, `scanned`, `empty`), reporting character counts and OCR recommendations in human-readable or `--json` format.
- **Hybrid extraction pipeline:** Combines `pdf-inspector` behind a replaceable adapter trait (`docmd-pdf`) with DocMD's own engine-independent domain model (`docmd-core`) and custom structural reconstruction (`docmd-markdown`).
- **Structural Markdown reconstruction:** Reconstructs headings, wrapped and de-hyphenated paragraphs, unordered/ordered/nested lists, spatial grid tables (GFM), and structured legal text (articles, paragraphs, Roman numerals, and alphabetic sub-items).
- **Layout and noise intelligence:** Removes high-confidence repeated headers and footers using multi-signal detection (margin position, normalized similarity, cross-page frequency, font size, and page-number patterns) and recovers multi-column reading order via XY-cut segmentation.
- **Configurable output profiles:** Choose between `standard`, `ai-ready`, and `compact` profiles, with optional `--no-frontmatter` and `--no-page-markers` flags.
- **Optional selective OCR (`--features ocr`):** Disabled by default to keep standard builds lightweight and pure Rust. When compiled with `--features ocr`, `--ocr auto` runs local `pdftoppm` + `tesseract` only on pages classified as scanned, while `--ocr force` runs OCR on every page.
- **Parallel batch processing with SHA-256 caching (`batch`):** Recursively converts directory trees in parallel using Rayon, mirrors directory layout, supports `--dry-run`, and skips unchanged files via `<output>/.docmd/manifest.json`.
- **Safe, script-friendly CLI:** Atomic writes (temp file + sync + rename), overwrite protection (`--overwrite` required to replace existing files), `stdout` data / `stderr` logs & diagnostics separation, `--json` summaries, Unicode/whitespace path safety, and predictable exit codes (`0`, `1`, `2`).

## Installation

DocMD is currently distributed as source code (no crates.io package or published GitHub Release binaries exist yet). Local release scripts are included for building portable Windows and Linux archives.

### Prerequisites

- **Rust toolchain:** Rust **1.88 or newer** (Rust Edition 2024).
- **Supported operating systems:** **Windows (`x86_64`)** and **Linux (`x86_64`)** are actively supported and validated. macOS is not officially tested or packaged.
- **Standard build external dependencies:** None. Text-based PDF inspection and conversion compile as a standalone Rust binary.
- **Optional OCR dependencies** *(only needed when building with `--features ocr`)*:
  - **Poppler (`pdftoppm`)** — rasterizes individual scanned PDF pages to PNG.
  - **Tesseract OCR (`tesseract`)** — recognizes text from rasterized pages, plus any language packs you need (e.g., `eng`, `por`).

### Install from Source (Cargo)

```bash
git clone https://github.com/marcospaulov/documd.git
cd documd

# Standard build (pure Rust, no OCR runtime required)
cargo install --path crates/docmd-cli

# Or with optional selective OCR support
cargo install --path crates/docmd-cli --features ocr
```

Alternatively, build the release binary without installing it into Cargo's bin directory:

```bash
cargo build --release -p docmd-cli
# Binary location:
#   Windows: .\target\release\docmd.exe
#   Linux:   ./target/release/docmd
```

### Installing Optional OCR Prerequisites

Only required if you compile with `--features ocr` and pass `--ocr auto` or `--ocr force`:

**Windows (winget or Chocolatey)**

```powershell
# Install Tesseract OCR (includes default English traineddata)
winget install UB-Mannheim.TesseractOCR

# Install Poppler (`pdftoppm`) via Chocolatey, Scoop, or a Windows Poppler release archive
choco install poppler
```

Ensure both `tesseract.exe` and `pdftoppm.exe` are on your `PATH`, or point DocMD to them via `DOCMD_TESSERACT_BIN` and `DOCMD_PDFTOPPM_BIN`.

**Linux (Debian / Ubuntu)**

```bash
sudo apt-get update
sudo apt-get install -y poppler-utils tesseract-ocr tesseract-ocr-por
```

**Linux (Fedora)**

```bash
sudo dnf install -y poppler-utils tesseract tesseract-langpack-por
```

### Packaging Local Release Archives

To build stripped, LTO-optimized portable archives with SHA-256 checksums under `dist/`:

**Windows (`x86_64-pc-windows-msvc`)**

```powershell
.\scripts\release-windows.ps1
.\scripts\release-windows.ps1 -WithOcr
```

**Linux (`x86_64-unknown-linux-gnu`)**

```bash
./scripts/release-linux.sh
./scripts/release-linux.sh --with-ocr
```

## Quick Start

1. **Install DocMD** from source:

   ```bash
   cargo install --path crates/docmd-cli
   ```

2. **Convert a single PDF** (using an included test fixture):

   ```bash
   docmd convert tests/fixtures/simple-text.pdf -o ./output --profile ai-ready
   ```

   Expected output:

   ```text
   Converted: tests/fixtures/simple-text.pdf -> ./output/simple-text.md
   Engine: pdf-inspector
   Profile: ai-ready
   Classification: text-based
   Pages: 2
   Diagnostics: 0
   ```

3. **Open the generated Markdown** at `./output/simple-text.md`:

   ```markdown
   ---
   title: "Guia de Estudo - Direito Constitucional"
   author: "DocMD Fixtures"
   source: "simple-text.pdf"
   pages: 2
   classification: "text-based"
   converter: "docmd"
   profile: "ai-ready"
   ---

   <!-- Page: 1 -->

   # Direito Constitucional - Resumo

   ## 1. Principios Fundamentais
   ...
   ```

## Usage

### Inspecting a PDF Before Conversion

Use `inspect` to check whether a document is text-based, scanned, or mixed before committing to OCR:

```bash
docmd inspect tests/fixtures/mixed-content.pdf
```

```text
File: tests/fixtures/mixed-content.pdf
Title: Documento Misto - Texto e Anexo Escaneado
Author: DocMD Fixtures
Engine: pdf-inspector
Classification: mixed
Pages: 2 total (1 text-based, 1 scanned, 0 empty)

Pages detail:
  page 1: text-based | chars=177 | ocr=no
  page 2: scanned | chars=0 | ocr=yes (scanned)

Next step: docmd convert "tests/fixtures/mixed-content.pdf" --ocr auto
```

Pass `--json` for machine-readable inspection output suitable for scripts or AI agents:

```bash
docmd inspect tests/fixtures/mixed-content.pdf --json
```

### Single PDF Conversion

Convert a PDF into the current directory (`edital.md`), a specific output directory, an explicit file path, or `stdout`:

```bash
# Writes ./edital.md in the current directory
docmd convert edital.pdf

# Writes ./output/edital.md using the ai-ready profile
docmd convert edital.pdf -o ./output --profile ai-ready

# Writes to an explicit file path, replacing an existing file
docmd convert edital.pdf -o ./notes/edital-summary.md --overwrite

# Streams Markdown directly to stdout
docmd convert edital.pdf -o - --profile compact

# Emits a JSON summary to stdout (when combined with `-o -`, embeds `markdown` in JSON)
docmd convert edital.pdf -o ./output --json
```

**Output path resolution rules:**
- Omitting `-o` writes `<stem>.md` to the current working directory.
- Passing `-o -` writes Markdown directly to `stdout`.
- Passing an existing directory, a path ending with `/` or `\`, or a path without a file extension treats the target as a directory and writes `<target>/<stem>.md`.
- Passing a path with a file extension (e.g., `notes.md`) writes to that exact file path.
- Missing parent directories are created automatically. Existing files are never overwritten unless `--overwrite` is passed.

### Batch Conversion

Convert an entire directory tree of PDFs in parallel while preserving relative folder structure:

```bash
# Preview what would be converted without writing files
docmd batch ./documents -o ./markdown --dry-run

# Convert recursively with 4 worker threads and the ai-ready profile
docmd batch ./documents -o ./markdown --profile ai-ready --jobs 4

# Only convert PDFs in the top-level directory (non-recursive)
docmd batch ./documents -o ./markdown --no-recursive

# Force full reconversion, ignoring cached entries
docmd batch ./documents -o ./markdown --no-cache --overwrite
```

Example output on a first run and an immediate cached second run:

```text
Batch conversion: tests/fixtures -> ./markdown
Engine: pdf-inspector | Profile: ai-ready | OCR: off | Jobs: 4 | Cache: on
Files: 7 total (7 converted, 0 cached, 0 would-convert, 0 failed)
Manifest: ./markdown/.docmd/manifest.json
  [converted] headers-footers.pdf -> headers-footers.md
  [converted] legal-document.pdf -> legal-document.md
  [converted] mixed-content.pdf -> mixed-content.md
  [converted] multi-column.pdf -> multi-column.md
  [converted] scanned.pdf -> scanned.md
  [converted] simple-text.pdf -> simple-text.md
  [converted] tables.pdf -> tables.md
```

On subsequent runs, DocMD validates each file against `<output>/.docmd/manifest.json` using a SHA-256 fingerprint covering the source PDF bytes, DocMD version, extractor engine and version, output profile, OCR mode/backend/language, frontmatter/page-marker flags, and the on-disk output file's SHA-256 hash. Unchanged files are reported as `[cached]` and skipped.

When `stderr` is an interactive terminal (and neither `--quiet`, `--json`, nor `--dry-run` is set), `batch` displays a progress bar on `stderr`.

### Optional Selective OCR

OCR is disabled by default (`--ocr off`). When a scanned page is encountered with OCR disabled, DocMD never silently drops the page—it emits a warning to `stderr` and writes an explicit placeholder notice under that page's `<!-- Page: N -->` marker.

To process scanned or mixed PDFs, build DocMD with `--features ocr` and install `pdftoppm` and `tesseract`:

```bash
# Selective OCR: extracts text natively on digital pages, runs OCR only on scanned pages
docmd convert mixed-content.pdf -o ./output --ocr auto --ocr-lang por+eng

# Force OCR on every page (useful when embedded PDF text has broken font encoding)
docmd convert broken-fonts.pdf -o ./output --ocr force --ocr-lang eng

# Batch conversion with selective OCR (concurrency is automatically capped to the OCR backend's safety limit, default 2)
docmd batch ./documents -o ./markdown --ocr auto --ocr-lang por+eng
```

**OCR notes and limitations:**
- Running `--ocr auto` on a purely text-based PDF skips OCR completely (even without `--features ocr`).
- Requesting OCR on scanned pages (or `--ocr force`) in a build without `--features ocr` returns an actionable error and exits with code `1`.
- OCR output is parsed into paragraphs and list items with line de-hyphenation; it does not recover bounding-box tables or multi-column geometry from rasterized scans.

### Output Customization and Profiles

| Profile | Behavior |
| :--- | :--- |
| `standard` *(default)* | Preserves reconstructed headings, paragraphs, lists, tables, images, YAML frontmatter, and page markers faithfully. |
| `ai-ready` | Normalizes skipped heading levels (e.g., `H1 -> H4` becomes `H1 -> H2`), strips decorative/uncaptioned image placeholders, and shortens scanned-page notices. |
| `compact` | Applies `ai-ready` cleanup and emits compact GFM tables (`|a|b|`) and HTML-comment scanned-page notices for smaller token and byte budgets. |

You can omit metadata or page markers on any profile:

```bash
docmd convert document.pdf -o ./output --no-frontmatter --no-page-markers
```

### Environment Variables

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `DOCMD_OCR_LANG` | `eng` | Default language code(s) for `--ocr-lang` (e.g., `por+eng`). |
| `DOCMD_TESSERACT_BIN` | `tesseract` | Path or executable name for Tesseract OCR (`--features ocr`). |
| `DOCMD_PDFTOPPM_BIN` | `pdftoppm` | Path or executable name for Poppler's `pdftoppm` (`--features ocr`). |
| `DOCMD_OCR_DPI` | `300` | Page rasterization DPI for OCR (clamped to `72..=600`). |
| `RUST_LOG` | `warn` | Overrides tracing log filter (logs always write to `stderr`). |

> **Migration note:** Legacy `DOCUMD_OCR_LANG`, `DOCUMD_TESSERACT_BIN`, `DOCUMD_PDFTOPPM_BIN`, and `DOCUMD_OCR_DPI` environment variables remain accepted as deprecated fallbacks (with a warning) when their `DOCMD_*` equivalents are unset.

### CLI Reference

#### Global Options

| Flag | Default | Description |
| :--- | :--- | :--- |
| `-v`, `--verbose` | off | Increase log verbosity (`-v` info, `-vv` debug). Writes to `stderr`. |
| `-q`, `--quiet` | off | Suppress non-error log output (conflicts with `--verbose`). |
| `-h`, `--help` | — | Print help (also displayed when invoked with zero arguments). |
| `-V`, `--version` | — | Print version. |

#### Subcommands

| Command | Summary |
| :--- | :--- |
| `docmd inspect <INPUT>` | Validate and classify a PDF and its pages. |
| `docmd convert <INPUT>` | Convert a single PDF file to Markdown. |
| `docmd batch <INPUT_DIR> -o <OUTPUT>` | Convert a directory of PDFs in parallel with SHA-256 caching. |
| `docmd version` | Print `docmd <version>`. |

#### `inspect` Options

| Flag | Default | Description |
| :--- | :--- | :--- |
| `--json` | `false` | Emit inspection report as JSON to `stdout`. |

#### `convert` Options

| Flag | Default | Description |
| :--- | :--- | :--- |
| `-o`, `--output <OUTPUT>` | current dir | Output file path, directory path, or `-` for `stdout`. |
| `--profile <PROFILE>` | `standard` | Output profile: `standard`, `ai-ready`, or `compact`. |
| `--ocr <OCR>` | `off` | OCR mode: `off`, `auto`, or `force`. |
| `--ocr-lang <OCR_LANG>` | `eng` (via env/backend) | OCR language code(s) (also reads `DOCMD_OCR_LANG`). |
| `--no-frontmatter` | `false` | Omit YAML frontmatter metadata. |
| `--no-page-markers` | `false` | Omit `<!-- Page: N -->` markers. |
| `--overwrite` | `false` | Allow replacing an existing output file. |
| `--json` | `false` | Emit machine-readable JSON conversion summary to `stdout`. |

#### `batch` Options

| Flag | Default | Description |
| :--- | :--- | :--- |
| `-o`, `--output <OUTPUT>` | *(required)* | Output directory for Markdown files and `.docmd/manifest.json`. |
| `--profile <PROFILE>` | `standard` | Output profile: `standard`, `ai-ready`, or `compact`. |
| `--ocr <OCR>` | `off` | OCR mode: `off`, `auto`, or `force`. |
| `--ocr-lang <OCR_LANG>` | `eng` (via env/backend) | OCR language code(s) (also reads `DOCMD_OCR_LANG`). |
| `--no-frontmatter` | `false` | Omit YAML frontmatter metadata. |
| `--no-page-markers` | `false` | Omit `<!-- Page: N -->` markers. |
| `-j`, `--jobs <JOBS>` | available CPUs | Max parallel workers (capped to OCR safety limit when OCR is active; must be `>= 1`). |
| `--no-recursive` | `false` | Process only PDFs directly inside `<INPUT_DIR>`. |
| `--no-cache` | `false` | Ignore `.docmd/manifest.json` and reconvert all discovered PDFs. |
| `--dry-run` | `false` | Preview conversion/cache decisions without writing any files. |
| `--overwrite` | `false` | Allow replacing existing output files on cache miss. |
| `--json` | `false` | Emit machine-readable JSON batch summary to `stdout`. |

#### Exit Codes

| Code | Meaning |
| :--- | :--- |
| `0` | Success. |
| `1` | Runtime, extraction, OCR, I/O, or batch conversion failure. |
| `2` | CLI usage or input/output validation error (missing file, invalid `%PDF-` header, existing output without `--overwrite`, invalid `--jobs`). |

## How It Works

DocMD's conversion pipeline separates PDF parsing, optional OCR, and Markdown structural intelligence into distinct stages:

```mermaid
flowchart TD
    A["PDF Input"] --> B["1. Input Validation (%PDF- header, paths, overwrite guard)"]
    B --> C["2. Page Inspection & Classification (docmd-pdf / pdf-inspector)"]
    C --> D{"Page Type & OCR Mode"}
    D -- "Text-based pages" --> E["Text & Layout Extraction (positioned spans + font metadata)"]
    D -- "Scanned pages (--ocr auto/force)" --> F["Selective OCR (docmd-ocr: pdftoppm -> tesseract)"]
    D -- "Scanned pages (--ocr off)" --> G["Preserve Page + Emit OCR Diagnostic"]
    E --> H["3. Engine-Independent Document Model (docmd-core)"]
    F --> H
    G --> H
    H --> I["4. Structural Reconstruction (docmd-markdown)"]
    I --> J["5. Profile Normalization & Markdown Rendering"]
    J --> K["6. Atomic File Write / stdout (+ .docmd/manifest.json in batch)"]
```

1. **Input validation:** Verifies the file exists, is a regular file, starts with the `%PDF-` header, and respects the `--overwrite` guard before running extraction.
2. **Inspection and classification:** Uses `pdf-inspector` (`ProcessMode::DetectOnly` with `ScanStrategy::Full`) to inspect every page and classify pages as `text-based`, `scanned`, or `empty`, flagging font-encoding issues when detected.
3. **Hybrid extraction and selective OCR:** Extracts positioned text spans (`BoundingBox`, font size, bold/italic) into `docmd-core` domain types. When `--ocr auto` is active (with `--features ocr`), only scanned pages are rasterized via `pdftoppm` and recognized via `tesseract`; `--ocr force` runs OCR on all pages.
4. **Structural reconstruction (`docmd-markdown`):** Runs multi-signal repeated header/footer filtering, XY-cut multi-column reading-order recovery, spatial grid table reconstruction, and typographic/pattern-based heading, paragraph, list, and legal-structure reconstruction.
5. **Profile rendering and atomic output:** Applies `standard`, `ai-ready`, or `compact` profile rules, emits YAML frontmatter and `<!-- Page: N -->` provenance markers, and writes files atomically (sibling temporary file + `sync_all` + rename). In `batch` mode, updates `<output>/.docmd/manifest.json` with SHA-256 input/output digests.

## Project Architecture

DocMD is organized as a five-crate Cargo workspace with strict dependency boundaries:

```text
docmd/
├── Cargo.toml                  # Workspace manifest, shared dependencies, strict lints, release profile
├── crates/
│   ├── docmd-core/            # Engine-independent domain model, config, pipeline, cache manifest, traits, errors
│   ├── docmd-pdf/             # PDF validation, document classification, replaceable pdf-inspector adapter
│   ├── docmd-markdown/        # Boilerplate detection, reading order, tables, reconstruction, profiles, renderer
│   ├── docmd-ocr/             # Optional feature-gated OCR backend (pdftoppm + tesseract subprocesses)
│   └── docmd-cli/             # `docmd` CLI binary (clap), subcommands, atomic output, exit codes
├── benches/
│   ├── conversion_pipeline.rs  # Criterion micro- and end-to-end benchmarks
│   └── quality_report.rs       # Speed, peak memory, text recall, reading order, and OCR routing report
├── tests/
│   └── fixtures/               # Synthetic, legally distributable PDF fixtures (7 layout categories)
├── scripts/
│   ├── release-windows.ps1     # Windows release archive + SHA-256 packaging
│   └── release-linux.sh        # Linux release archive + SHA-256 packaging
└── docs/
    ├── PRD.md                  # Product requirements and scope
    ├── ARCHITECTURE.md         # Architecture overview and invariants
    ├── BENCHMARKS.md           # Measured performance, memory, and quality results
    ├── POC-PDF-ENGINE.md       # PDF engine evaluation report
    └── adr/                    # Architecture Decision Records (ADR-001 through ADR-007)
```

Key architectural choices:

- **Decoupled core (`docmd-core`):** Contains zero PDF engine, OCR runtime, or CLI dependencies. All downstream stages operate solely on `docmd-core` types.
- **Replaceable extraction adapter (`docmd-pdf`):** External `pdf-inspector` types stay private inside `docmd-pdf/src/adapter/`, allowing engines to be swapped or benchmarked without leaking types across crates.
- **Feature-gated OCR (`docmd-ocr`):** Isolated behind `--features ocr` and uses subprocess invocation (`pdftoppm` + `tesseract`) to stay free of `unsafe` FFI (`unsafe_code = "forbid"` workspace-wide).
- **Strict workspace lints:** `unsafe_code = "forbid"`, `clippy::unwrap_used = "deny"`, `clippy::redundant_clone = "deny"`, and `clippy::pedantic = "warn"`.

## Development

### Clone and Build

```bash
git clone https://github.com/marcospaulov/documd.git
cd documd

# Build all workspace crates
cargo build --workspace

# Build CLI with optional OCR feature enabled
cargo build -p docmd-cli --features ocr
```

### Run Locally

```bash
cargo run -p docmd-cli -- inspect tests/fixtures/simple-text.pdf
cargo run -p docmd-cli -- convert tests/fixtures/simple-text.pdf -o - --profile ai-ready
cargo run -p docmd-cli -- batch tests/fixtures -o ./tmp-out --dry-run
```

### Verification Checks

All checks are run locally against the full workspace:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --workspace --features docmd-cli/ocr
```

### Benchmarks and Quality Reports

```bash
# Reproducible throughput, peak memory, text recall, reading order, and OCR routing report
cargo run --release -p docmd-cli --example quality_report
cargo run --release -p docmd-cli --example quality_report -- --json

# Criterion statistical benchmarks
cargo bench --bench conversion_pipeline
```

See [docs/BENCHMARKS.md](docs/BENCHMARKS.md) for measured performance, memory, and accuracy baselines on the bundled fixtures.

## Roadmap

Milestones **M0 through M5** (workspace foundation, PDF extraction & inspection, Markdown generation & profiles, structural intelligence, optional selective OCR & cached batch processing, and performance/release packaging) are complete in **`v0.1.0`** (see [CHANGELOG.md](CHANGELOG.md)).

Future enhancements documented as P2 priorities in [docs/PRD.md](docs/PRD.md) (not yet implemented):

- **Conversion reports (`FR-14`):** Structured reports summarizing conversion results across runs.
- **Image and asset extraction (`FR-15`):** Exporting embedded PDF images alongside generated Markdown.
- **RAG chunk generation (`FR-16`):** Producing structured document chunks tailored for retrieval pipelines.

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.

- **Bug reports & feature requests:** Open an issue with a clear description, your OS/Rust version, and minimal reproduction steps.
- **Pull requests:**
  - Preserve crate boundaries (`docmd-core` stays engine/OCR/CLI-free; PDF engine types remain inside `docmd-pdf/src/adapter/`).
  - Use `thiserror` in library crates and avoid `.unwrap()` / `.expect()` in production code.
  - Ensure `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass.
  - Never commit copyrighted PDFs; add synthetic or legally distributable fixtures to `tests/fixtures/`.
  - Document significant architectural changes as a new ADR under `docs/adr/`.

## License

DocMD is licensed under the **MIT License**. See [LICENSE](LICENSE) for details.
