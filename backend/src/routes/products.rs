use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::Claims;
use crate::error::{AppError, AppResult};
use crate::AppState;

/// One whole product with its sales units and per-tier prices, assembled in SQL
/// so a client (and the offline cache) needs only one request.
pub const PRODUCT_SELECT: &str = r#"
SELECT jsonb_build_object(
  'id', p.id, 'sku', p.sku, 'name', p.name, 'base_unit', p.base_unit,
  'is_weighed', p.is_weighed, 'has_expiry', p.has_expiry,
  'min_stock', p.min_stock, 'avg_cost', p.avg_cost, 'stock_cache', p.stock_cache,
  'is_active', p.is_active, 'category_id', p.category_id, 'image_url', p.image_url,
  'category_name', c.name, 'updated_at', p.updated_at,
  'units', COALESCE((
    SELECT jsonb_agg(jsonb_build_object(
      'id', u.id, 'unit_name', u.unit_name, 'factor_to_base', u.factor_to_base,
      'barcode', u.barcode, 'is_default', u.is_default,
      'prices', COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
          'id', pp.id, 'price_tier_id', pp.price_tier_id, 'tier_name', t.name,
          'price', pp.price, 'min_qty', pp.min_qty) ORDER BY t.name, pp.min_qty)
        FROM product_prices pp JOIN price_tiers t ON t.id = pp.price_tier_id
        WHERE pp.product_unit_id = u.id), '[]'::jsonb)
    ) ORDER BY u.factor_to_base)
    FROM product_units u WHERE u.product_id = p.id), '[]'::jsonb)
) AS doc
FROM products p LEFT JOIN categories c ON c.id = p.category_id
"#;

#[derive(Deserialize)]
pub struct ListQuery {
    pub q: Option<String>,
    pub limit: Option<i64>,
    pub include_inactive: Option<bool>,
}

