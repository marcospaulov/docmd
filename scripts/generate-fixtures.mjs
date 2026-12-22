#!/usr/bin/env node
/**
 * Deterministic, zero-dependency generator for DocuMD's synthetic PDF test fixtures.
 * Produces spec-compliant PDF 1.4 documents with accurate xref tables, Type1 fonts,
 * vector grid lines (for tables), and real Image XObjects (for scanned/mixed pages).
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = path.resolve(__dirname, "..", "tests", "fixtures");

/** Escape text for PDF literal strings using WinAnsiEncoding (ISO-8859-1 subset). */
function pdfEscape(text) {
  return text
    .replaceAll("\\", "\\\\")
    .replaceAll("(", "\\(")
    .replaceAll(")", "\\)");
}

/** Draw a single line of text at (x, y) using font resource name (F1 regular, F2 bold). */
function textOp(font, size, x, y, text) {
  return `BT /${font} ${size} Tf 1 0 0 1 ${x} ${y} Tm (${pdfEscape(text)}) Tj ET`;
}

/** Draw a vector line from (x1, y1) to (x2, y2). */
function lineOp(x1, y1, x2, y2) {
  return `0.5 w ${x1} ${y1} m ${x2} ${y2} l S`;
}

/**
 * Build a valid PDF 1.4 binary Buffer from structured page specs.
 * Each page spec: { ops: string[], hasImage?: boolean }
 */
function buildPdf({ title, author = "DocuMD Fixtures", pages }) {
  const objects = [];
  const addObj = (body) => {
    objects.push(body);
    return objects.length;
  };

  // 1: Catalog (placeholder, updated once Pages id is known)
  const catalogId = addObj("");
  // 2: Pages (placeholder)
  const pagesId = addObj("");
  // 3: Info dictionary
  const infoId = addObj(
    `<< /Title (${pdfEscape(title)}) /Author (${pdfEscape(author)}) /Producer (DocuMD Fixture Generator) >>`
  );
  // 4 & 5: Standard Type1 fonts with WinAnsiEncoding
  const fontRegularId = addObj(
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
  );
  const fontBoldId = addObj(
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
  );

  // Optional shared synthetic 200x260 RGB raster image XObject for scanned pages
  let imageObjId = null;
  if (pages.some((p) => p.hasImage)) {
    const imgW = 120;
    const imgH = 160;
    const rawPixels = Buffer.alloc(imgW * imgH * 3);
    for (let y = 0; y < imgH; y++) {
      for (let x = 0; x < imgW; x++) {
        const idx = (y * imgW + x) * 3;
        // Faint horizontal bands mimicking scanned text lines on light paper
        const isLine = y % 12 === 4 && x > 12 && x < imgW - 12;
        const v = isLine ? 60 : 245;
        rawPixels[idx] = v;
        rawPixels[idx + 1] = v;
        rawPixels[idx + 2] = v;
      }
    }
    const header = Buffer.from(
      `<< /Type /XObject /Subtype /Image /Width ${imgW} /Height ${imgH} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length ${rawPixels.length} >>\nstream\n`,
      "latin1"
    );
    const footer = Buffer.from("\nendstream", "latin1");
    imageObjId = addObj(Buffer.concat([header, rawPixels, footer]));
  }

  const pageIds = [];
  for (const page of pages) {
    const streamStr = page.ops.join("\n") + "\n";
    const streamBuf = Buffer.from(streamStr, "latin1");
    const contentId = addObj(
      Buffer.concat([
        Buffer.from(`<< /Length ${streamBuf.length} >>\nstream\n`, "latin1"),
        streamBuf,
        Buffer.from("endstream", "latin1"),
      ])
    );

    const resources = page.hasImage
      ? `<< /Font << /F1 ${fontRegularId} 0 R /F2 ${fontBoldId} 0 R >> /XObject << /Im1 ${imageObjId} 0 R >> >>`
      : `<< /Font << /F1 ${fontRegularId} 0 R /F2 ${fontBoldId} 0 R >> >>`;

    const pageId = addObj(
      `<< /Type /Page /Parent ${pagesId} 0 R /MediaBox [0 0 595 842] /Resources ${resources} /Contents ${contentId} 0 R >>`
    );
    pageIds.push(pageId);
  }

  objects[catalogId - 1] = `<< /Type /Catalog /Pages ${pagesId} 0 R >>`;
  objects[pagesId - 1] = `<< /Type /Pages /Kids [${pageIds.map((id) => `${id} 0 R`).join(" ")}] /Count ${pageIds.length} >>`;

  const chunks = [Buffer.from("%PDF-1.4\n%\xE2\xE3\xCF\xD3\n", "latin1")];
  const offsets = [0];
  let cursor = chunks[0].length;

  for (let i = 0; i < objects.length; i++) {
    offsets.push(cursor);
    const prefix = Buffer.from(`${i + 1} 0 obj\n`, "latin1");
    const body = Buffer.isBuffer(objects[i])
      ? objects[i]
      : Buffer.from(objects[i], "latin1");
    const suffix = Buffer.from("\nendobj\n", "latin1");
    chunks.push(prefix, body, suffix);
    cursor += prefix.length + body.length + suffix.length;
  }

  const xrefOffset = cursor;
  let xref = `xref\n0 ${objects.length + 1}\n`;
  xref += "0000000000 65535 f \n";
  for (let i = 1; i <= objects.length; i++) {
    xref += `${String(offsets[i]).padStart(10, "0")} 00000 n \n`;
  }
  xref += `trailer\n<< /Size ${objects.length + 1} /Root ${catalogId} 0 R /Info ${infoId} 0 R >>\n`;
  xref += `startxref\n${xrefOffset}\n%%EOF\n`;

  chunks.push(Buffer.from(xref, "latin1"));
  return Buffer.concat(chunks);
}

