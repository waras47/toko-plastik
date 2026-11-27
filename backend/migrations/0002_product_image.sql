-- Foto produk. Isinya URL, bukan berkas: foto contoh ada di frontend
-- (/produk/<sku>.jpg) supaya tetap tampil saat internet toko mati, tapi owner
-- juga boleh menempel URL dari luar lewat halaman Produk.
ALTER TABLE products ADD COLUMN image_url TEXT;

-- Database yang sudah berisi data contoh tidak ikut di-seed ulang, jadi isi
-- dulu dari sku. Berkas yang tidak ada ditangani layar kasir (jatuh ke gambar
-- bawaan), bukan di sini.
UPDATE products SET image_url = '/produk/' || replace(sku, '/', '-') || '.jpg'
WHERE sku IS NOT NULL AND image_url IS NULL;
