//! Reproducible Criterion benchmark suite for `DocuMD`.
//!
//! Run all benchmarks with:
//! ```bash
//! cargo bench
//! ```
//!
//! Save or compare baselines across optimization commits:
//! ```bash
//! cargo bench -- --save-baseline before
//! cargo bench -- --baseline before
//! ```

use std::fs;
use std::hint::black_box;
use std::path::PathBuf;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use documd_core::{
    BoundingBox, ConversionConfig, ConversionPipeline, Document, DocumentClassification,
    DocumentElement, DocumentMetadata, DocumentRenderer, ElementProvenance, OutputProfile, Page,
    PageClassification, PageNumber, Paragraph, PdfExtractor, sha256_file,
};
use documd_markdown::MarkdownFormatter;
use documd_pdf::PdfInspectorExtractor;

const FIXTURES: [(&str, u64); 6] = [
    ("simple-text.pdf", 2),
    ("multi-column.pdf", 1),
    ("legal-document.pdf", 1),
    ("tables.pdf", 1),
    ("headers-footers.pdf", 4),
    ("mixed-content.pdf", 2),
];

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn synthetic_large_pdf_path() -> PathBuf {
    std::env::temp_dir().join("documd_bench_synthetic_40p.pdf")
}

/// Builds a deterministic, spec-compliant 40-page synthetic PDF 1.4 study handbook with
/// repeated running headers/footers, multi-column pages, structured tables, and legal clauses.
fn ensure_synthetic_large_pdf(pages: usize) -> PathBuf {
    let path = synthetic_large_pdf_path();
    let pdf_bytes = generate_synthetic_pdf_bytes(pages);
    assert!(
        fs::write(&path, &pdf_bytes).is_ok(),
        "failed to write synthetic benchmark PDF at {}",
        path.display()
    );
    path
}

