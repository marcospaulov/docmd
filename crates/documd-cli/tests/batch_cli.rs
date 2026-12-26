//! End-to-end CLI integration tests for `documd batch`, SHA-256 caching, concurrency,
//! `--dry-run`, error isolation, and optional selective OCR.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use documd_core::CacheManifest;
use serde_json::Value;

static BATCH_CLI_SEQ: AtomicU64 = AtomicU64::new(0);

fn documd_bin() -> &'static str {
    env!("CARGO_BIN_EXE_documd")
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn unique_temp_dir(label: &str) -> PathBuf {
    let seq = BATCH_CLI_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "documd_batch_cli_{label}_{}_{seq}",
        std::process::id()
    ))
}

#[test]
fn batch_converts_nested_directory_with_parallel_jobs_and_writes_manifest()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = unique_temp_dir("parallel_nested");
    let in_dir = temp.join("docs");
    let out_dir = temp.join("markdown");
    let nested = in_dir.join("direito constitucional");
    let tables_dir = in_dir.join("quadros");
    fs::create_dir_all(&nested)?;
    fs::create_dir_all(&tables_dir)?;

    fs::copy(
        fixture_path("simple-text.pdf"),
        nested.join("aula 01 revisão.pdf"),
    )?;
    fs::copy(fixture_path("tables.pdf"), tables_dir.join("vagas.pdf"))?;
    fs::copy(
        fixture_path("multi-column.pdf"),
        in_dir.join("multi-column.pdf"),
    )?;
    fs::write(in_dir.join("README.txt"), "ignored non-pdf file")?;

    let output = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--jobs", "4", "--json"])
        .output()?;

    assert!(
        output.status.success(),
        "batch failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stderr, b"");

    let summary: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(summary["engine"], "pdf-inspector");
    assert_eq!(summary["profile"], "standard");
    assert_eq!(summary["jobs"], 4);
    assert_eq!(summary["total"], 3);
    assert_eq!(summary["converted"], 3);
    assert_eq!(summary["cached"], 0);
    assert_eq!(summary["failed"], 0);

    let files = summary["files"].as_array().expect("files array");
    let inputs: Vec<&str> = files.iter().filter_map(|f| f["input"].as_str()).collect();
    assert_eq!(
        inputs,
        vec![
            "direito constitucional/aula 01 revisão.pdf",
            "multi-column.pdf",
            "quadros/vagas.pdf",
        ]
    );

    let nested_md = fs::read_to_string(
        out_dir
            .join("direito constitucional")
            .join("aula 01 revisão.md"),
    )?;
    assert!(nested_md.contains("# Direito Constitucional - Resumo"));

    let table_md = fs::read_to_string(out_dir.join("quadros").join("vagas.md"))?;
    assert!(table_md.contains("| Cargo | Vagas | Remuneracao |"));

    let manifest_path = CacheManifest::default_path(&out_dir);
    let manifest_raw = fs::read_to_string(&manifest_path)?;
    // ADR-006: manifest must never store sensitive document body text.
    assert!(!manifest_raw.contains("Direito Constitucional - Resumo"));

    let manifest: CacheManifest = serde_json::from_str(&manifest_raw)?;
    assert_eq!(manifest.schema_version, 1);
    assert_eq!(manifest.entries.len(), 3);
    for entry in manifest.entries.values() {
        assert_eq!(entry.fingerprint.source_sha256.len(), 64);
        assert_eq!(entry.output_sha256.len(), 64);
    }

    let _ = fs::remove_dir_all(&temp);
    Ok(())
}

