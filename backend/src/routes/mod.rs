pub mod customers;
pub mod products;
pub mod reports;
pub mod sales;
pub mod stock;
pub mod sync;

use axum::{
    routing::{get, post},
    Router,
};
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppResult;
use crate::AppState;

/// Trail of sensitive actions: price changes, voided sales, stock adjustments.
pub async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    action: &str,
    entity: &str,
    entity_id: Uuid,
    before: Option<Value>,
    after: Option<Value>,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO audit_logs (id, user_id, action, entity, entity_id, before, after)
         VALUES ($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(Uuid::now_v7())
    .bind(user_id)
    .bind(action)
    .bind(entity)
    .bind(entity_id)
    .bind(before)
    .bind(after)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/login", post(crate::auth::login))
        .route("/auth/refresh", post(crate::auth::refresh))
        .route("/auth/me", get(crate::auth::me))
        .route("/products", get(products::list).post(products::upsert))
        .route("/products/lookup", get(products::lookup))
        .route("/products/:id", get(products::get_one).delete(products::remove))
        .route("/products/:id/restore", post(products::restore))
        .route("/categories", get(products::categories))
        .route("/price-tiers", get(products::price_tiers))
        .route("/customers", get(customers::list).post(customers::upsert))
        .route("/customers/:id/credits", get(customers::credits))
        .route("/customers/:id/credit-payments", post(customers::pay_credit))
        .route("/sales", get(sales::list).post(sales::create))
        .route("/sales/:id/receipt", get(sales::receipt))
        .route("/sales/:id/void", post(sales::void))
        .route("/stock/purchases", post(stock::purchase))
        .route("/stock/adjustments", post(stock::adjust))
        .route("/stock/movements", get(stock::movements))
        .route("/stock/low", get(stock::low_stock))
        .route("/reports/daily", get(reports::daily))
        .route("/sync/pull", get(sync::pull))
        .route("/sync/push", post(sync::push))
}
