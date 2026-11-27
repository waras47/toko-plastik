#!/usr/bin/env bash
# Backup database toko. Dump terkompresi, simpan 14 terakhir, salin ke luar host.
#
# Pasang di cron setelah toko tutup:
#   0 22 * * * /path/toko-plastik/backend/backup.sh >> /var/log/toko-backup.log 2>&1
#
# Memulihkan satu dump ke database kosong:
#   createdb toko_plastik_uji
#   pg_restore -d toko_plastik_uji --clean --if-exists backups/toko-YYYYmmdd-HHMMSS.dump
#
# Lakukan pemulihan itu sekali setiap kuartal dan catat waktunya. Skrip restore
# yang belum pernah dijalankan belum terbukti, dan waktu pemulihan yang belum
# pernah diukur hanya tebakan.
set -euo pipefail
cd "$(dirname "$0")"

# DATABASE_URL dibaca dari .env yang sama dengan API, jadi tidak ada dua sumber
# kebenaran untuk alamat database.
if [[ -f .env ]]; then
    set -a
    # shellcheck disable=SC1091
    source .env
    set +a
fi
: "${DATABASE_URL:?DATABASE_URL belum diisi (lihat backend/.env)}"

mkdir -p backups
FILE="backups/toko-$(date +%Y%m%d-%H%M%S)-$$.dump"

pg_dump "$DATABASE_URL" -Fc -f "$FILE"
echo "backup selesai: $FILE ($(du -h "$FILE" | cut -f1))"

# Simpan 14 salinan terbaru di host, hapus sisanya.
ls -1t backups/toko-*.dump | tail -n +15 | xargs -r rm --

# Salinan di luar host. Tanpa ini, satu disk rusak menghapus database beserta
# seluruh backupnya: riwayat penjualan dan saldo kasbon pelanggan ikut hilang.
# Isi BACKUP_REMOTE di .env, contoh: BACKUP_REMOTE=r2:toko-backup
if [[ -n "${BACKUP_REMOTE:-}" ]]; then
    rclone copy "$FILE" "$BACKUP_REMOTE" --no-traverse
    echo "disalin ke $BACKUP_REMOTE"
else
    echo "PERINGATAN: BACKUP_REMOTE kosong, backup hanya ada di host ini." >&2
fi