#[test]
fn batch_skips_unchanged_pdfs_via_cache_and_invalidates_on_profile_or_content_change()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = unique_temp_dir("cache_invalidation");
    let in_dir = temp.join("in");
    let out_dir = temp.join("out");
    fs::create_dir_all(&in_dir)?;

    let pdf_a = in_dir.join("a.pdf");
    let pdf_b = in_dir.join("b.pdf");
    fs::copy(fixture_path("simple-text.pdf"), &pdf_a)?;
    fs::copy(fixture_path("tables.pdf"), &pdf_b)?;

    // Run 1: cold cache converts both files.
    let run1 = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--json"])
        .output()?;
    assert!(run1.status.success());
    let s1: Value = serde_json::from_slice(&run1.stdout)?;
    assert_eq!(s1["converted"], 2);
    assert_eq!(s1["cached"], 0);

    // Run 2: identical invocation skips both files via SHA-256 manifest without needing --overwrite.
    let run2 = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--json"])
        .output()?;
    assert!(run2.status.success());
    let s2: Value = serde_json::from_slice(&run2.stdout)?;
    assert_eq!(s2["converted"], 0);
    assert_eq!(s2["cached"], 2);

    // Run 3: changing --profile invalidates cache; without --overwrite existing outputs are protected.
    let run3 = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--profile", "ai-ready", "--json"])
        .output()?;
    assert_eq!(run3.status.code(), Some(1));
    let s3: Value = serde_json::from_slice(&run3.stdout)?;
    assert_eq!(s3["failed"], 2);
    assert_eq!(s3["cached"], 0);
    assert!(
        s3["files"][0]["error"]
            .as_str()
            .is_some_and(|e| e.contains("--overwrite"))
    );

    // Run 4: passing --overwrite regenerates both under the new profile.
    let run4 = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--profile", "ai-ready", "--overwrite", "--json"])
        .output()?;
    assert!(run4.status.success());
    let s4: Value = serde_json::from_slice(&run4.stdout)?;
    assert_eq!(s4["converted"], 2);
    assert_eq!(s4["cached"], 0);
    assert!(fs::read_to_string(out_dir.join("a.md"))?.contains("profile: \"ai-ready\""));

    // Run 5: modifying only `a.pdf` invalidates `a.pdf` while `b.pdf` stays cached.
    fs::copy(fixture_path("legal-document.pdf"), &pdf_a)?;
    let run5 = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--profile", "ai-ready", "--overwrite", "--json"])
        .output()?;
    assert!(run5.status.success());
    let s5: Value = serde_json::from_slice(&run5.stdout)?;
    assert_eq!(s5["converted"], 1);
    assert_eq!(s5["cached"], 1);
    assert_eq!(s5["files"][0]["status"], "converted");
    assert_eq!(s5["files"][1]["status"], "cached");
    assert!(
        fs::read_to_string(out_dir.join("a.md"))?
            .contains("# EDITAL N. 01/2026 - CONCURSO PUBLICO")
    );

    let _ = fs::remove_dir_all(&temp);
    Ok(())
}

#[test]
fn batch_dry_run_previews_without_writing_and_reflects_cache_hits()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = unique_temp_dir("dry_run");
    let in_dir = temp.join("in");
    let out_dir = temp.join("out");
    fs::create_dir_all(&in_dir)?;
    fs::copy(fixture_path("simple-text.pdf"), in_dir.join("doc1.pdf"))?;
    fs::copy(fixture_path("tables.pdf"), in_dir.join("doc2.pdf"))?;

    let dry1 = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--dry-run", "--json"])
        .output()?;
    assert!(dry1.status.success());
    assert!(
        !out_dir.exists(),
        "dry-run must not create output directory"
    );
    let d1: Value = serde_json::from_slice(&dry1.stdout)?;
    assert_eq!(d1["dry_run"], true);
    assert_eq!(d1["would_convert"], 2);
    assert_eq!(d1["converted"], 0);
    assert_eq!(d1["cached"], 0);

    let real = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--json"])
        .output()?;
    assert!(real.status.success());

    let dry2 = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--dry-run", "--json"])
        .output()?;
    assert!(dry2.status.success());
    let d2: Value = serde_json::from_slice(&dry2.stdout)?;
    assert_eq!(d2["would_convert"], 0);
    assert_eq!(d2["cached"], 2);

    let _ = fs::remove_dir_all(&temp);
    Ok(())
}

#[test]
fn batch_supports_no_recursive_and_no_cache_flags() -> Result<(), Box<dyn std::error::Error>> {
    let temp = unique_temp_dir("flags");
    let in_dir = temp.join("in");
    let sub_dir = in_dir.join("nested");
    let out_dir = temp.join("out");
    fs::create_dir_all(&sub_dir)?;
    fs::copy(fixture_path("simple-text.pdf"), in_dir.join("top.pdf"))?;
    fs::copy(fixture_path("tables.pdf"), sub_dir.join("child.pdf"))?;

    let flat = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--no-recursive", "--json"])
        .output()?;
    assert!(flat.status.success());
    let s1: Value = serde_json::from_slice(&flat.stdout)?;
    assert_eq!(s1["total"], 1);
    assert_eq!(s1["converted"], 1);
    assert!(!out_dir.join("nested").exists());

    let nocache = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--no-recursive", "--no-cache", "--overwrite", "--json"])
        .output()?;
    assert!(nocache.status.success());
    let s2: Value = serde_json::from_slice(&nocache.stdout)?;
    assert_eq!(s2["cache_enabled"], false);
    assert_eq!(s2["converted"], 1);
    assert_eq!(s2["cached"], 0);

    let _ = fs::remove_dir_all(&temp);
    Ok(())
}

#[test]
fn batch_isolates_corrupted_pdf_failures_and_persists_successful_outputs()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = unique_temp_dir("partial_failure");
    let in_dir = temp.join("in");
    let out_dir = temp.join("out");
    fs::create_dir_all(&in_dir)?;
    fs::copy(fixture_path("simple-text.pdf"), in_dir.join("good.pdf"))?;
    fs::write(in_dir.join("broken.pdf"), b"not actually a pdf")?;

    let output = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--json"])
        .output()?;

    assert_eq!(output.status.code(), Some(1));
    let summary: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(summary["total"], 2);
    assert_eq!(summary["converted"], 1);
    assert_eq!(summary["failed"], 1);
    assert!(out_dir.join("good.md").is_file());
    assert!(!out_dir.join("broken.md").exists());
    assert!(CacheManifest::default_path(&out_dir).is_file());

    let _ = fs::remove_dir_all(&temp);
    Ok(())
}

