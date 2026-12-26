//! End-to-end M3 structural regression tests against all synthetic PDF fixtures.
//!
//! Validates repeated header/footer filtering, multi-column reading order, GFM table
//! reconstruction, and zero-silent-page-loss traceability across all fixture documents.

use std::path::PathBuf;
use std::process::Command;

fn documd_bin() -> &'static str {
    env!("CARGO_BIN_EXE_documd")
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn convert_to_stdout(fixture: &str, profile: &str) -> Result<String, Box<dyn std::error::Error>> {
    let output = Command::new(documd_bin())
        .args(["convert"])
        .arg(fixture_path(fixture))
        .args(["-o", "-", "--profile", profile])
        .output()?;

    assert!(
        output.status.success(),
        "conversion of {fixture} ({profile}) failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

#[test]
fn headers_footers_fixture_strips_running_boilerplate_and_preserves_all_sections()
-> Result<(), Box<dyn std::error::Error>> {
    for profile in ["standard", "ai-ready", "compact"] {
        let md = convert_to_stdout("headers-footers.pdf", profile)?;

        assert!(
            !md.contains("EDITAL N. 01/2026 - CONCURSO PUBLICO NACIONAL"),
            "running header leaked in profile {profile}"
        );
        assert!(
            !md.contains("Material de Estudo - Pagina"),
            "running footer leaked in profile {profile}"
        );

        for page in 1..=4 {
            assert!(
                md.contains(&format!("<!-- Page: {page} -->")),
                "missing page marker {page} in profile {profile}"
            );
            assert!(
                md.contains(&format!("# Secao {page} - Conteudo Programatico")),
                "missing section heading {page} in profile {profile}"
            );
            assert!(
                md.contains(&format!(
                    "Este paragrafo pertence exclusivamente a pagina {page} do material de revisao."
                )),
                "missing page-unique body text on page {page} in profile {profile}"
            );
            assert!(
                md.contains(&format!("Topico {page}.1:")),
                "missing topic on page {page} in profile {profile}"
            );
        }
    }
    Ok(())
}

#[test]
fn multi_column_fixture_preserves_sequential_column_reading_order_and_dehyphenates()
-> Result<(), Box<dyn std::error::Error>> {
    let md = convert_to_stdout("multi-column.pdf", "standard")?;

    // Must NOT be misclassified as a Markdown table.
    assert!(!md.contains("| --- |"));

    let idx_title = md
        .find("# Atos Administrativos - Resumo em Colunas")
        .expect("missing full-width title");
    let idx_col1_heading = md
        .find("## Coluna 1: Requisitos")
        .expect("missing column 1 heading");
    let idx_col1_p1 = md
        .find(
            "Os elementos do ato administrativo sao competencia, finalidade, forma, motivo e objeto. Cada requisito possui regras proprias de validade e convalidacao.",
        )
        .expect("missing merged column 1 first paragraph");
    let idx_col1_p2 = md
        .find("A competencia e irrenunciavel e se exerce pelos orgaos atribuidos em lei.")
        .expect("missing merged column 1 second paragraph");
    let idx_col2_heading = md
        .find("## Coluna 2: Atributos")
        .expect("missing column 2 heading");
    let idx_col2_p1 = md
        .find(
            "Os atributos principais incluem a presuncao de legitimidade, a imperatividade, a autoexecutoriedade e a tipicidade previstos pela doutrina.",
        )
        .expect("missing merged and de-hyphenated column 2 first paragraph");
    let idx_col2_p2 = md
        .find("A presuncao de veracidade e relativa, admitindo prova em contrario.")
        .expect("missing merged column 2 second paragraph");

    assert!(idx_title < idx_col1_heading);
    assert!(idx_col1_heading < idx_col1_p1);
    assert!(idx_col1_p1 < idx_col1_p2);
    assert!(idx_col1_p2 < idx_col2_heading);
    assert!(idx_col2_heading < idx_col2_p1);
    assert!(idx_col2_p1 < idx_col2_p2);
    Ok(())
}

#[test]
fn tables_fixture_reconstructs_valid_gfm_table_across_profiles()
-> Result<(), Box<dyn std::error::Error>> {
    let standard = convert_to_stdout("tables.pdf", "standard")?;
    assert!(standard.contains("# Quadro de Vagas e Cronograma"));
    assert!(
        standard.contains("A tabela abaixo apresenta a distribuicao de cargos e remuneracoes:")
    );
    assert!(standard.contains(
        "| Cargo | Vagas | Remuneracao |\n| --- | --- | --- |\n| Analista de TI | 15 | R$ 12.500,00 |\n| Auditor Fiscal | 8 | R$ 21.000,00 |\n| Tecnico Judiciario | 30 | R$ 8.500,00 |\n"
    ));

    let compact = convert_to_stdout("tables.pdf", "compact")?;
    assert!(compact.contains(
        "|Cargo|Vagas|Remuneracao|\n|---|---|---|\n|Analista de TI|15|R$ 12.500,00|\n|Auditor Fiscal|8|R$ 21.000,00|\n|Tecnico Judiciario|30|R$ 8.500,00|\n"
    ));
    Ok(())
}

#[test]
fn all_fixtures_preserve_every_original_page_marker_in_order()
-> Result<(), Box<dyn std::error::Error>> {
    let cases = [
        ("simple-text.pdf", 2_usize),
        ("multi-column.pdf", 1),
        ("legal-document.pdf", 1),
        ("tables.pdf", 1),
        ("headers-footers.pdf", 4),
        ("mixed-content.pdf", 2),
        ("scanned.pdf", 2),
    ];

    for (fixture, page_count) in cases {
        let md = convert_to_stdout(fixture, "ai-ready")?;
        let mut last_pos = 0_usize;
        for page in 1..=page_count {
            let marker = format!("<!-- Page: {page} -->");
            let pos = md
                .find(&marker)
                .unwrap_or_else(|| panic!("missing `{marker}` in {fixture}"));
            assert!(
                pos >= last_pos,
                "out-of-order page marker `{marker}` in {fixture}"
            );
            last_pos = pos;
        }
    }
    Ok(())
}
