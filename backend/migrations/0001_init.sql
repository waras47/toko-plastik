-- Fase 1: master produk, multi-satuan, harga bertingkat, kasir, stok, kasbon.
-- Uang disimpan BIGINT rupiah. avg_cost & unit_cost BIGINT rupiah x100 (presisi per gram).
-- Stok BIGINT dalam satuan dasar. Tidak ada FLOAT untuk uang atau stok.

CREATE TABLE stores (
  id      UUID PRIMARY KEY,
  name    TEXT NOT NULL,
  address TEXT,
  phone   TEXT
);

CREATE TABLE users (
  id            UUID PRIMARY KEY,
  store_id      UUID NOT NULL REFERENCES stores(id),
  name          TEXT NOT NULL,
  username      TEXT NOT NULL UNIQUE,
  password_hash TEXT,
  pin_hash      TEXT,
  role          TEXT NOT NULL CHECK (role IN ('owner','kasir','gudang')),
  is_active     BOOLEAN NOT NULL DEFAULT true
);

CREATE TABLE categories (
  id       UUID PRIMARY KEY,
  store_id UUID NOT NULL REFERENCES stores(id),
  name     TEXT NOT NULL
);

CREATE TABLE products (
  id          UUID PRIMARY KEY,
  store_id    UUID NOT NULL REFERENCES stores(id),
  category_id UUID REFERENCES categories(id),
  sku         TEXT,
  name        TEXT NOT NULL,
  base_unit   TEXT NOT NULL,                     -- 'pcs' | 'gram' | 'ml'
  is_weighed  BOOLEAN NOT NULL DEFAULT false,
  has_expiry  BOOLEAN NOT NULL DEFAULT false,
  min_stock   BIGINT  NOT NULL DEFAULT 0,
  avg_cost    BIGINT  NOT NULL DEFAULT 0,        -- rupiah per satuan dasar x100
  stock_cache BIGINT  NOT NULL DEFAULT 0,        -- cache; sumber benar = stock_movements
  is_active   BOOLEAN NOT NULL DEFAULT true,
  updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX ON products (store_id, is_active);
CREATE INDEX ON products (store_id, name);

CREATE TABLE product_units (
  id             UUID PRIMARY KEY,
  product_id     UUID NOT NULL REFERENCES products(id) ON DELETE CASCADE,
  unit_name      TEXT   NOT NULL,                -- 'biji' | 'pack' | 'bal' | 'gram'
  factor_to_base BIGINT NOT NULL CHECK (factor_to_base > 0),
  barcode        TEXT UNIQUE,
  is_default     BOOLEAN NOT NULL DEFAULT false
);
CREATE INDEX ON product_units (product_id);

CREATE TABLE price_tiers (
  id       UUID PRIMARY KEY,
  store_id UUID NOT NULL REFERENCES stores(id),
  name     TEXT NOT NULL,                        -- eceran | grosir | langganan
  is_default BOOLEAN NOT NULL DEFAULT false
);

CREATE TABLE product_prices (
  id              UUID PRIMARY KEY,
  product_unit_id UUID NOT NULL REFERENCES product_units(id) ON DELETE CASCADE,
  price_tier_id   UUID NOT NULL REFERENCES price_tiers(id),
  price           BIGINT NOT NULL,               -- rupiah per 1 satuan jual
  min_qty         BIGINT NOT NULL DEFAULT 1,
  UNIQUE (product_unit_id, price_tier_id, min_qty)
);

CREATE TABLE price_history (
  id               UUID PRIMARY KEY,
  product_price_id UUID NOT NULL,
  old_price        BIGINT NOT NULL,
  new_price        BIGINT NOT NULL,
  changed_by       UUID NOT NULL REFERENCES users(id),
  changed_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE customers (
  id            UUID PRIMARY KEY,
  store_id      UUID NOT NULL REFERENCES stores(id),
  name          TEXT NOT NULL,
  phone_wa      TEXT,
  price_tier_id UUID REFERENCES price_tiers(id),
  credit_limit  BIGINT NOT NULL DEFAULT 0,       -- 0 = tanpa batas
  is_active     BOOLEAN NOT NULL DEFAULT true,
  updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE sales (
  id          UUID PRIMARY KEY,
  store_id    UUID NOT NULL REFERENCES stores(id),
  invoice_no  TEXT NOT NULL,
  customer_id UUID REFERENCES customers(id),
  cashier_id  UUID NOT NULL REFERENCES users(id),
  subtotal    BIGINT NOT NULL,
  discount    BIGINT NOT NULL DEFAULT 0,
  total       BIGINT NOT NULL,
  status      TEXT NOT NULL DEFAULT 'paid' CHECK (status IN ('paid','credit','void')),
  void_reason TEXT,
  device_id   TEXT,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX ON sales (store_id, invoice_no);
CREATE INDEX ON sales (store_id, created_at);

CREATE TABLE sale_items (
  id              UUID PRIMARY KEY,
  sale_id         UUID NOT NULL REFERENCES sales(id) ON DELETE CASCADE,
  product_id      UUID NOT NULL REFERENCES products(id),
  product_unit_id UUID NOT NULL REFERENCES product_units(id),
  qty             BIGINT NOT NULL,               -- dalam satuan jual
  qty_base        BIGINT NOT NULL,               -- qty * factor_to_base
  unit_price      BIGINT NOT NULL,
  cost_at_sale    BIGINT NOT NULL DEFAULT 0,     -- avg_cost x100 per satuan dasar saat jual
  discount        BIGINT NOT NULL DEFAULT 0,
  batch_id        UUID
);
CREATE INDEX ON sale_items (sale_id);
CREATE INDEX ON sale_items (product_id);

CREATE TABLE payments (
  id      UUID PRIMARY KEY,
  sale_id UUID NOT NULL REFERENCES sales(id) ON DELETE CASCADE,
  method  TEXT NOT NULL CHECK (method IN ('cash','transfer','qris','credit')),
  amount  BIGINT NOT NULL
);
CREATE INDEX ON payments (sale_id);

CREATE TABLE customer_credits (
  id          UUID PRIMARY KEY,
  customer_id UUID NOT NULL REFERENCES customers(id),
  sale_id     UUID NOT NULL REFERENCES sales(id),
  amount      BIGINT NOT NULL,
  due_date    DATE,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX ON customer_credits (customer_id);

CREATE TABLE credit_payments (
  id          UUID PRIMARY KEY,
  customer_id UUID NOT NULL REFERENCES customers(id),
  amount      BIGINT NOT NULL,
  method      TEXT NOT NULL CHECK (method IN ('cash','transfer','qris')),
  paid_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  received_by UUID NOT NULL REFERENCES users(id),
  note        TEXT
);
CREATE INDEX ON credit_payments (customer_id);

CREATE TABLE stock_movements (
  id         UUID PRIMARY KEY,
  store_id   UUID NOT NULL REFERENCES stores(id),
  product_id UUID NOT NULL REFERENCES products(id),
  batch_id   UUID,
  type       TEXT   NOT NULL CHECK (type IN ('sale','purchase','adjust','repack_in','repack_out','opname','void')),
  qty_base   BIGINT NOT NULL,                    -- positif masuk, negatif keluar
  unit_cost  BIGINT NOT NULL DEFAULT 0,          -- rupiah per satuan dasar x100
  reason     TEXT,
  ref_type   TEXT,
  ref_id     UUID,
  created_by UUID REFERENCES users(id),
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX ON stock_movements (product_id, created_at);

CREATE TABLE audit_logs (
  id         UUID PRIMARY KEY,
  user_id    UUID REFERENCES users(id),
  action     TEXT NOT NULL,
  entity     TEXT NOT NULL,
  entity_id  UUID,
  before     JSONB,
  after      JSONB,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX ON audit_logs (created_at);

-- Idempotensi: id transaksi dibuat klien, jadi kiriman ulang offline ditolak di sini.
CREATE TABLE idempotency_keys (
  key        TEXT PRIMARY KEY,
  response   JSONB NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
