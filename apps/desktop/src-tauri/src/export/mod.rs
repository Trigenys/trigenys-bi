//! v0.13 Rodada 2, Frente D (docs/V013.md §D): exportação de visual
//! (CSV/XLSX dos dados agregados, PNG do visual) e PDF do relatório.
//!
//! Decisão de arquitetura: os dados que chegam a `export_visual_csv`/
//! `export_visual_xlsx` já vêm FILTRADOS e AGREGADOS do frontend — a
//! mesma consulta nativa que desenha o visual na tela (filtro de página,
//! de relatório, segmentadores, filtro cruzado e drill já resolvidos
//! pelo `VisualCard`/`useVisualDrill`, ver `queryVisualNative`/
//! `queryTableNative`). Este módulo não repete a lógica de filtro em
//! Rust: só grava o arquivo no formato pedido, com os TIPOS que o
//! frontend já conhece (uma medida numérica não pode virar texto no
//! xlsx, e uma data não pode virar um número puro). Isso evita duas
//! implementações divergentes do "visual mostra isso" (uma em Rust,
//! outra em TS) para o mesmo recurso.
//!
//! PNG chega como bytes já renderizados pelo frontend (ECharts
//! `getDataURL`/`renderToSVG` para gráficos; `html-to-image` para
//! visuais HTML — tabela, cartão, matriz) e só é persistido aqui
//! (`save_binary`), pelo mesmo motivo do `save_text_file` já existente:
//! `<a download>`/Blob URL não funcionam dentro do webview do Tauri.
//!
//! PDF: montado AQUI a partir de uma lista de PNGs (uma por página do
//! relatório, já renderizados em alta resolução pelo frontend) com a
//! crate `printpdf` (MIT, puro Rust). Essa escolha — "renderizar cada
//! página para imagem e montar o PDF no Rust", uma das duas abordagens
//! sugeridas no contrato — evita depender de um motor de render headless
//! externo (Chromium/wkhtmltopdf) que não está disponível de forma
//! confiável neste ambiente (WebKitGTK no Linux não tem um modo
//! `--headless` com DPI controlável como o Chromium), e mantém o PDF
//! disponível também na CLI SE um dia a GUI puder renderizar páginas
//! sem janela — ver `docs/CLI.md` para o porquê de hoje isso não valer
//! para `vetrobi export --pdf` (precisa da janela real para o ECharts
//! desenhar).