function generateAll() {
  fs.mkdirSync(FIXTURES_DIR, { recursive: true });

  // 1. simple-text.pdf
  const simpleText = buildPdf({
    title: "Guia de Estudo - Direito Constitucional",
    pages: [
      {
        ops: [
          textOp("F2", 20, 72, 770, "Direito Constitucional - Resumo"),
          textOp("F2", 14, 72, 730, "1. Principios Fundamentais"),
          textOp("F1", 11, 72, 706, "A Republica Federativa do Brasil constitui-se em Estado Democratico de Direito."),
          textOp("F1", 11, 72, 690, "Seus fundamentos orientam toda a interpretacao constitucional e administrativa."),
          textOp("F2", 14, 72, 654, "2. Fundamentos da Republica"),
          textOp("F1", 11, 88, 630, "- Soberania"),
          textOp("F1", 11, 88, 614, "- Cidadania"),
          textOp("F1", 11, 88, 598, "- Dignidade da pessoa humana"),
          textOp("F1", 11, 88, 582, "- Valores sociais do trabalho e da livre iniciativa"),
          textOp("F1", 11, 88, 566, "- Pluralismo politico"),
        ],
      },
      {
        ops: [
          textOp("F2", 14, 72, 770, "3. Objetivos Fundamentais"),
          textOp("F1", 11, 72, 746, "Constituem objetivos fundamentais da Republica Federativa do Brasil:"),
          textOp("F1", 11, 88, 722, "1. Construir uma sociedade livre, justa e solidaria."),
          textOp("F1", 11, 88, 706, "2. Garantir o desenvolvimento nacional."),
          textOp("F1", 11, 88, 690, "3. Erradicar a pobreza e a marginalizacao."),
          textOp("F1", 11, 88, 674, "4. Promover o bem de todos, sem preconceitos."),
        ],
      },
    ],
  });

  // 2. multi-column.pdf
  const multiColumn = buildPdf({
    title: "Apostila em Duas Colunas - Direito Administrativo",
    pages: [
      {
        ops: [
          textOp("F2", 18, 72, 780, "Atos Administrativos - Resumo em Colunas"),
          // Left column (x = 56..270)
          textOp("F2", 13, 56, 740, "Coluna 1: Requisitos"),
          textOp("F1", 10, 56, 720, "Os elementos do ato administrativo sao"),
          textOp("F1", 10, 56, 706, "competencia, finalidade, forma, motivo"),
          textOp("F1", 10, 56, 692, "e objeto. Cada requisito possui regras"),
          textOp("F1", 10, 56, 678, "proprias de validade e convalidacao."),
          textOp("F1", 10, 56, 654, "A competencia e irrenunciavel e se"),
          textOp("F1", 10, 56, 640, "exerce pelos orgaos atribuidos em lei."),
          // Right column (x = 315..540)
          textOp("F2", 13, 315, 740, "Coluna 2: Atributos"),
          textOp("F1", 10, 315, 720, "Os atributos principais incluem a"),
          textOp("F1", 10, 315, 706, "presuncao de legitimidade, a imperativi-"),
          textOp("F1", 10, 315, 692, "dade, a autoexecutoriedade e a"),
          textOp("F1", 10, 315, 678, "tipicidade previstos pela doutrina."),
          textOp("F1", 10, 315, 654, "A presuncao de veracidade e relativa,"),
          textOp("F1", 10, 315, 640, "admitindo prova em contrario."),
        ],
      },
    ],
  });

  // 3. legal-document.pdf
  const legalDocument = buildPdf({
    title: "Edital Modelo n. 01/2026",
    pages: [
      {
        ops: [
          textOp("F2", 16, 72, 780, "EDITAL N. 01/2026 - CONCURSO PUBLICO"),
          textOp("F2", 13, 72, 745, "CAPITULO I - DAS DISPOSICOES PRELIMINARES"),
          textOp("F1", 11, 72, 720, "Art. 1. O concurso publico sera regido por este Edital e executado pela banca."),
          textOp("F1", 11, 72, 698, "Paragrafo unico. A selecao compreendera provas objetivas e discursivas."),
          textOp("F1", 11, 72, 674, "Art. 2. Sao requisitos basicos para investidura no cargo:"),
          textOp("F1", 11, 90, 654, "I - nacionalidade brasileira ou portuguesa amparada por estatuto;"),
          textOp("F1", 11, 90, 638, "II - gozo dos direitos politicos e quitacao com obrigacoes eleitorais;"),
          textOp("F1", 11, 90, 622, "III - idade minima de dezoito anos completos na data da posse."),
          textOp("F2", 13, 72, 586, "CAPITULO II - DAS INSCRICOES"),
          textOp("F1", 11, 72, 562, "Art. 3. As inscricoes serao realizadas exclusivamente via internet."),
          textOp("F1", 11, 90, 542, "a) O candidato devera preencher o formulario eletronico completo;"),
          textOp("F1", 11, 90, 526, "b) O pagamento da taxa devera ocorrer ate a data limite do cronograma."),
        ],
      },
    ],
  });

  // 4. tables.pdf
  const tableOps = [
    textOp("F2", 16, 72, 780, "Quadro de Vagas e Cronograma"),
    textOp("F1", 11, 72, 754, "A tabela abaixo apresenta a distribuicao de cargos e remuneracoes:"),
    // Table grid (x: 72, 230, 350, 510; y: 720, 695, 670, 645, 620)
    lineOp(72, 720, 510, 720),
    lineOp(72, 695, 510, 695),
    lineOp(72, 670, 510, 670),
    lineOp(72, 645, 510, 645),
    lineOp(72, 620, 510, 620),
    lineOp(72, 720, 72, 620),
    lineOp(230, 720, 230, 620),
    lineOp(350, 720, 350, 620),
    lineOp(510, 720, 510, 620),
    // Header row
    textOp("F2", 10, 80, 703, "Cargo"),
    textOp("F2", 10, 240, 703, "Vagas"),
    textOp("F2", 10, 360, 703, "Remuneracao"),
    // Row 1
    textOp("F1", 10, 80, 678, "Analista de TI"),
    textOp("F1", 10, 240, 678, "15"),
    textOp("F1", 10, 360, 678, "R$ 12.500,00"),
    // Row 2
    textOp("F1", 10, 80, 653, "Auditor Fiscal"),
    textOp("F1", 10, 240, 653, "8"),
    textOp("F1", 10, 360, 653, "R$ 21.000,00"),
    // Row 3
    textOp("F1", 10, 80, 628, "Tecnico Judiciario"),
    textOp("F1", 10, 240, 628, "30"),
    textOp("F1", 10, 360, 628, "R$ 8.500,00"),
  ];
  const tables = buildPdf({
    title: "Quadro de Vagas - Tabelas",
    pages: [{ ops: tableOps }],
  });

  // 5. headers-footers.pdf (4 pages with repeated running headers/footers)
  const headersFootersPages = [1, 2, 3, 4].map((n) => ({
    ops: [
      // Repeated running header
      textOp("F1", 9, 72, 812, "EDITAL N. 01/2026 - CONCURSO PUBLICO NACIONAL"),
      // Unique body
      textOp("F2", 14, 72, 740, `Secao ${n} - Conteudo Programatico`),
      textOp(
        "F1",
        11,
        72,
        712,
        `Este paragrafo pertence exclusivamente a pagina ${n} do material de revisao.`
      ),
      textOp(
        "F1",
        11,
        72,
        694,
        `Topico ${n}.1: Estudo dirigido com referencias rastreaveis por pagina.`
      ),
      // Repeated running footer
      textOp("F1", 9, 72, 32, `Material de Estudo - Pagina ${n} de 4`),
    ],
  }));
  const headersFooters = buildPdf({
    title: "Apostila com Cabecalho e Rodape",
    pages: headersFootersPages,
  });

  // 6. scanned.pdf (pure image XObject, zero text ops)
  const scanned = buildPdf({
    title: "Documento Escaneado",
    pages: [
      {
        hasImage: true,
        ops: ["q 480 0 0 640 58 100 cm /Im1 Do Q"],
      },
      {
        hasImage: true,
        ops: ["q 480 0 0 640 58 100 cm /Im1 Do Q"],
      },
    ],
  });

  // 7. mixed-content.pdf (page 1 native text, page 2 scanned image)
  const mixedContent = buildPdf({
    title: "Documento Misto - Texto e Anexo Escaneado",
    pages: [
      {
        ops: [
          textOp("F2", 16, 72, 770, "Relatorio Principal (Texto Nativo)"),
          textOp("F1", 11, 72, 740, "A primeira pagina deste documento possui texto selecionavel e pesquisavel."),
          textOp("F1", 11, 72, 722, "A segunda pagina contem um anexo digitalizado que exige OCR seletivo."),
        ],
      },
      {
        hasImage: true,
        ops: ["q 480 0 0 640 58 100 cm /Im1 Do Q"],
      },
    ],
  });

  const files = [
    ["simple-text.pdf", simpleText],
    ["multi-column.pdf", multiColumn],
    ["legal-document.pdf", legalDocument],
    ["tables.pdf", tables],
    ["headers-footers.pdf", headersFooters],
    ["scanned.pdf", scanned],
    ["mixed-content.pdf", mixedContent],
  ];

  for (const [name, buf] of files) {
    const dest = path.join(FIXTURES_DIR, name);
    fs.writeFileSync(dest, buf);
    console.log(`Generated ${name} (${buf.length} bytes)`);
  }
}

generateAll();
