<script lang="ts">
  import { app, api, search, pull, rupiah, canEditStock, isOwner, uuidv7, tanggal,
           statusStok, GAMBAR_DEFAULT, type Product, type Unit } from '$lib/app.svelte';

  let q = $state('');
  let notice = $state('');
  let error = $state('');
  let busy = $state(false);

  // Low stock is computed from the device cache, so the shopping list still
  // opens when the shop internet is down.
  let hanyaMenipis = $state(false);
  // Archive: inactive products. These two filters cancel each other, so the
  // list is never empty for no visible reason.
  let arsip = $state(false);
  const menipis = (p: Product) => p.min_stock > 0 && p.stock_cache <= p.min_stock;
  let jumlahMenipis = $derived(app.cache.products.filter((p) => p.is_active && menipis(p)).length);
  let jumlahArsip = $derived(app.cache.products.filter((p) => !p.is_active).length);
  let results = $derived(
    search(q, 300, null, !arsip).filter((p) => !hanyaMenipis || menipis(p))
  );
  // The third and fourth actions (Adjust, Edit) go into the three-dot menu so
  // the card is not crowded with four buttons shouting equally loud.
  let menuFor = $state<string | null>(null);

  /** Name and colour of each stock movement kind. The kind comes from
   *  `stock_movements.type`: purchase, sale, adjust, void. */
  const MUTASI: Record<string, { label: string; kelas: string; ikon: string }> = {
    purchase: { label: 'Barang masuk', kelas: 'badge-success', ikon: '🚚' },
    sale: { label: 'Terjual', kelas: 'badge-neutral', ikon: '🧾' },
    adjust: { label: 'Penyesuaian', kelas: 'badge-warning', ikon: '⚖️' },
    void: { label: 'Nota dibatalkan', kelas: 'badge-neutral', ikon: '↩️' }
  };
  const jenisMutasi = (t: string) =>
    MUTASI[t] ?? { label: t, kelas: 'badge-neutral', ikon: '•' };

  /** Price of one sales unit per tier, for the price row on the card. */
  function hargaTingkat(u: Unit): { nama: string; nilai: number }[] {
    return u.prices
      .filter((x) => x.min_qty === 1)
      .map((x) => ({ nama: x.tier_name, nilai: x.price }));
  }

  /** The smallest unit is the reference for the retail price on the card. */
  function unitDasar(p: Product): Unit {
    return [...p.units].sort((a, b) => a.factor_to_base - b.factor_to_base)[0];
  }

  /** The first large unit (pack/bal), shown as the fourth column. */
  function unitBesar(p: Product): Unit | null {
    return [...p.units].sort((a, b) => b.factor_to_base - a.factor_to_base)[0] ?? null;
  }

  // --- Goods in ---
  let masuk = $state<{ product: Product; unitId: string; qty: number; total: number; note: string } | null>(null);
  async function simpanMasuk() {
    if (!masuk) return;
    busy = true; error = '';
    try {
      await api('/stock/purchases', {
        method: 'POST',
        body: JSON.stringify({
          id: uuidv7(), product_unit_id: masuk.unitId, qty: masuk.qty,
          total_cost: masuk.total, note: masuk.note || 'barang masuk'
        })
      });
      notice = `Stok ${masuk.product.name} bertambah`;
      masuk = null;
      await pull();
    } catch (e) { error = (e as Error).message; } finally { busy = false; }
  }

  // --- Stock adjustment ---
  let adjust = $state<{ product: Product; qty: number; reason: string } | null>(null);
  async function simpanAdjust() {
    if (!adjust) return;
    busy = true; error = '';
    try {
      await api('/stock/adjustments', {
        method: 'POST',
        body: JSON.stringify({
          id: uuidv7(), product_id: adjust.product.id, qty_base: adjust.qty, reason: adjust.reason
        })
      });
      notice = 'Penyesuaian tercatat di kartu stok';
      adjust = null;
      await pull();
    } catch (e) { error = (e as Error).message; } finally { busy = false; }
  }

  // --- Stock card ---
  let kartu = $state<{ product: Product; rows: any[]; cache: number; computed: number } | null>(null);
  async function bukaKartu(p: Product) {
    error = '';
    try {
      const d = await api<any>(`/stock/movements?product_id=${p.id}`);
      kartu = { product: p, rows: d.movements, cache: d.stock_cache, computed: d.stock_computed };
    } catch (e) { error = (e as Error).message; }
  }

  // --- Add / edit product ---
  type Draft = {
    id?: string; name: string; sku: string; category_id: string | null; base_unit: string;
    is_weighed: boolean; has_expiry: boolean; min_stock: number; image_url: string;
    units: { id?: string; unit_name: string; factor_to_base: number; barcode: string;
             prices: Record<string, number> }[];
  };
  let draft = $state<Draft | null>(null);
  // Cashiers and warehouse staff rarely want to invent a code; the SKU is filled
  // from the name until someone types their own. Existing products are left
  // alone: the SKU is used in sales history and photo file names, so it must
  // never change quietly.
  let skuDiketik = $state(false);

  /** SKU from the item name: lower case, no spaces, only letters/digits/'-'.
   *  A slash becomes '-' too, because the SKU is used as a photo file name. */
  function skuDariNama(nama: string, dipakai: string[] = []): string {
    const dasar = nama
      .toLowerCase()
      .normalize('NFKD')
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '');
    if (!dasar) return '';
    let sku = dasar;
    for (let n = 2; dipakai.includes(sku); n++) sku = `${dasar}-${n}`;
    return sku;
  }

  $effect(() => {
    if (jumlahArsip === 0) arsip = false;
  });

  $effect(() => {
    if (!draft || draft.id || skuDiketik) return;
    const dipakai = app.cache.products.map((p) => p.sku).filter((x): x is string => !!x);
    draft.sku = skuDariNama(draft.name, dipakai);
  });

  // A new product has no sales history to compute a minimum from, so a rough
  // suggestion is taken from its sales units; the owner can correct it.
  let minDiketik = $state(false);

  /** Suggested minimum stock in base units: one largest sales unit, but never
   *  below ten of the smallest, so retail goods do not run dry. */
  function saranStokMinimum(units: { factor_to_base: number }[]): number {
    const isi = units.map((u) => u.factor_to_base).filter((f) => f > 0);
    if (!isi.length) return 0;
    return Math.max(Math.max(...isi), Math.min(...isi) * 10);
  }

  $effect(() => {
    if (!draft || draft.id || minDiketik) return;
    draft.min_stock = saranStokMinimum(draft.units);
  });

  function baru() {
    skuDiketik = false;
    minDiketik = false;
    draft = {
      name: '', sku: '', category_id: null, base_unit: 'pcs',
      is_weighed: false, has_expiry: false, min_stock: 0, image_url: '',
      units: [{ unit_name: 'biji', factor_to_base: 1, barcode: '', prices: {} }]
    };
  }
  function ubah(p: Product) {
    skuDiketik = true;
    minDiketik = true;
    draft = {
      id: p.id, name: p.name, sku: p.sku ?? '', category_id: p.category_id,
      base_unit: p.base_unit, is_weighed: p.is_weighed, has_expiry: p.has_expiry,
      min_stock: p.min_stock, image_url: p.image_url ?? '',
      units: p.units.map((u) => ({
        id: u.id, unit_name: u.unit_name, factor_to_base: u.factor_to_base,
        barcode: u.barcode ?? '',
        prices: Object.fromEntries(u.prices.filter((x) => x.min_qty === 1).map((x) => [x.price_tier_id, x.price]))
      }))
    };
  }
  async function simpanProduk() {
    if (!draft) return;
    busy = true; error = '';
    try {
      await api('/products', {
        method: 'POST',
        body: JSON.stringify({
          ...draft,
          sku: draft.sku || null,
          image_url: draft.image_url.trim() || null,
          units: draft.units.map((u) => ({
            id: u.id, unit_name: u.unit_name, factor_to_base: u.factor_to_base,
            barcode: u.barcode || null,
            is_default: u.factor_to_base === Math.min(...draft!.units.map((x) => x.factor_to_base)),
            prices: Object.entries(u.prices)
              .filter(([, v]) => v > 0)
              .map(([price_tier_id, price]) => ({ price_tier_id, price, min_qty: 1 }))
          }))
        })
      });
      notice = 'Produk tersimpan';
      draft = null;
      await pull();
    } catch (e) { error = (e as Error).message; } finally { busy = false; }
  }
  // --- Multi-select, delete, undo ---
  let memilih = $state(false);
  let pilihan = $state<string[]>([]);
  /** Undo payload. A product deleted for real is kept whole because its row is
   *  gone from the server; an archived one only needs its id. */
  let urung = $state<{ produk: Product[]; arsip: string[] } | null>(null);

  const terpilih = (id: string) => pilihan.includes(id);
  const togglePilih = (id: string) =>
    (pilihan = terpilih(id) ? pilihan.filter((x) => x !== id) : [...pilihan, id]);
  function keluarPilih() {
    memilih = false;
    pilihan = [];
  }
  // Only what is visible in the list right now: if the search term changes
  // after selecting, the bottom bar must not promise products that are no
  // longer on screen.
  let dipilih = $derived(results.filter((p) => terpilih(p.id)));

  /** Delete one or many products. The server deletes for real only a product
   *  that has never moved; one that has been sold or received through goods-in
   *  is archived so history and reports stay intact. */
  async function hapus(list: Product[]) {
    if (!list.length) return;
    const apa = list.length === 1 ? `"${list[0].name}"` : `${list.length} produk`;
    const ya = confirm(
      `Hapus ${apa}?\n\n` +
        'Produk yang pernah terjual atau pernah kena barang masuk tidak ikut ' +
        'terhapus — produk itu dipindah ke Arsip supaya riwayat dan laporan ' +
        'tetap utuh. Semuanya masih bisa diurungkan setelah ini.'
    );
    if (!ya) return;
    busy = true; error = ''; notice = ''; urung = null;
    // One at a time, not one bulk request: if something fails midway, what has
    // already gone through is still recorded and can still be undone.
    const bekal: { produk: Product[]; arsip: string[] } = { produk: [], arsip: [] };
    try {
      for (const p of list) {
        const hasil = await api<{ mode: string }>(`/products/${p.id}`, { method: 'DELETE' });
        if (hasil.mode === 'hapus') bekal.produk.push(p);
        else bekal.arsip.push(p.id);
      }
    } catch (e) {
      error = (e as Error).message;
    } finally {
      const n = bekal.produk.length + bekal.arsip.length;
      if (n) {
        urung = bekal;
        const bagian = [
          bekal.produk.length ? `${bekal.produk.length} dihapus` : '',
          bekal.arsip.length ? `${bekal.arsip.length} dipindah ke Arsip` : ''
        ].filter(Boolean);
        notice =
          n === 1 && list.length === 1
            ? bekal.arsip.length
              ? `"${list[0].name}" dipindah ke Arsip — pernah ada transaksi, riwayatnya dijaga`
              : `"${list[0].name}" dihapus`
            : `${bagian.join(', ')}.`;
        menuFor = null;
        keluarPilih();
        await pull();
      }
      busy = false;
    }
  }

  async function aktifkan(list: Product[]) {
    if (!list.length) return;
    busy = true; error = ''; notice = ''; urung = null;
    let n = 0;
    try {
      for (const p of list) {
        await api(`/products/${p.id}/restore`, { method: 'POST' });
        n++;
      }
    } catch (e) {
      error = (e as Error).message;
    } finally {
      if (n) {
        notice = n === 1 ? `"${list[0].name}" aktif kembali` : `${n} produk aktif kembali`;
        keluarPilih();
        await pull();
      }
      busy = false;
    }
  }

  /** Undo the last deletion. A product deleted for real is sent back as it was
   *  — the id is unchanged, so the stock card and reports notice no difference;
   *  its COGS and stock are zero because it had never moved. */
  async function urungkan() {
    if (!urung) return;
    const bekal = urung;
    busy = true; error = ''; notice = '';
    try {
      for (const p of bekal.produk) {
        await api('/products', { method: 'POST', body: JSON.stringify({ ...p, is_active: true }) });
      }
      for (const id of bekal.arsip) {
        await api(`/products/${id}/restore`, { method: 'POST' });
      }
      urung = null;
      notice = 'Penghapusan diurungkan';
      await pull();
    } catch (e) { error = (e as Error).message; } finally { busy = false; }
  }

  /** Esc closes whatever is open: a laptop user should not have to hunt for
   *  the ✕ button with a mouse. */
  function onEsc(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    if (menuFor) menuFor = null;
    else if (kartu) kartu = null;
    else if (masuk) masuk = null;
    else if (adjust) adjust = null;
    else if (draft) draft = null;
    else if (memilih) keluarPilih();
  }
