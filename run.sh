#!/usr/bin/env bash
# Jalankan satu toko di satu mesin: build web lalu layani lewat API Rust di :8080.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.nvm/versions/node/v24.22.1/bin:$PATH"

createdb toko_plastik 2>/dev/null || true

echo "== build web"
(cd frontend && npm install --silent && npx vite build >/dev/null)
rm -rf backend/static && cp -r frontend/build backend/static

echo "== build & jalankan API (migrasi dan data contoh otomatis)"
cd backend
cargo run --release
