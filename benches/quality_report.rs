//! Reproducible speed, memory, and output-quality benchmark runner for `DocuMD` (PRD Section 17).
//!
//! Measures execution time, throughput (pages/sec), peak process memory, text recall, reading-order
//! accuracy, estimated token count, output byte size across profiles, and selective OCR routing
//! coverage against `tests/fixtures/` plus a deterministic 40-page synthetic study PDF.
//!
//! Run with:
//! ```bash
//! cargo run --release -p documd-cli --example quality_report
//! cargo run --release -p documd-cli --example quality_report -- --json
//! ```

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use documd_core::{
    ConversionConfig, ConversionPipeline, DocumentClassification, OutputProfile, PdfExtractor,
};
use documd_markdown::MarkdownFormatter;
use documd_pdf::PdfInspectorExtractor;
use serde::Serialize;

const WARMUP_RUNS: usize = 3;
const MEASURE_RUNS: usize = 15;

#[derive(Debug, Clone)]
struct FixtureSpec {
    name: &'static str,
    expected_classification: DocumentClassification,
    expected_ocr_pages: usize,
    /// Representative body content tokens expected to survive conversion (text recall check).
    expected_tokens: &'static [&'static str],
    /// Ordered anchor phrases that must appear in strictly increasing byte offset order.
    ordered_anchors: &'static [&'static str],
}

const FIXTURE_SPECS: &[FixtureSpec] = &[
    FixtureSpec {
        name: "simple-text.pdf",
        expected_classification: DocumentClassification::TextBased,
        expected_ocr_pages: 0,
        expected_tokens: &[
            "direito",
            "constitucional",
            "principios",
            "fundamentais",
            "soberania",
            "cidadania",
            "dignidade",
            "pluralismo",
            "objetivos",
            "sociedade",
            "desenvolvimento",
            "preconceitos",
        ],
        ordered_anchors: &[
            "<!-- Page: 1 -->",
            "1. Principios Fundamentais",
            "2. Fundamentos da Republica",
            "Soberania",
            "<!-- Page: 2 -->",
            "3. Objetivos Fundamentais",
            "Promover o bem de todos",
        ],
    },
    FixtureSpec {
        name: "multi-column.pdf",
        expected_classification: DocumentClassification::TextBased,
        expected_ocr_pages: 0,
        expected_tokens: &[
            "atos",
            "administrativos",
            "requisitos",
            "competencia",
            "finalidade",
            "convalidacao",
            "irrenunciavel",
            "atributos",
            "presuncao",
            "legitimidade",
            "imperatividade",
            "autoexecutoriedade",
            "tipicidade",
            "veracidade",
        ],
        ordered_anchors: &[
            "Atos Administrativos",
            "Coluna 1: Requisitos",
            "irrenunciavel",
            "Coluna 2: Atributos",
            "imperatividade",
            "admitindo prova em contrario",
        ],
    },
    FixtureSpec {
        name: "legal-document.pdf",
        expected_classification: DocumentClassification::TextBased,
        expected_ocr_pages: 0,
        expected_tokens: &[
            "edital",
            "concurso",
            "capitulo",
            "disposicoes",
            "art",
            "paragrafo",
            "objetivas",
            "discursivas",
            "nacionalidade",
            "eleitorais",
            "dezoito",
            "inscricoes",
            "internet",
            "cronograma",
        ],
        ordered_anchors: &[
            "CAPITULO I",
            "Art. 1.",
            "Paragrafo unico.",
            "Art. 2.",
            "I - nacionalidade brasileira",
            "III - idade minima",
            "CAPITULO II",
            "Art. 3.",
            "a) O candidato",
            "b) O pagamento",
        ],
    },
    FixtureSpec {
        name: "tables.pdf",
        expected_classification: DocumentClassification::TextBased,
        expected_ocr_pages: 0,
        expected_tokens: &[
            "quadro",
            "vagas",
            "cronograma",
            "cargo",
            "remuneracao",
            "analista",
            "15",
            "auditor",
            "fiscal",
            "tecnico",
            "judiciario",
            "30",
        ],
        ordered_anchors: &[
            "Quadro de Vagas",
            "| Cargo | Vagas | Remuneracao |",
            "Analista de TI",
            "Auditor Fiscal",
            "Tecnico Judiciario",
        ],
    },
    FixtureSpec {
        name: "headers-footers.pdf",
        expected_classification: DocumentClassification::TextBased,
        expected_ocr_pages: 0,
        expected_tokens: &[
            "secao",
            "conteudo",
            "programatico",
            "paragrafo",
            "pertence",
            "exclusivamente",
            "revisao",
            "topico",
            "rastreaveis",
        ],
        ordered_anchors: &[
            "<!-- Page: 1 -->",
            "Secao 1",
            "<!-- Page: 2 -->",
            "Secao 2",
            "<!-- Page: 3 -->",
            "Secao 3",
            "<!-- Page: 4 -->",
            "Secao 4",
        ],
    },
    FixtureSpec {
        name: "scanned.pdf",
        expected_classification: DocumentClassification::Scanned,
        expected_ocr_pages: 2,
        expected_tokens: &[],
        ordered_anchors: &["<!-- Page: 1 -->", "<!-- Page: 2 -->"],
    },
    FixtureSpec {
        name: "mixed-content.pdf",
        expected_classification: DocumentClassification::Mixed,
        expected_ocr_pages: 1,
        expected_tokens: &[
            "relatorio",
            "principal",
            "primeira",
            "selecionavel",
            "pesquisavel",
            "segunda",
            "digitalizado",
            "seletivo",
        ],
        ordered_anchors: &[
            "<!-- Page: 1 -->",
            "Relatorio Principal",
            "<!-- Page: 2 -->",
            "scanned content requires OCR",
        ],
    },
];