fn generate_synthetic_pdf_bytes(page_count: usize) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = Vec::with_capacity(page_count * 2 + 5);
    // 1: Catalog, 2: Pages (filled once page IDs are known)
    objects.push(Vec::new());
    objects.push(Vec::new());
    // 3: Info
    objects.push(
        b"<< /Title (Apostila Sintetica de Benchmark - 40 Paginas) /Author (DocuMD Bench) >>"
            .to_vec(),
    );
    // 4 & 5: Standard Helvetica Type1 fonts
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );

    let mut page_ids = Vec::with_capacity(page_count);
    for idx in 1..=page_count {
        let stream = build_synthetic_page_stream(idx, page_count);
        let mut content_obj = Vec::with_capacity(stream.len() + 48);
        content_obj
            .extend_from_slice(format!("<< /Length {} >>\nstream\n", stream.len()).as_bytes());
        content_obj.extend_from_slice(stream.as_bytes());
        content_obj.extend_from_slice(b"endstream");
        objects.push(content_obj);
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
    objects[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>").into_bytes();

    let mut out = Vec::with_capacity(page_count * 1200);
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
    out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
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
    out
}

fn build_synthetic_page_stream(page: usize, total: usize) -> String {
    use std::fmt::Write as _;

    let mut ops = String::with_capacity(1400);
    // Repeated header
    let _ = writeln!(
        ops,
        "BT /F1 9 Tf 1 0 0 1 72 812 Tm (APOSTILA DE CONCURSO - DIREITO PUBLICO) Tj ET"
    );

    match page % 3 {
        0 => {
            // Multi-column layout
            let _ = writeln!(
                ops,
                "BT /F2 16 Tf 1 0 0 1 72 770 Tm (Capitulo {page} - Resumo em Colunas) Tj ET"
            );
            let _ = writeln!(
                ops,
                "BT /F2 12 Tf 1 0 0 1 56 736 Tm (Coluna 1: Conceitos) Tj ET"
            );
            let _ = writeln!(
                ops,
                "BT /F2 12 Tf 1 0 0 1 315 736 Tm (Coluna 2: Jurisprudencia) Tj ET"
            );
            for line in 0..10 {
                let y = 716 - line * 14;
                let _ = writeln!(
                    ops,
                    "BT /F1 10 Tf 1 0 0 1 56 {y} Tm (Linha {line} da coluna esquerda tratando de principios administra-) Tj ET"
                );
                let _ = writeln!(
                    ops,
                    "BT /F1 10 Tf 1 0 0 1 315 {y} Tm (Linha {line} da coluna direita resumindo entendimentos sumula-) Tj ET"
                );
            }
        }
        1 => {
            // Headings, paragraphs, legal clauses, and lists
            let _ = writeln!(
                ops,
                "BT /F2 16 Tf 1 0 0 1 72 770 Tm (Secao {page} - Legislacao Comentada) Tj ET"
            );
            let _ = writeln!(
                ops,
                "BT /F1 11 Tf 1 0 0 1 72 742 Tm (Art. {page}. A administracao publica obedecera aos principios constitucionais.) Tj ET"
            );
            let _ = writeln!(
                ops,
                "BT /F1 11 Tf 1 0 0 1 72 722 Tm (Paragrafo unico. Os atos administrativos presumem-se legitimos ate prova em contrario.) Tj ET"
            );
            for item in 1..=6 {
                let y = 696 - item * 16;
                let _ = writeln!(
                    ops,
                    "BT /F1 11 Tf 1 0 0 1 88 {y} Tm (- Topico {page}.{item}: verificacao sistematica de requisitos legais.) Tj ET"
                );
            }
        }
        _ => {
            // Structured 3-column table
            let _ = writeln!(
                ops,
                "BT /F2 16 Tf 1 0 0 1 72 770 Tm (Quadro {page} - Cronograma e Vagas) Tj ET"
            );
            let _ = writeln!(ops, "BT /F2 10 Tf 1 0 0 1 80 730 Tm (Cargo) Tj ET");
            let _ = writeln!(ops, "BT /F2 10 Tf 1 0 0 1 240 730 Tm (Vagas) Tj ET");
            let _ = writeln!(ops, "BT /F2 10 Tf 1 0 0 1 360 730 Tm (Remuneracao) Tj ET");
            for row in 0..8 {
                let y = 706 - row * 22;
                let vagas = (row + 1) * 5;
                let salario = 8500 + row * 1200;
                let _ = writeln!(
                    ops,
                    "BT /F1 10 Tf 1 0 0 1 80 {y} Tm (Analista Area {row}) Tj ET"
                );
                let _ = writeln!(ops, "BT /F1 10 Tf 1 0 0 1 240 {y} Tm ({vagas}) Tj ET");
                let _ = writeln!(
                    ops,
                    "BT /F1 10 Tf 1 0 0 1 360 {y} Tm (R$ {salario},00) Tj ET"
                );
            }
        }
    }

    // Repeated footer with varying page stamp
    let _ = writeln!(
        ops,
        "BT /F1 9 Tf 1 0 0 1 72 32 Tm (Material de Estudo - Pagina {page} de {total}) Tj ET"
    );
    ops
}

/// Builds a pure in-memory 50-page [`Document`] for isolating `documd-markdown` CPU performance.
fn build_synthetic_document(page_count: usize) -> Document {
    let mut doc = Document::new(
        DocumentMetadata {
            title: Some("Apostila Completa de Benchmark".to_owned()),
            author: Some("DocuMD".to_owned()),
            page_count,
            source_name: Some("apostila-50p.pdf".to_owned()),
        },
        DocumentClassification::TextBased,
    );

    for raw_page in 1..=page_count {
        let Ok(page_num) = PageNumber::new(raw_page) else {
            continue;
        };
        let mut elements = Vec::with_capacity(32);

        elements.push(make_span(
            page_num,
            72.0,
            812.0,
            9.0,
            false,
            "EDITAL N. 01/2026 - CONCURSO PUBLICO NACIONAL",
        ));

        match raw_page % 3 {
            0 => push_two_column_page_spans(&mut elements, page_num, raw_page),
            1 => push_legal_page_spans(&mut elements, page_num, raw_page),
            _ => push_table_page_spans(&mut elements, page_num, raw_page),
        }

        elements.push(make_span(
            page_num,
            72.0,
            32.0,
            9.0,
            false,
            &format!("Material de Estudo - Pagina {raw_page} de {page_count}"),
        ));

        doc.pages.push(Page {
            number: page_num,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::TextBased,
            elements,
        });
    }

    doc
}

fn push_two_column_page_spans(
    elements: &mut Vec<DocumentElement>,
    page_num: PageNumber,
    raw_page: usize,
) {
    elements.push(make_span(
        page_num,
        72.0,
        770.0,
        18.0,
        true,
        &format!("Capitulo {raw_page} - Resumo em Duas Colunas"),
    ));
    elements.push(make_span(
        page_num,
        56.0,
        736.0,
        13.0,
        true,
        "Coluna 1: Requisitos",
    ));
    elements.push(make_span(
        page_num,
        315.0,
        736.0,
        13.0,
        true,
        "Coluna 2: Atributos",
    ));
    for row in 0..18 {
        #[expect(
            clippy::cast_precision_loss,
            reason = "small row index is exact in f32"
        )]
        let y = 716.0 - (row as f32) * 14.0;
        elements.push(make_span(
            page_num,
            56.0,
            y,
            10.0,
            false,
            "Os elementos do ato administrativo compreendem competencia e forma",
        ));
        elements.push(make_span(
            page_num,
            315.0,
            y,
            10.0,
            false,
            "Os atributos incluem presuncao de legitimidade e autoexecutoriedade",
        ));
    }
}

