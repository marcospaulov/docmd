//! End-to-end CLI integration tests for `documd convert`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

fn documd_bin() -> &'static str {
    env!("CARGO_BIN_EXE_documd")
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn unique_temp_dir(label: &str) -> PathBuf {
    let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "documd_convert_cli_{label}_{}_{seq}",
        std::process::id()
    ))
}

#[test]
fn convert_simple_text_writes_structured_markdown_into_output_directory()
-> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = unique_temp_dir("simple_text");
    let out_dir = temp_dir.join("output");

    let output = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("simple-text.pdf"))
        .args(["-o"])
        .arg(&out_dir)
        .output()?;

    let md_path = out_dir.join("simple-text.md");
    let markdown = if md_path.exists() {
        fs::read_to_string(&md_path)?
    } else {
        String::new()
    };
    let _ = fs::remove_dir_all(&temp_dir);

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout)?;
    let stderr = String::from_utf8(output.stderr)?;

    assert_eq!(stderr, "");
    assert!(stdout.contains("Engine: pdf-inspector"));
    assert!(stdout.contains("Profile: standard"));
    assert!(stdout.contains("Pages: 2"));

    assert!(markdown.starts_with("---\n"));
    assert!(markdown.contains("title: \"Guia de Estudo - Direito Constitucional\""));
    assert!(markdown.contains("source: \"simple-text.pdf\""));
    assert!(markdown.contains("profile: \"standard\""));
    assert!(markdown.contains("<!-- Page: 1 -->"));
    assert!(markdown.contains("# Direito Constitucional - Resumo"));
    assert!(markdown.contains("## 1. Principios Fundamentais"));
    assert!(markdown.contains(
        "A Republica Federativa do Brasil constitui-se em Estado Democratico de Direito. Seus fundamentos orientam toda a interpretacao constitucional e administrativa."
    ));
    assert!(markdown.contains("- Soberania\n- Cidadania\n"));
    assert!(markdown.contains("<!-- Page: 2 -->"));
    assert!(markdown.contains("## 3. Objetivos Fundamentais"));
    assert!(markdown.contains("1. Construir uma sociedade livre, justa e solidaria.\n"));
    assert!(markdown.contains("4. Promover o bem de todos, sem preconceitos.\n"));
    Ok(())
}

#[test]
fn convert_legal_document_to_stdout_preserves_articles_and_incisos()
-> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("legal-document.pdf"))
        .args(["-o", "-", "--profile", "ai-ready"])
        .output()?;

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout)?;
    let stderr = String::from_utf8(output.stderr)?;

    assert_eq!(stderr, "");
    assert!(stdout.contains("profile: \"ai-ready\""));
    assert!(stdout.contains("# EDITAL N. 01/2026 - CONCURSO PUBLICO"));
    assert!(stdout.contains("## CAPITULO I - DAS DISPOSICOES PRELIMINARES"));
    assert!(stdout.contains(
        "Art. 1. O concurso publico sera regido por este Edital e executado pela banca.\n\nParagrafo unico."
    ));
    assert!(stdout.contains("- I - nacionalidade brasileira ou portuguesa amparada por estatuto;"));
    assert!(stdout.contains("- III - idade minima de dezoito anos completos na data da posse."));
    assert!(stdout.contains("## CAPITULO II - DAS INSCRICOES"));
    assert!(stdout.contains("- a) O candidato devera preencher o formulario eletronico completo;"));
    Ok(())
}

#[test]
fn convert_mixed_pdf_preserves_scanned_page_marker_and_warns_on_stderr()
-> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = unique_temp_dir("mixed_ai");
    let out_file = temp_dir.join("mixed.md");

    let output = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("mixed-content.pdf"))
        .args(["-o"])
        .arg(&out_file)
        .args(["--profile", "ai-ready"])
        .output()?;

    let markdown = fs::read_to_string(&out_file)?;
    let _ = fs::remove_dir_all(&temp_dir);

    assert!(output.status.success());
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("warning: page 2:"));
    assert!(stderr.contains("OCR"));

    assert!(markdown.contains("<!-- Page: 1 -->"));
    assert!(markdown.contains("# Relatorio Principal (Texto Nativo)"));
    assert!(markdown.contains("<!-- Page: 2 -->"));
    assert!(markdown.contains("> [Page 2: scanned content requires OCR]"));
    assert!(!markdown.contains("Image: Im1"));
    Ok(())
}

