/** App state + bridge to the API. All master data is cached on the device so
 *  the cashier can still find goods and sell when the internet is down. */

const BASE = '/api/v1';
const LS = {
  token: 'toko.token',
  refresh: 'toko.refresh',
  user: 'toko.user',
  cache: 'toko.cache',
  queue: 'toko.queue'
};

export type Price = { price_tier_id: string; tier_name: string; price: number; min_qty: number };
export type Unit = {
  id: string;
  unit_name: string;
  factor_to_base: number;
  barcode: string | null;
  is_default: boolean;
  prices: Price[];
};
export type Product = {
  id: string;
  sku: string | null;
  name: string;
  base_unit: string;
  is_weighed: boolean;
  has_expiry: boolean;
  min_stock: number;
  avg_cost: number;
  stock_cache: number;
  is_active: boolean;
  category_id: string | null;
  category_name: string | null;
  image_url: string | null;
  units: Unit[];
};
export type Customer = {
  id: string;
  name: string;
  phone_wa: string | null;
  price_tier_id: string | null;
  tier_name?: string | null;
  credit_limit: number;
  is_active?: boolean;
  debt?: number;
};
export type Tier = { id: string; name: string; is_default: boolean };
export type Category = { id: string; name: string };
export type QueuedSale = { id: string; body: unknown; created_at: string };

function read<T>(key: string, fallback: T): T {
  if (typeof localStorage === 'undefined') return fallback;
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}
function write(key: string, value: unknown) {
  if (typeof localStorage !== 'undefined') localStorage.setItem(key, JSON.stringify(value));
}

/** ponytail: master cache in localStorage, fine for a few thousand SKUs.
 *  Move to IndexedDB/Dexie if the catalogue passes ~5,000 SKUs or starts to choke. */
type Cache = {
  products: Product[];
  customers: Customer[];
  price_tiers: Tier[];
  categories: Category[];
  pulled_at: string | null;
};

export const app = $state({
  token: read<string | null>(LS.token, null),
  user: read<{ id: string; name: string; role: string } | null>(LS.user, null),
  cache: read<Cache>(LS.cache, { products: [], customers: [], price_tiers: [], categories: [], pulled_at: null }),
  queue: read<QueuedSale[]>(LS.queue, []),
  online: true,
  syncing: false,
  lastError: '' as string
});

export function isOwner() {
  return app.user?.role === 'owner';
}
export function canEditStock() {
  return app.user?.role === 'owner' || app.user?.role === 'gudang';
}

export class ApiError extends Error {
  code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

export async function api<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  headers.set('content-type', 'application/json');
  if (app.token) headers.set('authorization', `Bearer ${app.token}`);

  const res = await fetch(BASE + path, { ...init, headers });
  if (res.status === 401 && app.token) {
    if (await tryRefresh()) return api<T>(path, init);
    logout();
    throw new ApiError('UNAUTHORIZED', 'Sesi berakhir, silakan login lagi');
  }
  const text = await res.text();
  const data = text ? JSON.parse(text) : null;
  if (!res.ok) {
    const e = data?.error ?? { code: 'HTTP_' + res.status, message: 'Permintaan gagal' };
    throw new ApiError(e.code, e.message);
  }
  return data as T;
}

async function tryRefresh(): Promise<boolean> {
  const refresh = read<string | null>(LS.refresh, null);
  if (!refresh) return false;
  try {
    const res = await fetch(BASE + '/auth/refresh', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ refresh_token: refresh })
    });
    if (!res.ok) return false;
    const { access_token } = await res.json();
    app.token = access_token;
    write(LS.token, access_token);
    return true;
  } catch {
    return false;
  }
}

export async function login(username: string, secret: string, usePin: boolean) {
  const body = usePin ? { username, pin: secret } : { username, password: secret };
  const res = await api<{ access_token: string; refresh_token: string; user: any }>('/auth/login', {
    method: 'POST',
    body: JSON.stringify(body)
  });
  app.token = res.access_token;
  app.user = res.user;
  write(LS.token, res.access_token);
  write(LS.refresh, res.refresh_token);
  write(LS.user, res.user);
  await pull();
}

export function logout() {
  app.token = null;
  app.user = null;
  localStorage.removeItem(LS.token);
  localStorage.removeItem(LS.refresh);
  localStorage.removeItem(LS.user);
}

/** Pull master data to the device. Called on login, on app open, and after a sync. */
export async function pull() {
  if (!app.token) return;
  app.syncing = true;
  try {
    const d = await api<{
      products: Product[];
      customers: Customer[];
      price_tiers: Tier[];
      categories: Category[];
      server_time: string;
    }>('/sync/pull');
    app.cache = {
      products: d.products,
      customers: d.customers,
      price_tiers: d.price_tiers,
      categories: d.categories ?? [],
      pulled_at: d.server_time
    };
    write(LS.cache, app.cache);
    app.online = true;
  } catch (e) {
    app.online = false;
    app.lastError = (e as Error).message;
  } finally {
    app.syncing = false;
  }
}