#[derive(Debug, Serialize)]
struct ProfileStats {
    bytes: usize,
    estimated_tokens: usize,
}

#[derive(Debug, Serialize)]
struct FixtureReport {
    fixture: String,
    pages: usize,
    classification: String,
    classification_ok: bool,
    ocr_pages_detected: usize,
    ocr_routing_ok: bool,
    inspect_median_ms: f64,
    convert_median_ms: f64,
    pages_per_sec: f64,
    text_recall_pct: f64,
    reading_order_pct: f64,
    standard: ProfileStats,
    ai_ready: ProfileStats,
    compact: ProfileStats,
    pdfmd_median_ms: Option<f64>,
    pdfmd_bytes: Option<usize>,
}

#[derive(Debug, Serialize)]
struct BenchmarkSummary {
    documd_version: String,
    os: String,
    arch: String,
    iterations_per_fixture: usize,
    peak_memory_kib: Option<u64>,
    fixtures: Vec<FixtureReport>,
    synthetic_40p_convert_median_ms: f64,
    synthetic_40p_pages_per_sec: f64,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let json_mode = std::env::args().any(|arg| arg == "--json");
    let extractor = PdfInspectorExtractor::new();
    let pipeline = ConversionPipeline::new(PdfInspectorExtractor::new(), MarkdownFormatter::new());

    let mut reports = Vec::with_capacity(FIXTURE_SPECS.len());
    for spec in FIXTURE_SPECS {
        let path = fixture_path(spec.name);
        reports.push(evaluate_fixture(spec, &path, extractor, &pipeline)?);
    }

    let large_pdf = write_synthetic_40p_pdf()?;
    let large_config = ConversionConfig {
        profile: OutputProfile::AiReady,
        ..ConversionConfig::default()
    };
    let large_median_ms = measure_median_ms(WARMUP_RUNS, MEASURE_RUNS, || {
        pipeline.convert(&large_pdf, &large_config).map(|_| ())
    })?;
    let _ = fs::remove_file(&large_pdf);
    let large_pages_per_sec = if large_median_ms > 0.0 {
        40.0 / (large_median_ms / 1000.0)
    } else {
        0.0
    };

