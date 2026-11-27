# Sistem Toko Plastik & Bahan Kue

Implementasi Fase 1 (MVP) dari PRD: kasir, master produk multi-satuan, harga
bertingkat, stok, kasbon, laporan harian, login berperan, dan mode offline.

Stack sesuai PRD: **Rust + Axum + SQLx + PostgreSQL** di belakang, **SvelteKit
(PWA) + Tailwind** di depan. Satu proses Rust melayani API sekaligus file web,
jadi satu VPS kecil cukup.

## Jalankan

```bash
./run.sh            # build web + jalankan API di http://localhost:8080
./dev.sh            # mode pengembangan: API :8080, web hot-reload :5174
```

Langkah lengkap, prasyarat, dan penanganan masalah ada di
[docs/running.md](docs/running.md). Penerapan mockup layar kasir ada di
[docs/kasir-pos-ui.md](docs/kasir-pos-ui.md), cara menambah produk dan fotonya di
[docs/produk-dan-foto.md](docs/produk-dan-foto.md), alur yang baru
dilengkapi di [docs/flow-frontend.md](docs/flow-frontend.md), tata letak HP
(PWA) di [docs/ui-mobile-pwa.md](docs/ui-mobile-pwa.md), token desainnya di
[docs/design-system.md](docs/design-system.md), layar masuk beserta aset
ilustrasinya di [docs/login-dan-aset.md](docs/login-dan-aset.md), cara
membagikan versi uji di
[docs/berbagi-tes-cloudflare.md](docs/berbagi-tes-cloudflare.md), cara
membagikan kode sumbernya ke orang lain di
[docs/berbagi-projek-ke-teman.md](docs/berbagi-projek-ke-teman.md), batas skala
beserta celah keandalannya di [docs/skalabilitas.md](docs/skalabilitas.md), dan riwayat
permintaan beserta keputusannya di
[docs/riwayat-permintaan.md](docs/riwayat-permintaan.md).

`run.sh` membuat database `toko_plastik`, menjalankan migrasi, dan mengisi data
contoh (10 produk khas toko plastik + bahan kue, 4 pelanggan, 3 pengguna).

Akun contoh:

| Peran | Masuk dengan |
| --- | --- |
| Owner | `owner` / kata sandi `owner123` |
| Kasir | `kasir` / PIN `1234` |
| Gudang | `gudang` / PIN `5678` |

Konfigurasi ada di `backend/.env` (`DATABASE_URL`, `JWT_SECRET`, `PORT`).
**Ganti `JWT_SECRET` sebelum dipakai di toko.** Kata sandi dan PIN akun contoh
bisa diatur lewat `SEED_OWNER_PASSWORD`, `SEED_KASIR_PIN`, dan
`SEED_GUDANG_PIN`; pada database yang sudah terisi, terapkan sekali dengan
`APPLY_SEED_CREDENTIALS=1 cargo run --release`.

## Uji

```bash
cd backend && cargo test      # logika konversi satuan, HPP, alokasi cicilan
cd backend && ./smoke.sh      # alur inti lewat HTTP, dari login sampai void
```

`smoke.sh` memverifikasi kriteria penerimaan PRD: jual 1 bal kresek mengurangi
stok tepat 1.000 biji, 250 g meses mengurangi 250 g, kiriman ulang dengan
`Idempotency-Key` sama tidak dobel, stok kurang ditolak, kasir tidak boleh
memberi diskon, saldo kasbon = nota dikurangi pembayaran, dan pembatalan nota
mengembalikan stok lewat mutasi baru.

## Yang sudah jalan (Fase 1)

- **M1 Multi-satuan.** Stok selalu disimpan dalam satuan dasar; satuan jual
  punya faktor konversi dan barcode sendiri.
- **M2 Harga bertingkat.** Eceran, grosir, langganan; memilih pelanggan langsung
  mengubah harga di keranjang. `min_qty` dipakai untuk harga grosir otomatis.
  Perubahan harga tercatat di `price_history` dan hanya boleh oleh owner.
