//! Local subprocess-based OCR backend powered by `pdftoppm` (Poppler) and `tesseract`.
//!
//! Keeps builds fast, cross-platform (Windows and Linux), and completely free of unsafe FFI
//! bindings while invoking external rasterization and OCR only for explicitly requested pages.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use docmd_core::{
    DocumentElement, ElementProvenance, OcrEngine, OcrError, Page, PageClassification, PageNumber,
    Paragraph,
};
use tracing::{debug, warn};

const BACKEND_NAME: &str = "tesseract";
const DEFAULT_TESSERACT_BIN: &str = "tesseract";
const DEFAULT_PDFTOPPM_BIN: &str = "pdftoppm";
const DEFAULT_LANG: &str = "eng";
const DEFAULT_DPI: u16 = 300;
const DEFAULT_MAX_CONCURRENCY: usize = 2;

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

/// Configuration for [`TesseractOcrEngine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TesseractConfig {
    /// Executable name or path for `tesseract`.
    pub tesseract_bin: PathBuf,
    /// Executable name or path for `pdftoppm` (Poppler PDF rasterizer).
    pub pdftoppm_bin: PathBuf,
    /// Default Tesseract language code(s) (e.g. `"eng"`, `"por+eng"`).
    pub default_lang: String,
    /// Rasterization resolution in DPI passed to `pdftoppm` and `tesseract`.
    pub dpi: u16,
    /// Optional upper bound on concurrent OCR invocations.
    pub max_concurrency: Option<usize>,
}

impl Default for TesseractConfig {
    fn default() -> Self {
        Self {
            tesseract_bin: PathBuf::from(DEFAULT_TESSERACT_BIN),
            pdftoppm_bin: PathBuf::from(DEFAULT_PDFTOPPM_BIN),
            default_lang: DEFAULT_LANG.to_owned(),
            dpi: DEFAULT_DPI,
            max_concurrency: Some(DEFAULT_MAX_CONCURRENCY),
        }
    }
}

impl TesseractConfig {
    /// Builds a [`TesseractConfig`] reading optional environment variable overrides:
    /// - `DOCMD_TESSERACT_BIN` (deprecated fallback: `DOCUMD_TESSERACT_BIN`)
    /// - `DOCMD_PDFTOPPM_BIN` (deprecated fallback: `DOCUMD_PDFTOPPM_BIN`)
    /// - `DOCMD_OCR_LANG` (deprecated fallback: `DOCUMD_OCR_LANG`)
    /// - `DOCMD_OCR_DPI` (clamped to `72..=600`; deprecated fallback: `DOCUMD_OCR_DPI`)
    pub fn from_env() -> Self {
        Self::from_env_lookup(|name| std::env::var(name).ok())
    }

    fn from_env_lookup<F>(mut lookup: F) -> Self
    where
        F: FnMut(&str) -> Option<String>,
    {
        let mut config = Self::default();

        if let Some(bin) =
            non_empty_env_with_legacy(&mut lookup, "DOCMD_TESSERACT_BIN", "DOCUMD_TESSERACT_BIN")
        {
            config.tesseract_bin = PathBuf::from(bin);
        }
        if let Some(bin) =
            non_empty_env_with_legacy(&mut lookup, "DOCMD_PDFTOPPM_BIN", "DOCUMD_PDFTOPPM_BIN")
        {
            config.pdftoppm_bin = PathBuf::from(bin);
        }
        if let Some(lang) =
            non_empty_env_with_legacy(&mut lookup, "DOCMD_OCR_LANG", "DOCUMD_OCR_LANG")
        {
            config.default_lang = lang;
        }
        if let Some(raw_dpi) =
            non_empty_env_with_legacy(&mut lookup, "DOCMD_OCR_DPI", "DOCUMD_OCR_DPI")
            && let Ok(parsed) = raw_dpi.parse::<u16>()
        {
            config.dpi = parsed.clamp(72, 600);
        }

        config
    }
}

/// Optional local OCR engine delegating single-page rendering to `pdftoppm` and text
/// recognition to `tesseract`.
#[derive(Debug, Default, Clone)]
pub struct TesseractOcrEngine {
    config: TesseractConfig,
}