    let summary = BenchmarkSummary {
        documd_version: env!("CARGO_PKG_VERSION").to_owned(),
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
        iterations_per_fixture: MEASURE_RUNS,
        peak_memory_kib: read_peak_memory_kib(),
        fixtures: reports,
        synthetic_40p_convert_median_ms: round3(large_median_ms),
        synthetic_40p_pages_per_sec: round1(large_pages_per_sec),
    };

    if json_mode {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        print!("{}", format_markdown_report(&summary));
    }

    Ok(())
}

fn evaluate_fixture(
    spec: &FixtureSpec,
    path: &Path,
    extractor: PdfInspectorExtractor,
    pipeline: &ConversionPipeline<PdfInspectorExtractor, MarkdownFormatter>,
) -> Result<FixtureReport, Box<dyn std::error::Error>> {
    let inspection = extractor.inspect(path)?;
    let pages = inspection.metadata.page_count;
    let ocr_pages_detected = inspection.pages.iter().filter(|p| p.needs_ocr).count();

    let inspect_median_ms = measure_median_ms(WARMUP_RUNS, MEASURE_RUNS, || {
        extractor.inspect(path).map(|_| ())
    })?;

    let ai_cfg = ConversionConfig {
        profile: OutputProfile::AiReady,
        ..ConversionConfig::default()
    };
    let convert_median_ms = measure_median_ms(WARMUP_RUNS, MEASURE_RUNS, || {
        pipeline.convert(path, &ai_cfg).map(|_| ())
    })?;

    let std_out = pipeline.convert(
        path,
        &ConversionConfig {
            profile: OutputProfile::Standard,
            ..ConversionConfig::default()
        },
    )?;
    let ai_out = pipeline.convert(path, &ai_cfg)?;
    let compact_out = pipeline.convert(
        path,
        &ConversionConfig {
            profile: OutputProfile::Compact,
            ..ConversionConfig::default()
        },
    )?;

    let text_recall_pct = compute_text_recall(&ai_out.markdown, spec.expected_tokens);
    let reading_order_pct = compute_reading_order(&ai_out.markdown, spec.ordered_anchors);

    #[expect(
        clippy::cast_precision_loss,
        reason = "fixture page count fits exactly in f64"
    )]
    let pages_per_sec = if convert_median_ms > 0.0 {
        (pages as f64) / (convert_median_ms / 1000.0)
    } else {
        0.0
    };

    // Reference comparison against pdfmd on the same PDF bytes.
    let bytes = fs::read(path)?;
    let pdfmd_result = pdfmd::convert_pdf_to_markdown(&bytes, &pdfmd::ConvertOptions::default());
    let (pdfmd_median_ms, pdfmd_bytes) = if let Ok(res) = pdfmd_result {
        let ms = measure_median_ms(WARMUP_RUNS, MEASURE_RUNS, || {
            pdfmd::convert_pdf_to_markdown(&bytes, &pdfmd::ConvertOptions::default()).map(|_| ())
        })
        .ok();
        (ms.map(round3), Some(res.markdown.len()))
    } else {
        (None, None)
    };

    Ok(FixtureReport {
        fixture: spec.name.to_owned(),
        pages,
        classification: inspection.classification.to_string(),
        classification_ok: inspection.classification == spec.expected_classification,
        ocr_pages_detected,
        ocr_routing_ok: ocr_pages_detected == spec.expected_ocr_pages,
        inspect_median_ms: round3(inspect_median_ms),
        convert_median_ms: round3(convert_median_ms),
        pages_per_sec: round1(pages_per_sec),
        text_recall_pct: round1(text_recall_pct),
        reading_order_pct: round1(reading_order_pct),
        standard: profile_stats(&std_out.markdown),
        ai_ready: profile_stats(&ai_out.markdown),
        compact: profile_stats(&compact_out.markdown),
        pdfmd_median_ms,
        pdfmd_bytes,
    })
}