/** Sales that fail to send go into a queue on the device instead of being lost. */
export function enqueue(body: any) {
  app.queue = [...app.queue, { id: body.id, body, created_at: new Date().toISOString() }];
  write(LS.queue, app.queue);
}

export async function flushQueue() {
  if (!app.token || app.queue.length === 0 || app.syncing) return;
  app.syncing = true;
  try {
    const res = await api<{ accepted: any[]; rejected: any[]; stock: { id: string; stock_cache: number }[] }>(
      '/sync/push',
      { method: 'POST', body: JSON.stringify({ sales: app.queue.map((q) => q.body) }) }
    );
    const done = new Set([...res.accepted, ...res.rejected].map((r: any) => r.local_id));
    app.queue = app.queue.filter((q) => !done.has(q.id));
    write(LS.queue, app.queue);
    applyStock(res.stock);
    app.online = true;
    if (res.rejected.length) {
      app.lastError = `${res.rejected.length} transaksi ditolak server: ${res.rejected[0].message}`;
    }
  } catch (e) {
    app.online = false;
    app.lastError = (e as Error).message;
  } finally {
    app.syncing = false;
  }
}

/** Save a new or edited customer, then plant the result into the device cache
 *  so the cashier picker uses it right away without a full master pull. */
export async function saveCustomer(body: {
  id?: string;
  name: string;
  phone_wa: string | null;
  price_tier_id: string | null;
  credit_limit: number;
  is_active?: boolean;
}): Promise<Customer> {
  const saved = await api<Customer>('/customers', { method: 'POST', body: JSON.stringify(body) });
  const rest = app.cache.customers.filter((c) => c.id !== saved.id);
  app.cache.customers = [...rest, saved].sort((a, b) => a.name.localeCompare(b.name, 'id'));
  write(LS.cache, app.cache);
  return saved;
}

export function applyStock(rows: { id: string; stock_cache: number }[]) {
  const map = new Map(rows.map((r) => [r.id, r.stock_cache]));
  for (const p of app.cache.products) {
    const s = map.get(p.id);
    if (s !== undefined) p.stock_cache = s;
  }
  write(LS.cache, app.cache);
}

/** Reduce stock in the local cache so the cashier screen is right without waiting for the server. */
export function reduceLocalStock(items: { product_id: string; qty_base: number }[]) {
  for (const it of items) {
    const p = app.cache.products.find((x) => x.id === it.product_id);
    if (p) p.stock_cache -= it.qty_base;
  }
  write(LS.cache, app.cache);
}

/** Local search: token-AND, so "kres 28 htm" finds "Kresek 28 Hitam".
 *  A full barcode match is tried first so a scanner hits straight away. */
export function search(
  q: string,
  limit = 60,
  categoryId: string | null = null,
  /** `false` searches the archive: the Produk screen uses it for the inactive list. */
  aktif = true
): Product[] {
  const products = app.cache.products.filter(
    (p) => p.is_active === aktif && (!categoryId || p.category_id === categoryId)
  );
  const term = q.trim().toLowerCase();
  if (!term) return products.slice(0, limit);

  const byBarcode = products.find((p) => p.units.some((u) => u.barcode === term));
  if (byBarcode) return [byBarcode];

  const parts = term.split(/\s+/);
  return products
    .filter((p) => {
      const hay = `${p.name} ${p.sku ?? ''} ${p.category_name ?? ''}`.toLowerCase();
      return parts.every((t) => hay.includes(t));
    })
    .slice(0, limit);
}

export function unitByBarcode(code: string): { product: Product; unit: Unit } | null {
  for (const p of app.cache.products) {
    const u = p.units.find((x) => x.barcode === code);
    if (u) return { product: p, unit: u };
  }
  return null;
}

/** Price per sales unit for one tier and a given qty.
 *  Takes the largest min_qty row that is still <= qty (automatic wholesale price). */
export function priceOf(unit: Unit, tierId: string | null, qty = 1): number {
  const tier = tierId ?? app.cache.price_tiers.find((t) => t.is_default)?.id ?? null;
  const pick = (id: string | null) =>
    unit.prices
      .filter((p) => p.price_tier_id === id && p.min_qty <= qty)
      .sort((a, b) => b.min_qty - a.min_qty)[0];
  return (pick(tier) ?? pick(app.cache.price_tiers.find((t) => t.is_default)?.id ?? null) ?? unit.prices[0])?.price ?? 0;
}

/** Stock is written in the largest unit that makes sense: "4 bal 8 pack",
 *  not "4,008 pieces". A cashier reads the shelf, not base units. */