impl TesseractOcrEngine {
    /// Creates a new [`TesseractOcrEngine`] with the supplied configuration.
    pub const fn new(config: TesseractConfig) -> Self {
        Self { config }
    }

    /// Creates a new [`TesseractOcrEngine`] configured from environment variables and defaults.
    pub fn from_env() -> Self {
        Self::new(TesseractConfig::from_env())
    }

    /// Returns the active [`TesseractConfig`].
    pub const fn config(&self) -> &TesseractConfig {
        &self.config
    }

    fn rasterize_page(
        &self,
        input: &Path,
        page: PageNumber,
        work_dir: &Path,
    ) -> Result<PathBuf, OcrError> {
        let page_str = page.get().to_string();
        let dpi_str = self.config.dpi.to_string();
        let prefix = work_dir.join("page");

        debug!(
            bin = %self.config.pdftoppm_bin.display(),
            input = %input.display(),
            page = page.get(),
            dpi = self.config.dpi,
            "rasterizing PDF page for OCR"
        );

        let output = Command::new(&self.config.pdftoppm_bin)
            .args(["-png", "-singlefile", "-r", &dpi_str, "-f", &page_str, "-l", &page_str])
            .arg(input)
            .arg(&prefix)
            .output()
            .map_err(|err| {
                if err.kind() == ErrorKind::NotFound {
                    OcrError::BackendUnavailable {
                        backend: BACKEND_NAME.to_owned(),
                        reason: format!(
                            "PDF rasterizer '{}' was not found in PATH; install Poppler (`pdftoppm`) or set DOCMD_PDFTOPPM_BIN, or run with --ocr off",
                            self.config.pdftoppm_bin.display()
                        ),
                    }
                } else {
                    OcrError::RecognitionFailed {
                        page: page.get(),
                        message: format!(
                            "failed to spawn '{}': {err}",
                            self.config.pdftoppm_bin.display()
                        ),
                    }
                }
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(OcrError::RecognitionFailed {
                page: page.get(),
                message: format!("pdftoppm failed ({}): {}", output.status, stderr.trim()),
            });
        }

        let expected_png = work_dir.join("page.png");
        if expected_png.is_file() {
            return Ok(expected_png);
        }

        // Fallback scan in case a custom rasterizer appends a page suffix despite `-singlefile`.
        find_first_png(work_dir).ok_or_else(|| OcrError::RecognitionFailed {
            page: page.get(),
            message: "pdftoppm succeeded but did not produce a PNG page image".to_owned(),
        })
    }

    fn run_tesseract(
        &self,
        image_path: &Path,
        page: PageNumber,
        lang: &str,
    ) -> Result<String, OcrError> {
        let dpi_str = self.config.dpi.to_string();

        debug!(
            bin = %self.config.tesseract_bin.display(),
            image = %image_path.display(),
            page = page.get(),
            lang,
            "running tesseract OCR"
        );

        let output = Command::new(&self.config.tesseract_bin)
            .arg(image_path)
            .args(["stdout", "-l", lang, "--dpi", &dpi_str])
            .output()
            .map_err(|err| {
                if err.kind() == ErrorKind::NotFound {
                    OcrError::BackendUnavailable {
                        backend: BACKEND_NAME.to_owned(),
                        reason: format!(
                            "OCR executable '{}' was not found in PATH; install Tesseract OCR or set DOCMD_TESSERACT_BIN, or run with --ocr off",
                            self.config.tesseract_bin.display()
                        ),
                    }
                } else {
                    OcrError::RecognitionFailed {
                        page: page.get(),
                        message: format!(
                            "failed to spawn '{}': {err}",
                            self.config.tesseract_bin.display()
                        ),
                    }
                }
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(OcrError::RecognitionFailed {
                page: page.get(),
                message: format!("tesseract failed ({}): {}", output.status, stderr.trim()),
            });
        }

        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

impl OcrEngine for TesseractOcrEngine {
    fn backend_name(&self) -> &'static str {
        BACKEND_NAME
    }

    fn max_concurrency(&self) -> Option<usize> {
        self.config.max_concurrency
    }

    fn recognize_page(&self, input: &Path, page: PageNumber) -> Result<Page, OcrError> {
        self.recognize_page_with_lang(input, page, None)
    }

    fn recognize_page_with_lang(
        &self,
        input: &Path,
        page: PageNumber,
        lang: Option<&str>,
    ) -> Result<Page, OcrError> {
        let effective_lang = lang
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(&self.config.default_lang);

        let work_dir = TempDirGuard::create(page)?;
        let image_path = self.rasterize_page(input, page, work_dir.path())?;
        let raw_text = self.run_tesseract(&image_path, page, effective_lang)?;
        let elements = parse_ocr_text_to_elements(page, &raw_text);

        Ok(Page {
            number: page,
            width: 0.0,
            height: 0.0,
            classification: PageClassification::Scanned,
            elements,
        })
    }
}

/// Converts raw OCR text output into structured `docmd_core` paragraph elements.
///
/// Splits text on blank lines while keeping bulleted or numbered list lines isolated so
/// downstream structural reconstruction can recover lists cleanly.
pub fn parse_ocr_text_to_elements(page: PageNumber, raw_text: &str) -> Vec<DocumentElement> {
    let cleaned = raw_text
        .replace("\r\n", "\n")
        .replace(['\r', '\u{000C}'], "\n");

    let mut elements = Vec::new();
    let mut current_lines: Vec<String> = Vec::new();

    let flush_paragraph = |lines: &mut Vec<String>, out: &mut Vec<DocumentElement>| {
        if lines.is_empty() {
            return;
        }
        let joined = join_ocr_lines(lines);
        lines.clear();
        if !joined.is_empty() {
            out.push(DocumentElement::Paragraph(Paragraph {
                text: joined,
                provenance: ElementProvenance::new(page),
            }));
        }
    };

    for raw_line in cleaned.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            flush_paragraph(&mut current_lines, &mut elements);
            continue;
        }

        if looks_like_list_line(trimmed) {
            flush_paragraph(&mut current_lines, &mut elements);
            elements.push(DocumentElement::Paragraph(Paragraph {
                text: trimmed.to_owned(),
                provenance: ElementProvenance::new(page),
            }));
        } else {
            current_lines.push(trimmed.to_owned());
        }
    }

    flush_paragraph(&mut current_lines, &mut elements);
    elements
}

fn join_ocr_lines(lines: &[String]) -> String {
    let mut merged = String::new();
    for line in lines {
        if merged.is_empty() {
            merged.push_str(line);
            continue;
        }

        let starts_lowercase = line.chars().next().is_some_and(char::is_lowercase);
        if merged.ends_with('-')
            && !merged.ends_with("--")
            && starts_lowercase
            && merged.chars().rev().nth(1).is_some_and(char::is_alphabetic)
        {
            merged.pop();
            merged.push_str(line);
        } else {
            merged.push(' ');
            merged.push_str(line);
        }
    }
    merged
}

fn looks_like_list_line(line: &str) -> bool {
    if line.starts_with("- ") || line.starts_with("* ") || line.starts_with("• ") {
        return true;
    }

    let bytes = line.as_bytes();
    let mut digits = 0_usize;
    while digits < bytes.len() && bytes[digits].is_ascii_digit() {
        digits += 1;
    }
    digits > 0
        && digits + 1 < bytes.len()
        && matches!(bytes[digits], b'.' | b')')
        && bytes[digits + 1] == b' '
}

fn find_first_png(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            return Some(path);
        }
    }
    None
}

