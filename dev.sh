#!/usr/bin/env bash
# Mode pengembangan: API di :8080, web dengan hot reload di :5174 (proxy /api).
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.nvm/versions/node/v24.22.1/bin:$PATH"

createdb toko_plastik 2>/dev/null || true
(cd backend && cargo run) &
API=$!
trap 'kill $API 2>/dev/null' EXIT
(cd frontend && npm run dev)