#[test]
fn batch_exits_with_code_2_on_invalid_directories_or_zero_jobs()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = unique_temp_dir("validation");
    fs::create_dir_all(&temp)?;
    let not_a_dir = temp.join("file.pdf");
    fs::write(&not_a_dir, b"%PDF-1.4")?;

    let missing = Command::new(documd_bin())
        .args(["batch"])
        .arg(temp.join("missing"))
        .args(["-o"])
        .arg(temp.join("out"))
        .output()?;
    assert_eq!(missing.status.code(), Some(2));

    let file_input = Command::new(documd_bin())
        .args(["batch"])
        .arg(&not_a_dir)
        .args(["-o"])
        .arg(temp.join("out"))
        .output()?;
    assert_eq!(file_input.status.code(), Some(2));

    let zero_jobs = Command::new(documd_bin())
        .args(["batch"])
        .arg(&temp)
        .args(["-o"])
        .arg(temp.join("out"))
        .args(["--jobs", "0"])
        .output()?;
    assert_eq!(zero_jobs.status.code(), Some(2));

    let _ = fs::remove_dir_all(&temp);
    Ok(())
}

#[cfg(feature = "ocr")]
#[test]
fn batch_selective_ocr_caps_concurrency_and_caches_by_language()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = unique_temp_dir("batch_ocr");
    let in_dir = temp.join("in");
    let out_dir = temp.join("out");
    let tools_dir = temp.join("tools");
    fs::create_dir_all(&in_dir)?;
    fs::create_dir_all(&tools_dir)?;

    fs::copy(fixture_path("simple-text.pdf"), in_dir.join("01-text.pdf"))?;
    fs::copy(
        fixture_path("mixed-content.pdf"),
        in_dir.join("02-mixed.pdf"),
    )?;
    let (fake_pdftoppm, fake_tesseract) = create_stub_ocr_binaries(&tools_dir)?;

    let run1 = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args([
            "--ocr",
            "auto",
            "--ocr-lang",
            "por+eng",
            "--jobs",
            "8",
            "--json",
        ])
        .env("DOCUMD_PDFTOPPM_BIN", &fake_pdftoppm)
        .env("DOCUMD_TESSERACT_BIN", &fake_tesseract)
        .output()?;

    assert!(
        run1.status.success(),
        "batch OCR failed: {}",
        String::from_utf8_lossy(&run1.stderr)
    );
    let s1: Value = serde_json::from_slice(&run1.stdout)?;
    // Tesseract backend caps concurrency to 2 for stability.
    assert_eq!(s1["jobs"], 2);
    assert_eq!(s1["converted"], 2);
    assert_eq!(s1["files"][0]["ocr_pages"], 0);
    assert_eq!(s1["files"][1]["ocr_pages"], 1);
    assert!(
        fs::read_to_string(out_dir.join("02-mixed.md"))?.contains("OCR batch output (por+eng)")
    );

    // Identical OCR run hits cache without invoking binaries (even if binaries point nowhere).
    let run2 = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args(["--ocr", "auto", "--ocr-lang", "por+eng", "--json"])
        .env("DOCUMD_PDFTOPPM_BIN", "nonexistent_should_not_run")
        .env("DOCUMD_TESSERACT_BIN", "nonexistent_should_not_run")
        .output()?;
    assert!(run2.status.success());
    let s2: Value = serde_json::from_slice(&run2.stdout)?;
    assert_eq!(s2["converted"], 0);
    assert_eq!(s2["cached"], 2);

    // Changing --ocr-lang invalidates the cache fingerprint.
    let run3 = Command::new(documd_bin())
        .args(["batch"])
        .arg(&in_dir)
        .args(["-o"])
        .arg(&out_dir)
        .args([
            "--ocr",
            "auto",
            "--ocr-lang",
            "eng",
            "--overwrite",
            "--json",
        ])
        .env("DOCUMD_PDFTOPPM_BIN", &fake_pdftoppm)
        .env("DOCUMD_TESSERACT_BIN", &fake_tesseract)
        .output()?;
    assert!(run3.status.success());
    let s3: Value = serde_json::from_slice(&run3.stdout)?;
    assert_eq!(s3["converted"], 2);
    assert_eq!(s3["cached"], 0);
    assert!(fs::read_to_string(out_dir.join("02-mixed.md"))?.contains("OCR batch output (eng)"));

    let _ = fs::remove_dir_all(&temp);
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
            "@echo off\r\necho OCR batch output (%~4)\r\nexit /b 0\r\n",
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
            "#!/bin/sh\nprintf 'OCR batch output (%s)\\n' \"$4\"\n",
        )?;
        let mut p2 = fs::metadata(&tesseract)?.permissions();
        p2.set_mode(0o755);
        fs::set_permissions(&tesseract, p2)?;
        Ok((pdftoppm, tesseract))
    }
}