</script>

<svelte:window onkeydown={onEsc} />
<svelte:head><title>Produk & Stok</title></svelte:head>

<!-- Search across the full width, then one action row: a single primary plus a
     filter. Reload is not a main action, so it is an icon button beside the search box. -->
<div class="space-y-space-sm px-gutter-sm pt-space-sm">
  <div class="flex items-center gap-space-sm">
    <label class="search flex-1">
      <span class="ikon h-4 w-4 text-on-surface-variant" style="--ikon: url('/assets/icons/search.svg');" aria-hidden="true"></span>
      <input placeholder="Cari produk…" aria-label="Cari produk" bind:value={q} />
    </label>
    <button class="icon-btn bg-surface-container-lowest" title="Muat ulang" aria-label="Muat ulang" onclick={() => pull()}>
      ↻
    </button>
    <!-- Deleting many is rare, so it is an icon button beside the search box
         rather than a full button competing with Tambah Produk. -->
    {#if isOwner()}
      <button
        class="icon-btn {memilih ? 'bg-primary text-on-primary' : 'bg-surface-container-lowest'}"
        title="Pilih beberapa produk"
        aria-label="Pilih beberapa produk"
        aria-pressed={memilih}
        onclick={() => (memilih ? keluarPilih() : (memilih = true))}
      >
        ☑
      </button>
    {/if}
  </div>
  <div class="flex items-center gap-space-sm">
    {#if canEditStock()}
      <button class="btn-primary h-10 flex-1 px-space-md text-label-md" onclick={baru}>
        <span class="ikon h-4 w-4" style="--ikon: url('/assets/icons/plus.svg');" aria-hidden="true"></span>
        Tambah Produk
      </button>
    {/if}
    <button
      class="h-10 flex-1 px-space-md text-label-md {hanyaMenipis ? 'btn-primary' : 'btn-warning-soft'}"
      aria-pressed={hanyaMenipis}
      onclick={() => { hanyaMenipis = !hanyaMenipis; if (hanyaMenipis) arsip = false; pilihan = []; }}
    >
      <span class="ikon h-4 w-4" style="--ikon: url('/assets/icons/alert.svg');" aria-hidden="true"></span>
      Stok Menipis ({jumlahMenipis})
    </button>
    <!-- Shown only when an archive actually exists: the action row stays two
         buttons until the owner has deleted something. -->
    {#if isOwner() && jumlahArsip > 0}
      <button
        class="h-10 flex-1 px-space-md text-label-md {arsip ? 'btn-primary' : 'btn-accent'}"
        aria-pressed={arsip}
        onclick={() => { arsip = !arsip; if (arsip) hanyaMenipis = false; pilihan = []; }}
      >
        🗄 Arsip ({jumlahArsip})
      </button>
    {/if}
  </div>
</div>

{#if notice}
  <p class="mx-gutter mt-space-md flex items-center gap-space-sm rounded-lg bg-secondary-container px-space-md py-space-sm text-body-md text-on-secondary-container">
    <span class="flex-1">{notice}</span>
    {#if urung}
      <button class="shrink-0 font-semibold underline" disabled={busy} onclick={urungkan}>Urungkan</button>
    {/if}
  </p>
{/if}
{#if error}
  <p class="mx-gutter mt-space-md rounded-lg bg-error-container px-space-md py-space-sm text-body-md text-on-error-container" role="alert">
    {error}
  </p>
{/if}

<div class="mt-space-md flex items-center justify-between px-gutter-sm">
  <h2 class="text-headline-sm">{arsip ? 'Arsip Produk' : 'Daftar Produk'}</h2>
  <span class="text-label-sm text-on-surface-variant">{results.length} produk</span>
</div>

<!-- Product card: three groups of information (identity, stock, price) then one
     action row. Barcodes and other details live behind Edit, not on the card. -->
<ul class="mt-space-sm space-y-space-sm px-gutter-sm {memilih ? 'pb-40' : 'pb-space-xl'}">
  {#each results as p (p.id)}
    {@const st = statusStok(p)}
    {@const dasar = unitDasar(p)}
    {@const besar = unitBesar(p)}
    <li class="tile relative p-0">
      <!-- 1. Identity -->
      <div class="flex items-start gap-space-md p-space-md">
        <img
          class="h-14 w-14 shrink-0 rounded-md bg-surface-container object-cover"
          src={p.image_url || GAMBAR_DEFAULT}
          alt=""
          loading="lazy"
          onerror={(e) => ((e.currentTarget as HTMLImageElement).src = GAMBAR_DEFAULT)}
        />
        <div class="min-w-0 flex-1">
          <h2 class="truncate text-headline-sm">{p.name}</h2>
          <p class="truncate text-body-sm text-on-surface-variant">
            {p.category_name ?? 'Tanpa kategori'} · HPP {rupiah(p.avg_cost / 100)}
          </p>

          <!-- 2. Stock -->
          <div class="mt-space-sm flex flex-wrap items-center gap-space-sm">
            {#if !p.is_active}<span class="badge-danger">🗄 Arsip</span>{/if}
            <span class={st.kelas}><span class="badge-dot"></span>{st.label}</span>
            <span class="text-stock">{p.stock_cache.toLocaleString('id-ID')} {p.base_unit}</span>
            <span class="text-label-sm text-on-surface-variant">
              min {p.min_stock.toLocaleString('id-ID')}
            </span>
          </div>
        </div>

        {#if canEditStock() && p.is_active && !memilih}
          <button
            class="icon-btn -mt-1 -mr-1 h-9 w-9 text-on-surface-variant"
            aria-label="Menu lain"
            aria-expanded={menuFor === p.id}
            onclick={() => (menuFor = menuFor === p.id ? null : p.id)}
          >
            <span class="ikon h-[18px] w-[18px]" style="--ikon: url('/assets/icons/more.svg');" aria-hidden="true"></span>
          </button>
        {/if}
      </div>

      {#if menuFor === p.id}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="fixed inset-0 z-10" onclick={() => (menuFor = null)}></div>
        <div class="menu-pop right-space-md top-14">
          <button class="menu-item" onclick={() => { adjust = { product: p, qty: 0, reason: '' }; menuFor = null; }}>
            <span class="ikon h-4 w-4" style="--ikon: url('/assets/icons/sliders.svg');" aria-hidden="true"></span>
            Sesuaikan stok
          </button>
          <button class="menu-item" onclick={() => { ubah(p); menuFor = null; }}>
            <span class="ikon h-4 w-4" style="--ikon: url('/assets/icons/edit.svg');" aria-hidden="true"></span>
            Ubah produk
          </button>
          {#if isOwner()}
            <button class="menu-item text-error" disabled={busy} onclick={() => hapus([p])}>
              🗑️ Hapus produk
            </button>
          {/if}
        </div>
      {/if}

      <!-- 3. Price -->
      <div class="grid grid-cols-4 gap-px border-y border-outline-variant bg-outline-variant">
        {#each hargaTingkat(dasar) as h}
          <div class="bg-surface-container-lowest px-space-md py-space-sm">
            <div class="text-label-sm text-on-surface-variant">{h.nama}</div>
            <div class="text-label-lg">{rupiah(h.nilai)}</div>
          </div>
        {/each}
        {#if besar && besar.factor_to_base > 1}
          <div class="bg-surface-container-lowest px-space-md py-space-sm">
            <div class="text-label-sm text-on-surface-variant">
              {besar.unit_name} ×{besar.factor_to_base.toLocaleString('id-ID')}
            </div>
            <div class="text-label-lg">{rupiah(hargaTingkat(besar)[0]?.nilai ?? 0)}</div>
          </div>
        {/if}
      </div>

      <!-- Actions: one main, one supporting. The rest are in the three-dot menu. -->
      <div class="flex gap-space-sm p-space-md pt-space-sm">
        {#if memilih}
          <!-- A label wraps the checkbox: the whole card width becomes the touch
               target, with no hand-rolled click handler on a non-button element. -->
          <label
            class="flex flex-1 cursor-pointer items-center justify-center gap-space-sm
                   {terpilih(p.id) ? 'btn-primary' : 'btn-accent'}"
          >
            <input
              type="checkbox"
              class="h-4 w-4 accent-primary"
              checked={terpilih(p.id)}
              onchange={() => togglePilih(p.id)}
            />
            {terpilih(p.id) ? 'Terpilih' : 'Pilih'}
          </label>
        {:else}
          <button class="btn-accent h-9 flex-1 px-space-md text-label-md" onclick={() => bukaKartu(p)}>
            <span class="ikon h-[14px] w-[14px]" style="--ikon: url('/assets/icons/chart.svg');" aria-hidden="true"></span>
            Kartu Stok
          </button>
          {#if !p.is_active}
            <button class="btn-primary h-9 flex-1 px-space-md text-label-md" disabled={busy} onclick={() => aktifkan([p])}>
              ↩️ Aktifkan
            </button>
          {:else if canEditStock()}
            <button
              class="btn-accent h-9 flex-1 px-space-md text-label-md"
              onclick={() => (masuk = { product: p, unitId: p.units.at(-1)!.id, qty: 1, total: 0, note: '' })}
            >
              <span class="ikon h-[14px] w-[14px]" style="--ikon: url('/assets/icons/cash.svg');" aria-hidden="true"></span>
              Barang Masuk
            </button>
          {/if}
        {/if}
      </div>
    </li>
  {:else}
    <li class="tile py-space-xl text-center text-on-surface-variant">
      {#if arsip}
        Arsip kosong.
      {:else if hanyaMenipis}
        Tidak ada barang di bawah stok minimum.
      {:else}
        Tidak ada produk.
      {/if}
    </li>
  {/each}
</ul>

<!-- The selection bar sits right above the bottom navigation, the same pattern
     the error message in +layout.svelte uses. -->
{#if memilih}
  <div
    class="fixed bottom-[72px] left-1/2 z-30 w-[calc(100%-32px)] max-w-[448px] -translate-x-1/2 flex gap-space-sm rounded-lg border border-outline-variant
           bg-surface-container-lowest p-space-sm shadow-[0_-2px_12px_rgba(16,24,40,0.12)] print:hidden"
  >
    <button class="btn-accent flex-1" onclick={keluarPilih}>Batal</button>
    {#if arsip}
      <button class="btn-primary flex-1" disabled={busy || !dipilih.length} onclick={() => aktifkan(dipilih)}>
        ↩️ Aktifkan ({dipilih.length})
      </button>
    {:else}
      <button class="btn-danger flex-1" disabled={busy || !dipilih.length} onclick={() => hapus(dipilih)}>
        🗑️ Hapus ({dipilih.length})
      </button>
    {/if}
  </div>
{/if}

{#if masuk}
  <div class="modal-wrap">
    <div class="modal max-w-sm">
      <div class="flex items-start justify-between gap-space-sm">
        <div class="min-w-0">
          <h2 class="text-headline-md">Barang Masuk</h2>
          <p class="truncate text-body-sm text-on-surface-variant">{masuk.product.name}</p>
        </div>
        <button class="icon-btn -mt-1 -mr-1 shrink-0 bg-surface-container" aria-label="Tutup" onclick={() => (masuk = null)}>
          ✕
        </button>
      </div>
      <label class="block text-body-md">Satuan
        <select class="input mt-1" bind:value={masuk.unitId}>
          {#each masuk.product.units as u (u.id)}
            <option value={u.id}>{u.unit_name} (×{u.factor_to_base})</option>
          {/each}
        </select>
      </label>
      <label class="block text-body-md">Jumlah
        <input class="input mt-1 text-right" type="number" min="1" bind:value={masuk.qty} />
      </label>
      <label class="block text-body-md">Total harga beli (Rp)
        <input class="input mt-1 text-right" type="number" min="0" bind:value={masuk.total} />
      </label>
      <p class="text-body-sm text-on-surface-variant">HPP dihitung ulang rata-rata tertimbang dari harga beli ini.</p>
      <label class="block text-body-md">Catatan
        <input class="input mt-1" bind:value={masuk.note} placeholder="nota supplier, dll" />
      </label>
      <div class="flex gap-2">
        <button class="btn-secondary flex-1" onclick={() => (masuk = null)}>Batal</button>
        <button class="btn-primary flex-1" disabled={busy || masuk.qty < 1} onclick={simpanMasuk}>Simpan</button>
      </div>
    </div>
  </div>
{/if}

{#if adjust}
  <div class="modal-wrap">
    <div class="modal max-w-sm">
      <div class="flex items-start justify-between gap-space-sm">
        <div class="min-w-0">
          <h2 class="text-headline-md">Sesuaikan Stok</h2>
          <p class="truncate text-body-sm text-on-surface-variant">{adjust.product.name}</p>
        </div>
        <button class="icon-btn -mt-1 -mr-1 shrink-0 bg-surface-container" aria-label="Tutup" onclick={() => (adjust = null)}>
          ✕
        </button>
      </div>
      <p class="text-body-sm text-on-surface-variant">
        Stok sekarang {adjust.product.stock_cache.toLocaleString('id-ID')} {adjust.product.base_unit}.
        Isi selisih: positif menambah, negatif mengurangi.
      </p>
      <label class="block text-body-md">Selisih ({adjust.product.base_unit})
        <input class="input mt-1 text-right" type="number" bind:value={adjust.qty} />
      </label>
      <label class="block text-body-md">Alasan (wajib)
        <input class="input mt-1" bind:value={adjust.reason} placeholder="rusak, hilang, hasil opname" />
      </label>
      <div class="flex gap-2">
        <button class="btn-secondary flex-1" onclick={() => (adjust = null)}>Batal</button>
        <button class="btn-primary flex-1" disabled={busy || !adjust.qty || adjust.reason.trim().length < 3}
          onclick={simpanAdjust}>Simpan</button>
      </div>
    </div>
  </div>
{/if}

{#if kartu}
  {@const stKartu = statusStok(kartu.product)}
  <!-- Stock card: movement history, not product detail. One row = one movement,
       with the running balance on the right so it can be traced from the top. -->
  <div class="sheet">
    <div class="sheet-head">
      <div class="min-w-0">
        <h2 class="text-headline-md">Kartu Stok</h2>
        <p class="truncate text-body-sm text-on-surface-variant">{kartu.product.name}</p>
      </div>
      <button class="icon-btn bg-surface-container" aria-label="Tutup" onclick={() => (kartu = null)}>✕</button>
    </div>

    <div class="sheet-body">
      <!-- Summary: current stock, and whether the cache matches the sum of movements. -->
      <div class="tile space-y-space-sm">
        <div class="flex items-end justify-between gap-space-sm">
          <div>
            <div class="text-label-sm text-on-surface-variant">Stok sekarang</div>
            <div class="text-numeric">
              {kartu.cache.toLocaleString('id-ID')}
              <span class="text-label-lg text-on-surface-variant">{kartu.product.base_unit}</span>
            </div>
          </div>
          <span class={stKartu.kelas}><span class="badge-dot"></span>{stKartu.label}</span>
        </div>
        <div class="flex items-center justify-between border-t border-outline-variant pt-space-sm text-body-sm">
          <span class="text-on-surface-variant">Jumlah seluruh mutasi</span>
          <span class="flex items-center gap-space-sm">
            <span>{kartu.computed.toLocaleString('id-ID')}</span>
            <span class={kartu.cache === kartu.computed ? 'badge-success' : 'badge-danger'}>
              {kartu.cache === kartu.computed ? 'cocok' : 'tidak cocok'}
            </span>
          </span>
        </div>
        {#if kartu.cache !== kartu.computed}
          <p class="rounded-lg bg-error-container px-space-md py-space-sm text-body-sm text-on-error-container">
            Angka yang benar adalah jumlah mutasi. Selisih ini berarti ada penulisan stok
            yang gagal, bukan barang hilang di rak.
          </p>
        {/if}
      </div>

      <h3 class="px-1 text-label-lg">Riwayat pergerakan</h3>

      {#each kartu.rows as m (m.id)}
        {@const j = jenisMutasi(m.type)}
        <div class="tile flex items-start justify-between gap-space-md">
          <div class="min-w-0">
            <span class={j.kelas}>{j.ikon} {j.label}</span>
            <div class="mt-space-xs text-body-sm text-on-surface-variant">{tanggal(m.created_at)}</div>
            {#if m.reason || m.by}
              <div class="truncate text-body-sm text-on-surface-variant">
                {m.reason ?? ''}{m.reason && m.by ? ' · ' : ''}{m.by ?? ''}
              </div>
            {/if}
          </div>
          <div class="shrink-0 text-right">
            <div class="text-stock {m.qty_base < 0 ? 'text-error' : 'text-secondary'}">
              {m.qty_base > 0 ? '+' : ''}{m.qty_base.toLocaleString('id-ID')}
            </div>
            <div class="text-body-sm text-on-surface-variant">
              saldo {m.running.toLocaleString('id-ID')}
            </div>
          </div>
        </div>
      {:else}
        <p class="tile py-space-xl text-center text-on-surface-variant">
          Belum ada pergerakan stok. Catat lewat Barang Masuk.
        </p>
      {/each}
    </div>

    <div class="sheet-foot">
      <button class="btn-secondary w-full" onclick={() => (kartu = null)}>Tutup</button>
    </div>
  </div>
{/if}

{#if draft}
  <div class="modal-wrap">
    <div class="modal my-auto max-h-[85vh] max-w-2xl overflow-y-auto">
      <div class="flex items-start justify-between gap-space-sm">
        <div class="min-w-0">
          <h2 class="text-headline-md">{draft.id ? 'Ubah Produk' : 'Tambah Produk'}</h2>
          <p class="truncate text-body-sm text-on-surface-variant">
            {draft.id ? draft.name : 'Produk baru mulai dari stok 0 — isi stok lewat Barang Masuk.'}
          </p>
        </div>
        <button class="icon-btn -mt-1 -mr-1 shrink-0 bg-surface-container" aria-label="Tutup" onclick={() => (draft = null)}>
          ✕
        </button>
      </div>

      <div class="grid gap-3 sm:grid-cols-2">
        <label class="block text-body-md">Nama
          <input class="input mt-1" bind:value={draft.name} />
        </label>
        <!-- The SKU of an existing product is disabled, not merely warned about:
             it is used in sales history, the stock card, and photo file names. -->
        <label class="block text-body-md">SKU
          <input
            class="input mt-1 disabled:bg-surface-container disabled:text-on-surface-variant"
            bind:value={draft.sku}
            disabled={!!draft.id}
            readonly={!!draft.id}
            oninput={() => (skuDiketik = true)}
          />
          <span class="text-body-sm text-on-surface-variant">
            {draft.id ? 'Terkunci: dipakai di riwayat penjualan dan nama berkas foto.'
                      : skuDiketik ? 'Diisi sendiri.' : 'Terisi otomatis dari nama.'}
          </span>
        </label>
        <label class="block text-body-md">Kategori
          <select class="input mt-1" bind:value={draft.category_id}>
            <option value={null}>-</option>
            {#each app.cache.products.length ? [...new Map(app.cache.products.filter((p) => p.category_id).map((p) => [p.category_id, p.category_name])).entries()] : [] as [id, name]}
              <option value={id}>{name}</option>
            {/each}
          </select>
        </label>
        <label class="block text-body-md">Satuan dasar
          <select class="input mt-1" bind:value={draft.base_unit}>
            <option value="pcs">pcs</option><option value="gram">gram</option><option value="ml">ml</option>
          </select>
        </label>
        <label class="block text-body-md">Stok minimum ({draft.base_unit})
          <input class="input mt-1 text-right" type="number"
            value={draft.min_stock}
            oninput={(e) => { minDiketik = true; draft!.min_stock = +(e.currentTarget as HTMLInputElement).value; }} />
          <span class="text-body-sm text-on-surface-variant">
            {draft.id || minDiketik ? 'Batas peringatan stok menipis.' : 'Saran dari satuan jual — betulkan sesuai laju jual.'}
          </span>
        </label>
        <div class="flex items-end gap-4 text-body-md">
          <label class="flex items-center gap-2"><input type="checkbox" bind:checked={draft.is_weighed} /> Barang timbang</label>
          <label class="flex items-center gap-2"><input type="checkbox" bind:checked={draft.has_expiry} /> Ada kedaluwarsa</label>
        </div>

        <!-- Photo: a local file in frontend/static/produk/ or an address from the
             internet. Left empty = the cashier card uses the fallback image. -->
        <label class="block text-body-md sm:col-span-2">Foto (URL, boleh kosong)
          <div class="mt-1 flex items-center gap-3">
            <img
              class="h-14 w-14 shrink-0 rounded-xl bg-surface-container-high object-cover"
              src={draft.image_url || GAMBAR_DEFAULT}
              alt=""
              onerror={(e) => ((e.currentTarget as HTMLImageElement).src = GAMBAR_DEFAULT)}
            />
            <input class="input" placeholder="/produk/kresek-28-hitam.jpg" bind:value={draft.image_url} />
          </div>
        </label>
      </div>

      <h3 class="font-semibold">Satuan jual & harga</h3>
      {#each draft.units as u, i}
        <div class="rounded-xl bg-surface-container-low p-2">
          <div class="flex flex-wrap items-end gap-2">
            <label class="text-body-sm">Nama satuan
              <input class="input mt-1 w-28 py-2" bind:value={u.unit_name} />
            </label>
            <label class="text-body-sm">Isi ({draft.base_unit})
              <input class="input mt-1 w-24 py-2 text-right" type="number" min="1" bind:value={u.factor_to_base} />
            </label>
            <label class="text-body-sm">Barcode
              <input class="input mt-1 w-40 py-2" bind:value={u.barcode} />
            </label>
            {#each app.cache.price_tiers as t (t.id)}
              <label class="text-body-sm">{t.name}
                <input class="input mt-1 w-28 py-2 text-right" type="number"
                  value={u.prices[t.id] ?? 0}
                  oninput={(e) => (u.prices[t.id] = +(e.currentTarget as HTMLInputElement).value)} />
              </label>
            {/each}
            {#if draft.units.length > 1}
              <button class="btn-ghost px-2 py-2 text-body-sm text-error"
                onclick={() => (draft!.units = draft!.units.filter((_, j) => j !== i))}>Hapus</button>
            {/if}
          </div>
        </div>
      {/each}
      <button class="btn-secondary text-label-md"
        onclick={() => (draft!.units = [...draft!.units, { unit_name: '', factor_to_base: 1, barcode: '', prices: {} }])}>
        + Satuan jual
      </button>

      {#if !isOwner()}
        <p class="rounded-xl bg-primary-fixed px-3 py-2 text-body-sm text-on-primary-fixed">
          Hanya owner yang boleh mengubah harga yang sudah ada.
        </p>
      {/if}
      {#if error}<p class="rounded-xl bg-error-container px-3 py-2 text-body-md text-error">{error}</p>{/if}

      <div class="flex gap-2">
        <button class="btn-secondary flex-1" onclick={() => (draft = null)}>Batal</button>
        <button class="btn-primary flex-1" disabled={busy || !draft.name.trim()} onclick={simpanProduk}>Simpan</button>
      </div>
    </div>
  </div>
{/if}