pub async fn list(
    State(st): State<AppState>,
    claims: Claims,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Vec<Value>>> {
    // Token-AND search: "kres 28 htm" matches "Kresek 28 Hitam".
    let terms: Vec<String> = q
        .q
        .unwrap_or_default()
        .split_whitespace()
        .map(|t| format!("%{t}%"))
        .collect();

    let mut sql = format!("{PRODUCT_SELECT} WHERE p.store_id = $1");
    if !q.include_inactive.unwrap_or(false) {
        sql.push_str(" AND p.is_active");
    }
    for i in 0..terms.len() {
        sql.push_str(&format!(
            " AND (p.name ILIKE ${n} OR p.sku ILIKE ${n})",
            n = i + 2
        ));
    }
    sql.push_str(&format!(" ORDER BY p.name LIMIT ${}", terms.len() + 2));

    let mut query = sqlx::query_scalar::<_, Value>(&sql).bind(claims.store_id);
    for t in &terms {
        query = query.bind(t);
    }
    let rows = query
        .bind(q.limit.unwrap_or(200).clamp(1, 10_000))
        .fetch_all(&st.pool)
        .await?;
    Ok(Json(rows))
}

pub async fn get_one(
    State(st): State<AppState>,
    claims: Claims,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let doc: Value = sqlx::query_scalar(&format!("{PRODUCT_SELECT} WHERE p.id = $1 AND p.store_id = $2"))
        .bind(id)
        .bind(claims.store_id)
        .fetch_optional(&st.pool)
        .await?
        .ok_or_else(|| AppError::not_found("Produk tidak ditemukan"))?;
    Ok(Json(doc))
}

#[derive(Deserialize)]
pub struct LookupQuery {
    pub barcode: String,
}

pub async fn lookup(
    State(st): State<AppState>,
    claims: Claims,
    Query(q): Query<LookupQuery>,
) -> AppResult<Json<Value>> {
    let doc: Value = sqlx::query_scalar(&format!(
        "{PRODUCT_SELECT} WHERE p.store_id = $1 AND EXISTS \
         (SELECT 1 FROM product_units u WHERE u.product_id = p.id AND u.barcode = $2)"
    ))
    .bind(claims.store_id)
    .bind(&q.barcode)
    .fetch_optional(&st.pool)
    .await?
    .ok_or_else(|| AppError::not_found(format!("Barcode {} tidak dikenal", q.barcode)))?;
    Ok(Json(doc))
}

#[derive(Deserialize)]
pub struct PriceIn {
    pub price_tier_id: Uuid,
    pub price: i64,
    #[serde(default = "one")]
    pub min_qty: i64,
}
fn one() -> i64 {
    1
}

#[derive(Deserialize)]
pub struct UnitIn {
    pub id: Option<Uuid>,
    pub unit_name: String,
    pub factor_to_base: i64,
    pub barcode: Option<String>,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub prices: Vec<PriceIn>,
}

#[derive(Deserialize)]
pub struct ProductIn {
    pub id: Option<Uuid>,
    pub name: String,
    pub sku: Option<String>,
    pub category_id: Option<Uuid>,
    pub base_unit: String,
    #[serde(default)]
    pub is_weighed: bool,
    #[serde(default)]
    pub has_expiry: bool,
    #[serde(default)]
    pub min_stock: i64,
    #[serde(default)]
    pub is_active: Option<bool>,
    /// Photo URL: a local file "/produk/x.jpg" or a full address from the internet.
    pub image_url: Option<String>,
    pub units: Vec<UnitIn>,
}

/// Save a product together with its units and prices in one DB transaction.
/// Used for both create and update (upsert on the id sent by the client).
pub async fn upsert(
    State(st): State<AppState>,
    claims: Claims,
    Json(body): Json<ProductIn>,
) -> AppResult<Json<Value>> {
    claims.require(&["owner", "gudang"])?;
    if body.units.is_empty() {
        return Err(AppError::bad_request("UNIT_REQUIRED", "Produk butuh minimal satu satuan jual"));
    }
    if body.units.iter().any(|u| u.factor_to_base <= 0) {
        return Err(AppError::bad_request("FACTOR_INVALID", "Faktor konversi harus lebih dari 0"));
    }
    let product_id = body.id.unwrap_or_else(Uuid::now_v7);

    let mut tx = st.pool.begin().await?;

    sqlx::query(
        "INSERT INTO products (id, store_id, category_id, sku, name, base_unit, is_weighed, has_expiry, min_stock, is_active, image_url)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,COALESCE($10, true),$11)
         ON CONFLICT (id) DO UPDATE SET category_id = $3, sku = $4, name = $5, base_unit = $6,
           is_weighed = $7, has_expiry = $8, min_stock = $9,
           is_active = COALESCE($10, products.is_active), image_url = $11,
           updated_at = now()",
    )
    .bind(product_id)
    .bind(claims.store_id)
    .bind(body.category_id)
    .bind(&body.sku)
    .bind(&body.name)
    .bind(&body.base_unit)
    .bind(body.is_weighed)
    .bind(body.has_expiry)
    .bind(body.min_stock)
    .bind(body.is_active)
    .bind(&body.image_url)
    .execute(&mut *tx)
    .await?;

    let mut kept: Vec<Uuid> = Vec::new();
    for u in &body.units {
        let unit_id = u.id.unwrap_or_else(Uuid::now_v7);
        kept.push(unit_id);
        sqlx::query(
            "INSERT INTO product_units (id, product_id, unit_name, factor_to_base, barcode, is_default)
             VALUES ($1,$2,$3,$4,NULLIF($5,''),$6)
             ON CONFLICT (id) DO UPDATE SET unit_name = $3, factor_to_base = $4,
               barcode = NULLIF($5,''), is_default = $6",
        )
        .bind(unit_id)
        .bind(product_id)
        .bind(&u.unit_name)
        .bind(u.factor_to_base)
        .bind(u.barcode.clone().unwrap_or_default())
        .bind(u.is_default)
        .execute(&mut *tx)
        .await?;

        for p in &u.prices {
            // The old price goes to price_history: the PRD wants a trail of who changed what.
            let old: Option<(Uuid, i64)> = sqlx::query_as(
                "SELECT id, price FROM product_prices
                 WHERE product_unit_id = $1 AND price_tier_id = $2 AND min_qty = $3",
            )
            .bind(unit_id)
            .bind(p.price_tier_id)
            .bind(p.min_qty)
            .fetch_optional(&mut *tx)
            .await?;

            match old {
                Some((price_id, old_price)) if old_price != p.price => {
                    claims.require(&["owner"])?;
                    sqlx::query("UPDATE product_prices SET price = $2 WHERE id = $1")
                        .bind(price_id)
                        .bind(p.price)
                        .execute(&mut *tx)
                        .await?;
                    sqlx::query(
                        "INSERT INTO price_history (id, product_price_id, old_price, new_price, changed_by)
                         VALUES ($1,$2,$3,$4,$5)",
                    )
                    .bind(Uuid::now_v7())
                    .bind(price_id)
                    .bind(old_price)
                    .bind(p.price)
                    .bind(claims.sub)
                    .execute(&mut *tx)
                    .await?;
                }
                Some(_) => {}
                None => {
                    sqlx::query(
                        "INSERT INTO product_prices (id, product_unit_id, price_tier_id, price, min_qty)
                         VALUES ($1,$2,$3,$4,$5)",
                    )
                    .bind(Uuid::now_v7())
                    .bind(unit_id)
                    .bind(p.price_tier_id)
                    .bind(p.price)
                    .bind(p.min_qty)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
    }

    // Units dropped from the form are deleted, unless already used in a sale.
    sqlx::query(
        "DELETE FROM product_units u WHERE u.product_id = $1 AND u.id <> ALL($2)
           AND NOT EXISTS (SELECT 1 FROM sale_items s WHERE s.product_unit_id = u.id)",
    )
    .bind(product_id)
    .bind(&kept)
    .execute(&mut *tx)
    .await?;

    crate::routes::audit(&mut tx, claims.sub, "upsert", "products", product_id, None, None).await?;
    tx.commit().await?;

    get_one(State(st), claims, Path(product_id)).await
}

/// Delete a product. A product that has ever moved — sold, or received through
/// goods-in — is referenced by `sale_items` and `stock_movements`, so its row
/// must not disappear: it is deactivated instead, keeping history and reports
/// intact. A product never used (a typo, an experiment) is deleted for real.
pub async fn remove(
    State(st): State<AppState>,
    claims: Claims,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    claims.require(&["owner"])?;
    let mut tx = st.pool.begin().await?;

    let dipakai: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sale_items WHERE product_id = $1)
             OR EXISTS (SELECT 1 FROM stock_movements WHERE product_id = $1)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;

    // store_id is filtered too: a token from another store must not touch this product.
    let kena = sqlx::query(if dipakai {
        "UPDATE products SET is_active = false, updated_at = now() WHERE id = $1 AND store_id = $2"
    } else {
        "DELETE FROM products WHERE id = $1 AND store_id = $2"
    })
    .bind(id)
    .bind(claims.store_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    if kena == 0 {
        return Err(AppError::not_found("Produk tidak ditemukan"));
    }

    let action = if dipakai { "deactivate" } else { "delete" };
    crate::routes::audit(&mut tx, claims.sub, action, "products", id, None, None).await?;
    tx.commit().await?;

    Ok(Json(json!({ "id": id, "mode": if dipakai { "nonaktif" } else { "hapus" } })))
}

/// Bring an archived product back.
pub async fn restore(
    State(st): State<AppState>,
    claims: Claims,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    claims.require(&["owner"])?;
    let mut tx = st.pool.begin().await?;

    let kena = sqlx::query(
        "UPDATE products SET is_active = true, updated_at = now() WHERE id = $1 AND store_id = $2",
    )
    .bind(id)
    .bind(claims.store_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    if kena == 0 {
        return Err(AppError::not_found("Produk tidak ditemukan"));
    }

    crate::routes::audit(&mut tx, claims.sub, "activate", "products", id, None, None).await?;
    tx.commit().await?;

    get_one(State(st), claims, Path(id)).await
}

pub async fn categories(State(st): State<AppState>, claims: Claims) -> AppResult<Json<Vec<Value>>> {
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', id, 'name', name) FROM categories WHERE store_id = $1 ORDER BY name",
    )
    .bind(claims.store_id)
    .fetch_all(&st.pool)
    .await?;
    Ok(Json(rows))
}

pub async fn price_tiers(State(st): State<AppState>, claims: Claims) -> AppResult<Json<Vec<Value>>> {
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', id, 'name', name, 'is_default', is_default)
         FROM price_tiers WHERE store_id = $1 ORDER BY is_default DESC, name",
    )
    .bind(claims.store_id)
    .fetch_all(&st.pool)
    .await?;
    Ok(Json(rows))
}
