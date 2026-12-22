//! Proof-of-concept evaluation of `pdf-inspector` vs `pdfmd` (PRD Section 22).
//!
//! Run with: `cargo run -p documd-pdf --example poc_eval`

use std::path::Path;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fixtures = [
        "tests/fixtures/simple-text.pdf",
        "tests/fixtures/multi-column.pdf",
        "tests/fixtures/legal-document.pdf",
        "tests/fixtures/tables.pdf",
        "tests/fixtures/headers-footers.pdf",
        "tests/fixtures/scanned.pdf",
        "tests/fixtures/mixed-content.pdf",
    ];

    println!("=== DocuMD Section 22 PoC: pdf-inspector v1.27 vs pdfmd v0.5 ===\n");

    for fixture in fixtures {
        let path = Path::new(fixture);
        println!("------------------------------------------------------------");
        println!("Fixture: {fixture}");

        // 1. pdf-inspector full process
        let t0 = Instant::now();
        let pi_res = pdf_inspector::process_pdf(path);
        let pi_ms = t0.elapsed().as_secs_f64() * 1000.0;

        match pi_res {
            Ok(res) => {
                println!(
                    "  [pdf-inspector] time={pi_ms:.2}ms | type={:?} (conf={:.2}) | pages={} | ocr_pages={:?} | encoding_issues={}",
                    res.pdf_type,
                    res.confidence,
                    res.page_count,
                    res.pages_needing_ocr,
                    res.has_encoding_issues
                );
                if !res.ocr_reasons_by_page.is_empty() {
                    println!(
                        "  [pdf-inspector] ocr_reasons={:?}",
                        res.ocr_reasons_by_page
                    );
                }
                println!(
                    "  [pdf-inspector] title={:?} | author={:?} | layout={:?}",
                    res.title, res.author, res.layout
                );

                // Positioned TextItem extraction check
                match pdf_inspector::extract_text_with_positions(path) {
                    Ok(items) => {
                        let sample = items.first().map(|it| {
                            format!(
                                "page={} ({:.1},{:.1}) size={:.1} bold={} text={:?}",
                                it.page, it.x, it.y, it.font_size, it.is_bold, it.text
                            )
                        });
                        println!(
                            "  [pdf-inspector] positioned_items={} | first={}",
                            items.len(),
                            sample.as_deref().unwrap_or("<none>")
                        );
                    }
                    Err(err) => {
                        println!("  [pdf-inspector] extract_text_with_positions err: {err}");
                    }
                }

                if let Some(md) = res.markdown {
                    let preview: String = md.lines().take(12).collect::<Vec<_>>().join("\n    ");
                    println!(
                        "  [pdf-inspector] markdown ({} chars):\n    {preview}",
                        md.len()
                    );
                } else {
                    println!("  [pdf-inspector] markdown: <None>");
                }
            }
            Err(err) => {
                println!("  [pdf-inspector] ERROR ({pi_ms:.2}ms): {err}");
            }
        }

        // 2. pdfmd comparison
        let bytes = std::fs::read(path)?;
        let t1 = Instant::now();
        let pdfmd_res = pdfmd::convert_pdf_to_markdown(&bytes, &pdfmd::ConvertOptions::default());
        let pdfmd_ms = t1.elapsed().as_secs_f64() * 1000.0;

        match pdfmd_res {
            Ok(res) => {
                let preview: String = res
                    .markdown
                    .lines()
                    .take(8)
                    .collect::<Vec<_>>()
                    .join("\n    ");
                println!(
                    "  [pdfmd]         time={pdfmd_ms:.2}ms | empty_pages={:?} | markdown ({} chars):\n    {preview}",
                    res.empty_pages,
                    res.markdown.len()
                );
            }
            Err(err) => {
                println!("  [pdfmd]         ERROR ({pdfmd_ms:.2}ms): {err}");
            }
        }

        println!();
    }

    Ok(())
}
