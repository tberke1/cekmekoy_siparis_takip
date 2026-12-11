use crate::models::{
    now_hhmm, AddOrderRequest, BulkMenuEntry, MenuItem, MenuStateItem, Order, RecentMenuTemplate,
    StateResponse, UpdateOrderRequest, MAX_NO,
};
use serde::{Deserialize, Serialize};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgPool, Row};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum AppError {
    BadRequest(String),
    NotFound(String),
    Internal(String),
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::BadRequest(m) | AppError::NotFound(m) | AppError::Internal(m) => {
                write!(f, "{m}")
            }
        }
    }
}

impl std::error::Error for AppError {}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct LocalData {
    pub menu_items: Vec<MenuItem>,
    pub orders: Vec<Order>,
}

#[derive(Clone)]
pub enum Store {
    Postgres(PgPool),
    Local(Arc<RwLock<LocalData>>, PathBuf),
}

fn normalize_odeme(raw: &str) -> String {
    if raw.trim() == "Ödendi" {
        "Ödendi".to_string()
    } else {
        "Ödenmedi".to_string()
    }
}

fn validate_menu_fields(date: &str, urun: &str, fiyat: f64, max: i32) -> Result<(String, String), AppError> {
    let date = date.trim().to_string();
    let urun = urun.trim().to_string();
    if date.is_empty() {
        return Err(AppError::BadRequest("Tarih seçin.".into()));
    }
    if urun.is_empty() || !fiyat.is_finite() || fiyat < 0.0 || max <= 0 {
        return Err(AppError::BadRequest("Ürün, fiyat ve max stok girin.".into()));
    }
    Ok((date, urun))
}

fn validate_order_fields(req: &AddOrderRequest) -> Result<(String, String, String, String), AppError> {
    let date = req.date.trim().to_string();
    let urun = req.urun.trim().to_string();
    let ad = req.ad.trim().to_string();
    if date.is_empty() {
        return Err(AppError::BadRequest("Tarih seçin.".into()));
    }
    if !(0..=MAX_NO).contains(&req.no) {
        return Err(AppError::BadRequest(format!(
            "Numara 0-{MAX_NO} arasında olmalı (0 = hoca)."
        )));
    }
    if ad.is_empty() {
        return Err(AppError::BadRequest("Ad girin.".into()));
    }
    if req.no == 0 && ad.split_whitespace().count() < 2 {
        return Err(AppError::BadRequest(
            "Hocalar için ad ve soyad girilmesi zorunlu.".into(),
        ));
    }
    if req.adet <= 0 {
        return Err(AppError::BadRequest("Adet en az 1 olmalı.".into()));
    }
    if urun.is_empty() {
        return Err(AppError::BadRequest("Ürün seçin.".into()));
    }
    Ok((date, urun, ad, normalize_odeme(&req.odeme)))
}

