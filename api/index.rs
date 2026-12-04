use siparis_takip::build_router;
use siparis_takip::db::Store;
use std::sync::Arc;
use tower::ServiceBuilder;
use vercel_runtime::axum::VercelLayer;
use vercel_runtime::{run, Error};

#[tokio::main]
async fn main() -> Result<(), Error> {
    let store = Arc::new(
        Store::init()
            .await
            .map_err(|e| Error::from(e.to_string()))?,
    );
    let app = build_router(store);
    let service = ServiceBuilder::new()
        .layer(VercelLayer::new())
        .service(app);
    run(service).await
}
