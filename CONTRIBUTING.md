# Contributing to DocuMD

Thank you for contributing to DocuMD.

## Development Standards

1. **Crate boundaries:** keep `documd-core` free of PDF engine, OCR runtime, and CLI dependencies. Keep PDF engine types inside `documd-pdf/src/adapter/`.
2. **Error handling:** use `thiserror` in library crates and avoid `.unwrap()` / `.expect()` in production code.
3. **Formatting and linting:** every PR must pass:
   ```bash
   cargo fmt --all --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
4. **Test fixtures:** never commit copyrighted PDFs. Use synthetic or legally distributable fixtures in `tests/fixtures/`.
5. **Architecture changes:** document significant design decisions as a new ADR under `docs/adr/`.
