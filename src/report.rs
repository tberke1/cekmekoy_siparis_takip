use crate::db::AppError;
use crate::models::{
    MenuItem, Order, ReportDailyRow, ReportPersonRow, ReportProductRow, ReportResponse,
    ReportSummary,
};
use rust_xlsxwriter::{Chart, ChartType, Format, Workbook, Worksheet};
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
struct Agg {
    sayi: i32,
    adet: i32,
    ciro: f64,
    odenen: f64,
    borc: f64,
}

impl Agg {
    fn push(&mut self, o: &Order) {
        self.sayi += 1;
        self.adet += o.adet;
        self.ciro += o.toplam;
        if o.odeme == "Ödendi" {
            self.odenen += o.toplam;
        } else {
            self.borc += o.toplam;
        }
    }
}

pub fn build_report_json(orders: &[Order], from: &str, to: &str) -> Result<ReportResponse, AppError> {
    if orders.is_empty() {
        return Err(AppError::BadRequest("Bu aralıkta sipariş yok.".into()));
    }

    let mut total = Agg::default();
    let mut by_prod: HashMap<String, Agg> = HashMap::new();
    let mut by_day: BTreeMap<String, Agg> = BTreeMap::new();
    let mut by_person: HashMap<String, (i32, String, i32, f64, f64, f64)> = HashMap::new();

    for o in orders {
        total.push(o);
        by_prod.entry(o.urun.clone()).or_default().push(o);
        by_day.entry(o.date.clone()).or_default().push(o);

        let key = if o.no == 0 {
            format!("0|{}", o.ad)
        } else {
            o.no.to_string()
        };
        let entry = by_person
            .entry(key)
            .or_insert_with(|| (o.no, o.ad.clone(), 0, 0.0, 0.0, 0.0));
        entry.1 = o.ad.clone();
        entry.2 += o.adet;
        entry.3 += o.toplam;
        if o.odeme == "Ödendi" {
            entry.4 += o.toplam;
        } else {
            entry.5 += o.toplam;
        }
    }

    let oran = if total.ciro > 0.0 {
        ((total.odenen / total.ciro) * 100.0).round() as i32
    } else {
        0
    };

    let mut products: Vec<ReportProductRow> = by_prod
        .into_iter()
        .map(|(urun, g)| ReportProductRow {
            urun,
            sayi: g.sayi,
            adet: g.adet,
            ciro: g.ciro,
            odenen: g.odenen,
            borc: g.borc,
        })
        .collect();
    products.sort_by(|a, b| {
        b.ciro
            .partial_cmp(&a.ciro)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let daily: Vec<ReportDailyRow> = by_day
        .into_iter()
        .map(|(date, g)| ReportDailyRow {
            date,
            sayi: g.sayi,
            adet: g.adet,
            ciro: g.ciro,
            odenen: g.odenen,
            borc: g.borc,
        })
        .collect();

    let mut people_raw: Vec<(i32, String, i32, f64, f64, f64)> = by_person.into_values().collect();
    people_raw.sort_by(|a, b| {
        let a_no = if a.0 == 0 { -1 } else { a.0 };
        let b_no = if b.0 == 0 { -1 } else { b.0 };
        a_no.cmp(&b_no).then_with(|| a.1.cmp(&b.1))
    });
    let people: Vec<ReportPersonRow> = people_raw
        .into_iter()
        .map(|(no, ad, adet, toplam, odenen, borc)| ReportPersonRow {
            no: if no == 0 {
                "Hoca".to_string()
            } else {
                no.to_string()
            },
            ad,
            adet,
            toplam,
            odenen,
            borc,
        })
        .collect();

    Ok(ReportResponse {
        summary: ReportSummary {
            from: from.to_string(),
            to: to.to_string(),
            sayi: total.sayi,
            adet: total.adet,
            ciro: total.ciro,
            odenen: total.odenen,
            borc: total.borc,
            oran,
        },
        products,
        daily,
        people,
        detail: orders.to_vec(),
    })
}

fn header_format() -> Format {
    Format::new()
        .set_bold()
        .set_background_color(0x1f3a4d)
        .set_font_color(0xffffff)
}

fn money_format() -> Format {
    Format::new().set_num_format("#,##0.00 \"₺\"")
}

fn setup_sheet_headers(
    ws: &mut Worksheet,
    headers: &[&str],
    widths: &[f64],
    hdr_fmt: &Format,
) -> Result<(), AppError> {
    ws.set_freeze_panes(1, 0)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    for (col, h) in headers.iter().enumerate() {
        ws.write_string_with_format(0, col as u16, *h, hdr_fmt)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        if let Some(w) = widths.get(col) {
            ws.set_column_width(col as u16, *w)
                .map_err(|e| AppError::Internal(e.to_string()))?;
        }
    }
    Ok(())
}

pub fn build_report_xlsx(orders: &[Order], from: &str, to: &str) -> Result<Vec<u8>, AppError> {
    let report = build_report_json(orders, from, to)?;
    let mut wb = Workbook::new();
    let hdr_fmt = header_format();
    let money_fmt = money_format();

    // 1. Özet
    {
        let ws = wb
            .add_worksheet()
            .set_name("Özet")
            .map_err(|e| AppError::Internal(e.to_string()))?;
        setup_sheet_headers(ws, &["Gösterge", "Değer"], &[22.0, 24.0], &hdr_fmt)?;
        let period = format!("{from} – {to}");
        let oran_str = format!("{}%", report.summary.oran);
        ws.write_string(1, 0, "Dönem").map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_string(1, 1, &period).map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_string(2, 0, "Sipariş sayısı").map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_number(2, 1, report.summary.sayi as f64).map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_string(3, 0, "Toplam adet").map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_number(3, 1, report.summary.adet as f64).map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_string(4, 0, "Toplam ciro").map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_number_with_format(4, 1, report.summary.ciro, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_string(5, 0, "Ödenen").map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_number_with_format(5, 1, report.summary.odenen, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_string(6, 0, "Ödenmeyen").map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_number_with_format(6, 1, report.summary.borc, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_string(7, 0, "Tahsilat oranı").map_err(|e| AppError::Internal(e.to_string()))?;
        ws.write_string(7, 1, &oran_str).map_err(|e| AppError::Internal(e.to_string()))?;
    }

    // 2. Ürün Bazlı + Grafik
    {
        let ws = wb
            .add_worksheet()
            .set_name("Ürün Bazlı")
            .map_err(|e| AppError::Internal(e.to_string()))?;
        setup_sheet_headers(
            ws,
            &["Ürün", "Sipariş", "Adet", "Ciro", "Ödenen", "Ödenmeyen"],
            &[24.0, 12.0, 12.0, 16.0, 16.0, 16.0],
            &hdr_fmt,
        )?;
        for (i, p) in report.products.iter().enumerate() {
            let r = (i + 1) as u32;
            ws.write_string(r, 0, &p.urun).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number(r, 1, p.sayi as f64).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number(r, 2, p.adet as f64).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 3, p.ciro, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 4, p.odenen, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 5, p.borc, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
        }
        if !report.products.is_empty() {
            let last_row = report.products.len() as u32;
            let mut chart = Chart::new(ChartType::Column);
            chart.title().set_name("Ürün bazlı ciro");
            chart
                .add_series()
                .set_categories(("Ürün Bazlı", 1, 0, last_row, 0))
                .set_values(("Ürün Bazlı", 1, 3, last_row, 3))
                .set_name("Ciro");
            ws.insert_chart(1, 7, &chart)
                .map_err(|e| AppError::Internal(e.to_string()))?;
        }
    }

    // 3. Günlük
    {
        let ws = wb
            .add_worksheet()
            .set_name("Günlük")
            .map_err(|e| AppError::Internal(e.to_string()))?;
        setup_sheet_headers(
            ws,
            &["Tarih", "Sipariş", "Adet", "Ciro", "Ödenen", "Ödenmeyen"],
            &[14.0, 12.0, 12.0, 16.0, 16.0, 16.0],
            &hdr_fmt,
        )?;
        for (i, d) in report.daily.iter().enumerate() {
            let r = (i + 1) as u32;
            ws.write_string(r, 0, &d.date).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number(r, 1, d.sayi as f64).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number(r, 2, d.adet as f64).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 3, d.ciro, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 4, d.odenen, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 5, d.borc, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
        }
    }

    // 4. Kişi Bazlı
    {
        let ws = wb
            .add_worksheet()
            .set_name("Kişi Bazlı")
            .map_err(|e| AppError::Internal(e.to_string()))?;
        setup_sheet_headers(
            ws,
            &["No", "Ad", "Adet", "Toplam", "Ödenen", "Ödenmeyen"],
            &[10.0, 26.0, 10.0, 16.0, 16.0, 16.0],
            &hdr_fmt,
        )?;
        for (i, p) in report.people.iter().enumerate() {
            let r = (i + 1) as u32;
            ws.write_string(r, 0, &p.no).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 1, &p.ad).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number(r, 2, p.adet as f64).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 3, p.toplam, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 4, p.odenen, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 5, p.borc, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
        }
    }

    // 5. Detay
    {
        let ws = wb
            .add_worksheet()
            .set_name("Detay")
            .map_err(|e| AppError::Internal(e.to_string()))?;
        setup_sheet_headers(
            ws,
            &[
                "Tarih",
                "Saat",
                "No",
                "Ad",
                "Ürün",
                "Adet",
                "Birim Fiyat",
                "Toplam",
                "Ödeme",
            ],
            &[14.0, 10.0, 10.0, 24.0, 22.0, 10.0, 14.0, 14.0, 14.0],
            &hdr_fmt,
        )?;
        for (i, o) in report.detail.iter().enumerate() {
            let r = (i + 1) as u32;
            let no_str = if o.no == 0 {
                "Hoca".to_string()
            } else {
                o.no.to_string()
            };
            ws.write_string(r, 0, &o.date).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 1, &o.time).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 2, &no_str).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 3, &o.ad).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 4, &o.urun).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number(r, 5, o.adet as f64).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 6, o.fiyat, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 7, o.toplam, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 8, &o.odeme).map_err(|e| AppError::Internal(e.to_string()))?;
        }
    }

    wb.save_to_buffer()
        .map_err(|e| AppError::Internal(format!("Excel oluşturulamadı: {e}")))
}

