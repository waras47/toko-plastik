use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::Claims;
use crate::error::AppResult;
use crate::AppState;

#[derive(Deserialize)]
pub struct DailyQuery {
    pub date: Option<chrono::NaiveDate>,
}

/// Daily report F1: turnover, transaction count, cash in per method, credit,
/// plus gross profit (possible because cost_at_sale is stored at sale time).
/// The day is computed in the Asia/Jakarta zone.
pub async fn daily(
    State(st): State<AppState>,
    claims: Claims,
    Query(q): Query<DailyQuery>,
) -> AppResult<Json<Value>> {
    let date = q.date.unwrap_or_else(|| {
        chrono::Utc::now()
            .with_timezone(&chrono::FixedOffset::east_opt(7 * 3600).unwrap())
            .date_naive()
    });

    let (tx_count, omzet, diskon): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(total),0)::bigint, COALESCE(SUM(discount),0)::bigint FROM sales
         WHERE store_id = $1 AND status <> 'void'
           AND (created_at AT TIME ZONE 'Asia/Jakarta')::date = $2",
    )
    .bind(claims.store_id)
    .bind(date)
    .fetch_one(&st.pool)
    .await?;

    let by_method = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('method', pm.method, 'amount', SUM(pm.amount)::bigint)
         FROM payments pm JOIN sales s ON s.id = pm.sale_id
         WHERE s.store_id = $1 AND s.status <> 'void'
           AND (s.created_at AT TIME ZONE 'Asia/Jakarta')::date = $2
         GROUP BY pm.method ORDER BY pm.method",
    )
    .bind(claims.store_id)
    .bind(date)
    .fetch_all(&st.pool)
    .await?;

    // Gross profit = (selling price - item discount) - COGS at sale. COGS is stored x100.
    let laba: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(si.qty * si.unit_price - si.discount - (si.qty_base * si.cost_at_sale) / 100),0)::bigint
         FROM sale_items si JOIN sales s ON s.id = si.sale_id
         WHERE s.store_id = $1 AND s.status <> 'void'
           AND (s.created_at AT TIME ZONE 'Asia/Jakarta')::date = $2",
    )
    .bind(claims.store_id)
    .bind(date)
    .fetch_one(&st.pool)
    .await?;

    let kasbon_baru: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(cc.amount),0)::bigint FROM customer_credits cc JOIN sales s ON s.id = cc.sale_id
         WHERE s.store_id = $1 AND (cc.created_at AT TIME ZONE 'Asia/Jakarta')::date = $2",
    )
    .bind(claims.store_id)
    .bind(date)
    .fetch_one(&st.pool)
    .await?;

    let kasbon_dibayar: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(cp.amount),0)::bigint FROM credit_payments cp JOIN customers c ON c.id = cp.customer_id
         WHERE c.store_id = $1 AND (cp.paid_at AT TIME ZONE 'Asia/Jakarta')::date = $2",
    )
    .bind(claims.store_id)
    .bind(date)
    .fetch_one(&st.pool)
    .await?;

    let kasbon_total: i64 = sqlx::query_scalar(
        "SELECT (COALESCE((SELECT SUM(cc.amount) FROM customer_credits cc
                           JOIN customers c ON c.id = cc.customer_id WHERE c.store_id = $1),0)
               - COALESCE((SELECT SUM(cp.amount) FROM credit_payments cp
                           JOIN customers c ON c.id = cp.customer_id WHERE c.store_id = $1),0))::bigint",
    )
    .bind(claims.store_id)
    .fetch_one(&st.pool)
    .await?;

    let terlaris = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('name', p.name, 'qty_base', SUM(si.qty_base)::bigint,
           'base_unit', p.base_unit, 'omzet', SUM(si.qty * si.unit_price - si.discount)::bigint)
         FROM sale_items si JOIN sales s ON s.id = si.sale_id JOIN products p ON p.id = si.product_id
         WHERE s.store_id = $1 AND s.status <> 'void'
           AND (s.created_at AT TIME ZONE 'Asia/Jakarta')::date = $2
         GROUP BY p.id, p.name, p.base_unit ORDER BY SUM(si.qty * si.unit_price - si.discount) DESC LIMIT 10",
    )
    .bind(claims.store_id)
    .bind(date)
    .fetch_all(&st.pool)
    .await?;

    let void_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sales WHERE store_id = $1 AND status = 'void'
           AND (created_at AT TIME ZONE 'Asia/Jakarta')::date = $2",
    )
    .bind(claims.store_id)
    .bind(date)
    .fetch_one(&st.pool)
    .await?;

    Ok(Json(json!({
        "date": date,
        "transaksi": tx_count,
        "omzet": omzet,
        "diskon": diskon,
        "laba_kotor": laba,
        "per_metode": by_method,
        "kasbon_baru": kasbon_baru,
        "kasbon_dibayar": kasbon_dibayar,
        "kasbon_total": kasbon_total,
        "terlaris": terlaris,
        "dibatalkan": void_count
    })))
}
