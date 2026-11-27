use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::Claims;
use crate::error::{AppError, AppResult};
use crate::services::allocate_credit_payment;
use crate::AppState;

/// The credit balance is computed: total credit invoices minus total payments.
/// No balance column is ever updated, so it cannot drift.
pub const CUSTOMER_SELECT: &str = r#"
SELECT jsonb_build_object(
  'id', c.id, 'name', c.name, 'phone_wa', c.phone_wa,
  'price_tier_id', c.price_tier_id, 'tier_name', t.name,
  'credit_limit', c.credit_limit, 'is_active', c.is_active, 'updated_at', c.updated_at,
  'debt', (COALESCE((SELECT SUM(amount) FROM customer_credits  WHERE customer_id = c.id),0)
         - COALESCE((SELECT SUM(amount) FROM credit_payments   WHERE customer_id = c.id),0))::bigint
) FROM customers c LEFT JOIN price_tiers t ON t.id = c.price_tier_id
"#;

#[derive(Deserialize)]
pub struct ListQuery {
    pub q: Option<String>,
    pub with_debt: Option<bool>,
}

pub async fn list(
    State(st): State<AppState>,
    claims: Claims,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Vec<Value>>> {
    let mut sql = format!("{CUSTOMER_SELECT} WHERE c.store_id = $1 AND c.is_active AND ($2 = '' OR c.name ILIKE '%'||$2||'%' OR c.phone_wa ILIKE '%'||$2||'%')");
    if q.with_debt.unwrap_or(false) {
        sql.push_str(
            " AND COALESCE((SELECT SUM(amount) FROM customer_credits WHERE customer_id = c.id),0)
                > COALESCE((SELECT SUM(amount) FROM credit_payments WHERE customer_id = c.id),0)",
        );
    }
    sql.push_str(" ORDER BY c.name");
    let rows = sqlx::query_scalar::<_, Value>(&sql)
        .bind(claims.store_id)
        .bind(q.q.unwrap_or_default())
        .fetch_all(&st.pool)
        .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct CustomerIn {
    pub id: Option<Uuid>,
    pub name: String,
    pub phone_wa: Option<String>,
    pub price_tier_id: Option<Uuid>,
    #[serde(default)]
    pub credit_limit: i64,
    pub is_active: Option<bool>,
}

pub async fn upsert(
    State(st): State<AppState>,
    claims: Claims,
    Json(body): Json<CustomerIn>,
) -> AppResult<Json<Value>> {
    if body.name.trim().is_empty() {
        return Err(AppError::bad_request("NAME_REQUIRED", "Nama pelanggan wajib diisi"));
    }
    let id = body.id.unwrap_or_else(Uuid::now_v7);
    sqlx::query(
        "INSERT INTO customers (id, store_id, name, phone_wa, price_tier_id, credit_limit, is_active)
         VALUES ($1,$2,$3,NULLIF($4,''),$5,$6,$7)
         ON CONFLICT (id) DO UPDATE SET name = $3, phone_wa = NULLIF($4,''), price_tier_id = $5,
           credit_limit = $6, is_active = $7, updated_at = now()",
    )
    .bind(id)
    .bind(claims.store_id)
    .bind(body.name.trim())
    .bind(body.phone_wa.clone().unwrap_or_default())
    .bind(body.price_tier_id)
    .bind(body.credit_limit)
    .bind(body.is_active.unwrap_or(true))
    .execute(&st.pool)
    .await?;

    let doc: Value = sqlx::query_scalar(&format!("{CUSTOMER_SELECT} WHERE c.id = $1"))
        .bind(id)
        .fetch_one(&st.pool)
        .await?;
    Ok(Json(doc))
}

/// Credit detail: unpaid invoices (oldest first) and the payment history.
pub async fn credits(
    State(st): State<AppState>,
    claims: Claims,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let customer: Value = sqlx::query_scalar(&format!("{CUSTOMER_SELECT} WHERE c.id = $1 AND c.store_id = $2"))
        .bind(id)
        .bind(claims.store_id)
        .fetch_optional(&st.pool)
        .await?
        .ok_or_else(|| AppError::not_found("Pelanggan tidak ditemukan"))?;

    let invoices = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', cc.id, 'sale_id', cc.sale_id, 'invoice_no', s.invoice_no,
           'amount', cc.amount, 'due_date', cc.due_date, 'created_at', cc.created_at)
         FROM customer_credits cc JOIN sales s ON s.id = cc.sale_id
         WHERE cc.customer_id = $1 ORDER BY cc.created_at",
    )
    .bind(id)
    .fetch_all(&st.pool)
    .await?;

    let payments = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', cp.id, 'amount', cp.amount, 'method', cp.method,
           'paid_at', cp.paid_at, 'by', u.name, 'note', cp.note)
         FROM credit_payments cp JOIN users u ON u.id = cp.received_by
         WHERE cp.customer_id = $1 ORDER BY cp.paid_at DESC",
    )
    .bind(id)
    .fetch_all(&st.pool)
    .await?;

    // FIFO allocation is recomputed to mark which invoices are now closed.
    let paid_total: i64 = payments.iter().map(|p| p["amount"].as_i64().unwrap_or(0)).sum();
    let outstanding: Vec<(usize, i64)> = invoices
        .iter()
        .enumerate()
        .map(|(i, v)| (i, v["amount"].as_i64().unwrap_or(0)))
        .collect();
    let (alloc, _) = allocate_credit_payment(paid_total, &outstanding);

    let detail: Vec<Value> = invoices
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let covered = alloc.iter().find(|(j, _)| *j == i).map(|(_, a)| *a).unwrap_or(0);
            let amount = v["amount"].as_i64().unwrap_or(0);
            let mut o = v.clone();
            o["paid"] = json!(covered);
            o["remaining"] = json!(amount - covered);
            o
        })
        .collect();

    let debt = customer["debt"].as_i64().unwrap_or(0);
    let wa = wa_reminder(&customer, &detail, debt);

    Ok(Json(json!({ "customer": customer, "invoices": detail, "payments": payments, "wa": wa })))
}