pub fn build_full_export_xlsx(menus: &[MenuItem], orders: &[Order]) -> Result<Vec<u8>, AppError> {
    let mut wb = Workbook::new();
    let hdr_fmt = header_format();
    let money_fmt = money_format();

    {
        let ws = wb
            .add_worksheet()
            .set_name("Siparişler")
            .map_err(|e| AppError::Internal(e.to_string()))?;
        setup_sheet_headers(
            ws,
            &[
                "ID",
                "Tarih",
                "Saat",
                "No",
                "Ad",
                "Ürün",
                "Adet",
                "Birim Fiyat",
                "Toplam",
                "Ödeme",
            ],
            &[12.0, 14.0, 10.0, 10.0, 24.0, 22.0, 10.0, 14.0, 14.0, 14.0],
            &hdr_fmt,
        )?;
        for (i, o) in orders.iter().enumerate() {
            let r = (i + 1) as u32;
            let no_str = if o.no == 0 {
                "Hoca".to_string()
            } else {
                o.no.to_string()
            };
            ws.write_string(r, 0, &o.id).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 1, &o.date).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 2, &o.time).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 3, &no_str).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 4, &o.ad).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 5, &o.urun).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number(r, 6, o.adet as f64).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 7, o.fiyat, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 8, o.toplam, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 9, &o.odeme).map_err(|e| AppError::Internal(e.to_string()))?;
        }
    }

    {
        let ws = wb
            .add_worksheet()
            .set_name("Menü")
            .map_err(|e| AppError::Internal(e.to_string()))?;
        setup_sheet_headers(
            ws,
            &["Tarih", "Ürün", "Fiyat", "Max Stok"],
            &[14.0, 24.0, 14.0, 12.0],
            &hdr_fmt,
        )?;
        for (i, m) in menus.iter().enumerate() {
            let r = (i + 1) as u32;
            ws.write_string(r, 0, &m.date).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_string(r, 1, &m.urun).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number_with_format(r, 2, m.fiyat, &money_fmt).map_err(|e| AppError::Internal(e.to_string()))?;
            ws.write_number(r, 3, m.max as f64).map_err(|e| AppError::Internal(e.to_string()))?;
        }
    }

    wb.save_to_buffer()
        .map_err(|e| AppError::Internal(format!("Excel oluşturulamadı: {e}")))
}
