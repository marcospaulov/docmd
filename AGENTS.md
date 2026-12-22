# DocuMD — Agent & Engineering Guide

DocuMD is a local-first Rust CLI that converts PDF study materials into structured, traceable, AI-ready Markdown.

## Source of Truth

- Product requirements: [docs/PRD.md](docs/PRD.md)
- System architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- Architecture decisions: [docs/adr/](docs/adr/)

## Workspace Layout & Dependency Rules

Cargo workspace with 5 crates under `crates/`:

```text
documd-cli       --> documd-core, documd-pdf, documd-markdown, (optional) documd-ocr
documd-pdf       --> documd-core
documd-markdown  --> documd-core
documd-ocr       --> documd-core
documd-core      --> (zero PDF engine, OCR runtime, or CLI dependencies)
```

Strict crate boundaries:
1. `documd-core` MUST NEVER depend on a specific PDF library, OCR runtime, or `clap`.
2. `documd-markdown` MUST NEVER import PDF-engine-specific types; it operates exclusively on `documd-core` domain types.
3. `documd-ocr` MUST remain optional and behind a feature boundary so standard text-PDF conversion never pulls heavy runtimes.
4. `documd-cli` owns argument parsing, exit codes, `stdout`/`stderr` separation, and presentation — business logic belongs in library crates.

## Coding Standards (Rust)

Follow the workspace skills in `.agents/skills/` (`rust-best-practices`, `rust-skills`, `rust-patterns`, `rust-testing`, `m15-anti-pattern`, `domain-cli`, `cli-for-agents`):

- **Rust Edition:** 2024 (`rustc 1.88+`).
- **Errors:** Use `thiserror` for typed errors in library crates (`documd-core`, `documd-pdf`, `documd-markdown`, `documd-ocr`). Never use `.unwrap()` or `.expect()` in production code (tests only).
- **Ownership:** Prefer borrowing (`&str`, `&[T]`, `&Path`) over `.clone()`. Avoid cloning inside loops.
- **Lints:** Fix Clippy warnings instead of silencing them. If an override is truly necessary, use `#[expect(clippy::..., reason = "...")]`.
- **Docs:** Document all public items (`///`). Comments (`//`) explain *why*, not *what*.
- **No silent data loss:** Never silently drop PDF pages or strip content without a traceable rule. Preserve original PDF page numbers (`<!-- Page: N -->`).

## CLI Standards

- **Streams:** Data goes to `stdout`; errors, warnings, and progress indicators go to `stderr`.
- **Help:** Every subcommand must have clear descriptions and copy-pasteable `Examples:` in `--help`. Zero arguments should display help.
- **Non-interactive by default:** Express every option as a flag; never hang waiting for interactive prompts when stdin/stdout is not a TTY.
- **Machine-readable output:** Provide `--json` on inspection/report commands for scripting and agent workflows.
- **Safety:** Never overwrite existing output files unless `--overwrite` is explicitly passed. Write atomically (temp file + rename) when writing final outputs.
- **Exit codes:** `0` success, `1` runtime/conversion error, `2` CLI usage/validation error.

## Git Workflow, Atomic Commits & Conventional Commits

Every modification to this repository MUST follow **Atomic Commits**, **Conventional Commits v1.0.0**, and the **Git Flow CLI** (`git flow`):

### 1. Atomic Commits

- Make small, focused, self-contained commits: **one logical change per commit** (do not mix unrelated features, refactors, docs, or fixes in the same commit).
- Create a commit after each completed logical unit of work rather than batching an entire milestone into a single commit.
- Before committing any Rust code change, run the Verification Commands below so every commit on the history builds cleanly and passes tests.

### 2. Conventional Commits

Every commit message MUST follow:

```text
<type>(<scope>): <short imperative summary>

[optional body explaining why]

[optional footer(s), e.g., BREAKING CHANGE: ...]
```

- **Allowed types:** `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`.
- **Recommended scopes:** `core`, `pdf`, `markdown`, `ocr`, `cli`, `workspace`, `fixtures`, `docs`, `agents`, `skills`.
- **Rules:** lowercase summary in imperative mood, no trailing period, subject line ≤ 72 characters. Use `!` after type/scope (e.g. `feat(core)!: ...`) or a `BREAKING CHANGE:` footer for breaking changes.

### 3. Git Flow CLI (`git flow`)

Use the installed `git flow` CLI (`classic` preset: trunk `main`, integration `develop`, prefixes `feature/`, `bugfix/`, `release/`, `hotfix/`, version tag prefix `v`):

- **Never** commit regular feature or bugfix work directly to `main`.
- **Features & Milestone tasks** (branched from and merged back to `develop`):
  ```bash
  git flow feature start <short-kebab-name>
  # ... make atomic Conventional Commits ...
  git flow feature finish <short-kebab-name>
  ```
- **Bug fixes on `develop`:**
  ```bash
  git flow bugfix start <short-kebab-name>
  # ... make atomic Conventional Commits ...
  git flow bugfix finish <short-kebab-name>
  ```
- **Releases** (branched from `develop`, merged to `main` and `develop` with tag `vX.Y.Z`):
  ```bash
  git flow release start <X.Y.Z>
  # ... bump versions, update changelog ...
  git flow release finish <X.Y.Z>
  ```
- **Production hotfixes** (branched from `main`, merged to `main` and `develop`):
  ```bash
  git flow hotfix start <short-kebab-name>
  # ... fix and test ...
  git flow hotfix finish <short-kebab-name>
  ```

## Verification Commands

Run locally before completing any change (do **not** add Git/GitHub CI pipeline files such as `.github/workflows/*` unless explicitly requested):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Milestones

- **M0:** Workspace foundation, core domain models, typed errors, initial unit tests.
- **M1:** PDF extraction engine validation (`pdf-inspector`), adapter, classification, `inspect` command.
- **M2:** Markdown formatter, heading/paragraph/list reconstruction, page markers, `standard` & `ai-ready` profiles.
- **M3:** Header/footer detection, reading order, tables, structural regression tests.
- **M4:** Optional selective OCR, `batch` processing with controlled concurrency, SHA-256 cache manifests.
- **M5:** Reproducible benchmarks, optimization, Windows/Linux release binaries.
