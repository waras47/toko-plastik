use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::Claims;
use crate::error::AppResult;
use crate::routes::sales::SaleIn;
use crate::AppState;

#[derive(Deserialize)]
pub struct PullQuery {
    /// Empty = fetch everything. Set = only what changed since that moment.
    pub since: Option<chrono::DateTime<chrono::Utc>>,
}

/// Master data for the cashier device cache. The device calls this while online,
/// then the cashier can still search and sell with the shop internet down.
pub async fn pull(
    State(st): State<AppState>,
    claims: Claims,
    Query(q): Query<PullQuery>,
) -> AppResult<Json<Value>> {
    let since = q.since;
    let products = sqlx::query_scalar::<_, Value>(
        &format!("{} WHERE p.store_id = $1 AND ($2::timestamptz IS NULL OR p.updated_at > $2)",
                 crate::routes::products::PRODUCT_SELECT),
    )
    .bind(claims.store_id)
    .bind(since)
    .fetch_all(&st.pool)
    .await?;

    // Credit balances come along: the cashier screen shows a customer's remaining
    // limit before a credit sale is made, including while the device is offline.
    let customers = sqlx::query_scalar::<_, Value>(
        &format!(
            "{} WHERE c.store_id = $1 AND ($2::timestamptz IS NULL OR c.updated_at > $2)",
            crate::routes::customers::CUSTOMER_SELECT
        ),
    )
    .bind(claims.store_id)
    .bind(since)
    .fetch_all(&st.pool)
    .await?;

    let tiers = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', id, 'name', name, 'is_default', is_default)
         FROM price_tiers WHERE store_id = $1",
    )
    .bind(claims.store_id)
    .fetch_all(&st.pool)
    .await?;

    let categories = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', id, 'name', name) FROM categories WHERE store_id = $1",
    )
    .bind(claims.store_id)
    .fetch_all(&st.pool)
    .await?;

    Ok(Json(json!({
        "server_time": chrono::Utc::now(),
        "products": products,
        "customers": customers,
        "price_tiers": tiers,
        "categories": categories
    })))
}

#[derive(Deserialize)]
pub struct PushBody {
    #[serde(default)]
    pub sales: Vec<SaleIn>,
}

/// Queue of offline sales. Each sale gets its own DB transaction, so one
/// failure does not bring down the rest. IDs that already exist are ignored.
pub async fn push(
    State(st): State<AppState>,
    claims: Claims,
    Json(body): Json<PushBody>,
) -> AppResult<Json<Value>> {
    let mut accepted = Vec::new();
    let mut rejected = Vec::new();

    for sale in &body.sales {
        let local_id = sale.id.unwrap_or_else(Uuid::now_v7);
        let mut tx = st.pool.begin().await?;
        match crate::routes::sales::insert_sale(&mut tx, &claims, sale, true).await {
            Ok(doc) => {
                tx.commit().await?;
                accepted.push(json!({ "local_id": local_id, "sale": doc }));
            }
            Err(e) => {
                let _ = tx.rollback().await;
                rejected.push(json!({ "local_id": local_id, "code": e.code, "message": e.message }));
            }
        }
    }

    // Current stock is sent back so the device cache stays correct too.
    let stock = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', id, 'stock_cache', stock_cache) FROM products WHERE store_id = $1",
    )
    .bind(claims.store_id)
    .fetch_all(&st.pool)
    .await?;

    Ok(Json(json!({ "accepted": accepted, "rejected": rejected, "stock": stock,
                    "server_time": chrono::Utc::now() })))
}