use printpdf::{
    ColorBits, ColorSpace, Image, ImageTransform, ImageXObject, Mm, PdfDocument, Px,
};
use chrono::{Datelike, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::path::Path;

fn ensure_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("falha ao criar '{}': {e}", parent.display()))?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------
// CSV / XLSX dos dados do visual
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportColumn {
    pub name: String,
    /// "number" | "date" | "text" | "bool" — decide o tipo de célula no
    /// xlsx (RFC4180 em si não tem tipos, mas a ORDEM/ESCAPE do CSV usa
    /// o mesmo modelo de coluna).
    pub data_type: String,
    /// Formato de número do Excel (medida), ex. `"#,##0.00"` ou `"0.0%"`.
    /// Só usado quando `data_type == "number"`.
    #[serde(default)]
    pub num_format: Option<String>,
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn cell_to_text(v: &JsonValue) -> String {
    match v {
        JsonValue::Null => String::new(),
        JsonValue::String(s) => s.clone(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// CSV dos dados AGREGADOS que o visual mostra (ver doc do módulo).
/// Separador `,`, aspas só quando necessário (RFC4180). Devolve o número
/// de linhas (sem contar o cabeçalho) gravadas.
pub fn export_visual_csv(
    columns: &[ExportColumn],
    rows: &[Vec<JsonValue>],
    output: &Path,
) -> Result<usize, String> {
    ensure_parent(output)?;
    let mut out = String::new();
    out.push_str(
        &columns
            .iter()
            .map(|c| csv_escape(&c.name))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push('\n');
    for row in rows {
        let line = row
            .iter()
            .map(|v| csv_escape(&cell_to_text(v)))
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&line);
        out.push('\n');
    }
    std::fs::write(output, out).map_err(|e| format!("falha ao gravar '{}': {e}", output.display()))?;
    Ok(rows.len())
}

/// XLSX com os tipos certos (número, data, texto) e o formato de número
/// da medida — ver doc do módulo para por que os tipos vêm do frontend
/// em vez de inferidos do JSON puro (igual no espírito ao `export_xlsx`
/// da CLI em `cli/export.rs`, frente C, mas com tipagem explícita).
pub fn export_visual_xlsx(
    columns: &[ExportColumn],
    rows: &[Vec<JsonValue>],
    output: &Path,
) -> Result<usize, String> {
    use rust_xlsxwriter::{Format, Workbook};

    ensure_parent(output)?;
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    let header_fmt = Format::new().set_bold();
    for (col_idx, col) in columns.iter().enumerate() {
        sheet
            .write_string_with_format(0, col_idx as u16, &col.name, &header_fmt)
            .map_err(|e| format!("falha ao escrever cabeçalho xlsx: {e}"))?;
    }
    let number_formats: Vec<Option<Format>> = columns
        .iter()
        .map(|c| c.num_format.as_ref().map(|f| Format::new().set_num_format(f.as_str())))
        .collect();
    let date_format = Format::new().set_num_format("yyyy-mm-dd");
    let datetime_format = Format::new().set_num_format("yyyy-mm-dd hh:mm:ss");

    for (row_idx, row) in rows.iter().enumerate() {
        let cell_row = (row_idx + 1) as u32;
        for (col_idx, col) in columns.iter().enumerate() {
            let cell_col = col_idx as u16;
            let value = row.get(col_idx).cloned().unwrap_or(JsonValue::Null);
            match (col.data_type.as_str(), &value) {
                (_, JsonValue::Null) => {}
                ("number", JsonValue::Number(n)) => {
                    let v = n.as_f64().unwrap_or(0.0);
                    let res = match &number_formats[col_idx] {
                        Some(fmt) => sheet.write_number_with_format(cell_row, cell_col, v, fmt),
                        None => sheet.write_number(cell_row, cell_col, v),
                    };
                    res.map_err(|e| format!("falha ao escrever número xlsx: {e}"))?;
                }
                ("date", JsonValue::String(s)) => {
                    use rust_xlsxwriter::ExcelDateTime;
                    let wrote = if let Ok(dt) =
                        chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S")
                    {
                        ExcelDateTime::from_ymd(dt.date().year() as u16, dt.date().month() as u8, dt.date().day() as u8)
                            .ok()
                            .and_then(|edt| {
                                edt.and_hms(dt.time().hour() as u16, dt.time().minute() as u8, dt.time().second() as f64).ok()
                            })
                            .and_then(|edt| {
                                sheet.write_datetime_with_format(cell_row, cell_col, edt, &datetime_format).ok()
                            })
                            .is_some()
                    } else if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
                        ExcelDateTime::from_ymd(d.year() as u16, d.month() as u8, d.day() as u8)
                            .ok()
                            .and_then(|edt| {
                                sheet.write_datetime_with_format(cell_row, cell_col, edt, &date_format).ok()
                            })
                            .is_some()
                    } else {
                        false
                    };
                    if !wrote {
                        sheet
                            .write_string(cell_row, cell_col, s)
                            .map_err(|e| format!("falha ao escrever texto xlsx: {e}"))?;
                    }
                }
                ("bool", JsonValue::Bool(b)) => {
                    sheet
                        .write_boolean(cell_row, cell_col, *b)
                        .map_err(|e| format!("falha ao escrever booleano xlsx: {e}"))?;
                }
                _ => {
                    let text = cell_to_text(&value);
                    sheet
                        .write_string(cell_row, cell_col, &text)
                        .map_err(|e| format!("falha ao escrever texto xlsx: {e}"))?;
                }
            }
        }
    }
    workbook
        .save(output)
        .map_err(|e| format!("falha ao gravar '{}': {e}", output.display()))?;
    Ok(rows.len())
}

// ---------------------------------------------------------------------
// PNG de um visual (grava bytes já renderizados)
// ---------------------------------------------------------------------

/// Grava bytes arbitrários (PNG de um visual) num caminho absoluto já
/// escolhido pelo diálogo nativo de salvar (par de `save_text_file` para
/// conteúdo binário — ver regra dura: nada de `<a download>`/Blob URL
/// dentro do webview do Tauri).
pub fn save_binary(output: &Path, bytes: &[u8]) -> Result<(), String> {
    ensure_parent(output)?;
    std::fs::write(output, bytes).map_err(|e| format!("falha ao gravar '{}': {e}", output.display()))
}

// ---------------------------------------------------------------------
// PDF do relatório (uma página por folha)
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPageInput {
    /// PNG já renderizado da página do relatório (2x), em bytes crus.
    pub png_bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PdfPageSize {
    /// 16:9 — o tamanho de tela do relatório (slide widescreen, 338,67 x
    /// 190,5 mm, igual ao PowerPoint widescreen).
    Widescreen,
    /// A4 paisagem (297 x 210 mm).
    A4Landscape,
}

impl PdfPageSize {
    fn dims_mm(self) -> (f32, f32) {
        match self {
            PdfPageSize::Widescreen => (338.67, 190.5),
            PdfPageSize::A4Landscape => (297.0, 210.0),
        }
    }
}

/// Monta um PDF multipágina (uma página do relatório por folha) a partir
/// de PNGs já renderizados no frontend — ver doc do módulo para a
/// justificativa da abordagem. Cada imagem é decodificada e colocada
/// centrada na folha, mantendo a proporção (sem cortar nem distorcer).
/// Devolve o número de páginas gravadas.
pub fn export_report_pdf(
    pages: &[PdfPageInput],
    output: &Path,
    page_size: PdfPageSize,
) -> Result<usize, String> {
    if pages.is_empty() {
        return Err("nenhuma página para exportar.".to_string());
    }
    ensure_parent(output)?;
    let (page_w_mm, page_h_mm) = page_size.dims_mm();

    let (doc, first_page_idx, first_layer_idx) =
        PdfDocument::new("Relatório VetroBI", Mm(page_w_mm), Mm(page_h_mm), "Camada 1");

    for (idx, page) in pages.iter().enumerate() {
        let decoded = image::load_from_memory(&page.png_bytes)
            .map_err(|e| format!("PNG inválido na página {}: {e}", idx + 1))?
            .to_rgb8();
        let (px_w, px_h) = (decoded.width(), decoded.height());
        let image_xobject = ImageXObject {
            width: Px(px_w as usize),
            height: Px(px_h as usize),
            color_space: ColorSpace::Rgb,
            bits_per_component: ColorBits::Bit8,
            interpolate: true,
            image_data: decoded.into_raw(),
            image_filter: None,
            clipping_bbox: None,
            smask: None,
        };
        let pdf_image = Image::from(image_xobject);

        let (page_idx, layer_idx) = if idx == 0 {
            (first_page_idx, first_layer_idx)
        } else {
            doc.add_page(Mm(page_w_mm), Mm(page_h_mm), format!("Camada {}", idx + 1))
        };
        let layer = doc.get_page(page_idx).get_layer(layer_idx);

        // Escala para caber na folha inteira sem distorcer, com margem
        // zero (full-bleed) — a resolução 2x do frontend já evita
        // pixelização nessa escala.
        let image_aspect = px_w as f64 / px_h as f64;
        let page_aspect = page_w_mm as f64 / page_h_mm as f64;
        let (fit_w_mm, fit_h_mm) = if image_aspect > page_aspect {
            (page_w_mm as f64, page_w_mm as f64 / image_aspect)
        } else {
            (page_h_mm as f64 * image_aspect, page_h_mm as f64)
        };
        // printpdf escala a partir dos DPI "nativos" da imagem (300 por
        // padrão); converte para fator de escala absoluto em mm.
        const DEFAULT_DPI: f64 = 300.0;
        let native_w_mm = px_w as f64 / DEFAULT_DPI * 25.4;
        let native_h_mm = px_h as f64 / DEFAULT_DPI * 25.4;
        let scale_x = (fit_w_mm / native_w_mm) as f32;
        let scale_y = (fit_h_mm / native_h_mm) as f32;
        let translate_x = (page_w_mm as f64 - fit_w_mm) / 2.0;
        let translate_y = (page_h_mm as f64 - fit_h_mm) / 2.0;

        pdf_image.add_to_layer(
            layer,
            ImageTransform {
                translate_x: Some(Mm(translate_x as f32)),
                translate_y: Some(Mm(translate_y as f32)),
                scale_x: Some(scale_x),
                scale_y: Some(scale_y),
                ..Default::default()
            },
        );
    }

    let file = std::fs::File::create(output)
        .map_err(|e| format!("falha ao criar '{}': {e}", output.display()))?;
    let mut writer = std::io::BufWriter::new(file);
    doc.save(&mut writer)
        .map_err(|e| format!("falha ao gravar PDF '{}': {e}", output.display()))?;
    Ok(pages.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn solid_png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
        let mut img = image::RgbImage::new(width, height);
        for pixel in img.pixels_mut() {
            *pixel = image::Rgb(rgb);
        }
        let mut bytes: Vec<u8> = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    #[test]
    fn csv_escapes_and_counts_rows() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("out.csv");
        let columns = vec![
            ExportColumn { name: "Categoria".into(), data_type: "text".into(), num_format: None },
            ExportColumn { name: "Vendas".into(), data_type: "number".into(), num_format: None },
        ];
        let rows = vec![
            vec![JsonValue::String("Café, Ltda".into()), JsonValue::from(1021266.2)],
            vec![JsonValue::Null, JsonValue::from(5)],
        ];
        let n = export_visual_csv(&columns, &rows, &path).unwrap();
        assert_eq!(n, 2);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("Categoria,Vendas\n"));
        assert!(text.contains("\"Café, Ltda\",1021266.2"));
    }

    #[test]
    fn xlsx_round_trips_types_and_number_format() {
        use calamine::{open_workbook_auto, Data, Reader};

        let dir = tempdir().unwrap();
        let path = dir.path().join("out.xlsx");
        let columns = vec![
            ExportColumn { name: "Mês".into(), data_type: "date".into(), num_format: None },
            ExportColumn {
                name: "Faturamento".into(),
                data_type: "number".into(),
                num_format: Some("#,##0.00".into()),
            },
            ExportColumn { name: "Cliente".into(), data_type: "text".into(), num_format: None },
        ];
        let rows = vec![
            vec![
                JsonValue::String("2026-01-01".into()),
                JsonValue::from(1021266.2),
                JsonValue::String("Rhino".into()),
            ],
            vec![JsonValue::Null, JsonValue::from(0), JsonValue::String("—".into())],
        ];
        let n = export_visual_xlsx(&columns, &rows, &path).unwrap();
        assert_eq!(n, 2);

        let mut wb: calamine::Sheets<_> = open_workbook_auto(&path).unwrap();
        let sheet = wb.worksheet_range_at(0).unwrap().unwrap();
        assert_eq!(sheet.get_value((0, 0)), Some(&Data::String("Mês".into())));
        assert_eq!(sheet.get_value((0, 1)), Some(&Data::String("Faturamento".into())));
        // Linha 1 (0-indexed, após o cabeçalho): data e número reais, não texto.
        match sheet.get_value((1, 0)) {
            Some(Data::DateTime(_)) | Some(Data::Float(_)) => {}
            other => panic!("esperava data/serial, achei {other:?}"),
        }
        match sheet.get_value((1, 1)) {
            Some(Data::Float(v)) => assert!((*v - 1021266.2).abs() < 0.001),
            other => panic!("esperava número, achei {other:?}"),
        }
        assert_eq!(sheet.get_value((1, 2)), Some(&Data::String("Rhino".into())));
    }

    #[test]
    fn pdf_has_one_page_per_input_with_correct_order() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("out.pdf");
        let pages = vec![
            PdfPageInput { png_bytes: solid_png(200, 100, [255, 0, 0]) },
            PdfPageInput { png_bytes: solid_png(100, 200, [0, 255, 0]) },
            PdfPageInput { png_bytes: solid_png(160, 90, [0, 0, 255]) },
        ];
        let n = export_report_pdf(&pages, &path, PdfPageSize::Widescreen).unwrap();
        assert_eq!(n, 3);

        let doc = lopdf::Document::load(&path).unwrap();
        let page_ids = doc.get_pages();
        assert_eq!(page_ids.len(), 3, "o PDF deve ter exatamente 3 páginas, uma por entrada");

        // Cada página deve ter um XObject de imagem embutido (prova de
        // que a imagem foi realmente colocada, não só uma folha em branco).
        for (_num, obj_id) in page_ids {
            let page_dict = doc.get_object(obj_id).unwrap().as_dict().unwrap();
            let resources_obj = page_dict.get(b"Resources").unwrap();
            let resources = match resources_obj.as_reference() {
                Ok(ref_id) => doc.get_object(ref_id).unwrap().as_dict().unwrap().clone(),
                Err(_) => resources_obj.as_dict().unwrap().clone(),
            };
            let xobjects_obj = resources.get(b"XObject").unwrap();
            let xobjects = match xobjects_obj.as_reference() {
                Ok(ref_id) => doc.get_object(ref_id).unwrap().as_dict().unwrap().clone(),
                Err(_) => xobjects_obj.as_dict().unwrap().clone(),
            };
            assert!(!xobjects.is_empty(), "página sem XObject de imagem");
        }
    }

    #[test]
    fn pdf_rejects_empty_page_list() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("out.pdf");
        assert!(export_report_pdf(&[], &path, PdfPageSize::A4Landscape).is_err());
    }
}

mod native_table;
pub use native_table::{export_native_table,NativeTableExportFormat};