/** Stock status for the badge: green safe, yellow low, red out.
 *  One source, so the cashier card and the product card never disagree. */
export function statusStok(p: Product): { label: string; kelas: string } {
  if (p.stock_cache <= 0) return { label: 'Stok habis', kelas: 'badge-danger' };
  if (p.min_stock > 0 && p.stock_cache <= p.min_stock)
    return { label: 'Stok menipis', kelas: 'badge-warning' };
  return { label: 'Stok aman', kelas: 'badge-success' };
}

export function stokLabel(p: Product): string {
  const units = [...p.units].sort((a, b) => b.factor_to_base - a.factor_to_base);
  let sisa = p.stock_cache;
  const bagian: string[] = [];
  for (const u of units) {
    if (u.factor_to_base <= 1) continue;
    const n = Math.floor(sisa / u.factor_to_base);
    if (n > 0) {
      bagian.push(`${n.toLocaleString('id-ID')} ${u.unit_name}`);
      sisa -= n * u.factor_to_base;
    }
    if (bagian.length === 2) break;
  }
  if (sisa > 0 || bagian.length === 0) bagian.push(`${sisa.toLocaleString('id-ID')} ${p.base_unit}`);
  return bagian.join(' ');
}

/** Fallback image for a product without a photo, or a photo that fails to load. */
export const GAMBAR_DEFAULT = '/produk/default.svg';

/** Compact icon for places too narrow for a photo (cart rows).
 *  Guessed from a word in the item name, falling back to the category icon, then a box. */
const IKON_NAMA: [string, string][] = [
  ['kresek', '🛍️'], ['kantong', '🛍️'], ['plastik', '🧴'], ['klip', '🧷'],
  ['mika', '🍰'], ['cup', '🥤'], ['sedotan', '🥤'], ['loyang', '🥘'],
  ['lilin', '🕯️'], ['kardus', '📦'], ['tepung', '🌾'], ['gula', '🧂'],
  ['garam', '🧂'], ['meses', '🍫'], ['coklat', '🍫'], ['mentega', '🧈'],
  ['margarin', '🧈'], ['ragi', '🫧'], ['soda', '🫧'], ['telur', '🥚'],
  ['susu', '🥛'], ['keju', '🧇'], ['pewarna', '🎨'], ['pasta', '🎨'],
  ['selai', '🍓'], ['kacang', '🥜'], ['kelapa', '🥥'], ['vanila', '🍨']
];
const IKON_KATEGORI: Record<string, string> = {
  Plastik: '🛍️',
  'Bahan Kue': '🧁',
  'Perlengkapan Kue': '🎂'
};

export function ikonProduk(p: Product): string {
  const nama = p.name.toLowerCase();
  const cocok = IKON_NAMA.find(([kata]) => nama.includes(kata));
  return cocok?.[1] ?? IKON_KATEGORI[p.category_name ?? ''] ?? '📦';
}

/** Cash denominations a cashier would plausibly be handed for one total. */
export function tenderOptions(total: number): number[] {
  if (total <= 0) return [];
  const naik = [10_000, 50_000, 100_000].map((step) => Math.ceil(total / step) * step);
  return [...new Set(naik)].filter((n) => n > total).slice(0, 3);
}

export function rupiah(v: number): string {
  return 'Rp ' + Math.round(v).toLocaleString('id-ID');
}

export function tanggal(iso: string): string {
  return new Date(iso).toLocaleString('id-ID', {
    day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit',
    timeZone: 'Asia/Jakarta'
  });
}

export function uuidv7(): string {
  // UUID v7: 48 bits of time + randomness. Minted on the device so an offline
  // sale has its final id and a resend never duplicates on the server.
  const ts = Date.now();
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  for (let i = 0; i < 6; i++) bytes[i] = (ts / 2 ** (8 * (5 - i))) & 0xff;
  bytes[6] = (bytes[6] & 0x0f) | 0x70;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = [...bytes].map((b) => b.toString(16).padStart(2, '0')).join('');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export function deviceId(): string {
  let id = localStorage.getItem('toko.device');
  if (!id) {
    id = 'dev-' + Math.random().toString(36).slice(2, 8);
    localStorage.setItem('toko.device', id);
  }
  return id;
}

/** Watch the connection and flush the queue as soon as it is online. */
export function startSyncLoop() {
  const update = () => {
    app.online = navigator.onLine;
    if (app.online) void flushQueue();
  };
  app.online = navigator.onLine;
  addEventListener('online', update);
  addEventListener('offline', () => (app.online = false));
  const timer = setInterval(() => {
    if (navigator.onLine && app.queue.length) void flushQueue();
  }, 15000);
  return () => {
    removeEventListener('online', update);
    clearInterval(timer);
  };
}