#[test]
fn convert_respects_overwrite_guard_and_replaces_with_flag()
-> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = unique_temp_dir("overwrite");
    fs::create_dir_all(&temp_dir)?;
    let out_file = temp_dir.join("existing.md");
    fs::write(&out_file, "sentinel content")?;

    let blocked = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("simple-text.pdf"))
        .args(["-o"])
        .arg(&out_file)
        .output()?;

    assert_eq!(blocked.status.code(), Some(2));
    assert_eq!(blocked.stdout, b"");
    let blocked_err = String::from_utf8(blocked.stderr)?;
    assert!(blocked_err.contains("--overwrite"));
    assert_eq!(fs::read_to_string(&out_file)?, "sentinel content");

    let replaced = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("simple-text.pdf"))
        .args(["-o"])
        .arg(&out_file)
        .args(["--overwrite"])
        .output()?;

    let updated = fs::read_to_string(&out_file)?;
    let _ = fs::remove_dir_all(&temp_dir);

    assert!(replaced.status.success());
    assert!(updated.contains("# Direito Constitucional - Resumo"));
    Ok(())
}

#[test]
fn convert_json_emits_valid_summary_without_stderr_noise() -> Result<(), Box<dyn std::error::Error>>
{
    let temp_dir = unique_temp_dir("json_summary");
    let out_file = temp_dir.join("mixed-compact.md");

    let output = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("mixed-content.pdf"))
        .args(["-o"])
        .arg(&out_file)
        .args(["--profile", "compact", "--json"])
        .output()?;

    let markdown = fs::read_to_string(&out_file)?;
    let _ = fs::remove_dir_all(&temp_dir);

    assert!(output.status.success());
    assert_eq!(output.stderr, b"");

    let summary: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(summary["engine"], "pdf-inspector");
    assert_eq!(summary["profile"], "compact");
    assert_eq!(summary["classification"], "mixed");
    assert_eq!(summary["pages"], 2);
    assert_eq!(summary["bytes_written"], markdown.len());
    assert_eq!(summary["diagnostics"].as_array().map(Vec::len), Some(1));
    assert!(markdown.contains("<!-- Page 2: scanned content requires OCR -->"));
    Ok(())
}

#[test]
fn convert_supports_disabling_frontmatter_and_page_markers()
-> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("simple-text.pdf"))
        .args(["-o", "-", "--no-frontmatter", "--no-page-markers"])
        .output()?;

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout)?;
    assert!(!stdout.starts_with("---"));
    assert!(!stdout.contains("<!-- Page:"));
    assert!(stdout.starts_with("# Direito Constitucional - Resumo"));
    Ok(())
}

#[test]
fn convert_enforces_ocr_auto_and_force_policies() -> Result<(), Box<dyn std::error::Error>> {
    // `--ocr auto` succeeds on pure text-based PDFs without requiring an OCR backend.
    let text_auto = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("simple-text.pdf"))
        .args(["-o", "-", "--ocr", "auto"])
        .env("DOCUMD_PDFTOPPM_BIN", "nonexistent_pdftoppm_should_not_run")
        .env(
            "DOCUMD_TESSERACT_BIN",
            "nonexistent_tesseract_should_not_run",
        )
        .output()?;
    assert!(text_auto.status.success());

    #[cfg(not(feature = "ocr"))]
    {
        // `--ocr auto` fails explicitly when a scanned page is detected and OCR is not enabled.
        let mixed_auto = Command::new(documd_bin())
            .args(["convert"])
            .arg(fixture_path("mixed-content.pdf"))
            .args(["-o", "-", "--ocr", "auto"])
            .output()?;
        assert_eq!(mixed_auto.status.code(), Some(1));
        let mixed_err = String::from_utf8(mixed_auto.stderr)?;
        assert!(mixed_err.contains("OCR is not enabled"));

        // `--ocr force` fails explicitly when OCR is not enabled.
        let forced = Command::new(documd_bin())
            .args(["convert"])
            .arg(fixture_path("simple-text.pdf"))
            .args(["-o", "-", "--ocr", "force"])
            .output()?;
        assert_eq!(forced.status.code(), Some(1));
        let forced_err = String::from_utf8(forced.stderr)?;
        assert!(forced_err.contains("OCR is not enabled"));
    }

    Ok(())
}