impl Store {
    pub async fn init() -> Result<Self, AppError> {
        let db_url = std::env::var("DATABASE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("POSTGRES_URL")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            });

        if let Some(url) = db_url {
            let clean_url = url
                .replace("channel_binding=require&", "")
                .replace("&channel_binding=require", "")
                .replace("?channel_binding=require", "");
            let opts = PgConnectOptions::from_str(&clean_url)
                .map_err(|e| AppError::Internal(format!("Geçersiz veritabanı adresi: {e}")))?
                .statement_cache_capacity(0);
            let pool = PgPoolOptions::new()
                .max_connections(5)
                .connect_with(opts)
                .await
                .map_err(|e| AppError::Internal(format!("Postgres bağlantı hatası: {e}")))?;

            Self::init_pg_schema(&pool).await?;
            return Ok(Store::Postgres(pool));
        }

        let path = Self::default_local_path();
        Self::new_local(path)
    }

    pub fn new_local(path: PathBuf) -> Result<Self, AppError> {
        let data = if path.exists() {
            match std::fs::read_to_string(&path) {
                Ok(raw) if !raw.trim().is_empty() => serde_json::from_str::<LocalData>(&raw)
                    .map_err(|e| AppError::Internal(format!("Yerel veri okunamadı: {e}")))?,
                _ => LocalData::default(),
            }
        } else {
            LocalData::default()
        };
        Ok(Store::Local(Arc::new(RwLock::new(data)), path))
    }

    fn default_local_path() -> PathBuf {
        if std::env::var("VERCEL").is_ok() {
            PathBuf::from("/tmp/siparis_takip_data.json")
        } else {
            PathBuf::from("local_data.json")
        }
    }

    async fn init_pg_schema(pool: &PgPool) -> Result<(), AppError> {
        sqlx::query(
            r#"
            CREATE TABLE IF NOT EXISTS menu_items (
                date TEXT NOT NULL,
                urun TEXT NOT NULL,
                fiyat DOUBLE PRECISION NOT NULL,
                max_stok INTEGER NOT NULL,
                created_at BIGSERIAL,
                PRIMARY KEY (date, urun)
            )
            "#,
        )
        .execute(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Tablo hatası (menu_items): {e}")))?;

        sqlx::query(
            r#"
            CREATE TABLE IF NOT EXISTS orders (
                id TEXT PRIMARY KEY,
                date TEXT NOT NULL,
                time TEXT NOT NULL,
                no INTEGER NOT NULL,
                ad TEXT NOT NULL,
                urun TEXT NOT NULL,
                adet INTEGER NOT NULL,
                fiyat DOUBLE PRECISION NOT NULL,
                toplam DOUBLE PRECISION NOT NULL,
                odeme TEXT NOT NULL,
                seq BIGSERIAL
            )
            "#,
        )
        .execute(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Tablo hatası (orders): {e}")))?;

        sqlx::query("CREATE INDEX IF NOT EXISTS idx_orders_date ON orders(date)")
            .execute(pool)
            .await
            .map_err(|e| AppError::Internal(format!("İndeks hatası: {e}")))?;

        sqlx::query("CREATE INDEX IF NOT EXISTS idx_orders_odeme ON orders(odeme)")
            .execute(pool)
            .await
            .map_err(|e| AppError::Internal(format!("İndeks hatası: {e}")))?;

        Ok(())
    }

    pub fn db_mode(&self) -> &'static str {
        match self {
            Store::Postgres(_) => "postgres",
            Store::Local(_, _) => "local",
        }
    }

    fn persist_local(path: &PathBuf, data: &LocalData) -> Result<(), AppError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let json = serde_json::to_string_pretty(data)
            .map_err(|e| AppError::Internal(format!("JSON serileştirme hatası: {e}")))?;
        std::fs::write(path, json)
            .map_err(|e| AppError::Internal(format!("Yerel veri yazılamadı: {e}")))
    }

    pub async fn get_state(&self, date: &str) -> Result<StateResponse, AppError> {
        let date = date.trim();
        if date.is_empty() {
            return Err(AppError::BadRequest("Tarih gerekli.".into()));
        }

        match self {
            Store::Postgres(pool) => {
                let menu_rows = sqlx::query(
                    "SELECT urun, fiyat, max_stok FROM menu_items WHERE date = $1 ORDER BY created_at ASC, urun ASC",
                )
                .bind(date)
                .fetch_all(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;

                let day_order_rows = sqlx::query(
                    "SELECT id, date, time, no, ad, urun, adet, fiyat, toplam, odeme FROM orders WHERE date = $1 ORDER BY seq DESC",
                )
                .bind(date)
                .fetch_all(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;

                let orders: Vec<Order> = day_order_rows
                    .into_iter()
                    .map(|r| Order {
                        id: r.get("id"),
                        date: r.get("date"),
                        time: r.get("time"),
                        no: r.get("no"),
                        ad: r.get("ad"),
                        urun: r.get("urun"),
                        adet: r.get("adet"),
                        fiyat: r.get("fiyat"),
                        toplam: r.get("toplam"),
                        odeme: normalize_odeme(r.get::<String, _>("odeme").as_str()),
                    })
                    .collect();

                let mut sold_map: HashMap<String, i32> = HashMap::new();
                for o in &orders {
                    *sold_map.entry(o.urun.clone()).or_insert(0) += o.adet;
                }

                let menu: Vec<MenuStateItem> = menu_rows
                    .into_iter()
                    .map(|r| {
                        let urun: String = r.get("urun");
                        let fiyat: f64 = r.get("fiyat");
                        let max: i32 = r.get("max_stok");
                        let sold = *sold_map.get(&urun).unwrap_or(&0);
                        MenuStateItem {
                            urun,
                            fiyat,
                            max,
                            sold,
                            kalan: max - sold,
                        }
                    })
                    .collect();

                let name_rows = sqlx::query(
                    "SELECT no, ad FROM orders WHERE no > 0 ORDER BY seq ASC",
                )
                .fetch_all(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;

                let mut names = HashMap::new();
                for r in name_rows {
                    let no: i32 = r.get("no");
                    let ad: String = r.get("ad");
                    names.insert(no.to_string(), ad.trim().to_string());
                }

                let hoca_rows = sqlx::query(
                    "SELECT DISTINCT ad FROM orders WHERE no = 0 ORDER BY ad ASC",
                )
                .fetch_all(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
                let hoca_names: Vec<String> = hoca_rows
                    .into_iter()
                    .map(|r| r.get::<String, _>("ad").trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();

                let date_rows = sqlx::query(
                    "SELECT DISTINCT date FROM menu_items ORDER BY date DESC LIMIT 5",
                )
                .fetch_all(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
                let menu_dates: Vec<String> = date_rows.into_iter().map(|r| r.get("date")).collect();

                let recent_rows = sqlx::query(
                    r#"
                    SELECT DISTINCT ON (urun) urun, fiyat, max_stok
                    FROM menu_items
                    ORDER BY urun, date DESC, created_at DESC
                    LIMIT 24
                    "#,
                )
                .fetch_all(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
                let recent_items: Vec<RecentMenuTemplate> = recent_rows
                    .into_iter()
                    .map(|r| RecentMenuTemplate {
                        urun: r.get("urun"),
                        fiyat: r.get("fiyat"),
                        max: r.get("max_stok"),
                    })
                    .collect();

                Ok(StateResponse {
                    menu,
                    orders,
                    names,
                    hoca_names,
                    menu_dates,
                    recent_items,
                    db_mode: self.db_mode().to_string(),
                })
            }
            Store::Local(lock, _) => {
                let guard = lock.read().await;
                let mut orders: Vec<Order> = guard
                    .orders
                    .iter()
                    .filter(|o| o.date == date)
                    .cloned()
                    .collect();
                orders.reverse();

                let mut sold_map: HashMap<String, i32> = HashMap::new();
                for o in &orders {
                    *sold_map.entry(o.urun.clone()).or_insert(0) += o.adet;
                }

                let menu: Vec<MenuStateItem> = guard
                    .menu_items
                    .iter()
                    .filter(|m| m.date == date)
                    .map(|m| {
                        let sold = *sold_map.get(&m.urun).unwrap_or(&0);
                        MenuStateItem {
                            urun: m.urun.clone(),
                            fiyat: m.fiyat,
                            max: m.max,
                            sold,
                            kalan: m.max - sold,
                        }
                    })
                    .collect();

                let mut names = HashMap::new();
                let mut hoca_set = BTreeSet::new();
                for o in &guard.orders {
                    let trimmed = o.ad.trim().to_string();
                    if o.no > 0 {
                        names.insert(o.no.to_string(), trimmed);
                    } else if !trimmed.is_empty() {
                        hoca_set.insert(trimmed);
                    }
                }
                let hoca_names: Vec<String> = hoca_set.into_iter().collect();

                let dates_set: BTreeSet<String> =
                    guard.menu_items.iter().map(|m| m.date.clone()).collect();
                let menu_dates: Vec<String> = dates_set.into_iter().rev().take(5).collect();

                let mut recent_map: HashMap<String, RecentMenuTemplate> = HashMap::new();
                for m in &guard.menu_items {
                    recent_map.insert(
                        m.urun.clone(),
                        RecentMenuTemplate {
                            urun: m.urun.clone(),
                            fiyat: m.fiyat,
                            max: m.max,
                        },
                    );
                }
                let mut recent_items: Vec<RecentMenuTemplate> = recent_map.into_values().collect();
                recent_items.sort_by(|a, b| a.urun.cmp(&b.urun));
                recent_items.truncate(24);

                Ok(StateResponse {
                    menu,
                    orders,
                    names,
                    hoca_names,
                    menu_dates,
                    recent_items,
                    db_mode: self.db_mode().to_string(),
                })
            }
        }
    }

    pub async fn save_menu_item(
        &self,
        date: &str,
        urun: &str,
        fiyat: f64,
        max: i32,
    ) -> Result<(), AppError> {
        let (date, urun) = validate_menu_fields(date, urun, fiyat, max)?;
        match self {
            Store::Postgres(pool) => {
                sqlx::query(
                    r#"
                    INSERT INTO menu_items (date, urun, fiyat, max_stok)
                    VALUES ($1, $2, $3, $4)
                    ON CONFLICT (date, urun)
                    DO UPDATE SET fiyat = EXCLUDED.fiyat, max_stok = EXCLUDED.max_stok
                    "#,
                )
                .bind(&date)
                .bind(&urun)
                .bind(fiyat)
                .bind(max)
                .execute(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
                Ok(())
            }
            Store::Local(lock, path) => {
                let mut guard = lock.write().await;
                if let Some(existing) = guard
                    .menu_items
                    .iter_mut()
                    .find(|m| m.date == date && m.urun == urun)
                {
                    existing.fiyat = fiyat;
                    existing.max = max;
                } else {
                    guard.menu_items.push(MenuItem {
                        date,
                        urun,
                        fiyat,
                        max,
                    });
                }
                Self::persist_local(path, &guard)
            }
        }
    }

    pub async fn save_menu_bulk(
        &self,
        date: &str,
        items: &[BulkMenuEntry],
    ) -> Result<usize, AppError> {
        let date = date.trim().to_string();
        if date.is_empty() {
            return Err(AppError::BadRequest("Tarih seçin.".into()));
        }
        if items.is_empty() {
            return Err(AppError::BadRequest("En az bir ürün girin.".into()));
        }

        let mut cleaned = Vec::with_capacity(items.len());
        for item in items {
            let (d, u) = validate_menu_fields(&date, &item.urun, item.fiyat, item.max)?;
            cleaned.push((d, u, item.fiyat, item.max));
        }

        match self {
            Store::Postgres(pool) => {
                let mut tx = pool
                    .begin()
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                for (d, u, f, m) in &cleaned {
                    sqlx::query(
                        r#"
                        INSERT INTO menu_items (date, urun, fiyat, max_stok)
                        VALUES ($1, $2, $3, $4)
                        ON CONFLICT (date, urun)
                        DO UPDATE SET fiyat = EXCLUDED.fiyat, max_stok = EXCLUDED.max_stok
                        "#,
                    )
                    .bind(d)
                    .bind(u)
                    .bind(*f)
                    .bind(*m)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                }
                tx.commit()
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                Ok(cleaned.len())
            }
            Store::Local(lock, path) => {
                let mut guard = lock.write().await;
                for (d, u, f, m) in &cleaned {
                    if let Some(existing) = guard
                        .menu_items
                        .iter_mut()
                        .find(|x| x.date == *d && x.urun == *u)
                    {
                        existing.fiyat = *f;
                        existing.max = *m;
                    } else {
                        guard.menu_items.push(MenuItem {
                            date: d.clone(),
                            urun: u.clone(),
                            fiyat: *f,
                            max: *m,
                        });
                    }
                }
                Self::persist_local(path, &guard)?;
                Ok(cleaned.len())
            }
        }
    }

    pub async fn copy_menu(&self, date: &str) -> Result<String, AppError> {
        let date = date.trim().to_string();
        if date.is_empty() {
            return Err(AppError::BadRequest("Tarih seçin.".into()));
        }

        match self {
            Store::Postgres(pool) => {
                let mut tx = pool
                    .begin()
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                let existing_count: i64 =
                    sqlx::query_scalar("SELECT COUNT(*) FROM menu_items WHERE date = $1")
                        .bind(&date)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(|e| AppError::Internal(e.to_string()))?;
                if existing_count > 0 {
                    return Err(AppError::BadRequest("Bu günün menüsü zaten dolu.".into()));
                }

                let prev: Option<String> = sqlx::query_scalar(
                    "SELECT date FROM menu_items WHERE date < $1 ORDER BY date DESC LIMIT 1",
                )
                .bind(&date)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;

                let prev_date = prev.ok_or_else(|| {
                    AppError::BadRequest("Kopyalanacak önceki menü yok.".into())
                })?;

                sqlx::query(
                    r#"
                    INSERT INTO menu_items (date, urun, fiyat, max_stok)
                    SELECT $1, urun, fiyat, max_stok
                    FROM menu_items
                    WHERE date = $2
                    ORDER BY created_at ASC
                    "#,
                )
                .bind(&date)
                .bind(&prev_date)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;

                tx.commit()
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                Ok(prev_date)
            }
            Store::Local(lock, path) => {
                let mut guard = lock.write().await;
                if guard.menu_items.iter().any(|m| m.date == date) {
                    return Err(AppError::BadRequest("Bu günün menüsü zaten dolu.".into()));
                }
                let prev = guard
                    .menu_items
                    .iter()
                    .filter(|m| m.date < date)
                    .map(|m| m.date.clone())
                    .max()
                    .ok_or_else(|| {
                        AppError::BadRequest("Kopyalanacak önceki menü yok.".into())
                    })?;

                let to_copy: Vec<MenuItem> = guard
                    .menu_items
                    .iter()
                    .filter(|m| m.date == prev)
                    .map(|m| MenuItem {
                        date: date.clone(),
                        urun: m.urun.clone(),
                        fiyat: m.fiyat,
                        max: m.max,
                    })
                    .collect();

                guard.menu_items.extend(to_copy);
                Self::persist_local(path, &guard)?;
                Ok(prev)
            }
        }
    }

    pub async fn delete_menu_item(&self, date: &str, urun: &str) -> Result<(), AppError> {
        let date = date.trim();
        let urun = urun.trim();
        match self {
            Store::Postgres(pool) => {
                sqlx::query("DELETE FROM menu_items WHERE date = $1 AND urun = $2")
                    .bind(date)
                    .bind(urun)
                    .execute(pool)
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                Ok(())
            }
            Store::Local(lock, path) => {
                let mut guard = lock.write().await;
                guard
                    .menu_items
                    .retain(|m| !(m.date == date && m.urun == urun));
                Self::persist_local(path, &guard)
            }
        }
    }

    pub async fn add_order(&self, req: &AddOrderRequest) -> Result<Order, AppError> {
        let (date, urun, ad, odeme) = validate_order_fields(req)?;
        let id = format!("S{}", &Uuid::new_v4().simple().to_string()[..7]);
        let time = now_hhmm();

        match self {
            Store::Postgres(pool) => {
                let mut tx = pool
                    .begin()
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;

                // Lock menu item row so concurrent orders cannot oversell stock.
                let menu_row = sqlx::query(
                    "SELECT fiyat, max_stok FROM menu_items WHERE date = $1 AND urun = $2 FOR UPDATE",
                )
                .bind(&date)
                .bind(&urun)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?
                .ok_or_else(|| AppError::BadRequest("Ürün bu günün menüsünde yok.".into()))?;

                let fiyat: f64 = menu_row.get("fiyat");
                let max_stok: i32 = menu_row.get("max_stok");

                let sold: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(SUM(adet), 0)::BIGINT FROM orders WHERE date = $1 AND urun = $2",
                )
                .bind(&date)
                .bind(&urun)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;

                let sold_i32 = sold as i32;
                if sold_i32 + req.adet > max_stok {
                    return Err(AppError::BadRequest(format!(
                        "Stok yetersiz. Kalan: {}",
                        max_stok - sold_i32
                    )));
                }

                let toplam = (req.adet as f64) * fiyat;
                let order = Order {
                    id,
                    date,
                    time,
                    no: req.no,
                    ad,
                    urun,
                    adet: req.adet,
                    fiyat,
                    toplam,
                    odeme,
                };

                sqlx::query(
                    r#"
                    INSERT INTO orders (id, date, time, no, ad, urun, adet, fiyat, toplam, odeme)
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                    "#,
                )
                .bind(&order.id)
                .bind(&order.date)
                .bind(&order.time)
                .bind(order.no)
                .bind(&order.ad)
                .bind(&order.urun)
                .bind(order.adet)
                .bind(order.fiyat)
                .bind(order.toplam)
                .bind(&order.odeme)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;

                tx.commit()
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                Ok(order)
            }
            Store::Local(lock, path) => {
                let mut guard = lock.write().await;
                let menu_item = guard
                    .menu_items
                    .iter()
                    .find(|m| m.date == date && m.urun == urun)
                    .cloned()
                    .ok_or_else(|| AppError::BadRequest("Ürün bu günün menüsünde yok.".into()))?;

                let sold: i32 = guard
                    .orders
                    .iter()
                    .filter(|o| o.date == date && o.urun == urun)
                    .map(|o| o.adet)
                    .sum();

                if sold + req.adet > menu_item.max {
                    return Err(AppError::BadRequest(format!(
                        "Stok yetersiz. Kalan: {}",
                        menu_item.max - sold
                    )));
                }

                let toplam = (req.adet as f64) * menu_item.fiyat;
                let order = Order {
                    id,
                    date,
                    time,
                    no: req.no,
                    ad,
                    urun,
                    adet: req.adet,
                    fiyat: menu_item.fiyat,
                    toplam,
                    odeme,
                };
                guard.orders.push(order.clone());
                Self::persist_local(path, &guard)?;
                Ok(order)
            }
        }
    }

    pub async fn set_paid(&self, id: &str, durum: &str) -> Result<(), AppError> {
        let durum = normalize_odeme(durum);
        match self {
            Store::Postgres(pool) => {
                sqlx::query("UPDATE orders SET odeme = $1 WHERE id = $2")
                    .bind(&durum)
                    .bind(id)
                    .execute(pool)
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                Ok(())
            }
            Store::Local(lock, path) => {
                let mut guard = lock.write().await;
                if let Some(o) = guard.orders.iter_mut().find(|o| o.id == id) {
                    o.odeme = durum;
                }
                Self::persist_local(path, &guard)
            }
        }
    }

    pub async fn set_paid_many(&self, ids: &[String], durum: &str) -> Result<(), AppError> {
        if ids.is_empty() {
            return Ok(());
        }
        let durum = normalize_odeme(durum);
        match self {
            Store::Postgres(pool) => {
                sqlx::query("UPDATE orders SET odeme = $1 WHERE id = ANY($2)")
                    .bind(&durum)
                    .bind(ids)
                    .execute(pool)
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                Ok(())
            }
            Store::Local(lock, path) => {
                let mut guard = lock.write().await;
                for o in &mut guard.orders {
                    if ids.iter().any(|id| id == &o.id) {
                        o.odeme = durum.clone();
                    }
                }
                Self::persist_local(path, &guard)
            }
        }
    }

    pub async fn delete_order(&self, id: &str) -> Result<(), AppError> {
        match self {
            Store::Postgres(pool) => {
                sqlx::query("DELETE FROM orders WHERE id = $1")
                    .bind(id)
                    .execute(pool)
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                Ok(())
            }
            Store::Local(lock, path) => {
                let mut guard = lock.write().await;
                guard.orders.retain(|o| o.id != id);
                Self::persist_local(path, &guard)
            }
        }
    }

    pub async fn update_order(&self, id: &str, req: &UpdateOrderRequest) -> Result<Order, AppError> {
        let ad = req.ad.trim().to_string();
        if !(0..=MAX_NO).contains(&req.no) {
            return Err(AppError::BadRequest(format!(
                "Numara 0-{MAX_NO} arasında olmalı (0 = hoca)."
            )));
        }
        if ad.is_empty() {
            return Err(AppError::BadRequest("Ad girin.".into()));
        }
        if req.no == 0 && ad.split_whitespace().count() < 2 {
            return Err(AppError::BadRequest(
                "Hocalar için ad ve soyad girilmesi zorunlu.".into(),
            ));
        }
        if req.adet <= 0 {
            return Err(AppError::BadRequest("Adet en az 1 olmalı.".into()));
        }
        let odeme = normalize_odeme(&req.odeme);

        match self {
            Store::Postgres(pool) => {
                let mut tx = pool
                    .begin()
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;

                let existing = sqlx::query(
                    "SELECT date, time, urun, adet, fiyat FROM orders WHERE id = $1 FOR UPDATE",
                )
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?
                .ok_or_else(|| AppError::NotFound("Sipariş bulunamadı.".into()))?;

                let date: String = existing.get("date");
                let time: String = existing.get("time");
                let urun: String = existing.get("urun");
                let old_adet: i32 = existing.get("adet");
                let fiyat: f64 = existing.get("fiyat");

                if req.adet > old_adet {
                    let menu_row = sqlx::query(
                        "SELECT max_stok FROM menu_items WHERE date = $1 AND urun = $2 FOR UPDATE",
                    )
                    .bind(&date)
                    .bind(&urun)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;

                    if let Some(mr) = menu_row {
                        let max_stok: i32 = mr.get("max_stok");
                        let sold: i64 = sqlx::query_scalar(
                            "SELECT COALESCE(SUM(adet), 0)::BIGINT FROM orders WHERE date = $1 AND urun = $2",
                        )
                        .bind(&date)
                        .bind(&urun)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(|e| AppError::Internal(e.to_string()))?;
                        let delta = req.adet - old_adet;
                        if (sold as i32) + delta > max_stok {
                            return Err(AppError::BadRequest(format!(
                                "Stok yetersiz. Kalan: {}",
                                max_stok - (sold as i32)
                            )));
                        }
                    }
                }

                let toplam = (req.adet as f64) * fiyat;
                sqlx::query(
                    "UPDATE orders SET no = $1, ad = $2, adet = $3, toplam = $4, odeme = $5 WHERE id = $6",
                )
                .bind(req.no)
                .bind(&ad)
                .bind(req.adet)
                .bind(toplam)
                .bind(&odeme)
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;

                tx.commit()
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;

                Ok(Order {
                    id: id.to_string(),
                    date,
                    time,
                    no: req.no,
                    ad,
                    urun,
                    adet: req.adet,
                    fiyat,
                    toplam,
                    odeme,
                })
            }
            Store::Local(lock, path) => {
                let mut guard = lock.write().await;
                let idx = guard
                    .orders
                    .iter()
                    .position(|o| o.id == id)
                    .ok_or_else(|| AppError::NotFound("Sipariş bulunamadı.".into()))?;
                let date = guard.orders[idx].date.clone();
                let urun = guard.orders[idx].urun.clone();
                let old_adet = guard.orders[idx].adet;
                let fiyat = guard.orders[idx].fiyat;

                if req.adet > old_adet {
                    if let Some(m) = guard
                        .menu_items
                        .iter()
                        .find(|m| m.date == date && m.urun == urun)
                    {
                        let sold: i32 = guard
                            .orders
                            .iter()
                            .filter(|o| o.date == date && o.urun == urun)
                            .map(|o| o.adet)
                            .sum();
                        let delta = req.adet - old_adet;
                        if sold + delta > m.max {
                            return Err(AppError::BadRequest(format!(
                                "Stok yetersiz. Kalan: {}",
                                m.max - sold
                            )));
                        }
                    }
                }

                let o = &mut guard.orders[idx];
                o.no = req.no;
                o.ad = ad;
                o.adet = req.adet;
                o.toplam = (req.adet as f64) * fiyat;
                o.odeme = odeme;
                let updated = o.clone();
                Self::persist_local(path, &guard)?;
                Ok(updated)
            }
        }
    }

    pub async fn get_debts(&self) -> Result<Vec<Order>, AppError> {
        match self {
            Store::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, date, time, no, ad, urun, adet, fiyat, toplam, odeme FROM orders WHERE odeme <> 'Ödendi' ORDER BY date ASC, seq ASC",
                )
                .fetch_all(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;

                Ok(rows
                    .into_iter()
                    .map(|r| Order {
                        id: r.get("id"),
                        date: r.get("date"),
                        time: r.get("time"),
                        no: r.get("no"),
                        ad: r.get("ad"),
                        urun: r.get("urun"),
                        adet: r.get("adet"),
                        fiyat: r.get("fiyat"),
                        toplam: r.get("toplam"),
                        odeme: normalize_odeme(r.get::<String, _>("odeme").as_str()),
                    })
                    .collect())
            }
            Store::Local(lock, _) => {
                let guard = lock.read().await;
                let mut debts: Vec<Order> = guard
                    .orders
                    .iter()
                    .filter(|o| o.odeme != "Ödendi")
                    .cloned()
                    .collect();
                debts.sort_by(|a, b| a.date.cmp(&b.date));
                Ok(debts)
            }
        }
    }

    pub async fn get_orders_range(&self, from: &str, to: &str) -> Result<Vec<Order>, AppError> {
        let from = from.trim();
        let to = to.trim();
        if from.is_empty() || to.is_empty() {
            return Err(AppError::BadRequest("Başlangıç ve bitiş tarihi seçin.".into()));
        }
        match self {
            Store::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, date, time, no, ad, urun, adet, fiyat, toplam, odeme FROM orders WHERE date >= $1 AND date <= $2 ORDER BY date ASC, seq ASC",
                )
                .bind(from)
                .bind(to)
                .fetch_all(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;

                Ok(rows
                    .into_iter()
                    .map(|r| Order {
                        id: r.get("id"),
                        date: r.get("date"),
                        time: r.get("time"),
                        no: r.get("no"),
                        ad: r.get("ad"),
                        urun: r.get("urun"),
                        adet: r.get("adet"),
                        fiyat: r.get("fiyat"),
                        toplam: r.get("toplam"),
                        odeme: normalize_odeme(r.get::<String, _>("odeme").as_str()),
                    })
                    .collect())
            }
            Store::Local(lock, _) => {
                let guard = lock.read().await;
                Ok(guard
                    .orders
                    .iter()
                    .filter(|o| o.date.as_str() >= from && o.date.as_str() <= to)
                    .cloned()
                    .collect())
            }
        }
    }

    pub async fn get_all_data(&self) -> Result<(Vec<MenuItem>, Vec<Order>), AppError> {
        match self {
            Store::Postgres(pool) => {
                let m_rows = sqlx::query(
                    "SELECT date, urun, fiyat, max_stok FROM menu_items ORDER BY date ASC, created_at ASC",
                )
                .fetch_all(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
                let menus = m_rows
                    .into_iter()
                    .map(|r| MenuItem {
                        date: r.get("date"),
                        urun: r.get("urun"),
                        fiyat: r.get("fiyat"),
                        max: r.get("max_stok"),
                    })
                    .collect();

                let o_rows = sqlx::query(
                    "SELECT id, date, time, no, ad, urun, adet, fiyat, toplam, odeme FROM orders ORDER BY date ASC, seq ASC",
                )
                .fetch_all(pool)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
                let orders = o_rows
                    .into_iter()
                    .map(|r| Order {
                        id: r.get("id"),
                        date: r.get("date"),
                        time: r.get("time"),
                        no: r.get("no"),
                        ad: r.get("ad"),
                        urun: r.get("urun"),
                        adet: r.get("adet"),
                        fiyat: r.get("fiyat"),
                        toplam: r.get("toplam"),
                        odeme: normalize_odeme(r.get::<String, _>("odeme").as_str()),
                    })
                    .collect();

                Ok((menus, orders))
            }
            Store::Local(lock, _) => {
                let guard = lock.read().await;
                Ok((guard.menu_items.clone(), guard.orders.clone()))
            }
        }
    }
}
