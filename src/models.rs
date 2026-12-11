use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAX_NO: i32 = 107;

/// Returns the current timestamp in Europe/Istanbul (UTC+3).
pub fn istanbul_now() -> DateTime<FixedOffset> {
    let tz = FixedOffset::east_opt(3 * 3600).expect("valid UTC+3 offset");
    Utc::now().with_timezone(&tz)
}

pub fn today_iso() -> String {
    istanbul_now().format("%Y-%m-%d").to_string()
}

pub fn now_hhmm() -> String {
    istanbul_now().format("%H:%M").to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MenuItem {
    pub date: String,
    pub urun: String,
    pub fiyat: f64,
    pub max: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuStateItem {
    pub urun: String,
    pub fiyat: f64,
    pub max: i32,
    pub sold: i32,
    pub kalan: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentMenuTemplate {
    pub urun: String,
    pub fiyat: f64,
    pub max: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Order {
    pub id: String,
    pub date: String,
    pub time: String,
    pub no: i32,
    pub ad: String,
    pub urun: String,
    pub adet: i32,
    pub fiyat: f64,
    pub toplam: f64,
    pub odeme: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateResponse {
    pub menu: Vec<MenuStateItem>,
    pub orders: Vec<Order>,
    pub names: HashMap<String, String>,
    #[serde(rename = "hocaNames")]
    pub hoca_names: Vec<String>,
    #[serde(rename = "menuDates")]
    pub menu_dates: Vec<String>,
    #[serde(rename = "recentItems")]
    pub recent_items: Vec<RecentMenuTemplate>,
    #[serde(rename = "dbMode")]
    pub db_mode: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveMenuRequest {
    pub date: String,
    pub urun: String,
    pub fiyat: f64,
    pub max: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BulkMenuEntry {
    pub urun: String,
    pub fiyat: f64,
    pub max: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BulkMenuRequest {
    pub date: String,
    pub items: Vec<BulkMenuEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CopyMenuRequest {
    pub date: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddOrderRequest {
    pub date: String,
    pub no: i32,
    pub ad: String,
    pub urun: String,
    pub adet: i32,
    pub odeme: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateOrderRequest {
    pub no: i32,
    pub ad: String,
    pub adet: i32,
    pub odeme: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SetPaidRequest {
    pub durum: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SetPaidManyRequest {
    pub ids: Vec<String>,
    pub durum: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportSummary {
    pub from: String,
    pub to: String,
    pub sayi: i32,
    pub adet: i32,
    pub ciro: f64,
    pub odenen: f64,
    pub borc: f64,
    pub oran: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportProductRow {
    pub urun: String,
    pub sayi: i32,
    pub adet: i32,
    pub ciro: f64,
    pub odenen: f64,
    pub borc: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportDailyRow {
    pub date: String,
    pub sayi: i32,
    pub adet: i32,
    pub ciro: f64,
    pub odenen: f64,
    pub borc: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportPersonRow {
    pub no: String,
    pub ad: String,
    pub adet: i32,
    pub toplam: f64,
    pub odenen: f64,
    pub borc: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportResponse {
    pub summary: ReportSummary,
    pub products: Vec<ReportProductRow>,
    pub daily: Vec<ReportDailyRow>,
    pub people: Vec<ReportPersonRow>,
    pub detail: Vec<Order>,
}
