use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::auth::Claims;
use crate::error::{AppError, AppResult};
use crate::services::{cost_per_base_x100, moving_average, to_base};
use crate::AppState;

/// The only way to write stock. Every change becomes one `stock_movements` row;
/// `stock_cache` and `avg_cost` are updated in the same transaction.
#[allow(clippy::too_many_arguments)]
pub async fn post_movement(
    tx: &mut Transaction<'_, Postgres>,
    store_id: Uuid,
    product_id: Uuid,
    kind: &str,
    qty_base: i64,
    unit_cost_x100: i64,
    reason: Option<&str>,
    ref_type: Option<&str>,
    ref_id: Option<Uuid>,
    user_id: Option<Uuid>,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO stock_movements (id, store_id, product_id, type, qty_base, unit_cost, reason, ref_type, ref_id, created_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(Uuid::now_v7())
    .bind(store_id)
    .bind(product_id)
    .bind(kind)
    .bind(qty_base)
    .bind(unit_cost_x100)
    .bind(reason)
    .bind(ref_type)
    .bind(ref_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await?;

    // Goods in with a cost: COGS becomes a weighted average.
    if qty_base > 0 && unit_cost_x100 > 0 {
        let (stock, avg): (i64, i64) =
            sqlx::query_as("SELECT stock_cache, avg_cost FROM products WHERE id = $1 FOR UPDATE")
                .bind(product_id)
                .fetch_one(&mut **tx)
                .await?;
        let new_avg = moving_average(stock, avg, qty_base, unit_cost_x100);
        sqlx::query("UPDATE products SET stock_cache = stock_cache + $2, avg_cost = $3, updated_at = now() WHERE id = $1")
            .bind(product_id)
            .bind(qty_base)
            .bind(new_avg)
            .execute(&mut **tx)
            .await?;
    } else {
        sqlx::query("UPDATE products SET stock_cache = stock_cache + $2, updated_at = now() WHERE id = $1")
            .bind(product_id)
            .bind(qty_base)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct PurchaseIn {
    pub id: Option<Uuid>,
    pub product_unit_id: Uuid,
    /// Qty in sales units (example: 2 sacks).
    pub qty: i64,
    /// Total purchase price for the whole qty, in rupiah.
    pub total_cost: i64,
    pub note: Option<String>,
}

/// Simple goods-in (F1). Suppliers and supplier debt follow in F2.
pub async fn purchase(
    State(st): State<AppState>,
    claims: Claims,
    Json(body): Json<PurchaseIn>,
) -> AppResult<Json<Value>> {
    claims.require(&["owner", "gudang"])?;
    if body.qty <= 0 {
        return Err(AppError::bad_request("QTY_INVALID", "Qty harus lebih dari 0"));
    }
    if body.total_cost < 0 {
        return Err(AppError::bad_request("COST_INVALID", "Harga beli tidak boleh negatif"));
    }

    let (product_id, factor): (Uuid, i64) = sqlx::query_as(
        "SELECT p.id, u.factor_to_base FROM product_units u JOIN products p ON p.id = u.product_id
         WHERE u.id = $1 AND p.store_id = $2",
    )
    .bind(body.product_unit_id)
    .bind(claims.store_id)
    .fetch_optional(&st.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Satuan produk tidak ditemukan"))?;

    let qty_base = to_base(body.qty, factor);
    let unit_cost = cost_per_base_x100(body.total_cost, qty_base);

    let mut tx = st.pool.begin().await?;
    post_movement(
        &mut tx, claims.store_id, product_id, "purchase", qty_base, unit_cost,
        body.note.as_deref(), Some("purchase"), body.id, Some(claims.sub),
    )
    .await?;
    let (stock, avg): (i64, i64) =
        sqlx::query_as("SELECT stock_cache, avg_cost FROM products WHERE id = $1")
            .bind(product_id)
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;

    Ok(Json(json!({ "product_id": product_id, "qty_base": qty_base, "stock_cache": stock, "avg_cost": avg })))
}

#[derive(Deserialize)]
pub struct AdjustIn {
    pub id: Option<Uuid>,
    pub product_id: Uuid,
    /// Difference in base units. Positive adds, negative subtracts.
    pub qty_base: i64,
    pub reason: String,
}

pub async fn adjust(
    State(st): State<AppState>,
    claims: Claims,
    Json(body): Json<AdjustIn>,
) -> AppResult<Json<Value>> {
    claims.require(&["owner", "gudang"])?;
    if body.reason.trim().len() < 3 {
        return Err(AppError::bad_request("REASON_REQUIRED", "Alasan penyesuaian wajib diisi"));
    }
    if body.qty_base == 0 {
        return Err(AppError::bad_request("QTY_INVALID", "Selisih tidak boleh 0"));
    }

    let exists: Option<i64> = sqlx::query_scalar("SELECT stock_cache FROM products WHERE id = $1 AND store_id = $2")
        .bind(body.product_id)
        .bind(claims.store_id)
        .fetch_optional(&st.pool)
        .await?;
    let before = exists.ok_or_else(|| AppError::not_found("Produk tidak ditemukan"))?;

    let mut tx = st.pool.begin().await?;
    post_movement(
        &mut tx, claims.store_id, body.product_id, "adjust", body.qty_base, 0,
        Some(&body.reason), Some("adjustment"), body.id, Some(claims.sub),
    )
    .await?;
    crate::routes::audit(
        &mut tx, claims.sub, "adjust", "products", body.product_id,
        Some(json!({ "stock_cache": before })),
        Some(json!({ "qty_base": body.qty_base, "reason": body.reason })),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true, "stock_cache": before + body.qty_base })))
}

#[derive(Deserialize)]
pub struct MovementQuery {
    pub product_id: Uuid,
    pub limit: Option<i64>,
}

/// Stock card. The running balance is computed from movements, not from the cache.
pub async fn movements(
    State(st): State<AppState>,
    claims: Claims,
    Query(q): Query<MovementQuery>,
) -> AppResult<Json<Value>> {
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', m.id, 'type', m.type, 'qty_base', m.qty_base,
           'unit_cost', m.unit_cost, 'reason', m.reason, 'ref_type', m.ref_type, 'ref_id', m.ref_id,
           'by', u.name, 'created_at', m.created_at,
           'running', (SUM(m.qty_base) OVER (ORDER BY m.created_at, m.id))::bigint)
         FROM stock_movements m LEFT JOIN users u ON u.id = m.created_by
         WHERE m.product_id = $1 AND m.store_id = $2
         ORDER BY m.created_at DESC, m.id DESC LIMIT $3",
    )
    .bind(q.product_id)
    .bind(claims.store_id)
    .bind(q.limit.unwrap_or(200).clamp(1, 2000))
    .fetch_all(&st.pool)
    .await?;

    // Compare cache with the sum of movements: a gap means a bug, not real stock.
    let (cache, computed): (i64, i64) = sqlx::query_as(
        "SELECT p.stock_cache, COALESCE((SELECT SUM(qty_base) FROM stock_movements WHERE product_id = p.id),0)::bigint
         FROM products p WHERE p.id = $1",
    )
    .bind(q.product_id)
    .fetch_one(&st.pool)
    .await?;

    Ok(Json(json!({ "movements": rows, "stock_cache": cache, "stock_computed": computed })))
}

pub async fn low_stock(State(st): State<AppState>, claims: Claims) -> AppResult<Json<Vec<Value>>> {
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', id, 'name', name, 'base_unit', base_unit,
           'stock_cache', stock_cache, 'min_stock', min_stock)
         FROM products WHERE store_id = $1 AND is_active AND min_stock > 0 AND stock_cache <= min_stock
         ORDER BY stock_cache - min_stock",
    )
    .bind(claims.store_id)
    .fetch_all(&st.pool)
    .await?;
    Ok(Json(rows))
}
