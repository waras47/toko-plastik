use axum::{
    extract::{Path, State},
    http::HeaderMap,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::auth::Claims;
use crate::error::{AppError, AppResult};
use crate::services::{line_total, to_base};
use crate::AppState;

#[derive(Deserialize, Clone)]
pub struct ItemIn {
    pub id: Option<Uuid>,
    pub product_unit_id: Uuid,
    /// Qty in sales units. Weighed goods: base unit is gram, qty = grams.
    pub qty: i64,
    /// The price is locked on the device when the sale is created (PRD: sync conflict mitigation).
    pub unit_price: i64,
    #[serde(default)]
    pub discount: i64,
}

#[derive(Deserialize, Clone)]
pub struct PaymentIn {
    pub method: String, // cash | transfer | qris | credit
    pub amount: i64,
}

#[derive(Deserialize, Clone)]
pub struct SaleIn {
    /// UUID v7 from the device, so an offline resend never duplicates.
    pub id: Option<Uuid>,
    pub customer_id: Option<Uuid>,
    #[serde(default)]
    pub discount: i64,
    pub items: Vec<ItemIn>,
    pub payments: Vec<PaymentIn>,
    pub device_id: Option<String>,
    pub created_at: Option<chrono::DateTime<chrono::Utc>>,
    pub due_date: Option<chrono::NaiveDate>,
}

pub async fn create(
    State(st): State<AppState>,
    claims: Claims,
    headers: HeaderMap,
    Json(body): Json<SaleIn>,
) -> AppResult<Json<Value>> {
    let key = headers.get("Idempotency-Key").and_then(|v| v.to_str().ok()).map(String::from);
    if let Some(k) = &key {
        if let Some(cached) = sqlx::query_scalar::<_, Value>("SELECT response FROM idempotency_keys WHERE key = $1")
            .bind(k)
            .fetch_optional(&st.pool)
            .await?
        {
            return Ok(Json(cached));
        }
    }

    let mut tx = st.pool.begin().await?;
    let doc = insert_sale(&mut tx, &claims, &body, false).await?;
    if let Some(k) = &key {
        sqlx::query("INSERT INTO idempotency_keys (key, response) VALUES ($1,$2) ON CONFLICT DO NOTHING")
            .bind(k)
            .bind(&doc)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Json(doc))
}

/// Save one sale. A single DB transaction: items, payments, stock movements,
/// and the credit entry all roll back together if anything fails.
/// `from_sync`: offline submissions are not rejected for negative stock; the
/// server is the source of truth and the gap shows up in the stock card.
pub async fn insert_sale(
    tx: &mut Transaction<'_, Postgres>,
    claims: &Claims,
    body: &SaleIn,
    from_sync: bool,
) -> AppResult<Value> {
    if body.items.is_empty() {
        return Err(AppError::bad_request("EMPTY_CART", "Keranjang kosong"));
    }
    let sale_id = body.id.unwrap_or_else(Uuid::now_v7);

    // The same sale sent again (offline resend): return the existing one.
    if let Some(existing) = fetch_doc(&mut *tx, sale_id, claims.store_id).await? {
        return Ok(existing);
    }

    if body.items.iter().any(|i| i.discount > 0) || body.discount > 0 {
        if !claims.is_owner() {
            return Err(AppError::forbidden("Hanya owner yang boleh memberi diskon"));
        }
    }

    let mut subtotal: i64 = 0;
    let mut prepared = Vec::new();

    for item in &body.items {
        if item.qty <= 0 {
            return Err(AppError::bad_request("QTY_INVALID", "Qty harus lebih dari 0"));
        }
        if item.unit_price < 0 {
            return Err(AppError::bad_request("PRICE_INVALID", "Harga tidak boleh negatif"));
        }

        // Lock the product row: stock_cache and avg_cost are read and then written.
        let row: Option<(Uuid, i64, String, i64, i64, bool)> = sqlx::query_as(
            "SELECT p.id, u.factor_to_base, p.name, p.stock_cache, p.avg_cost, p.is_active
             FROM product_units u JOIN products p ON p.id = u.product_id
             WHERE u.id = $1 AND p.store_id = $2 FOR UPDATE OF p",
        )
        .bind(item.product_unit_id)
        .bind(claims.store_id)
        .fetch_optional(&mut **tx)
        .await?;

        let (product_id, factor, name, stock, avg_cost, active) =
            row.ok_or_else(|| AppError::not_found("Satuan produk tidak ditemukan"))?;
        if !active {
            return Err(AppError::bad_request("PRODUCT_INACTIVE", format!("{name} sudah tidak aktif")));
        }

        let qty_base = to_base(item.qty, factor);
        if !from_sync && stock - qty_base < 0 {
            return Err(AppError::bad_request(
                "STOCK_INSUFFICIENT",
                format!("Stok {name} tidak cukup (tersisa {stock})"),
            ));
        }

        subtotal += line_total(item.qty, item.unit_price, item.discount);
        prepared.push((item.clone(), product_id, qty_base, avg_cost));
    }

    let total = (subtotal - body.discount).max(0);
    let paid_total: i64 = body.payments.iter().map(|p| p.amount).sum();
    let credit_total: i64 = body.payments.iter().filter(|p| p.method == "credit").map(|p| p.amount).sum();

    if body.payments.iter().any(|p| p.amount < 0) {
        return Err(AppError::bad_request("PAYMENT_INVALID", "Jumlah bayar tidak boleh negatif"));
    }
    if paid_total < total {
        return Err(AppError::bad_request(
            "PAYMENT_SHORT",
            format!("Pembayaran kurang Rp {}", total - paid_total),
        ));
    }
    if credit_total > 0 && body.customer_id.is_none() {
        return Err(AppError::bad_request("CUSTOMER_REQUIRED", "Kasbon wajib pilih pelanggan"));
    }

    if let (Some(cust), true) = (body.customer_id, credit_total > 0) {
        let (limit, owed): (i64, i64) = sqlx::query_as(
            "SELECT c.credit_limit,
                    (COALESCE((SELECT SUM(amount) FROM customer_credits WHERE customer_id = c.id),0)
                   - COALESCE((SELECT SUM(amount) FROM credit_payments  WHERE customer_id = c.id),0))::bigint
             FROM customers c WHERE c.id = $1 AND c.store_id = $2",
        )
        .bind(cust)
        .bind(claims.store_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| AppError::not_found("Pelanggan tidak ditemukan"))?;

        if limit > 0 && owed + credit_total > limit {
            return Err(AppError::bad_request(
                "CREDIT_LIMIT",
                format!("Batas kasbon terlampaui (sisa Rp {})", (limit - owed).max(0)),
            ));
        }
    }

    let status = if credit_total > 0 { "credit" } else { "paid" };
    let created_at = body.created_at.unwrap_or_else(chrono::Utc::now);
    let invoice_no = next_invoice(&mut *tx, claims.store_id, created_at).await?;

    sqlx::query(
        "INSERT INTO sales (id, store_id, invoice_no, customer_id, cashier_id, subtotal, discount, total, status, device_id, created_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(sale_id)
    .bind(claims.store_id)
    .bind(&invoice_no)
    .bind(body.customer_id)
    .bind(claims.sub)
    .bind(subtotal)
    .bind(body.discount)
    .bind(total)
    .bind(status)
    .bind(&body.device_id)
    .bind(created_at)
    .execute(&mut **tx)
    .await?;

    for (item, product_id, qty_base, avg_cost) in prepared {
        sqlx::query(
            "INSERT INTO sale_items (id, sale_id, product_id, product_unit_id, qty, qty_base, unit_price, cost_at_sale, discount)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(item.id.unwrap_or_else(Uuid::now_v7))
        .bind(sale_id)
        .bind(product_id)
        .bind(item.product_unit_id)
        .bind(item.qty)
        .bind(qty_base)
        .bind(item.unit_price)
        .bind(avg_cost)
        .bind(item.discount)
        .execute(&mut **tx)
        .await?;

        crate::routes::stock::post_movement(
            &mut *tx, claims.store_id, product_id, "sale", -qty_base, avg_cost,
            None, Some("sale"), Some(sale_id), Some(claims.sub),
        )
        .await?;
    }

    for p in &body.payments {
        if !["cash", "transfer", "qris", "credit"].contains(&p.method.as_str()) {
            return Err(AppError::bad_request("METHOD_INVALID", format!("Metode {} tidak dikenal", p.method)));
        }
        sqlx::query("INSERT INTO payments (id, sale_id, method, amount) VALUES ($1,$2,$3,$4)")
            .bind(Uuid::now_v7())
            .bind(sale_id)
            .bind(&p.method)
            .bind(p.amount)
            .execute(&mut **tx)
            .await?;
    }

    if credit_total > 0 {
        sqlx::query(
            "INSERT INTO customer_credits (id, customer_id, sale_id, amount, due_date, created_at)
             VALUES ($1,$2,$3,$4,$5,$6)",
        )
        .bind(Uuid::now_v7())
        .bind(body.customer_id)
        .bind(sale_id)
        .bind(credit_total)
        .bind(body.due_date)
        .bind(created_at)
        .execute(&mut **tx)
        .await?;
    }

    Ok(fetch_doc(&mut *tx, sale_id, claims.store_id)
        .await?
        .ok_or_else(|| AppError::not_found("Transaksi gagal dibaca"))?)
}

/// Invoice number per store per day: 20261124-0001.
/// ponytail: advisory lock per store+day, enough for one store with a few cashiers.
async fn next_invoice(
    tx: &mut Transaction<'_, Postgres>,
    store_id: Uuid,
    at: chrono::DateTime<chrono::Utc>,
) -> AppResult<String> {
    let day = at.with_timezone(&chrono::FixedOffset::east_opt(7 * 3600).unwrap()).format("%Y%m%d").to_string();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("{store_id}-{day}"))
        .execute(&mut **tx)
        .await?;
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sales WHERE store_id = $1 AND invoice_no LIKE $2",
    )
    .bind(store_id)
    .bind(format!("{day}-%"))
    .fetch_one(&mut **tx)
    .await?;
    Ok(format!("{day}-{:04}", n + 1))
}

const SALE_SELECT: &str = r#"
SELECT jsonb_build_object(
  'id', s.id, 'invoice_no', s.invoice_no, 'total', s.total, 'subtotal', s.subtotal,
  'discount', s.discount, 'status', s.status, 'created_at', s.created_at,
  'void_reason', s.void_reason,
  'cashier_name', cu.name,
  'customer', CASE WHEN c.id IS NULL THEN NULL ELSE
    jsonb_build_object('id', c.id, 'name', c.name, 'phone_wa', c.phone_wa) END,
  'items', COALESCE((SELECT jsonb_agg(jsonb_build_object(
      'id', si.id, 'product_id', si.product_id, 'product_unit_id', si.product_unit_id,
      'name', p.name, 'unit_name', u.unit_name, 'qty', si.qty, 'qty_base', si.qty_base,
      'unit_price', si.unit_price, 'discount', si.discount, 'cost_at_sale', si.cost_at_sale))
    FROM sale_items si JOIN products p ON p.id = si.product_id
    JOIN product_units u ON u.id = si.product_unit_id WHERE si.sale_id = s.id), '[]'::jsonb),
  'payments', COALESCE((SELECT jsonb_agg(jsonb_build_object('method', pm.method, 'amount', pm.amount))
    FROM payments pm WHERE pm.sale_id = s.id), '[]'::jsonb)
) FROM sales s
LEFT JOIN customers c ON c.id = s.customer_id
JOIN users cu ON cu.id = s.cashier_id
"#;

async fn fetch_doc(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    store_id: Uuid,
) -> AppResult<Option<Value>> {
    Ok(sqlx::query_scalar(&format!("{SALE_SELECT} WHERE s.id = $1 AND s.store_id = $2"))
        .bind(id)
        .bind(store_id)
        .fetch_optional(&mut **tx)
        .await?)
}

#[derive(Deserialize)]
pub struct SaleListQuery {
    pub date: Option<chrono::NaiveDate>,
    pub customer_id: Option<Uuid>,
    pub limit: Option<i64>,
}

pub async fn list(
    State(st): State<AppState>,
    claims: Claims,
    axum::extract::Query(q): axum::extract::Query<SaleListQuery>,
) -> AppResult<Json<Vec<Value>>> {
    let rows = sqlx::query_scalar::<_, Value>(&format!(
        "{SALE_SELECT} WHERE s.store_id = $1
           AND ($2::date IS NULL OR (s.created_at AT TIME ZONE 'Asia/Jakarta')::date = $2)
           AND ($3::uuid IS NULL OR s.customer_id = $3)
         ORDER BY s.created_at DESC LIMIT $4"
    ))
    .bind(claims.store_id)
    .bind(q.date)
    .bind(q.customer_id)
    .bind(q.limit.unwrap_or(100).clamp(1, 1000))
    .fetch_all(&st.pool)
    .await?;
    Ok(Json(rows))
}

pub async fn receipt(
    State(st): State<AppState>,
    claims: Claims,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let doc: Value = sqlx::query_scalar(&format!("{SALE_SELECT} WHERE s.id = $1 AND s.store_id = $2"))
        .bind(id)
        .bind(claims.store_id)
        .fetch_optional(&st.pool)
        .await?
        .ok_or_else(|| AppError::not_found("Transaksi tidak ditemukan"))?;

    let store: (String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT name, address, phone FROM stores WHERE id = $1")
            .bind(claims.store_id)
            .fetch_one(&st.pool)
            .await?;

    let text = render_receipt(&store, &doc);
    let phone = doc["customer"]["phone_wa"].as_str().unwrap_or("").replace(['-', ' ', '+'], "");
    let wa_phone = if phone.starts_with('0') { format!("62{}", &phone[1..]) } else { phone };

    Ok(Json(json!({
        "sale": doc,
        "text": text,
        "wa_url": if wa_phone.is_empty() { Value::Null } else {
            json!(format!("https://wa.me/{}?text={}", wa_phone, urlencode(&text)))
        }
    })))
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "%20".to_string(),
            other => format!("%{:02X}", other),
        })
        .collect()
}