fn measure_median_ms<E, F>(warmup: usize, runs: usize, mut f: F) -> Result<f64, E>
where
    F: FnMut() -> Result<(), E>,
{
    for _ in 0..warmup {
        f()?;
    }

    let mut samples_ms = Vec::with_capacity(runs);
    for _ in 0..runs {
        let t0 = Instant::now();
        f()?;
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    samples_ms.sort_by(f64::total_cmp);
    Ok(samples_ms[samples_ms.len() / 2])
}

fn compute_text_recall(markdown: &str, expected_tokens: &[&str]) -> f64 {
    if expected_tokens.is_empty() {
        return 100.0;
    }

    let present: HashSet<String> = markdown
        .split(|c: char| !c.is_alphanumeric())
        .filter(|tok| !tok.is_empty())
        .map(str::to_lowercase)
        .collect();

    let hits = expected_tokens
        .iter()
        .filter(|&&tok| present.contains(&tok.to_lowercase()))
        .count();

    #[expect(
        clippy::cast_precision_loss,
        reason = "token counts fit exactly in f64"
    )]
    let pct = (hits as f64) * 100.0 / (expected_tokens.len() as f64);
    pct
}

fn compute_reading_order(markdown: &str, anchors: &[&str]) -> f64 {
    if anchors.len() < 2 {
        return 100.0;
    }

    let positions: Vec<Option<usize>> = anchors.iter().map(|a| markdown.find(a)).collect();
    let total_pairs = anchors.len() - 1;
    let mut ordered_pairs = 0_usize;

    for pair in positions.windows(2) {
        if let (Some(a), Some(b)) = (pair[0], pair[1])
            && a < b
        {
            ordered_pairs += 1;
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "anchor counts fit exactly in f64"
    )]
    let pct = (ordered_pairs as f64) * 100.0 / (total_pairs as f64);
    pct
}

/// Estimates LLM token count using a simple deterministic BPE-like heuristic (~4 chars/token
/// bounded by whitespace-delimited words).
fn profile_stats(markdown: &str) -> ProfileStats {
    let words = markdown.split_whitespace().count();
    let chars = markdown.chars().count();
    let estimated_tokens = words.max(chars.div_ceil(4));
    ProfileStats {
        bytes: markdown.len(),
        estimated_tokens,
    }
}