fn push_legal_page_spans(
    elements: &mut Vec<DocumentElement>,
    page_num: PageNumber,
    raw_page: usize,
) {
    elements.push(make_span(
        page_num,
        72.0,
        770.0,
        16.0,
        true,
        &format!("Secao {raw_page} - Disposicoes Legais"),
    ));
    elements.push(make_span(
        page_num,
        72.0,
        742.0,
        11.0,
        false,
        &format!("Art. {raw_page}. A administracao publica obedece aos princi-"),
    ));
    elements.push(make_span(
        page_num,
        72.0,
        726.0,
        11.0,
        false,
        "pios da legalidade, impessoalidade, moralidade e eficiencia.",
    ));
    elements.push(make_span(
        page_num,
        72.0,
        706.0,
        11.0,
        false,
        "Paragrafo unico. O concurso publico garante isonomia aos candidatos:",
    ));
    for item in 1..=10 {
        #[expect(
            clippy::cast_precision_loss,
            reason = "small list index is exact in f32"
        )]
        let y = 684.0 - (item as f32) * 16.0;
        elements.push(make_span(
            page_num,
            88.0,
            y,
            11.0,
            false,
            &format!("- Requisito {raw_page}.{item} previsto no edital normativo."),
        ));
    }
}

fn push_table_page_spans(
    elements: &mut Vec<DocumentElement>,
    page_num: PageNumber,
    raw_page: usize,
) {
    elements.push(make_span(
        page_num,
        72.0,
        770.0,
        16.0,
        true,
        &format!("Quadro {raw_page} - Distribuicao de Vagas"),
    ));
    elements.push(make_span(page_num, 80.0, 730.0, 10.0, true, "Cargo"));
    elements.push(make_span(page_num, 240.0, 730.0, 10.0, true, "Vagas"));
    elements.push(make_span(page_num, 360.0, 730.0, 10.0, true, "Remuneracao"));
    for row in 0..12 {
        #[expect(
            clippy::cast_precision_loss,
            reason = "small table row index is exact in f32"
        )]
        let y = 706.0 - (row as f32) * 22.0;
        elements.push(make_span(
            page_num,
            80.0,
            y,
            10.0,
            false,
            &format!("Analista Especialidade {row}"),
        ));
        elements.push(make_span(
            page_num,
            240.0,
            y,
            10.0,
            false,
            &format!("{}", (row + 1) * 4),
        ));
        elements.push(make_span(
            page_num,
            360.0,
            y,
            10.0,
            false,
            &format!("R$ {}.500,00", 8 + row),
        ));
    }
}

fn make_span(
    page: PageNumber,
    x: f32,
    y: f32,
    size: f32,
    bold: bool,
    text: &str,
) -> DocumentElement {
    let width = f32::from(u16::try_from(text.len()).unwrap_or(u16::MAX)) * (size * 0.5);
    DocumentElement::Paragraph(Paragraph {
        text: text.to_owned(),
        provenance: ElementProvenance {
            page,
            bbox: Some(BoundingBox {
                x,
                y,
                width,
                height: size,
            }),
            font_size: Some(size),
            is_bold: Some(bold),
            is_italic: Some(false),
        },
    })
}

fn bench_pdf_inspect(c: &mut Criterion) {
    let extractor = PdfInspectorExtractor::new();
    let large_pdf = ensure_synthetic_large_pdf(40);
    let mut group = c.benchmark_group("pdf_inspect");

    for (name, pages) in FIXTURES {
        let path = fixture_path(name);
        group.throughput(Throughput::Elements(pages));
        group.bench_with_input(BenchmarkId::from_parameter(name), &path, |b, path| {
            b.iter(|| {
                let report = extractor.inspect(black_box(path));
                black_box(report)
            });
        });
    }

    group.throughput(Throughput::Elements(40));
    group.bench_with_input(
        BenchmarkId::from_parameter("synthetic-40p.pdf"),
        &large_pdf,
        |b, path| {
            b.iter(|| {
                let report = extractor.inspect(black_box(path));
                black_box(report)
            });
        },
    );

    group.finish();
}