#[cfg(feature = "ocr")]
#[test]
fn convert_selective_ocr_processes_only_scanned_pages_in_mixed_pdf()
-> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = unique_temp_dir("selective_ocr");
    fs::create_dir_all(&temp_dir)?;
    let out_file = temp_dir.join("mixed-ocr.md");

    let (fake_pdftoppm, fake_tesseract) = create_stub_ocr_binaries(&temp_dir)?;

    let output = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("mixed-content.pdf"))
        .args(["-o"])
        .arg(&out_file)
        .args(["--ocr", "auto", "--ocr-lang", "por+eng", "--json"])
        .env("DOCUMD_PDFTOPPM_BIN", &fake_pdftoppm)
        .env("DOCUMD_TESSERACT_BIN", &fake_tesseract)
        .output()?;

    let markdown = if out_file.exists() {
        fs::read_to_string(&out_file)?
    } else {
        String::new()
    };
    let _ = fs::remove_dir_all(&temp_dir);

    assert!(
        output.status.success(),
        "selective OCR failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stderr, b"");

    let summary: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(summary["ocr_backend"], "tesseract");
    assert_eq!(summary["ocr_pages"], 1);
    assert_eq!(summary["diagnostics"], Value::Null);

    assert!(markdown.contains("<!-- Page: 1 -->"));
    assert!(markdown.contains("# Relatorio Principal (Texto Nativo)"));
    assert!(markdown.contains("<!-- Page: 2 -->"));
    assert!(markdown.contains("Texto OCR recuperado (por+eng)"));
    assert!(!markdown.contains("scanned content requires OCR"));
    Ok(())
}

#[cfg(feature = "ocr")]
#[test]
fn convert_ocr_reports_unavailable_backend_when_binary_missing()
-> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("scanned.pdf"))
        .args(["-o", "-", "--ocr", "auto"])
        .env("DOCUMD_PDFTOPPM_BIN", "nonexistent_pdftoppm_binary_xyz")
        .output()?;

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("tesseract"));
    assert!(stderr.contains("pdftoppm"));
    Ok(())
}

#[cfg(feature = "ocr")]
fn create_stub_ocr_binaries(
    dir: &std::path::Path,
) -> Result<(PathBuf, PathBuf), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    {
        let pdftoppm = dir.join("fake_pdftoppm.cmd");
        fs::write(
            &pdftoppm,
            "@echo off\r\nsetlocal\r\n:loop\r\nif \"%~1\"==\"\" goto done\r\nset \"LAST=%~1\"\r\nshift\r\ngoto loop\r\n:done\r\necho PNG > \"%LAST%.png\"\r\nexit /b 0\r\n",
        )?;
        let tesseract = dir.join("fake_tesseract.cmd");
        fs::write(
            &tesseract,
            "@echo off\r\necho Texto OCR recuperado (%~4)\r\nexit /b 0\r\n",
        )?;
        Ok((pdftoppm, tesseract))
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;

        let pdftoppm = dir.join("fake_pdftoppm.sh");
        fs::write(
            &pdftoppm,
            "#!/bin/sh\nfor last; do :; done\nprintf 'PNG' > \"${last}.png\"\n",
        )?;
        let mut p1 = fs::metadata(&pdftoppm)?.permissions();
        p1.set_mode(0o755);
        fs::set_permissions(&pdftoppm, p1)?;

        let tesseract = dir.join("fake_tesseract.sh");
        fs::write(
            &tesseract,
            "#!/bin/sh\nprintf 'Texto OCR recuperado (%s)\\n' \"$4\"\n",
        )?;
        let mut p2 = fs::metadata(&tesseract)?.permissions();
        p2.set_mode(0o755);
        fs::set_permissions(&tesseract, p2)?;
        Ok((pdftoppm, tesseract))
    }
}

#[test]
fn convert_handles_unicode_and_spaces_in_output_path() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = unique_temp_dir("unicode").join("revisão edital");
    let out_file = temp_dir.join("saída final 01.md");

    let output = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path("simple-text.pdf"))
        .args(["-o"])
        .arg(&out_file)
        .output()?;

    let exists = out_file.is_file();
    let _ = fs::remove_dir_all(temp_dir.parent().unwrap_or(&temp_dir));

    assert!(output.status.success());
    assert!(exists);
    Ok(())
}
