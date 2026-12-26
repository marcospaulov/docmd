//! Structural regression tests for `documd-markdown` M3 capabilities:
//! repeated header/footer filtering, multi-column reading order, and table reconstruction.

use documd_core::{
    BoundingBox, ConversionConfig, Document, DocumentClassification, DocumentElement,
    DocumentMetadata, DocumentRenderer, ElementProvenance, OutputProfile, Page, PageClassification,
    PageNumber, Paragraph, Table,
};
use documd_markdown::{MarkdownFormatter, detect_headers_footers, reconstruct_document};

fn span(page: PageNumber, x: f32, y: f32, size: f32, bold: bool, text: &str) -> DocumentElement {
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

fn build_combined_handout_page_one(p1: PageNumber) -> Page {
    Page {
        number: p1,
        width: 595.0,
        height: 842.0,
        classification: PageClassification::TextBased,
        elements: vec![
            span(
                p1,
                72.0,
                812.0,
                9.0,
                false,
                "CURSO PREPARATORIO - DIREITO ADMINISTRATIVO",
            ),
            span(p1, 72.0, 770.0, 18.0, true, "Modulo I - Atos e Poderes"),
            span(p1, 56.0, 730.0, 13.0, true, "Coluna Esquerda"),
            span(p1, 315.0, 730.0, 13.0, true, "Coluna Direita"),
            span(
                p1,
                56.0,
                712.0,
                10.0,
                false,
                "O poder vincula a administracao a",
            ),
            span(
                p1,
                315.0,
                712.0,
                10.0,
                false,
                "A discricionariedade permite avalia-",
            ),
            span(
                p1,
                56.0,
                698.0,
                10.0,
                false,
                "cumprir exatamente o texto legal.",
            ),
            span(
                p1,
                315.0,
                698.0,
                10.0,
                false,
                "cao de conveniencia e oportunidade.",
            ),
            span(
                p1,
                72.0,
                640.0,
                10.0,
                false,
                "Paragrafo unico. Regra repetida no corpo deve ser mantida.",
            ),
            span(
                p1,
                72.0,
                32.0,
                9.0,
                false,
                "Apostila Oficial - Pagina 1 de 3",
            ),
        ],
    }
}

fn build_combined_handout_page_two(p2: PageNumber) -> Page {
    Page {
        number: p2,
        width: 595.0,
        height: 842.0,
        classification: PageClassification::TextBased,
        elements: vec![
            span(
                p2,
                72.0,
                812.0,
                9.0,
                false,
                "CURSO PREPARATORIO - DIREITO ADMINISTRATIVO",
            ),
            span(p2, 72.0, 760.0, 14.0, true, "Quadro de Pontuacao"),
            span(p2, 80.0, 710.0, 10.0, true, "Disciplina"),
            span(p2, 260.0, 710.0, 10.0, true, "Questoes"),
            span(p2, 380.0, 710.0, 10.0, true, "Peso"),
            span(p2, 80.0, 685.0, 10.0, false, "Constitucional"),
            span(p2, 260.0, 685.0, 10.0, false, "15"),
            span(p2, 380.0, 685.0, 10.0, false, "2.0"),
            span(p2, 80.0, 660.0, 10.0, false, "Administrativo"),
            span(p2, 260.0, 660.0, 10.0, false, "20"),
            span(p2, 380.0, 660.0, 10.0, false, "2.5"),
            span(
                p2,
                72.0,
                580.0,
                10.0,
                false,
                "Paragrafo unico. Regra repetida no corpo deve ser mantida.",
            ),
            span(
                p2,
                72.0,
                32.0,
                9.0,
                false,
                "Apostila Oficial - Pagina 2 de 3",
            ),
        ],
    }
}

fn build_combined_handout_page_three(p3: PageNumber) -> Page {
    Page {
        number: p3,
        width: 595.0,
        height: 842.0,
        classification: PageClassification::TextBased,
        elements: vec![
            span(
                p3,
                72.0,
                812.0,
                9.0,
                false,
                "CURSO PREPARATORIO - DIREITO ADMINISTRATIVO",
            ),
            span(p3, 72.0, 760.0, 14.0, true, "Consideracoes Finais"),
            span(
                p3,
                72.0,
                730.0,
                10.0,
                false,
                "Paragrafo unico. Regra repetida no corpo deve ser mantida.",
            ),
            span(
                p3,
                72.0,
                32.0,
                9.0,
                false,
                "Apostila Oficial - Pagina 3 de 3",
            ),
        ],
    }
}

#[test]
fn combined_handout_strips_boilerplate_orders_columns_and_reconstructs_table()
-> Result<(), Box<dyn std::error::Error>> {
    let mut doc = Document::new(
        DocumentMetadata {
            title: Some("Apostila Completa M3".to_owned()),
            author: Some("DocuMD".to_owned()),
            page_count: 3,
            source_name: Some("apostila-m3.pdf".to_owned()),
        },
        DocumentClassification::TextBased,
    );
    doc.pages
        .push(build_combined_handout_page_one(PageNumber::new(1)?));
    doc.pages
        .push(build_combined_handout_page_two(PageNumber::new(2)?));
    doc.pages
        .push(build_combined_handout_page_three(PageNumber::new(3)?));

    // Verify boilerplate report explicitly flags only the 3 headers + 3 footers.
    let report = detect_headers_footers(&doc);
    assert_eq!(report.patterns.len(), 2);
    assert_eq!(report.flagged_element_count(), 6);

    let md = MarkdownFormatter::new().render(&doc, &ConversionConfig::default())?;

    // Running boilerplate removed everywhere.
    assert!(!md.contains("CURSO PREPARATORIO - DIREITO ADMINISTRATIVO"));
    assert!(!md.contains("Apostila Oficial - Pagina"));

    // Repeated mid-page body text preserved on all 3 pages.
    assert_eq!(
        md.matches("Paragrafo unico. Regra repetida no corpo deve ser mantida.")
            .count(),
        3
    );

    // Page 1: full-width title, then Column 1 completely before Column 2, with de-hyphenation.
    let idx_title = md
        .find("# Modulo I - Atos e Poderes")
        .expect("missing title");
    let idx_col1 = md
        .find("## Coluna Esquerda")
        .expect("missing col 1 heading");
    let idx_col1_body = md
        .find("O poder vincula a administracao a cumprir exatamente o texto legal.")
        .expect("missing merged col 1 paragraph");
    let idx_col2 = md.find("## Coluna Direita").expect("missing col 2 heading");
    let idx_col2_body = md
        .find("A discricionariedade permite avaliacao de conveniencia e oportunidade.")
        .expect("missing de-hyphenated col 2 paragraph");
    assert!(idx_title < idx_col1);
    assert!(idx_col1 < idx_col1_body);
    assert!(idx_col1_body < idx_col2);
    assert!(idx_col2 < idx_col2_body);

    // Page 2: valid GFM table reconstructed.
    assert!(md.contains("| Disciplina | Questoes | Peso |"));
    assert!(md.contains("| --- | --- | --- |"));
    assert!(md.contains("| Constitucional | 15 | 2.0 |"));
    assert!(md.contains("| Administrativo | 20 | 2.5 |"));

    // All original page markers preserved.
    assert!(md.contains("<!-- Page: 1 -->"));
    assert!(md.contains("<!-- Page: 2 -->"));
    assert!(md.contains("<!-- Page: 3 -->"));
    Ok(())
}

#[test]
fn three_column_prose_layout_orders_left_middle_then_right()
-> Result<(), Box<dyn std::error::Error>> {
    let p1 = PageNumber::new(1)?;
    let mut doc = Document::new(
        DocumentMetadata::default(),
        DocumentClassification::TextBased,
    );
    doc.pages.push(Page {
        number: p1,
        width: 842.0,
        height: 595.0,
        classification: PageClassification::TextBased,
        elements: vec![
            span(
                p1,
                40.0,
                500.0,
                10.0,
                false,
                "Primeira coluna inicia o assunto",
            ),
            span(
                p1,
                300.0,
                500.0,
                10.0,
                false,
                "Segunda coluna desenvolve o tema",
            ),
            span(
                p1,
                560.0,
                500.0,
                10.0,
                false,
                "Terceira coluna apresenta resumo",
            ),
            span(
                p1,
                40.0,
                486.0,
                10.0,
                false,
                "com detalhes iniciais relevantes.",
            ),
            span(
                p1,
                300.0,
                486.0,
                10.0,
                false,
                "com argumentos complementares.",
            ),
            span(
                p1,
                560.0,
                486.0,
                10.0,
                false,
                "com conclusoes finais do estudo.",
            ),
        ],
    });

    let rebuilt = reconstruct_document(&doc);
    let elems = &rebuilt.pages[0].elements;
    assert_eq!(elems.len(), 3);
    assert!(matches!(
        &elems[0],
        DocumentElement::Paragraph(p)
            if p.text == "Primeira coluna inicia o assunto com detalhes iniciais relevantes."
    ));
    assert!(matches!(
        &elems[1],
        DocumentElement::Paragraph(p)
            if p.text == "Segunda coluna desenvolve o tema com argumentos complementares."
    ));
    assert!(matches!(
        &elems[2],
        DocumentElement::Paragraph(p)
            if p.text == "Terceira coluna apresenta resumo com conclusoes finais do estudo."
    ));
    Ok(())
}

#[test]
fn renders_headerless_table_as_valid_gfm_in_standard_and_compact_profiles()
-> Result<(), Box<dyn std::error::Error>> {
    let p1 = PageNumber::new(1)?;
    let mut doc = Document::new(
        DocumentMetadata::default(),
        DocumentClassification::TextBased,
    );
    doc.pages.push(Page {
        number: p1,
        width: 595.0,
        height: 842.0,
        classification: PageClassification::TextBased,
        elements: vec![DocumentElement::Table(Table {
            headers: Vec::new(),
            rows: vec![
                vec!["A".to_owned(), "10".to_owned()],
                vec!["B".to_owned(), "20".to_owned()],
            ],
            provenance: ElementProvenance::new(p1),
        })],
    });

    let standard = MarkdownFormatter::new().render(
        &doc,
        &ConversionConfig {
            include_frontmatter: false,
            include_page_markers: false,
            profile: OutputProfile::Standard,
            ..ConversionConfig::default()
        },
    )?;
    assert_eq!(standard, "|  |  |\n| --- | --- |\n| A | 10 |\n| B | 20 |\n");

    let compact = MarkdownFormatter::new().render(
        &doc,
        &ConversionConfig {
            include_frontmatter: false,
            include_page_markers: false,
            profile: OutputProfile::Compact,
            ..ConversionConfig::default()
        },
    )?;
    assert_eq!(compact, "|||\n|---|---|\n|A|10|\n|B|20|\n");
    Ok(())
}
