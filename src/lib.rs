pub mod db;
pub mod models;
pub mod report;

use crate::db::{AppError, Store};
use crate::models::{
    today_iso, AddOrderRequest, BulkMenuRequest, CopyMenuRequest, SaveMenuRequest,
    SetPaidManyRequest, SetPaidRequest, UpdateOrderRequest,
};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use tower_http::cors::CorsLayer;

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, msg) = match self {
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, m),
            AppError::Internal(m) => (StatusCode::INTERNAL_SERVER_ERROR, m),
        };
        (status, Json(json!({ "error": msg }))).into_response()
    }
}

#[derive(Deserialize)]
pub struct DateQuery {
    pub date: Option<String>,
}

#[derive(Deserialize)]
pub struct DeleteMenuQuery {
    pub date: String,
    pub urun: String,
}

#[derive(Deserialize)]
pub struct RangeQuery {
    pub from: String,
    pub to: String,
}

pub fn build_router(store: Arc<Store>) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/state", get(get_state))
        .route("/api/menu", post(save_menu_item).delete(delete_menu_item))
        .route("/api/menu/bulk", post(save_menu_bulk))
        .route("/api/menu/copy", post(copy_menu))
        .route("/api/orders", post(add_order))
        .route("/api/orders/{id}/paid", patch(set_paid))
        .route("/api/orders/paid-many", post(set_paid_many))
        .route("/api/orders/{id}", patch(update_order).delete(delete_order))
        .route("/api/debts", get(get_debts))
        .route("/api/report/json", get(get_report_json))
        .route("/api/report/xlsx", get(get_report_xlsx))
        .route("/api/export/xlsx", get(get_export_xlsx))
        .layer(CorsLayer::permissive())
        .with_state(store)
}

async fn health(State(store): State<Arc<Store>>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "dbMode": store.db_mode(),
        "today": today_iso()
    }))
}

async fn get_state(
    State(store): State<Arc<Store>>,
    Query(q): Query<DateQuery>,
) -> Result<Json<Value>, AppError> {
    let date = q
        .date
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(today_iso);
    let state = store.get_state(&date).await?;
    Ok(Json(serde_json::to_value(state).map_err(|e| AppError::Internal(e.to_string()))?))
}