fn non_empty_env_with_legacy<F>(lookup: &mut F, primary: &str, legacy: &str) -> Option<String>
where
    F: FnMut(&str) -> Option<String>,
{
    if let Some(val) = lookup(primary)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
    {
        return Some(val);
    }

    let legacy_val = lookup(legacy)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())?;
    warn!(
        legacy,
        primary, "environment variable '{legacy}' is deprecated; use '{primary}' instead"
    );
    Some(legacy_val)
}

/// RAII temporary directory ensuring rasterized page images are always removed on drop.
struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn create(page: PageNumber) -> Result<Self, OcrError> {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "docmd_ocr_p{}_{}_{seq}",
            page.get(),
            std::process::id()
        ));
        fs::create_dir_all(&path).map_err(|err| OcrError::RecognitionFailed {
            page: page.get(),
            message: format!(
                "failed to create temporary OCR working directory '{}': {err}",
                path.display()
            ),
        })?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_stub_script(
        dir: &Path,
        name: &str,
        windows_body: &str,
        unix_body: &str,
    ) -> Result<PathBuf, Box<dyn std::error::Error>> {
        #[cfg(windows)]
        {
            let _ = unix_body;
            let script = dir.join(format!("{name}.cmd"));
            fs::write(&script, windows_body)?;
            Ok(script)
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = windows_body;
            let script = dir.join(format!("{name}.sh"));
            fs::write(&script, unix_body)?;
            let mut perms = fs::metadata(&script)?.permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&script, perms)?;
            Ok(script)
        }
    }

    fn unique_test_dir(label: &str) -> Result<PathBuf, std::io::Error> {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "docmd_ocr_unit_{label}_{}_{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    #[test]
    fn parse_ocr_text_splits_paragraphs_dehyphenates_and_strips_form_feeds()
    -> Result<(), Box<dyn std::error::Error>> {
        let page = PageNumber::new(2)?;
        let raw = "Capitulo I\r\n\r\nPrimeira linha com pala-\nvra quebrada no meio.\n\n- Item A\n- Item B\n\u{000C}";
        let elements = parse_ocr_text_to_elements(page, raw);

        assert_eq!(elements.len(), 4);
        match &elements[0] {
            DocumentElement::Paragraph(p) => assert_eq!(p.text, "Capitulo I"),
            other => panic!("unexpected element: {other:?}"),
        }
        match &elements[1] {
            DocumentElement::Paragraph(p) => {
                assert_eq!(p.text, "Primeira linha com palavra quebrada no meio.");
            }
            other => panic!("unexpected element: {other:?}"),
        }
        match &elements[2] {
            DocumentElement::Paragraph(p) => assert_eq!(p.text, "- Item A"),
            other => panic!("unexpected element: {other:?}"),
        }
        match &elements[3] {
            DocumentElement::Paragraph(p) => assert_eq!(p.text, "- Item B"),
            other => panic!("unexpected element: {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn missing_pdftoppm_returns_backend_unavailable() -> Result<(), Box<dyn std::error::Error>> {
        let engine = TesseractOcrEngine::new(TesseractConfig {
            pdftoppm_bin: PathBuf::from("nonexistent_docmd_pdftoppm_binary_xyz"),
            ..TesseractConfig::default()
        });
        let page = PageNumber::new(1)?;
        let err = engine
            .recognize_page(Path::new("scanned.pdf"), page)
            .expect_err("expected missing rasterizer error");

        assert!(matches!(err, OcrError::BackendUnavailable { .. }));
        assert!(err.to_string().contains("pdftoppm"));
        Ok(())
    }

    #[test]
    fn stub_binaries_recognize_page_with_language_override()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = unique_test_dir("stub_ok")?;
        let fake_pdftoppm = write_stub_script(
            &dir,
            "fake_pdftoppm",
            "@echo off\r\nsetlocal\r\n:loop\r\nif \"%~1\"==\"\" goto done\r\nset \"LAST=%~1\"\r\nshift\r\ngoto loop\r\n:done\r\necho PNG > \"%LAST%.png\"\r\nexit /b 0\r\n",
            "#!/bin/sh\nfor last; do :; done\nprintf 'PNG' > \"${last}.png\"\n",
        )?;
        let fake_tesseract = write_stub_script(
            &dir,
            "fake_tesseract",
            "@echo off\r\necho Anexo Digitalizado (%~4)\r\necho.\r\necho Texto recuperado via OCR.\r\nexit /b 0\r\n",
            "#!/bin/sh\nprintf 'Anexo Digitalizado (%s)\\n\\nTexto recuperado via OCR.\\n' \"$4\"\n",
        )?;

        let engine = TesseractOcrEngine::new(TesseractConfig {
            tesseract_bin: fake_tesseract,
            pdftoppm_bin: fake_pdftoppm,
            default_lang: "eng".to_owned(),
            dpi: 200,
            max_concurrency: Some(1),
        });

        let page = engine.recognize_page_with_lang(
            Path::new("mixed.pdf"),
            PageNumber::new(2)?,
            Some("por+eng"),
        )?;

        let _ = fs::remove_dir_all(&dir);

        assert_eq!(engine.backend_name(), "tesseract");
        assert_eq!(engine.max_concurrency(), Some(1));
        assert_eq!(page.number.get(), 2);
        assert_eq!(page.elements.len(), 2);
        match &page.elements[0] {
            DocumentElement::Paragraph(p) => assert_eq!(p.text, "Anexo Digitalizado (por+eng)"),
            other => panic!("unexpected element: {other:?}"),
        }
        match &page.elements[1] {
            DocumentElement::Paragraph(p) => assert_eq!(p.text, "Texto recuperado via OCR."),
            other => panic!("unexpected element: {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn failing_tesseract_returns_recognition_failed() -> Result<(), Box<dyn std::error::Error>> {
        let dir = unique_test_dir("stub_fail")?;
        let fake_pdftoppm = write_stub_script(
            &dir,
            "fake_pdftoppm",
            "@echo off\r\nsetlocal\r\n:loop\r\nif \"%~1\"==\"\" goto done\r\nset \"LAST=%~1\"\r\nshift\r\ngoto loop\r\n:done\r\necho PNG > \"%LAST%.png\"\r\nexit /b 0\r\n",
            "#!/bin/sh\nfor last; do :; done\nprintf 'PNG' > \"${last}.png\"\n",
        )?;
        let failing_tesseract = write_stub_script(
            &dir,
            "fake_tesseract",
            "@echo off\r\necho Error opening data file >&2\r\nexit /b 1\r\n",
            "#!/bin/sh\necho 'Error opening data file' >&2\nexit 1\n",
        )?;

        let engine = TesseractOcrEngine::new(TesseractConfig {
            tesseract_bin: failing_tesseract,
            pdftoppm_bin: fake_pdftoppm,
            ..TesseractConfig::default()
        });

        let err = engine
            .recognize_page(Path::new("scanned.pdf"), PageNumber::new(1)?)
            .expect_err("expected recognition failure");

        let _ = fs::remove_dir_all(&dir);

        assert!(matches!(err, OcrError::RecognitionFailed { page: 1, .. }));
        assert!(err.to_string().contains("Error opening data file"));
        Ok(())
    }

    #[test]
    fn env_config_prefers_docmd_vars_and_falls_back_to_legacy_documd_vars() {
        let fallback = TesseractConfig::from_env_lookup(|name| match name {
            "DOCUMD_TESSERACT_BIN" => Some("/legacy/tesseract".to_owned()),
            "DOCUMD_PDFTOPPM_BIN" => Some("/legacy/pdftoppm".to_owned()),
            "DOCUMD_OCR_LANG" => Some("por".to_owned()),
            "DOCUMD_OCR_DPI" => Some("400".to_owned()),
            _ => None,
        });
        assert_eq!(fallback.tesseract_bin, PathBuf::from("/legacy/tesseract"));
        assert_eq!(fallback.pdftoppm_bin, PathBuf::from("/legacy/pdftoppm"));
        assert_eq!(fallback.default_lang, "por");
        assert_eq!(fallback.dpi, 400);

        let precedence = TesseractConfig::from_env_lookup(|name| match name {
            "DOCMD_TESSERACT_BIN" => Some("/new/tesseract".to_owned()),
            "DOCUMD_TESSERACT_BIN" => Some("/legacy/tesseract".to_owned()),
            "DOCMD_OCR_LANG" => Some("por+eng".to_owned()),
            "DOCUMD_OCR_LANG" => Some("eng".to_owned()),
            "DOCMD_OCR_DPI" => Some("999".to_owned()),
            "DOCUMD_OCR_DPI" => Some("150".to_owned()),
            _ => None,
        });
        assert_eq!(precedence.tesseract_bin, PathBuf::from("/new/tesseract"));
        assert_eq!(precedence.default_lang, "por+eng");
        assert_eq!(precedence.dpi, 600);
    }
}