/// A 32-column receipt for a 58 mm thermal printer, reused as the WhatsApp note text.
fn render_receipt(store: &(String, Option<String>, Option<String>), s: &Value) -> String {
    const W: usize = 32;
    let mut out = String::new();
    let center = |t: &str| format!("{:^W$}\n", t);
    out.push_str(&center(&store.0));
    if let Some(a) = &store.1 {
        out.push_str(&center(a));
    }
    if let Some(p) = &store.2 {
        out.push_str(&center(p));
    }
    out.push_str(&"-".repeat(W));
    out.push('\n');
    out.push_str(&format!("No : {}\n", s["invoice_no"].as_str().unwrap_or("")));
    out.push_str(&format!("Kasir: {}\n", s["cashier_name"].as_str().unwrap_or("")));
    if let Some(c) = s["customer"]["name"].as_str() {
        out.push_str(&format!("Plgn : {c}\n"));
    }
    out.push_str(&"-".repeat(W));
    out.push('\n');

    for it in s["items"].as_array().cloned().unwrap_or_default() {
        let qty = it["qty"].as_i64().unwrap_or(0);
        let price = it["unit_price"].as_i64().unwrap_or(0);
        let disc = it["discount"].as_i64().unwrap_or(0);
        out.push_str(&format!("{}\n", it["name"].as_str().unwrap_or("")));
        let left = format!("  {} {} x {}", qty, it["unit_name"].as_str().unwrap_or(""), rupiah(price));
        let right = rupiah(qty * price - disc);
        out.push_str(&pad(&left, &right, W));
        if disc > 0 {
            out.push_str(&pad("  diskon", &format!("-{}", rupiah(disc)), W));
        }
    }
    out.push_str(&"-".repeat(W));
    out.push('\n');
    out.push_str(&pad("SUBTOTAL", &rupiah(s["subtotal"].as_i64().unwrap_or(0)), W));
    let d = s["discount"].as_i64().unwrap_or(0);
    if d > 0 {
        out.push_str(&pad("DISKON", &format!("-{}", rupiah(d)), W));
    }
    out.push_str(&pad("TOTAL", &rupiah(s["total"].as_i64().unwrap_or(0)), W));
    for p in s["payments"].as_array().cloned().unwrap_or_default() {
        let label = match p["method"].as_str().unwrap_or("") {
            "cash" => "Tunai",
            "transfer" => "Transfer",
            "qris" => "QRIS",
            "credit" => "Kasbon",
            o => o,
        };
        out.push_str(&pad(label, &rupiah(p["amount"].as_i64().unwrap_or(0)), W));
    }
    let bayar: i64 = s["payments"].as_array().map(|a| {
        a.iter().filter(|p| p["method"] != "credit").map(|p| p["amount"].as_i64().unwrap_or(0)).sum()
    }).unwrap_or(0);
    let tagihan = s["total"].as_i64().unwrap_or(0)
        - s["payments"].as_array().map(|a| {
            a.iter().filter(|p| p["method"] == "credit").map(|p| p["amount"].as_i64().unwrap_or(0)).sum::<i64>()
        }).unwrap_or(0);
    if bayar > tagihan {
        out.push_str(&pad("KEMBALI", &rupiah(bayar - tagihan), W));
    }
    out.push_str(&"-".repeat(W));
    out.push('\n');
    out.push_str(&center("Terima kasih"));
    out
}