fn wa_reminder(customer: &Value, invoices: &[Value], debt: i64) -> Value {
    let phone = customer["phone_wa"].as_str().unwrap_or("").replace(['-', ' ', '+'], "");
    if phone.is_empty() || debt <= 0 {
        return Value::Null;
    }
    let phone = if phone.starts_with('0') { format!("62{}", &phone[1..]) } else { phone };
    let mut text = format!(
        "Halo {}, berikut rincian kasbon di toko kami:\n",
        customer["name"].as_str().unwrap_or("")
    );
    for inv in invoices.iter().filter(|i| i["remaining"].as_i64().unwrap_or(0) > 0) {
        text.push_str(&format!(
            "- Nota {}: Rp {}\n",
            inv["invoice_no"].as_str().unwrap_or(""),
            crate::routes::sales::rupiah(inv["remaining"].as_i64().unwrap_or(0))
        ));
    }
    text.push_str(&format!("\nTotal: Rp {}\nTerima kasih.", crate::routes::sales::rupiah(debt)));
    json!({ "text": text, "url": format!("https://wa.me/{}?text={}", phone, encode(&text)) })
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "%20".to_string(),
            other => format!("%{:02X}", other),
        })
        .collect()
}

#[derive(Deserialize)]
pub struct CreditPaymentIn {
    pub id: Option<Uuid>,
    pub amount: i64,
    pub method: String,
    pub note: Option<String>,
    pub paid_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// Pay or part-pay a credit. Money goes to the oldest invoices first.
pub async fn pay_credit(
    State(st): State<AppState>,
    claims: Claims,
    Path(id): Path<Uuid>,
    Json(body): Json<CreditPaymentIn>,
) -> AppResult<Json<Value>> {
    if body.amount <= 0 {
        return Err(AppError::bad_request("AMOUNT_INVALID", "Jumlah bayar harus lebih dari 0"));
    }
    if !["cash", "transfer", "qris"].contains(&body.method.as_str()) {
        return Err(AppError::bad_request("METHOD_INVALID", "Metode bayar tidak dikenal"));
    }

    let debt: Option<i64> = sqlx::query_scalar(
        "SELECT (COALESCE((SELECT SUM(amount) FROM customer_credits WHERE customer_id = c.id),0)
               - COALESCE((SELECT SUM(amount) FROM credit_payments  WHERE customer_id = c.id),0))::bigint
         FROM customers c WHERE c.id = $1 AND c.store_id = $2",
    )
    .bind(id)
    .bind(claims.store_id)
    .fetch_optional(&st.pool)
    .await?;
    let debt = debt.ok_or_else(|| AppError::not_found("Pelanggan tidak ditemukan"))?;
    if body.amount > debt {
        return Err(AppError::bad_request(
            "AMOUNT_TOO_BIG",
            format!("Hutang hanya Rp {}", crate::routes::sales::rupiah(debt)),
        ));
    }

    sqlx::query(
        "INSERT INTO credit_payments (id, customer_id, amount, method, paid_at, received_by, note)
         VALUES ($1,$2,$3,$4,COALESCE($5, now()),$6,$7) ON CONFLICT (id) DO NOTHING",
    )
    .bind(body.id.unwrap_or_else(Uuid::now_v7))
    .bind(id)
    .bind(body.amount)
    .bind(&body.method)
    .bind(body.paid_at)
    .bind(claims.sub)
    .bind(&body.note)
    .execute(&st.pool)
    .await?;

    Ok(Json(json!({ "ok": true, "debt": debt - body.amount })))
}