- **M3 Kasir.** Scan barcode (scanner mode papan ketik), pencarian token-AND
  ("kres 28 htm"), input gram untuk barang timbang, pembayaran tunai/transfer/
  QRIS/kasbon/campuran, hitung kembalian, tahan transaksi, struk 32 kolom untuk
  printer thermal 58 mm, dan nota WA.
- **M4 Stok dasar.** Barang masuk dengan HPP rata-rata tertimbang, penyesuaian
  stok dengan alasan wajib, kartu stok dengan saldo berjalan.
- **M5 Kasbon.** Saldo dihitung dari nota dikurangi pembayaran, cicilan
  dialokasikan ke nota tertua, batas kasbon ditegakkan, tombol tagih via WA.
- **M9 Laporan harian.** Omzet, jumlah transaksi, kas masuk per metode, laba
  kotor, barang terlaris, kasbon baru/dibayar/berjalan.
- **M10 Pengguna & akses.** Login username + password (owner) atau PIN (kasir,
  gudang), Argon2, JWT pendek + refresh token, audit log untuk ubah harga,
  pembatalan nota, dan penyesuaian stok.
- **Offline-first.** Master data di-cache di perangkat, pencarian jalan dari
  cache, transaksi gagal kirim masuk antrean lokal lalu dikirim ke `/sync/push`
  saat online. ID transaksi UUID v7 dibuat di perangkat sehingga kiriman ulang
  tidak pernah dobel.

## Keputusan desain

- **Stok tidak pernah di-update langsung.** Semua perubahan jadi baris
  `stock_movements`; `stock_cache` hanya cache yang ditulis di transaksi yang
  sama. Kartu stok menampilkan keduanya supaya selisih langsung kelihatan.
- **Uang integer.** Rupiah sebagai `BIGINT`. HPP per satuan dasar disimpan ×100
  supaya tepung Rp 12,4/gram tidak hilang karena pembulatan.
- **Harga dikunci di perangkat** saat transaksi dibuat, jadi transaksi offline
  yang baru sampai besok tidak ikut berubah saat harga naik.
- **Kiriman offline tidak ditolak karena stok minus.** Server tetap menyimpan
  dan selisihnya muncul di kartu stok; menolak berarti kehilangan penjualan yang
  sudah terjadi di toko.
- **Logika bisnis murni** (konversi satuan, HPP, alokasi cicilan) ada di
  `backend/src/services.rs` dan diuji tanpa database.

## Belum dikerjakan (Fase 2–4, sesuai urutan PRD)

Fase 2: repack, batch + kedaluwarsa (FEFO), cetak label barcode, supplier dan
hutang supplier, stock opname. Kolom `batch_id` dan `has_expiry` sudah ada di
skema supaya penambahannya tidak membongkar data. Fase 3: pre-order musiman,
laporan laba lanjutan, export Excel. Fase 4: katalog online.

Belum ada juga: import SKU dari Excel/CSV, cetak langsung via WebUSB (sekarang
lewat dialog cetak browser), dan backup otomatis `pg_dump`.

## Struktur

```
backend/
  migrations/0001_init.sql   skema Fase 1
  migrations/0002_*.sql      kolom foto produk
  src/services.rs            logika bisnis murni + unit test
  src/auth.rs                login, JWT, pagar peran
  src/routes/                products, sales, customers, stock, reports, sync
  src/seed.rs                data contoh
  smoke.sh                   uji alur inti lewat HTTP
frontend/
  static/produk/             foto produk + KREDIT.md (lisensi)
  src/lib/app.svelte.ts      status aplikasi, cache offline, antrean sync
  src/lib/receipt.ts         struk 32 kolom
  src/routes/                kasir, produk, kasbon, laporan, login
tools/
  gambar-produk.py           ambil foto produk berlisensi bebas dari Wikimedia Commons
```
