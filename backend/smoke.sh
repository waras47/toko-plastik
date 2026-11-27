#!/usr/bin/env bash
# Uji alur inti lewat HTTP: login, jual multi-satuan, kasbon, cicilan, laporan, void.
set -euo pipefail
API=${API:-http://localhost:8080/api/v1}
j() { python3 -c 'import sys,json;print(eval("d"+sys.argv[1],{"d":json.load(sys.stdin)}))' "$1"; }

TOK=$(curl -sf -X POST $API/auth/login -H 'content-type: application/json' \
  -d '{"username":"owner","password":"owner123"}' | j "['access_token']")
H=(-H "authorization: Bearer $TOK" -H "content-type: application/json")

echo "== cari produk 'kres'"
P=$(curl -sf "$API/products?q=kres" "${H[@]}")
echo "$P" | python3 -c "import sys,json
d=json.load(sys.stdin)[0]
print(' ', d['name'], 'stok', d['stock_cache'], d['base_unit'], '| HPP x100', d['avg_cost'])
for u in d['units']: print('   satuan', u['unit_name'], 'x', u['factor_to_base'], '| eceran', [p['price'] for p in u['prices'] if p['tier_name']=='eceran'])"
BAL=$(echo "$P" | j "[0]['units'][2]['id']")
STOK0=$(echo "$P" | j "[0]['stock_cache']")

echo "== lookup barcode bal kresek"
curl -sf "$API/products/lookup?barcode=8991001000028" "${H[@]}" | j "['name']"

echo "== jual 1 bal kresek (faktor 1000) tunai"
S=$(curl -sf -X POST $API/sales "${H[@]}" -H "Idempotency-Key: smoke-1" -d "{
  \"items\":[{\"product_unit_id\":\"$BAL\",\"qty\":1,\"unit_price\":245000}],
  \"payments\":[{\"method\":\"cash\",\"amount\":250000}]}")
echo "  nota $(echo "$S" | j "['invoice_no']") total $(echo "$S" | j "['total']")"
SID=$(echo "$S" | j "['id']")

echo "== kirim ulang dengan Idempotency-Key sama (tidak boleh dobel)"
S2=$(curl -sf -X POST $API/sales "${H[@]}" -H "Idempotency-Key: smoke-1" -d "{
  \"items\":[{\"product_unit_id\":\"$BAL\",\"qty\":1,\"unit_price\":245000}],
  \"payments\":[{\"method\":\"cash\",\"amount\":250000}]}")
[ "$(echo "$S2" | j "['id']")" = "$SID" ] && echo "  OK id sama, tidak dobel"

STOK1=$(curl -sf "$API/products?q=kres" "${H[@]}" | j "[0]['stock_cache']")
echo "== stok $STOK0 -> $STOK1 (harus turun 1000)"
[ $((STOK0-STOK1)) -eq 1000 ] || { echo "  GAGAL selisih $((STOK0-STOK1))"; exit 1; }

echo "== jual barang timbang 250 g meses"
MESES=$(curl -sf "$API/products?q=meses" "${H[@]}" | j "[0]['units'][0]['id']")
curl -sf -X POST $API/sales "${H[@]}" -d "{
  \"items\":[{\"product_unit_id\":\"$MESES\",\"qty\":250,\"unit_price\":42}],
  \"payments\":[{\"method\":\"qris\",\"amount\":10500}]}" | j "['total']"

echo "== kasbon Bu Sari (harga langganan)"
CUST=$(curl -sf "$API/customers?q=Sari" "${H[@]}" | j "[0]['id']")
TEPUNG=$(curl -sf "$API/products?q=tepung" "${H[@]}" | j "[0]['units'][0]['id']")
curl -sf -X POST $API/sales "${H[@]}" -d "{
  \"customer_id\":\"$CUST\",
  \"items\":[{\"product_unit_id\":\"$TEPUNG\",\"qty\":10,\"unit_price\":12800}],
  \"payments\":[{\"method\":\"cash\",\"amount\":28000},{\"method\":\"credit\",\"amount\":100000}]}" | j "['status']"
curl -sf "$API/customers/$CUST/credits" "${H[@]}" | j "['customer']['debt']" | sed 's/^/  hutang /'

echo "== cicil kasbon 40.000 (alokasi ke nota tertua)"
curl -sf -X POST $API/customers/$CUST/credit-payments "${H[@]}" -d '{"amount":40000,"method":"cash"}' | j "['debt']" | sed 's/^/  sisa /'
curl -sf "$API/customers/$CUST/credits" "${H[@]}" | python3 -c "import sys,json
d=json.load(sys.stdin)
for i in d['invoices']: print('  nota',i['invoice_no'],'dibayar',i['paid'],'sisa',i['remaining'])
print('  link WA tagih:', (d['wa'] or {}).get('url','-')[:60],'...')"

echo "== tolak jual melebihi stok"
curl -s -X POST $API/sales "${H[@]}" -d "{
  \"items\":[{\"product_unit_id\":\"$BAL\",\"qty\":999,\"unit_price\":245000}],
  \"payments\":[{\"method\":\"cash\",\"amount\":1}]}" | j "['error']['code']" | sed 's/^/  /'

echo "== struk thermal"
curl -sf "$API/sales/$SID/receipt" "${H[@]}" | python3 -c "import sys,json;print(json.load(sys.stdin)['text'])"

echo "== laporan harian"
curl -sf "$API/reports/daily" "${H[@]}" | python3 -c "import sys,json
d=json.load(sys.stdin)
print('  transaksi',d['transaksi'],'omzet',d['omzet'],'laba kotor',d['laba_kotor'])
print('  per metode',[(m['method'],m['amount']) for m in d['per_metode']])
print('  kasbon baru',d['kasbon_baru'],'dibayar',d['kasbon_dibayar'],'total',d['kasbon_total'])"

echo "== kartu stok kresek"
PID=$(curl -sf "$API/products?q=kres" "${H[@]}" | j "[0]['id']")
curl -sf "$API/stock/movements?product_id=$PID" "${H[@]}" | python3 -c "import sys,json
d=json.load(sys.stdin)
print('  cache',d['stock_cache'],'hitung dari mutasi',d['stock_computed'])
for m in d['movements'][:5]: print('  ',m['type'],m['qty_base'],m['reason'] or '')"

echo "== batal transaksi (owner, wajib alasan) lalu stok kembali"
curl -sf -X POST $API/sales/$SID/void "${H[@]}" -d '{"reason":"salah input satuan"}' | j "['status']" | sed 's/^/  /'
STOK2=$(curl -sf "$API/products?q=kres" "${H[@]}" | j "[0]['stock_cache']")
echo "  stok $STOK1 -> $STOK2"
[ $((STOK2-STOK1)) -eq 1000 ] || { echo "  GAGAL stok tidak kembali"; exit 1; }

echo "== kasir tidak boleh beri diskon"
KTOK=$(curl -sf -X POST $API/auth/login -H 'content-type: application/json' \
  -d '{"username":"kasir","pin":"1234"}' | j "['access_token']")
curl -s -X POST $API/sales -H "authorization: Bearer $KTOK" -H 'content-type: application/json' -d "{
  \"items\":[{\"product_unit_id\":\"$MESES\",\"qty\":100,\"unit_price\":42,\"discount\":500}],
  \"payments\":[{\"method\":\"cash\",\"amount\":3700}]}" | j "['error']['code']" | sed 's/^/  /'

echo "== sync push antrean offline (2 transaksi, 1 dobel)"
curl -sf -X POST $API/sync/push "${H[@]}" -d "{\"sales\":[
  {\"id\":\"$SID\",\"items\":[{\"product_unit_id\":\"$BAL\",\"qty\":1,\"unit_price\":245000}],\"payments\":[{\"method\":\"cash\",\"amount\":245000}]},
  {\"items\":[{\"product_unit_id\":\"$MESES\",\"qty\":500,\"unit_price\":42}],\"payments\":[{\"method\":\"cash\",\"amount\":21000}]}]}" \
  | python3 -c "import sys,json
d=json.load(sys.stdin)
print('  diterima',len(d['accepted']),'ditolak',len(d['rejected']))
for a in d['accepted']: print('   ',a['sale']['invoice_no'],a['sale']['total'])"

echo "== hapus produk yang belum pernah bergerak -> hilang betulan"
PROD=$(curl -sf -X POST $API/products "${H[@]}" -d '{
  "name":"Uji Hapus","base_unit":"pcs","min_stock":0,
  "units":[{"unit_name":"biji","factor_to_base":1,"is_default":true,"prices":[]}]}')
BARU=$(echo "$PROD" | j "['id']")
[ "$(curl -sf -X DELETE $API/products/$BARU "${H[@]}" | j "['mode']")" = hapus ] \
  || { echo "  GAGAL mestinya terhapus betulan"; exit 1; }
curl -s -o /dev/null -w '  GET setelah hapus: %{http_code} (harus 404)\n' "$API/products/$BARU" "${H[@]}"

echo "== urungkan: produk dikirim ulang apa adanya, id tetap"
# Payload persis seperti tombol Urungkan di web: objek produk utuh dari cache,
# termasuk kolom yang tidak dikenal ProductIn (avg_cost, category_name,
# tier_name) yang harus diabaikan server, bukan ditolak.
echo "$PROD" | python3 -c 'import sys,json;d=json.load(sys.stdin);d["is_active"]=True;print(json.dumps(d))' \
  | curl -sf -X POST $API/products "${H[@]}" -d @- > /dev/null
[ "$(curl -sf "$API/products/$BARU" "${H[@]}" | j "['is_active']")" = True ] \
  || { echo "  GAGAL produk tidak kembali"; exit 1; }
[ "$(curl -sf "$API/products/$BARU" "${H[@]}" | j "['units'][0]['unit_name']")" = biji ] \
  || { echo "  GAGAL satuan tidak kembali"; exit 1; }
curl -sf -X DELETE $API/products/$BARU "${H[@]}" > /dev/null

# Produk uji berikutnya tidak bisa dihapus betulan (nanti punya mutasi stok),
# jadi id-nya dipatok supaya smoke yang diulang menimpa baris yang sama.
PU=00000000-0000-0000-0000-0000000000ff
echo "== produk yang sudah punya mutasi stok -> diarsipkan, bukan dihapus"
UUNIT=$(curl -sf -X POST $API/products "${H[@]}" -d "{\"id\":\"$PU\",
  \"name\":\"Uji Arsip\",\"base_unit\":\"pcs\",\"min_stock\":0,\"is_active\":true,
  \"units\":[{\"unit_name\":\"biji\",\"factor_to_base\":1,\"is_default\":true,\"prices\":[]}]}" \
  | j "['units'][0]['id']")
curl -sf -X POST $API/stock/purchases "${H[@]}" \
  -d "{\"product_unit_id\":\"$UUNIT\",\"qty\":1,\"total_cost\":1000,\"note\":\"uji arsip\"}" > /dev/null
[ "$(curl -sf -X DELETE $API/products/$PU "${H[@]}" | j "['mode']")" = nonaktif ] \
  || { echo "  GAGAL mestinya diarsipkan"; exit 1; }
[ "$(curl -sf "$API/products?q=Uji+Arsip" "${H[@]}" | j "")" = "[]" ] \
  || { echo "  GAGAL masih muncul di daftar aktif"; exit 1; }
[ "$(curl -sf "$API/products?q=Uji+Arsip&include_inactive=true" "${H[@]}" | j "[0]['is_active']")" = False ] \
  || { echo "  GAGAL tidak kelihatan di arsip"; exit 1; }

echo "== menyimpan produk arsip tidak menghidupkannya kembali"
curl -sf -X POST $API/products "${H[@]}" -d "{\"id\":\"$PU\",
  \"name\":\"Uji Arsip\",\"base_unit\":\"pcs\",\"min_stock\":0,
  \"units\":[{\"id\":\"$UUNIT\",\"unit_name\":\"biji\",\"factor_to_base\":1,\"is_default\":true,\"prices\":[]}]}" \
  > /dev/null
[ "$(curl -sf "$API/products?q=Uji+Arsip&include_inactive=true" "${H[@]}" | j "[0]['is_active']")" = False ] \
  || { echo "  GAGAL produk arsip hidup lagi gara-gara disimpan"; exit 1; }

echo "== kasir tidak boleh menghapus produk"
curl -s -X DELETE $API/products/$PU -H "authorization: Bearer $KTOK" | j "['error']['code']" | sed 's/^/  /'

echo "== aktifkan kembali lalu arsipkan lagi (DB uji tetap rapi)"
[ "$(curl -sf -X POST $API/products/$PU/restore "${H[@]}" | j "['is_active']")" = True ] \
  || { echo "  GAGAL tidak aktif kembali"; exit 1; }
curl -sf -X DELETE $API/products/$PU "${H[@]}" > /dev/null

echo "ALUR INTI LULUS"