async fn save_menu_item(
    State(store): State<Arc<Store>>,
    Json(req): Json<SaveMenuRequest>,
) -> Result<Json<Value>, AppError> {
    store
        .save_menu_item(&req.date, &req.urun, req.fiyat, req.max)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

async fn save_menu_bulk(
    State(store): State<Arc<Store>>,
    Json(req): Json<BulkMenuRequest>,
) -> Result<Json<Value>, AppError> {
    let count = store.save_menu_bulk(&req.date, &req.items).await?;
    Ok(Json(json!({ "ok": true, "count": count })))
}

async fn copy_menu(
    State(store): State<Arc<Store>>,
    Json(req): Json<CopyMenuRequest>,
) -> Result<Json<Value>, AppError> {
    let prev = store.copy_menu(&req.date).await?;
    Ok(Json(json!({ "ok": true, "copiedFrom": prev })))
}

async fn delete_menu_item(
    State(store): State<Arc<Store>>,
    Query(q): Query<DeleteMenuQuery>,
) -> Result<Json<Value>, AppError> {
    store.delete_menu_item(&q.date, &q.urun).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn add_order(
    State(store): State<Arc<Store>>,
    Json(req): Json<AddOrderRequest>,
) -> Result<Json<Value>, AppError> {
    let order = store.add_order(&req).await?;
    Ok(Json(json!({ "ok": true, "order": order })))
}

async fn set_paid(
    State(store): State<Arc<Store>>,
    Path(id): Path<String>,
    Json(req): Json<SetPaidRequest>,
) -> Result<Json<Value>, AppError> {
    store.set_paid(&id, &req.durum).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn set_paid_many(
    State(store): State<Arc<Store>>,
    Json(req): Json<SetPaidManyRequest>,
) -> Result<Json<Value>, AppError> {
    store.set_paid_many(&req.ids, &req.durum).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_order(
    State(store): State<Arc<Store>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, AppError> {
    store.delete_order(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn update_order(
    State(store): State<Arc<Store>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateOrderRequest>,
) -> Result<Json<Value>, AppError> {
    let order = store.update_order(&id, &req).await?;
    Ok(Json(json!({ "ok": true, "order": order })))
}

async fn get_debts(State(store): State<Arc<Store>>) -> Result<Json<Value>, AppError> {
    let debts = store.get_debts().await?;
    Ok(Json(json!({ "debts": debts })))
}

async fn get_report_json(
    State(store): State<Arc<Store>>,
    Query(q): Query<RangeQuery>,
) -> Result<Json<Value>, AppError> {
    let orders = store.get_orders_range(&q.from, &q.to).await?;
    let report = report::build_report_json(&orders, &q.from, &q.to)?;
    Ok(Json(serde_json::to_value(report).map_err(|e| AppError::Internal(e.to_string()))?))
}

async fn get_report_xlsx(
    State(store): State<Arc<Store>>,
    Query(q): Query<RangeQuery>,
) -> Result<Response, AppError> {
    let orders = store.get_orders_range(&q.from, &q.to).await?;
    let bytes = report::build_report_xlsx(&orders, &q.from, &q.to)?;
    let filename = format!("rapor_{}_{}.xlsx", q.from, q.to);
    xlsx_response(bytes, &filename)
}

async fn get_export_xlsx(State(store): State<Arc<Store>>) -> Result<Response, AppError> {
    let (menus, orders) = store.get_all_data().await?;
    let bytes = report::build_full_export_xlsx(&menus, &orders)?;
    let filename = format!("siparis_takip_{}.xlsx", today_iso());
    xlsx_response(bytes, &filename)
}

fn xlsx_response(bytes: Vec<u8>, filename: &str) -> Result<Response, AppError> {
    let mut res = Response::new(axum::body::Body::from(bytes));
    *res.status_mut() = StatusCode::OK;
    let headers = res.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
    );
    let disp = format!("attachment; filename=\"{filename}\"");
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disp).map_err(|e| AppError::Internal(e.to_string()))?,
    );
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::BulkMenuEntry;
    use uuid::Uuid;

    fn temp_store(name: &str) -> Store {
        let mut p = std::env::temp_dir();
        p.push(format!("siparis_takip_test_{}_{}.json", name, Uuid::new_v4()));
        Store::new_local(p).expect("local store")
    }

    fn cleanup_store(store: &Store) {
        if let Store::Local(_, path) = store {
            let _ = std::fs::remove_file(path);
        }
    }

    #[tokio::test]
    async fn menu_bulk_copy_and_order_flow() {
        let store = temp_store("flow");
        store
            .save_menu_bulk(
                "2026-12-01",
                &[
                    BulkMenuEntry {
                        urun: "Pilav".into(),
                        fiyat: 80.0,
                        max: 3,
                    },
                    BulkMenuEntry {
                        urun: "Ayran".into(),
                        fiyat: 20.0,
                        max: 5,
                    },
                ],
            )
            .await
            .unwrap();

        let copied_from = store.copy_menu("2026-12-02").await.unwrap();
        assert_eq!(copied_from, "2026-12-01");

        // Hoca rule requires at least 2 words
        let hoca_err = store
            .add_order(&AddOrderRequest {
                date: "2026-12-02".into(),
                no: 0,
                ad: "Ahmet".into(),
                urun: "Pilav".into(),
                adet: 1,
                odeme: "Ödenmedi".into(),
            })
            .await;
        assert!(hoca_err.is_err());

        // Valid order
        let o1 = store
            .add_order(&AddOrderRequest {
                date: "2026-12-02".into(),
                no: 12,
                ad: "Ali Yılmaz".into(),
                urun: "Pilav".into(),
                adet: 2,
                odeme: "Ödenmedi".into(),
            })
            .await
            .unwrap();
        assert_eq!(o1.toplam, 160.0);

        // Oversell rejected
        let over = store
            .add_order(&AddOrderRequest {
                date: "2026-12-02".into(),
                no: 15,
                ad: "Veli Demir".into(),
                urun: "Pilav".into(),
                adet: 2,
                odeme: "Ödendi".into(),
            })
            .await;
        assert!(over.is_err());

        let state = store.get_state("2026-12-02").await.unwrap();
        assert_eq!(state.menu[0].kalan, 1);
        assert_eq!(state.names.get("12").unwrap(), "Ali Yılmaz");

        // Debts and mark paid
        let debts = store.get_debts().await.unwrap();
        assert_eq!(debts.len(), 1);
        store.set_paid(&o1.id, "Ödendi").await.unwrap();
        assert!(store.get_debts().await.unwrap().is_empty());

        // Report XLSX generation
        let orders = store.get_orders_range("2026-12-01", "2026-12-02").await.unwrap();
        let xlsx = report::build_report_xlsx(&orders, "2026-12-01", "2026-12-02").unwrap();
        assert!(xlsx.len() > 500);
        assert_eq!(&xlsx[0..2], b"PK");

        cleanup_store(&store);
    }
}
