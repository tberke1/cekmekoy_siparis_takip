use axum::response::Html;
use axum::routing::get;
use siparis_takip::build_router;
use siparis_takip::db::Store;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let store = Arc::new(Store::init().await.expect("failed to initialize store"));
    let index_html = include_str!("../../public/index.html");
    let app = build_router(store).route(
        "/",
        get(move || {
            let html = index_html;
            async move { Html(html) }
        }),
    );

    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".to_string());
    let addr = format!("127.0.0.1:{port}");
    println!("Sipariş Takip yerel sunucu: http://{addr}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("bind failed");
    axum::serve(listener, app).await.expect("serve failed");
}