fn bench_pdf_extract(c: &mut Criterion) {
    let extractor = PdfInspectorExtractor::new();
    let large_pdf = ensure_synthetic_large_pdf(40);
    let mut group = c.benchmark_group("pdf_extract");

    for (name, pages) in [
        ("simple-text.pdf", 2_u64),
        ("headers-footers.pdf", 4_u64),
        ("multi-column.pdf", 1_u64),
        ("tables.pdf", 1_u64),
    ] {
        let path = fixture_path(name);
        group.throughput(Throughput::Elements(pages));
        group.bench_with_input(BenchmarkId::from_parameter(name), &path, |b, path| {
            b.iter(|| {
                let doc = extractor.extract(black_box(path));
                black_box(doc)
            });
        });
    }

    group.throughput(Throughput::Elements(40));
    group.bench_with_input(
        BenchmarkId::from_parameter("synthetic-40p.pdf"),
        &large_pdf,
        |b, path| {
            b.iter(|| {
                let doc = extractor.extract(black_box(path));
                black_box(doc)
            });
        },
    );

    group.finish();
}

fn bench_markdown_pipeline(c: &mut Criterion) {
    let formatter = MarkdownFormatter::new();
    let doc_50p = build_synthetic_document(50);
    let mut group = c.benchmark_group("markdown_render");
    group.throughput(Throughput::Elements(50));

    for (label, profile) in [
        ("synthetic-50p/standard", OutputProfile::Standard),
        ("synthetic-50p/ai-ready", OutputProfile::AiReady),
        ("synthetic-50p/compact", OutputProfile::Compact),
    ] {
        let config = ConversionConfig {
            profile,
            ..ConversionConfig::default()
        };
        group.bench_with_input(BenchmarkId::from_parameter(label), &config, |b, cfg| {
            b.iter(|| {
                let rendered = formatter.render(black_box(&doc_50p), black_box(cfg));
                black_box(rendered)
            });
        });
    }

    group.finish();
}

fn bench_end_to_end_convert(c: &mut Criterion) {
    let pipeline = ConversionPipeline::new(PdfInspectorExtractor::new(), MarkdownFormatter::new());
    let config = ConversionConfig {
        profile: OutputProfile::AiReady,
        ..ConversionConfig::default()
    };
    let large_pdf = ensure_synthetic_large_pdf(40);
    let mut group = c.benchmark_group("end_to_end_convert");

    for (name, pages) in [
        ("simple-text.pdf", 2_u64),
        ("headers-footers.pdf", 4_u64),
        ("multi-column.pdf", 1_u64),
        ("tables.pdf", 1_u64),
    ] {
        let path = fixture_path(name);
        group.throughput(Throughput::Elements(pages));
        group.bench_with_input(BenchmarkId::from_parameter(name), &path, |b, path| {
            b.iter(|| {
                let out = pipeline.convert(black_box(path), black_box(&config));
                black_box(out)
            });
        });
    }

    group.throughput(Throughput::Elements(40));
    group.bench_with_input(
        BenchmarkId::from_parameter("synthetic-40p.pdf"),
        &large_pdf,
        |b, path| {
            b.iter(|| {
                let out = pipeline.convert(black_box(path), black_box(&config));
                black_box(out)
            });
        },
    );

    group.finish();
}

fn bench_cache_sha256(c: &mut Criterion) {
    let large_pdf = ensure_synthetic_large_pdf(40);
    let size = fs::metadata(&large_pdf).map_or(0, |m| m.len());
    let mut group = c.benchmark_group("cache_sha256");
    group.throughput(Throughput::Bytes(size));
    group.bench_with_input(
        BenchmarkId::from_parameter("synthetic-40p.pdf"),
        &large_pdf,
        |b, path: &PathBuf| {
            b.iter(|| {
                let digest = sha256_file(black_box(path.as_path()));
                black_box(digest)
            });
        },
    );
    group.finish();
}

criterion_group!(
    benches,
    bench_pdf_inspect,
    bench_pdf_extract,
    bench_markdown_pipeline,
    bench_end_to_end_convert,
    bench_cache_sha256
);
criterion_main!(benches);