fn read_peak_memory_kib() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = fs::read_to_string("/proc/self/status").ok()?;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmHWM:") {
                let value = rest.split_whitespace().next()?;
                return value.parse::<u64>().ok();
            }
        }
        None
    }

    #[cfg(target_os = "windows")]
    {
        let pid = std::process::id();
        let script = format!("(Get-Process -Id {pid}).PeakWorkingSet64");
        let output = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let bytes = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<u64>()
            .ok()?;
        Some(bytes / 1024)
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn write_synthetic_40p_pdf() -> Result<PathBuf, std::io::Error> {
    let path = std::env::temp_dir().join(format!(
        "documd_quality_report_40p_{}.pdf",
        std::process::id()
    ));
    let mut objects: Vec<Vec<u8>> = Vec::with_capacity(85);
    objects.push(Vec::new());
    objects.push(Vec::new());
    objects.push(b"<< /Title (Apostila Sintetica 40 Paginas) /Author (DocuMD) >>".to_vec());
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );

    let mut page_ids = Vec::with_capacity(40);
    for page in 1..=40_usize {
        let mut ops = String::with_capacity(1024);
        let _ = writeln!(
            ops,
            "BT /F1 9 Tf 1 0 0 1 72 812 Tm (APOSTILA DE CONCURSO - DIREITO PUBLICO) Tj ET"
        );
        let _ = writeln!(
            ops,
            "BT /F2 16 Tf 1 0 0 1 72 770 Tm (Secao {page} - Conteudo Programatico) Tj ET"
        );
        for line in 0..10_usize {
            let y = 740 - line * 16;
            let _ = writeln!(
                ops,
                "BT /F1 11 Tf 1 0 0 1 72 {y} Tm (Paragrafo {page}.{line}: estudo dirigido de direito constitucional e administrativo.) Tj ET"
            );
        }
        let _ = writeln!(
            ops,
            "BT /F1 9 Tf 1 0 0 1 72 32 Tm (Material de Estudo - Pagina {page} de 40) Tj ET"
        );

        let mut content = Vec::with_capacity(ops.len() + 48);
        content.extend_from_slice(format!("<< /Length {} >>\nstream\n", ops.len()).as_bytes());
        content.extend_from_slice(ops.as_bytes());
        content.extend_from_slice(b"endstream");
        objects.push(content);
        let content_id = objects.len();

        let page_obj = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
             /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> \
             /Contents {content_id} 0 R >>"
        );
        objects.push(page_obj.into_bytes());
        page_ids.push(objects.len());
    }

    objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    let kids: String = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    objects[1] = format!("<< /Type /Pages /Kids [{kids}] /Count 40 >>").into_bytes();

    let mut out = Vec::with_capacity(64 * 1024);
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objects.len() + 1);
    offsets.push(0_usize);
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", idx + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_offset = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    fs::write(&path, out)?;
    Ok(path)
}

fn format_markdown_report(summary: &BenchmarkSummary) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# DocuMD Benchmark Report (v{}, {}/{})\n",
        summary.documd_version, summary.os, summary.arch
    );
    let _ = writeln!(
        out,
        "- **Iterations per fixture:** {} (after {WARMUP_RUNS} warmup runs)",
        summary.iterations_per_fixture
    );
    if let Some(kib) = summary.peak_memory_kib {
        #[expect(
            clippy::cast_precision_loss,
            reason = "process memory in KiB fits comfortably in f64"
        )]
        let mib = (kib as f64) / 1024.0;
        let _ = writeln!(out, "- **Peak Process Memory:** {mib:.2} MiB ({kib} KiB)");
    }
    let _ = writeln!(
        out,
        "- **Synthetic 40-page study PDF (`ai-ready`):** {:.3} ms ({:.1} pages/sec)\n",
        summary.synthetic_40p_convert_median_ms, summary.synthetic_40p_pages_per_sec
    );

    let _ = writeln!(
        out,
        "| Fixture | Pages | Class | OCR | Inspect (ms) | Convert (ms) | Pages/s | Recall | Order | Std (B/tok) | AI-Ready (B/tok) | Compact (B/tok) | pdfmd (ms) |"
    );
    let _ = writeln!(
        out,
        "| :--- | ---: | :--- | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    for f in &summary.fixtures {
        let ocr_flag = if f.ocr_routing_ok { "ok" } else { "FAIL" };
        let pdfmd_col = f
            .pdfmd_median_ms
            .map_or_else(|| "n/a".to_owned(), |ms| format!("{ms:.3}"));
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {}/{} ({}) | {:.3} | {:.3} | {:.1} | {:.1}% | {:.1}% | {}/{} | {}/{} | {}/{} | {} |",
            f.fixture,
            f.pages,
            f.classification,
            f.ocr_pages_detected,
            f.pages,
            ocr_flag,
            f.inspect_median_ms,
            f.convert_median_ms,
            f.pages_per_sec,
            f.text_recall_pct,
            f.reading_order_pct,
            f.standard.bytes,
            f.standard.estimated_tokens,
            f.ai_ready.bytes,
            f.ai_ready.estimated_tokens,
            f.compact.bytes,
            f.compact.estimated_tokens,
            pdfmd_col
        );
    }
    out
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}