fn pad(left: &str, right: &str, w: usize) -> String {
    let space = w.saturating_sub(left.chars().count() + right.chars().count());
    format!("{left}{}{right}\n", " ".repeat(space.max(1)))
}

pub fn rupiah(v: i64) -> String {
    let neg = v < 0;
    let digits: Vec<char> = v.abs().to_string().chars().collect();
    let mut out = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(*c);
    }
    format!("{}{}", if neg { "-" } else { "" }, out)
}

#[derive(Deserialize)]
pub struct VoidReq {
    pub reason: String,
}

/// Void a sale: owner only, a reason is required, and stock returns through a
/// new movement (not by deleting rows) so the stock card stays honest.
pub async fn void(
    State(st): State<AppState>,
    claims: Claims,
    Path(id): Path<Uuid>,
    Json(req): Json<VoidReq>,
) -> AppResult<Json<Value>> {
    claims.require(&["owner"])?;
    if req.reason.trim().len() < 3 {
        return Err(AppError::bad_request("REASON_REQUIRED", "Alasan pembatalan wajib diisi"));
    }

    let mut tx = st.pool.begin().await?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM sales WHERE id = $1 AND store_id = $2 FOR UPDATE")
            .bind(id)
            .bind(claims.store_id)
            .fetch_optional(&mut *tx)
            .await?;
    match status.as_deref() {
        None => return Err(AppError::not_found("Transaksi tidak ditemukan")),
        Some("void") => return Err(AppError::bad_request("ALREADY_VOID", "Transaksi sudah dibatalkan")),
        _ => {}
    }

    let items: Vec<(Uuid, i64, i64)> =
        sqlx::query_as("SELECT product_id, qty_base, cost_at_sale FROM sale_items WHERE sale_id = $1")
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
    for (product_id, qty_base, cost) in items {
        crate::routes::stock::post_movement(
            &mut tx, claims.store_id, product_id, "void", qty_base, cost,
            Some(&req.reason), Some("sale_void"), Some(id), Some(claims.sub),
        )
        .await?;
    }

    // The credit entry from this sale is written off too.
    sqlx::query("DELETE FROM customer_credits WHERE sale_id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query("UPDATE sales SET status = 'void', void_reason = $2 WHERE id = $1")
        .bind(id)
        .bind(&req.reason)
        .execute(&mut *tx)
        .await?;

    crate::routes::audit(
        &mut tx, claims.sub, "void", "sales", id, None,
        Some(json!({ "reason": req.reason })),
    )
    .await?;
    let doc = fetch_doc(&mut tx, id, claims.store_id).await?;
    tx.commit().await?;
    Ok(Json(doc.unwrap_or(Value::Null)))
}

#[cfg(test)]
mod tests {
    use super::rupiah;

    #[test]
    fn format_rupiah_pakai_titik_ribuan() {
        assert_eq!(rupiah(12_500), "12.500");
        assert_eq!(rupiah(1_000_000), "1.000.000");
        assert_eq!(rupiah(0), "0");
        assert_eq!(rupiah(-2_500), "-2.500");
    }
}
