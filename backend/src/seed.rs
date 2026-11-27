//! Sample data so the app can be tried right away: one store, three users, and
//! products typical of a plastics and baking-supply shop (multi-unit, weighed, expiring).
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::hash_secret;
use crate::error::AppResult;

/// Credentials for the three sample users. Taken from env so a shop exposed to
/// the internet does not use the password written in the README.
fn kredensial() -> [(&'static str, &'static str, &'static str, Option<String>, Option<String>); 3] {
    let owner = std::env::var("SEED_OWNER_PASSWORD").unwrap_or_else(|_| "owner123".into());
    let kasir = std::env::var("SEED_KASIR_PIN").unwrap_or_else(|_| "1234".into());
    let gudang = std::env::var("SEED_GUDANG_PIN").unwrap_or_else(|_| "5678".into());
    [
        ("Isma", "owner", "owner", Some(owner), None),
        ("Mbak Ani", "kasir", "kasir", None, Some(kasir)),
        ("Mas Joko", "gudang", "gudang", None, Some(gudang)),
    ]
}

/// Reset the password and PIN of the three sample users on a database that is
/// already populated. Runs only when `APPLY_SEED_CREDENTIALS=1`, so it never
/// overwrites credentials unasked. Used before exposing the app through a
/// tunnel: change credentials without throwing away data.
async fn setel_kredensial(pool: &PgPool) -> AppResult<()> {
    // Names are set too: a populated database never goes through `run()` again,
    // so without this the sample user names could not be updated without
    // manual SQL.
    for (name, user, _, pass, pin) in kredensial() {
        sqlx::query("UPDATE users SET password_hash = $2, pin_hash = $3, name = $4 WHERE username = $1")
            .bind(user)
            .bind(pass.as_deref().map(hash_secret).transpose()?)
            .bind(pin.as_deref().map(hash_secret).transpose()?)
            .bind(name)
            .execute(pool)
            .await?;
    }
    tracing::warn!("nama dan kredensial pengguna contoh disetel ulang dari env");
    Ok(())
}

pub async fn run(pool: &PgPool) -> AppResult<()> {
    let already: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stores").fetch_one(pool).await?;
    if already > 0 {
        if std::env::var("APPLY_SEED_CREDENTIALS").is_ok_and(|v| v == "1") {
            setel_kredensial(pool).await?;
        }
        return Ok(());
    }
    tracing::info!("database kosong, mengisi data contoh");

    let store = Uuid::now_v7();
    sqlx::query("INSERT INTO stores (id, name, address, phone) VALUES ($1,$2,$3,$4)")
        .bind(store)
        .bind("Toko Berkah Plastik & Bahan Kue")
        .bind("Jl. Pasar Lama No. 12")
        .bind("0812-3456-7890")
        .execute(pool)
        .await?;

    for (name, user, role, pass, pin) in kredensial() {
        sqlx::query(
            "INSERT INTO users (id, store_id, name, username, password_hash, pin_hash, role)
             VALUES ($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(Uuid::now_v7())
        .bind(store)
        .bind(name)
        .bind(user)
        .bind(pass.as_deref().map(hash_secret).transpose()?)
        .bind(pin.as_deref().map(hash_secret).transpose()?)
        .bind(role)
        .execute(pool)
        .await?;
    }
    let owner_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = 'owner'")
        .fetch_one(pool)
        .await?;

    let mut tiers = std::collections::HashMap::new();
    for (name, default) in [("eceran", true), ("grosir", false), ("langganan", false)] {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO price_tiers (id, store_id, name, is_default) VALUES ($1,$2,$3,$4)")
            .bind(id)
            .bind(store)
            .bind(name)
            .bind(default)
            .execute(pool)
            .await?;
        tiers.insert(name, id);
    }

    let mut cats = std::collections::HashMap::new();
    for name in ["Plastik", "Bahan Kue", "Perlengkapan Kue", "Lain-lain"] {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO categories (id, store_id, name) VALUES ($1,$2,$3)")
            .bind(id)
            .bind(store)
            .bind(name)
            .execute(pool)
            .await?;
        cats.insert(name, id);
    }

    // (name, category, base unit, weighed, expiring, min stock,
    //  sales units: (name, factor, barcode, retail/wholesale/regular price),
    //  opening stock in base units + total purchase cost)
    type Unit<'a> = (&'a str, i64, Option<&'a str>, i64, i64, i64);
    let catalog: Vec<(&str, &str, &str, bool, bool, i64, Vec<Unit>, i64, i64)> = vec![
        ("Kresek 28 Hitam", "Plastik", "pcs", false, false, 2000,
         vec![("biji", 1, None, 300, 275, 250),
              ("pack", 50, Some("8991001000011"), 13_000, 12_500, 12_000),
              ("bal", 1000, Some("8991001000028"), 245_000, 240_000, 235_000)],
         5_000, 1_150_000),
        ("Plastik PE 1/4 kg", "Plastik", "pcs", false, false, 1000,
         vec![("biji", 1, None, 150, 130, 120),
              ("pack", 100, Some("8991001000035"), 12_000, 11_500, 11_000)],
         3_000, 300_000),
        ("Mika Bolu 22 cm", "Perlengkapan Kue", "pcs", false, false, 100,
         vec![("biji", 1, Some("8991001000042"), 2_500, 2_300, 2_200),
              ("pack", 25, None, 55_000, 53_000, 52_000)],
         500, 950_000),
        ("Tepung Kunci Biru 1 kg", "Bahan Kue", "gram", false, false, 10_000,
         vec![("bungkus", 1000, Some("8991001000059"), 13_500, 13_000, 12_800),
              ("karung", 25_000, None, 320_000, 315_000, 310_000)],
         75_000, 900_000),
        ("Gula Pasir", "Bahan Kue", "gram", true, false, 20_000,
         vec![("gram", 1, None, 18, 17, 16),
              ("kg", 1000, Some("8991001000066"), 18_000, 17_000, 16_500)],
         50_000, 740_000),
        ("Meses Ceres Curah", "Bahan Kue", "gram", true, false, 5_000,
         vec![("gram", 1, None, 42, 40, 38),
              ("kg", 1000, Some("8991001000073"), 42_000, 40_000, 38_000)],
         20_000, 620_000),
        ("Mentega Blue Band 2 kg", "Bahan Kue", "gram", false, true, 4_000,
         vec![("kaleng", 2000, Some("8991001000080"), 72_000, 70_000, 69_000),
              ("gram", 1, None, 40, 38, 37)],
         20_000, 620_000),
        ("Ragi Instan Fermipan 11 g", "Bahan Kue", "pcs", false, true, 50,
         vec![("sachet", 1, Some("8991001000097"), 5_500, 5_200, 5_000),
              ("box", 24, None, 125_000, 122_000, 120_000)],
         200, 880_000),
        ("Coklat Blok Colatta 1 kg", "Bahan Kue", "gram", true, false, 3_000,
         vec![("gram", 1, None, 58, 55, 53),
              ("kg", 1000, Some("8991001000103"), 58_000, 55_000, 53_000)],
         10_000, 480_000),
        // Five sales units: used to see the Kasir card when a product has many
        // units — the row has to wrap instead of squeezing every box.
        ("Kantong Plastik Bening", "Plastik", "pcs", false, false, 3_000,
         vec![("biji", 1, None, 120, 110, 100),
              ("ikat", 25, None, 2_800, 2_700, 2_600),
              ("pack", 100, Some("8991001000127"), 10_500, 10_000, 9_800),
              ("lusin pack", 1_200, None, 120_000, 118_000, 115_000),
              ("bal", 5_000, Some("8991001000134"), 480_000, 470_000, 465_000)],
         12_000, 1_200_000),
        ("Cup Puding Kecil", "Perlengkapan Kue", "pcs", false, false, 500,
         vec![("biji", 1, None, 400, 370, 350),
              ("pack", 50, Some("8991001000110"), 18_000, 17_000, 16_500)],
         2_000, 600_000),
    ];

    for (name, cat, base_unit, weighed, expiry, min_stock, units, stock, cost) in catalog {
        let pid = Uuid::now_v7();
        // Sample photos live in frontend/static/produk/<sku>.jpg (see tools/gambar-produk.py).
        // A file name must not contain '/', so "1/4" becomes "1-4".
        let sku = name.to_lowercase().replace(' ', "-");
        let image_url = format!("/produk/{}.jpg", sku.replace('/', "-"));
        sqlx::query(
            "INSERT INTO products (id, store_id, category_id, sku, name, base_unit, is_weighed, has_expiry, min_stock, image_url)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
        )
        .bind(pid)
        .bind(store)
        .bind(cats[cat])
        .bind(&sku)
        .bind(name)
        .bind(base_unit)
        .bind(weighed)
        .bind(expiry)
        .bind(min_stock)
        .bind(&image_url)
        .execute(pool)
        .await?;

        for (i, (unit_name, factor, barcode, eceran, grosir, langganan)) in units.iter().enumerate() {
            let uid = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO product_units (id, product_id, unit_name, factor_to_base, barcode, is_default)
                 VALUES ($1,$2,$3,$4,$5,$6)",
            )
            .bind(uid)
            .bind(pid)
            .bind(unit_name)
            .bind(factor)
            .bind(*barcode)
            .bind(i == 0)
            .execute(pool)
            .await?;

            for (tier, price) in [("eceran", eceran), ("grosir", grosir), ("langganan", langganan)] {
                sqlx::query(
                    "INSERT INTO product_prices (id, product_unit_id, price_tier_id, price, min_qty)
                     VALUES ($1,$2,$3,$4,1)",
                )
                .bind(Uuid::now_v7())
                .bind(uid)
                .bind(tiers[tier])
                .bind(*price)
                .execute(pool)
                .await?;
            }
        }

        // Opening stock through a goods-in, so COGS forms from a real buying price.
        let mut tx = pool.begin().await?;
        crate::routes::stock::post_movement(
            &mut tx, store, pid, "purchase", stock,
            crate::services::cost_per_base_x100(cost, stock),
            Some("stok awal"), Some("seed"), None, Some(owner_id),
        )
        .await?;
        tx.commit().await?;
    }

    for (name, phone, tier, limit) in [
        ("Bu Sari (katering)", "081200000001", "langganan", 2_000_000i64),
        ("Toko Jaya", "081200000002", "grosir", 5_000_000),
        ("Mbak Rina (kue rumahan)", "081200000003", "langganan", 1_000_000),
        ("Umum", "", "eceran", 0),
    ] {
        sqlx::query(
            "INSERT INTO customers (id, store_id, name, phone_wa, price_tier_id, credit_limit)
             VALUES ($1,$2,$3,NULLIF($4,''),$5,$6)",
        )
        .bind(Uuid::now_v7())
        .bind(store)
        .bind(name)
        .bind(phone)
        .bind(tiers[tier])
        .bind(limit)
        .execute(pool)
        .await?;
    }

    sqlx::query("INSERT INTO audit_logs (id, user_id, action, entity, entity_id, after) VALUES ($1,$2,'seed','stores',$3,$4)")
        .bind(Uuid::now_v7())
        .bind(owner_id)
        .bind(store)
        .bind(json!({ "note": "data contoh" }))
        .execute(pool)
        .await?;

    tracing::info!("data contoh siap: login owner/owner123, kasir PIN 1234, gudang PIN 5678");
    Ok(())
}
