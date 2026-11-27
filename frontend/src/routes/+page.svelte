<script lang="ts">
  import {
    app, api, search, unitByBarcode, priceOf, rupiah, uuidv7, deviceId,
    enqueue, flushQueue, reduceLocalStock, applyStock, isOwner, ApiError,
    stokLabel, statusStok, tenderOptions, ikonProduk, tanggal, GAMBAR_DEFAULT,
    type Product, type Unit, type Customer
  } from '$lib/app.svelte';
  import { renderReceipt, waUrl, type ReceiptData } from '$lib/receipt';
  import Struk from '$lib/Struk.svelte';
  import PelangganModal from '$lib/PelangganModal.svelte';
  import Centang from '$lib/ui/Centang.svelte';
  import { onMount } from 'svelte';

  type Line = {
    key: string;
    product: Product;
    unit: Unit;
    qty: number;
    price: number;
    discount: number;
    manualPrice: boolean;
  };

  let q = $state('');
  let cat = $state<string | null>(null);
  let lines = $state<Line[]>([]);
  let customerId = $state<string | null>(null);
  let saleDiscount = $state(0);
  let busy = $state(false);
  let notice = $state('');
  let error = $state('');
  let lastReceipt = $state<{ text: string; wa: string | null } | null>(null);
  // The print choice is remembered per device: the cashier sets it once, not
  // per sale. A shop that never hands out paper notes simply turns it off.
  const LS_CETAK = 'toko.cetak-nota';
  let cetakNota = $state(localStorage.getItem(LS_CETAK) !== '0');
  $effect(() => localStorage.setItem(LS_CETAK, cetakNota ? '1' : '0'));
  // A new buyer asking for regular pricing or credit has to be registerable
  // here; sending the cashier to another page stops the queue.
  let pelangganBaru = $state(false);
  // Reprinting a note: cashiers have no access to the reports page, but a buyer
  // can still come back for a receipt. Needs the server, so it is offline-only off.
  let notaHariIni = $state<any[] | null>(null);
  // A phone screen has no room for a cart column, so the cart, the customer
  // picker, and held sales all appear as full sheets.
  let cartOpen = $state(false);
  let pelangganSheet = $state(false);
  let holdSheet = $state(false);
  let qPelanggan = $state('');

  /** Quick weights for weighed goods: the amounts most often weighed in the shop. */
  // One step of the −/+ buttons on bulk goods. The four preset buttons were
  // dropped: the figure can still be typed for a weight that is not round.
  const LANGKAH_GRAM = 250;
  let searchBox: HTMLInputElement | null = $state(null);
  let gram = $state<Record<string, number>>({});
  // The selected unit per card: a pill only selects, the add button is what puts
  // it in, so the cashier can see the unit price before it reaches the cart.
  let pilihUnit = $state<Record<string, string>>({});

  // Payment: one tab per method, each amount stored separately so a mixed
  // payment (part cash, the rest on credit) is still possible.
  let method = $state<'cash' | 'transfer' | 'qris' | 'credit'>('cash');
  let payCash = $state(0);
  let payTransfer = $state(0);
  let payQris = $state(0);
  let payCredit = $state(0);
  let cashTouched = $state(false);

  let results = $derived(search(q, 60, cat));
  let customer = $derived<Customer | null>(app.cache.customers.find((c) => c.id === customerId) ?? null);
  // The price tier can be set straight from the till without picking a customer.
  // Once a customer is picked, their tier applies again (the manual choice is
  // cleared where the picking happens).
  let tierPilihan = $state<string | null>(null);
  let tierId = $derived(
    tierPilihan ?? customer?.price_tier_id ?? app.cache.price_tiers.find((t) => t.is_default)?.id ?? null
  );
  let tierName = $derived(app.cache.price_tiers.find((t) => t.id === tierId)?.name ?? 'eceran');
  let defaultTierId = $derived(app.cache.price_tiers.find((t) => t.is_default)?.id ?? null);
  let tierSaving = $derived(lines.reduce((a, l) => a + hematTier(l), 0));
  let subtotal = $derived(lines.reduce((a, l) => a + Math.max(0, l.qty * l.price - l.discount), 0));
  let total = $derived(Math.max(0, subtotal - saleDiscount));
  let qtyTotal = $derived(lines.reduce((a, l) => a + l.qty, 0));
  let paid = $derived(payCash + payTransfer + payQris + payCredit);
  let kembalian = $derived(Math.max(0, paid - total));
  let sisaLimit = $derived(
    customer && customer.credit_limit > 0
      ? customer.credit_limit - (customer.debt ?? 0) - payCredit
      : null
  );

  // Customer changes -> prices follow their tier, except prices edited by hand.
  $effect(() => {
    const t = tierId;
    for (const l of lines) if (!l.manualPrice) l.price = priceOf(l.unit, t, l.qty);
  });

  // The cash box follows the total until the cashier types their own figure.
  $effect(() => {
    const t = total;
    if (!cashTouched) payCash = t;
  });

  onMount(() => {
    searchBox?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'F8') {
        e.preventDefault();
        hold();
      } else if (e.key === 'Escape') {
        reset();
      } else if (e.key === 'F7') {
        e.preventDefault();
        method = 'cash';
      } else if (e.key === 'Enter') {
        // Enter outside a field = finish the payment. Inside a field Enter still
        // belongs to that field (barcode scan, typing an amount).
        const t = e.target as HTMLElement | null;
        if (t && ['INPUT', 'SELECT', 'TEXTAREA', 'BUTTON', 'A'].includes(t.tagName)) return;
        if (!lines.length) return;
        if (!cartOpen) {
          cartOpen = true;
          return;
        }
        if (paid >= total && !busy) void submit();
      }
    };
    addEventListener('keydown', onKey);
    return () => removeEventListener('keydown', onKey);
  });

  async function bukaNotaHariIni() {
    error = '';
    const hari = new Date(Date.now() + 7 * 3600_000).toISOString().slice(0, 10);
    try {
      notaHariIni = await api<any[]>(`/sales?date=${hari}&limit=20`);
    } catch (e) {
      error = `Cetak ulang butuh koneksi ke server: ${(e as Error).message}`;
    }
  }

  async function cetakUlang(sale: any) {
    error = '';
    try {
      const d = await api<{ text: string; wa_url: string | null }>(`/sales/${sale.id}/receipt`);
      notaHariIni = null;
      lastReceipt = { text: d.text, wa: d.wa_url };
    } catch (e) {
      error = (e as Error).message;
    }
  }

  let pelangganCocok = $derived(
    app.cache.customers.filter((c) => c.name.toLowerCase().includes(qPelanggan.trim().toLowerCase()))
  );

  function defaultUnit(p: Product) {
    return p.units.find((x) => x.is_default) ?? p.units[0];
  }

  /** The unit currently selected on a catalogue card. */
  function unitTerpilih(p: Product): Unit {
    return p.units.find((x) => x.id === pilihUnit[p.id]) ?? defaultUnit(p);
  }

  /** Difference against the retail price: what the customer saves through their tier. */
  function hematTier(l: Line): number {
    if (l.manualPrice) return 0;
    return Math.max(0, (priceOf(l.unit, defaultTierId, l.qty) - l.price) * l.qty);
  }

  function addProduct(p: Product, unit?: Unit, qty?: number) {
    const u = unit ?? defaultUnit(p);
    if (!u) return;
    const existing = lines.find((l) => l.unit.id === u.id && !l.manualPrice);
    if (existing && !p.is_weighed) {
      existing.qty += qty ?? 1;
      existing.price = priceOf(existing.unit, tierId, existing.qty);
    } else {
      const n = qty ?? (p.is_weighed ? 0 : 1);
      lines = [
        ...lines,
        {
          key: uuidv7(),
          product: p,
          unit: u,
          qty: n,
          price: priceOf(u, tierId, n || 1),
          discount: 0,
          manualPrice: false
        }
      ];
    }
    q = '';
    searchBox?.focus();
  }

  /** A USB barcode scanner behaves like a keyboard: it fills the search box then presses Enter. */
  function onSearchKey(e: KeyboardEvent) {
    if (e.key !== 'Enter') return;
    const code = q.trim();
    if (!code) return;
    const hit = unitByBarcode(code);
    if (hit) {
      addProduct(hit.product, hit.unit);
      return;
    }
    if (results.length >= 1) addProduct(results[0]);
  }

  function setUnit(l: Line, unitId: string) {
    const u = l.product.units.find((x) => x.id === unitId);
    if (!u) return;
    l.unit = u;
    l.manualPrice = false;
    l.price = priceOf(u, tierId, l.qty);
  }

  function setQty(l: Line, qty: number) {
    l.qty = Math.max(0, qty);
    if (!l.manualPrice) l.price = priceOf(l.unit, tierId, l.qty);
  }

  function stokSisa(l: Line) {
    return l.product.stock_cache - l.qty * l.unit.factor_to_base;
  }

  /** Base unit for weighed goods: used by the gram card in the catalogue. */
  function baseUnit(p: Product) {
    return p.units.find((u) => u.factor_to_base === 1) ?? defaultUnit(p);
  }

  function reset() {
    lines = [];
    customerId = null;
    tierPilihan = null;
    saleDiscount = 0;
    payCash = payTransfer = payQris = payCredit = 0;
    cashTouched = false;
    method = 'cash';
    error = '';
    searchBox?.focus();
  }

  function pilihMetode(m: typeof method) {
    method = m;
    const lain = paid - (m === 'cash' ? payCash : m === 'transfer' ? payTransfer : m === 'qris' ? payQris : payCredit);
    const sisa = Math.max(0, total - lain);
    if (m === 'transfer') payTransfer = sisa;
    if (m === 'qris') payQris = sisa;
    if (m === 'credit') payCredit = sisa;
    if (m === 'cash') {
      payCash = sisa;
      cashTouched = false;
    }
  }

  // Held sales: the cashier can serve another buyer and come back to this one.
  type Hold = { id: string; at: string; label: string; lines: Line[]; customerId: string | null };
  let holds = $state<Hold[]>(JSON.parse(localStorage.getItem('toko.holds') ?? '[]'));
  function saveHolds() {
    localStorage.setItem('toko.holds', JSON.stringify(holds));
  }
  function hold() {
    if (!lines.length) return;
    holds = [
      ...holds,
      {
        id: uuidv7(),
        at: new Date().toISOString(),
        label: `${lines.length} item · ${rupiah(total)}`,
        lines,
        customerId
      }
    ];
    saveHolds();
    reset();
    cartOpen = false;
    notice = 'Transaksi ditahan';
  }
  function resume(h: Hold) {
    lines = h.lines;
    customerId = h.customerId;
    holds = holds.filter((x) => x.id !== h.id);
    saveHolds();
  }

  async function submit() {
    if (!lines.length) return;
    if (lines.some((l) => l.qty <= 0)) {
      error = 'Ada baris dengan qty 0';
      return;
    }
    if (paid < total) {
      error = `Pembayaran kurang ${rupiah(total - paid)}`;
      return;
    }
    if (payCredit > 0 && !customerId) {
      error = 'Kasbon wajib pilih pelanggan';
      return;
    }
    busy = true;
    error = '';

    const saleId = uuidv7();
    const payments = [
      { method: 'cash', amount: Math.min(payCash, Math.max(0, total - payTransfer - payQris - payCredit)) + kembalian },
      { method: 'transfer', amount: payTransfer },
      { method: 'qris', amount: payQris },
      { method: 'credit', amount: payCredit }
    ].filter((p) => p.amount > 0);

    const body = {
      id: saleId,
      customer_id: customerId,
      discount: saleDiscount,
      device_id: deviceId(),
      created_at: new Date().toISOString(),
      items: lines.map((l) => ({
        id: uuidv7(),
        product_unit_id: l.unit.id,
        qty: l.qty,
        unit_price: l.price,
        discount: l.discount
      })),
      payments
    };

    const receipt: ReceiptData = {
      store: 'Toko Berkah Plastik & Bahan Kue',
      invoice: 'OFFLINE-' + saleId.slice(0, 8),
      cashier: app.user?.name ?? '',
      customer: customer?.name ?? null,
      at: new Date(),
      lines: lines.map((l) => ({
        name: l.product.name, qty: l.qty, unit: l.unit.unit_name, price: l.price, discount: l.discount
      })),
      subtotal,
      discount: saleDiscount,
      total,
      payments
    };

    try {
      const sale = await api<any>('/sales', {
        method: 'POST',
        headers: { 'Idempotency-Key': saleId },
        body: JSON.stringify(body)
      });
      receipt.invoice = sale.invoice_no;
      applyStock([]);
      reduceLocalStock(sale.items.map((i: any) => ({ product_id: i.product_id, qty_base: i.qty_base })));
      notice = `Nota ${sale.invoice_no} tersimpan`;
    } catch (e) {
      // Rule errors (not enough stock, credit limit) must be shown, not queued.
      if (e instanceof ApiError && e.code !== 'UNAUTHORIZED' && !(e instanceof TypeError)) {
        if (['STOCK_INSUFFICIENT', 'CREDIT_LIMIT', 'PAYMENT_SHORT', 'FORBIDDEN', 'CUSTOMER_REQUIRED'].includes(e.code)) {
          error = e.message;
          busy = false;
          return;
        }
      }
      enqueue(body);
      reduceLocalStock(
        lines.map((l) => ({ product_id: l.product.id, qty_base: l.qty * l.unit.factor_to_base }))
      );
      notice = 'Offline: transaksi masuk antrean, akan terkirim otomatis';
      void flushQueue();
    }

    // The note is still assembled even when not shown: its text feeds the WhatsApp
    // link and can be opened again through "Nota lalu" if the buyer changes their mind.
    const text = renderReceipt(receipt);
    if (cetakNota) lastReceipt = { text, wa: waUrl(customer?.phone_wa, text) };
    reset();
    cartOpen = false;
    busy = false;
  }
</script>

<svelte:head><title>Kasir</title></svelte:head>

<!-- The search box leans on the bottom edge of the gradient header, as in
     ui_kasir_toko_plastik.html: a floating white card rather than a plain row.
     Online status and the queue count already live in the header, so the device
     status row that used to sit here is gone — along with the "🖨 58mm" badge
     that promised a thermal printer not yet wired up. -->
<!-- No overlap into the header: the header here is `fixed`, so a search box
     pulled upwards would hide behind it as the page scrolls. The floating card
     shape stays — 17 px corners and a warm shadow. -->
<div class="mt-space-sm px-gutter print:hidden">
  <label class="search h-13 rounded-[17px] shadow-[0_8px_18px_rgba(169,71,23,0.10)]">
    <span class="ikon h-[18px] w-[18px] text-on-surface-variant" style="--ikon: url('/assets/icons/search.svg');" aria-hidden="true"></span>
    <input
      bind:this={searchBox}
      placeholder="Cari barang atau scan barcode…"
      bind:value={q}
      onkeydown={onSearchKey}
      autocomplete="off"
    />
    {#if q}
      <button class="shrink-0 p-1 text-on-surface-variant" aria-label="Bersihkan" onclick={() => { q = ''; searchBox?.focus(); }}>
        ⌫
      </button>
    {/if}
  </label>
</div>

<!-- Category filter: one scrollable row, not a dropdown. -->
<nav class="no-scrollbar mt-space-md flex items-center gap-2 overflow-x-auto px-gutter print:hidden">
  <button class="chip shrink-0 {cat === null ? 'chip-active' : ''}" onclick={() => (cat = null)}>Semua</button>
  {#each app.cache.categories as c (c.id)}
    <button class="chip shrink-0 {cat === c.id ? 'chip-active' : ''}" onclick={() => (cat = c.id)}>
      {c.name}
    </button>
  {/each}
</nav>

{#if notice}
  <div class="mx-gutter mb-space-sm rounded-lg bg-secondary-container px-space-md py-space-sm text-body-md text-on-secondary-container print:hidden">
    {notice}
    <button class="ml-2 underline" onclick={() => (notice = '')}>tutup</button>
  </div>
{/if}
{#if error && !cartOpen}
  <div class="mx-gutter mb-space-sm rounded-lg bg-error-container px-space-md py-space-sm text-body-md text-on-error-container print:hidden" role="alert">
    {error}
  </div>
{/if}

<div class="mt-space-lg flex items-center justify-between gap-space-sm px-gutter print:hidden">
  <h2 class="text-headline-sm">Daftar Barang</h2>
  <div class="flex items-center gap-space-sm">
    <span class="text-label-sm text-on-surface-variant">{results.length} produk</span>
    <button class="chip" onclick={bukaNotaHariIni}>🧾 Nota lalu</button>
  </div>
</div>

<!-- Catalogue: always one card per row. The app frame is locked at 480 px, so
     two columns would only squeeze the card rather than use the space. -->
<section class="mt-space-sm space-y-space-sm px-gutter pb-36 print:hidden">
  {#each results as p (p.id)}
    {@const u = unitTerpilih(p)}
    {@const st = statusStok(p)}
    <article class="tile flex flex-col gap-space-sm">
      <!-- Three columns as in ui_kasir_toko_plastik.html: image, details, then
           the add button. Everything the cashier needs to read is in the middle
           column and reads top to bottom: name, stock, price of the selected
           unit, then the other units to choose from. -->
      <div class="grid grid-cols-[76px_minmax(0,1fr)_38px] items-start gap-space-md">
        <img
          class="h-[82px] w-[76px] shrink-0 rounded-[13px] bg-surface-container object-cover"
          src={p.image_url || GAMBAR_DEFAULT}
          alt=""
          loading="lazy"
          onerror={(e) => ((e.currentTarget as HTMLImageElement).src = GAMBAR_DEFAULT)}
        />

        <div class="min-w-0">
          <h2 class="truncate text-label-lg leading-tight font-bold">{p.name}</h2>
          <div class="mt-1 flex flex-wrap items-center gap-space-xs">
            <span class={st.kelas}><span class="badge-dot"></span>{stokLabel(p)}</span>
            {#if p.has_expiry}
              <!-- Batches and expiry dates follow in Phase 2; the FEFO marker is
                   already shown so the cashier picks the oldest stock first. -->
              <span class="badge bg-primary-fixed text-on-primary-fixed">FEFO</span>
            {/if}
          </div>

          {#if p.is_weighed}
            {@const bu = baseUnit(p)}
            {@const berat = gram[p.id] ?? 0}
            <div class="mt-1 text-label-lg font-bold text-primary">
              {rupiah(priceOf(bu, tierId))}
              <span class="text-label-sm font-normal text-on-surface-variant">/ {p.base_unit}</span>
            </div>
            <!-- Bulk goods: one tight control holding minus, the figure, plus.
                 The figure can still be typed directly for a weight that is not
                 round. -->
            <div class="mt-space-sm flex w-max items-center overflow-hidden rounded-[11px] border border-outline-variant">
              <button
                class="h-8 w-9 bg-primary-fixed text-label-lg font-bold text-primary disabled:opacity-50"
                aria-label="Kurangi bobot"
                disabled={berat <= 0}
                onclick={() => (gram[p.id] = Math.max(0, berat - LANGKAH_GRAM))}
              >−</button>
              <input
                class="h-8 w-20 bg-surface-container-lowest text-center text-label-md outline-none"
                type="number"
                min="0"
                inputmode="numeric"
                aria-label="bobot {p.base_unit}"
                value={berat}
                oninput={(e) => (gram[p.id] = Math.max(0, +(e.currentTarget as HTMLInputElement).value))}
              />
              <button
                class="h-8 w-9 bg-primary-fixed text-label-lg font-bold text-primary"
                aria-label="Tambah bobot"
                onclick={() => (gram[p.id] = berat + LANGKAH_GRAM)}
              >+</button>
            </div>
            {#if berat > 0}
              <div class="mt-space-xs text-label-md">
                {berat.toLocaleString('id-ID')} {p.base_unit} ·
                <b class="text-primary">{rupiah(berat * priceOf(bu, tierId, berat))}</b>
              </div>
            {/if}
          {:else}
            <div class="mt-1 text-label-lg font-bold text-primary">
              {rupiah(priceOf(u, tierId))}
              <span class="text-label-sm font-normal text-on-surface-variant">/ {u?.unit_name}</span>
            </div>
            <!-- Units: small boxes with a name and a price, the selected one
                 filled. Columns are `auto-fill` with a 76 px minimum: three per
                 row in the 480 px frame, two on a 360 px phone. Five units wrap
                 instead of being squeezed until unreadable. -->
            <div
              class="mt-space-sm grid gap-space-xs"
              style="grid-template-columns: repeat(auto-fill, minmax(76px, 1fr));"
            >
              {#each p.units as un (un.id)}
                {@const aktif = un.id === u?.id}
                <button
                  class="min-w-0 rounded-[10px] border px-1 py-1 text-center transition
                         {aktif
                           ? 'border-primary bg-primary text-on-primary'
                           : 'border-outline-variant bg-surface-container-lowest text-on-surface-variant'}"
                  aria-pressed={aktif}
                  onclick={() => (pilihUnit[p.id] = un.id)}
                >
                  <span class="block truncate text-label-sm">
                    {un.unit_name}{un.factor_to_base > 1 ? ` (${un.factor_to_base.toLocaleString('id-ID')})` : ''}
                  </span>
                  <b class="block truncate text-label-md {aktif ? 'text-on-primary' : 'text-primary'}">
                    {rupiah(priceOf(un, tierId))}
                  </b>
                </button>
              {/each}
            </div>
          {/if}
        </div>

        <button
          class="flex h-[34px] w-[34px] shrink-0 items-center justify-center rounded-full bg-primary text-xl
                 leading-none text-on-primary shadow-[0_4px_9px_rgba(168,91,8,0.25)] transition
                 active:scale-95 disabled:opacity-60 disabled:active:scale-100"
          aria-label="Tambah {p.name} ke nota"
          disabled={p.is_weighed && (gram[p.id] ?? 0) <= 0}
          onclick={() => {
            if (p.is_weighed) {
              const berat = gram[p.id] ?? 0;
              if (berat <= 0) return;
              addProduct(p, baseUnit(p), berat);
              gram[p.id] = 0;
            } else {
              addProduct(p, u);
            }
          }}
        >
          <span aria-hidden="true">+</span>
        </button>
      </div>
    </article>
  {:else}
    <p class="py-space-xl text-center text-on-surface-variant">Tidak ada barang cocok.</p>
  {/each}
</section>

<!-- Cart bar floating above the tab bar: the note contents and the pay button stay visible. -->
{#if lines.length || holds.length}
  <!-- 28 px narrower than the frame, like `.cartbar` in the design:
       `max-w-[480px]` would make it flush with the frame edge, hugging the screen. -->
  <aside class="pointer-events-none fixed inset-x-0 bottom-[78px] z-30 py-2 print:hidden">
    <div class="pointer-events-auto mx-auto flex w-[calc(100%-28px)] max-w-[452px] flex-col items-stretch gap-space-xs">
      {#if holds.length}
        <button
          class="self-start rounded-full bg-surface-container-lowest px-3 py-1
                 text-label-sm font-semibold text-on-surface-variant shadow-sm"
          onclick={() => (holdSheet = true)}
        >
          ⏸ Ditahan ({holds.length})
        </button>
      {/if}
      {#if lines.length}
        <!-- Dark bar as in ui_kasir_toko_plastik.html: the cart contents on the
             left, one orange button holding the total on the right. Dark so this
             bar does not compete with the orange ＋ button on every card. -->
        <div
          class="flex items-center gap-space-md rounded-[19px] bg-[#252323] px-space-md py-space-md text-white
                 shadow-[0_9px_28px_rgba(33,21,14,0.30)]"
        >
          <span class="text-2xl leading-none" aria-hidden="true">🛒</span>
          <button class="min-w-0 flex-1 text-left" onclick={() => (cartOpen = true)}>
            <span class="block text-label-lg font-bold">Keranjang Belanja</span>
            <span class="block text-label-sm text-white/75">
              {qtyTotal.toLocaleString('id-ID')} item · {lines.length} baris
            </span>
          </button>
          <button
            class="shrink-0 rounded-[14px] px-space-lg py-space-md text-label-lg font-bold text-white
                   transition active:scale-95"
            style="background: linear-gradient(130deg, #f05b0b, #ff8b36);"
            onclick={() => (cartOpen = true)}
          >
            {rupiah(total)} ›
          </button>
        </div>
      {/if}
    </div>
  </aside>
{/if}

<!-- Cart + payment sheet -->
{#if cartOpen}
  <div class="sheet print:hidden">
    <div class="sheet-head">
      <div class="min-w-0">
        <h2 class="font-display text-headline-md">Rincian Nota</h2>
        <p class="truncate text-label-sm text-on-surface-variant">
          {app.user?.name ?? ''} · {customer?.name ?? 'Umum'} · harga {tierName}
        </p>
      </div>
      <div class="flex shrink-0 items-center gap-space-xs">
        <button
          class="icon-btn text-error"
          title="Kosongkan"
          aria-label="Kosongkan nota"
          onclick={() => { reset(); cartOpen = false; }}
        >🗑</button>
        <button class="icon-btn bg-surface-container" aria-label="Tutup" onclick={() => (cartOpen = false)}>✕</button>
      </div>
    </div>

    <div class="sheet-body">
      <!-- The price tier moved here: on the till screen it only needs touching
           when a wholesale buyer walks in, not pinned permanently above the
           catalogue. Each line price can still be typed by hand below. -->
      <div class="tile space-y-space-sm">
        <div class="flex items-center justify-between gap-space-sm">
          <span class="text-label-md text-on-surface-variant">Tingkat harga</span>
          <div class="flex flex-wrap justify-end gap-space-xs">
            {#each app.cache.price_tiers as t (t.id)}
              <button
                class="chip {t.id === tierId ? 'chip-active' : ''}"
                aria-pressed={t.id === tierId}
                onclick={() => (tierPilihan = t.id)}
              >
                {t.name}
              </button>
            {/each}
          </div>
        </div>
        <div class="flex items-center justify-between gap-space-sm border-t border-outline-variant pt-space-sm">
          <span class="min-w-0">
            <span class="block text-label-md text-on-surface-variant">Pelanggan</span>
            <span class="block truncate text-label-lg">{customer?.name ?? 'Umum'}</span>
          </span>
          <button class="btn-secondary h-9 shrink-0 px-space-md text-label-md" onclick={() => (pelangganSheet = true)}>
            {customer ? 'Ganti' : 'Pilih'}
          </button>
        </div>
      </div>

      {#each lines as l (l.key)}
        <div class="tile">
          <div class="flex items-start justify-between gap-space-sm">
            <div class="min-w-0 font-semibold">
              <span aria-hidden="true">{ikonProduk(l.product)}</span>
              {l.product.name}
            </div>
            <button class="px-1 text-error" title="Hapus" aria-label="Hapus baris" onclick={() => (lines = lines.filter((x) => x !== l))}>
              ✕
            </button>
          </div>

          <div class="mt-1 flex flex-wrap items-center gap-space-sm">
            <select
              class="rounded-lg bg-surface-container-low px-2 py-1 text-label-md"
              aria-label="satuan"
              value={l.unit.id}
              onchange={(e) => setUnit(l, (e.currentTarget as HTMLSelectElement).value)}
            >
              {#each l.product.units as u (u.id)}
                <option value={u.id}>{u.unit_name} (×{u.factor_to_base})</option>
              {/each}
            </select>

            {#if l.product.is_weighed && l.unit.factor_to_base === 1}
              <input
                class="w-24 rounded-lg bg-surface-container-low px-2 py-1 text-right"
                type="number"
                min="0"
                step="1"
                inputmode="numeric"
                aria-label="berat {l.product.base_unit}"
                value={l.qty}
                oninput={(e) => setQty(l, +(e.currentTarget as HTMLInputElement).value)}
              />
              <span class="text-label-md text-on-surface-variant">{l.product.base_unit}</span>
            {:else}
              <div class="flex items-center gap-1 rounded-full bg-surface-container-low p-1">
                <button class="step-btn bg-surface-container" aria-label="Kurangi" onclick={() => setQty(l, l.qty - 1)}>
                  −
                </button>
                <input
                  class="w-12 rounded-md bg-transparent px-1 py-1 text-center font-bold"
                  type="number"
                  min="0"
                  inputmode="numeric"
                  aria-label="jumlah"
                  value={l.qty}
                  oninput={(e) => setQty(l, +(e.currentTarget as HTMLInputElement).value)}
                />
                <button class="step-btn bg-primary text-on-primary" aria-label="Tambah" onclick={() => setQty(l, l.qty + 1)}>
                  ＋
                </button>
              </div>
            {/if}

            <span class="ml-auto font-semibold">{rupiah(Math.max(0, l.qty * l.price - l.discount))}</span>
          </div>

          <div class="mt-1 text-label-sm text-on-surface-variant">
            @ {rupiah(l.price)} / {l.unit.unit_name}
            {#if hematTier(l) > 0}<b class="text-secondary"> · harga {tierName}</b>{/if}
            {#if stokSisa(l) < 0}<b class="text-error"> · stok kurang</b>{/if}
          </div>

          {#if isOwner()}
            <div class="mt-1 flex gap-space-sm text-label-sm">
              <label class="flex items-center gap-1">
                harga
                <input
                  class="w-24 rounded-lg bg-surface-container-low px-1 py-1 text-right"
                  type="number"
                  value={l.price}
                  oninput={(e) => { l.price = +(e.currentTarget as HTMLInputElement).value; l.manualPrice = true; }}
                />
              </label>
              <label class="flex items-center gap-1">
                diskon
                <input
                  class="w-20 rounded-lg bg-surface-container-low px-1 py-1 text-right"
                  type="number"
                  bind:value={l.discount}
                />
              </label>
            </div>
          {/if}
        </div>
      {:else}
        <p class="py-space-xl text-center text-on-surface-variant">Keranjang kosong. Scan atau cari barang.</p>
      {/each}

      <div class="tile">
        <div class="flex justify-between text-label-md text-on-surface-variant">
          <span>Subtotal</span>
          <span>{rupiah(subtotal)}</span>
        </div>
        {#if tierSaving > 0}
          <div class="mt-1 flex justify-between text-label-sm text-secondary">
            <span>Hemat harga {tierName}</span>
            <span>−{rupiah(tierSaving)}</span>
          </div>
        {/if}
        {#if isOwner()}
          <div class="mt-space-sm flex items-center justify-between text-label-md">
            <span>Diskon nota</span>
            <input
              class="w-28 rounded-lg bg-surface-container-low px-2 py-1 text-right"
              type="number"
              bind:value={saleDiscount}
            />
          </div>
        {/if}
        <div class="mt-space-sm flex items-end justify-between border-t border-outline-variant/50 pt-space-sm">
          <span class="text-label-lg">Total</span>
          <span class="text-numeric text-primary">{rupiah(total)}</span>
        </div>
      </div>

      <!-- Payment methods: each amount is stored on its own, so a mix still works. -->
      <div class="tile p-0">
        <div class="flex overflow-hidden rounded-t-2xl border-b border-outline-variant/50">
          {#each [['cash', '💵 Tunai'], ['qris', '📱 QRIS'], ['transfer', '🏦 Transfer'], ['credit', '📒 Kasbon']] as [m, label]}
            <button
              class="flex-1 px-space-xs py-space-sm text-label-md transition-colors
                     {method === m ? 'bg-primary text-on-primary' : 'text-on-surface-variant'}"
              onclick={() => pilihMetode(m as typeof method)}
            >
              {label}
            </button>
          {/each}
        </div>

        <div class="space-y-space-sm p-space-md">
          {#if method === 'cash'}
            <div class="no-scrollbar flex items-center gap-space-xs overflow-x-auto">
              <button
                class="chip shrink-0 {payCash === total ? 'chip-active' : ''}"
                onclick={() => { payCash = total; cashTouched = true; }}
              >
                Uang pas
              </button>
              {#each tenderOptions(total) as n}
                <button
                  class="chip shrink-0 {payCash === n ? 'chip-active' : ''}"
                  onclick={() => { payCash = n; cashTouched = true; }}
                >
                  {n.toLocaleString('id-ID')}
                </button>
              {/each}
            </div>
            <label class="block">
              <span class="label">Diterima tunai (F7)</span>
              <input
                class="input text-right text-headline-md"
                type="number"
                min="0"
                inputmode="numeric"
                value={payCash}
                oninput={(e) => { payCash = +(e.currentTarget as HTMLInputElement).value; cashTouched = true; }}
              />
            </label>
            <!-- Change is worked out here, before Pay is pressed: the cashier
                 gets the money ready while the buyer is still in their wallet. A
                 small line in the sheet footer is not enough for a figure read
                 while counting cash. -->
            <div
              class="flex items-center justify-between gap-space-sm rounded-lg px-space-md py-space-sm
                     {paid >= total ? 'bg-secondary-container text-on-secondary-container' : 'bg-warning-container text-on-warning-container'}"
            >
              <span class="text-label-md">{paid >= total ? 'Kembalian' : 'Masih kurang'}</span>
              <span class="text-numeric">{rupiah(paid >= total ? kembalian : total - paid)}</span>
            </div>
          {:else if method === 'transfer'}
            <label class="block"><span class="label">Transfer</span>
              <input class="input text-right text-headline-md" type="number" min="0" inputmode="numeric" bind:value={payTransfer} />
            </label>
          {:else if method === 'qris'}
            <label class="block"><span class="label">QRIS</span>
              <input class="input text-right text-headline-md" type="number" min="0" inputmode="numeric" bind:value={payQris} />
            </label>
          {:else}
            <label class="block"><span class="label">Kasbon</span>
              <input class="input text-right text-headline-md" type="number" min="0" inputmode="numeric" bind:value={payCredit} />
            </label>
          {/if}

          {#if customer}
            <div class="flex flex-wrap justify-between gap-space-xs rounded-lg bg-tertiary-fixed px-space-md py-space-sm text-label-sm text-on-tertiary-fixed">
              <span>Saldo kasbon {customer.name}: <b>{rupiah(customer.debt ?? 0)}</b></span>
              <span>
                {customer.credit_limit > 0
                  ? `Limit ${rupiah(customer.credit_limit)} (sisa ${rupiah(Math.max(0, sisaLimit ?? 0))})`
                  : 'Tanpa batas kasbon'}
              </span>
            </div>
          {:else if payCredit > 0}
            <!-- Credit is the only thing that truly needs a customer: the debt
                 has to attach to someone. The message doubles as the way out
                 rather than a dead end. -->
            <button
              class="flex w-full items-center justify-between gap-space-sm rounded-lg bg-error-container
                     px-space-md py-space-sm text-label-md text-on-error-container"
              onclick={() => (pelangganSheet = true)}
            >
              <span>Kasbon harus atas nama pelanggan.</span>
              <span class="font-semibold underline">Pilih</span>
            </button>
          {/if}
        </div>
      </div>

      {#if error}
        <p class="rounded-lg bg-error-container px-space-md py-space-sm text-body-md text-on-error-container" role="alert">
          {error}
        </p>
      {/if}
    </div>

    <div class="sheet-foot">
      <div class="flex items-center justify-between gap-space-sm">
        <Centang bind:checked={cetakNota} label="Cetak nota setelah bayar" />
        <span class="text-label-sm text-on-surface-variant">
          {cetakNota ? 'Nota tampil di layar' : 'Langsung selesai'}
        </span>
      </div>
      <div class="flex justify-between text-label-md">
        <span class="text-on-surface-variant">Dibayar {rupiah(paid)}</span>
        <span class="font-semibold {paid >= total ? 'text-secondary' : 'text-error'}">
          {paid >= total ? `Kembalian ${rupiah(kembalian)}` : `Kurang ${rupiah(total - paid)}`}
        </span>
      </div>
      <!-- Hold is as tall as the Pay button: two buttons on a row must line up. -->
      <div class="flex items-stretch gap-space-sm">
        <button class="btn-secondary h-14 shrink-0 px-space-lg" onclick={hold} disabled={!lines.length}>
          ⏸ Tahan
        </button>
        <button
          class="btn-primary h-14 flex-1 text-headline-sm"
          disabled={busy || !lines.length || paid < total}
          onclick={submit}
        >
          {busy ? 'Menyimpan…' : `BAYAR ${rupiah(total)}`}
        </button>
      </div>
    </div>
  </div>
{/if}

<!-- Customer sheet: pick an existing one or register a new one without leaving the page. -->
{#if pelangganSheet}
  <div class="sheet print:hidden">
    <div class="sheet-head">
      <h2 class="font-display text-headline-md">Pilih Pelanggan</h2>
      <button class="icon-btn bg-surface-container" aria-label="Tutup" onclick={() => (pelangganSheet = false)}>✕</button>
    </div>
    <div class="sheet-body">
      <input class="input" placeholder="Cari nama pelanggan…" bind:value={qPelanggan} />
      <button
        class="tile w-full text-left"
        onclick={() => { customerId = null; tierPilihan = null; pelangganSheet = false; }}
      >
        <div class="font-semibold">Umum (tanpa pelanggan)</div>
        <div class="text-label-sm text-on-surface-variant">Harga eceran, tidak bisa kasbon</div>
      </button>
      {#each pelangganCocok as c (c.id)}
        <button
          class="tile w-full text-left {customerId === c.id ? 'ring-2 ring-primary' : ''}"
          onclick={() => { customerId = c.id; tierPilihan = null; pelangganSheet = false; }}
        >
          <div class="flex items-center justify-between gap-space-sm">
            <span class="truncate font-semibold">{c.name}</span>
            <span class="shrink-0 text-label-sm">{rupiah(c.debt ?? 0)}</span>
          </div>
          <div class="text-label-sm text-on-surface-variant">
            {app.cache.price_tiers.find((t) => t.id === c.price_tier_id)?.name ?? 'eceran'}
            {#if c.phone_wa}· {c.phone_wa}{/if}
          </div>
        </button>
      {:else}
        <p class="py-space-md text-center text-on-surface-variant">Tidak ada pelanggan cocok.</p>
      {/each}
    </div>
    <div class="sheet-foot">
      <button class="btn-primary w-full" onclick={() => { pelangganSheet = false; pelangganBaru = true; }}>
        ＋ Pelanggan baru
      </button>
    </div>
  </div>
{/if}

<!-- Held sales: the cashier serves another buyer, then comes back. -->
{#if holdSheet}
  <div class="sheet print:hidden">
    <div class="sheet-head">
      <h2 class="font-display text-headline-md">Transaksi Ditahan</h2>
      <button class="icon-btn bg-surface-container" aria-label="Tutup" onclick={() => (holdSheet = false)}>✕</button>
    </div>
    <div class="sheet-body">
      {#each holds as h (h.id)}
        <button
          class="tile flex w-full items-center justify-between text-left"
          onclick={() => { resume(h); holdSheet = false; }}
        >
          <span>
            <span class="block font-semibold">{h.label}</span>
            <span class="text-label-sm text-on-surface-variant">{tanggal(h.at)}</span>
          </span>
          <span class="text-label-md text-primary">lanjutkan ➜</span>
        </button>
      {:else}
        <p class="py-space-md text-center text-on-surface-variant">Tidak ada transaksi ditahan.</p>
      {/each}
    </div>
  </div>
{/if}

<!-- Today's notes: pick one to reprint its receipt. -->
{#if notaHariIni}
  <div class="sheet print:hidden">
    <div class="sheet-head">
      <h2 class="font-display text-headline-md">Nota Hari Ini</h2>
      <button class="icon-btn bg-surface-container" aria-label="Tutup" onclick={() => (notaHariIni = null)}>✕</button>
    </div>
    <div class="sheet-body">
      {#each notaHariIni as s (s.id)}
        <div class="tile flex items-center justify-between gap-space-sm">
          <div class="min-w-0">
            <div class="font-mono text-label-md">{s.invoice_no}</div>
            <div class="truncate text-label-sm text-on-surface-variant">
              {s.customer?.name ?? 'Umum'}{s.status === 'void' ? ' · dibatalkan' : ''}
            </div>
          </div>
          <span class="shrink-0 font-semibold">{rupiah(s.total)}</span>
          <button class="btn-secondary h-9 shrink-0 px-space-md text-label-md" onclick={() => cetakUlang(s)}>Struk</button>
        </div>
      {:else}
        <p class="py-space-md text-center text-on-surface-variant">Belum ada nota hari ini.</p>
      {/each}
    </div>
  </div>
{/if}

{#if lastReceipt}
  <Struk text={lastReceipt.text} wa={lastReceipt.wa} onclose={() => (lastReceipt = null)} />
{/if}

{#if pelangganBaru}
  <PelangganModal
    onclose={() => (pelangganBaru = false)}
    onsaved={(c) => {
      customerId = c.id;
      pelangganBaru = false;
      notice = `Pelanggan ${c.name} tersimpan, harga ikut tingkatnya`;
    }}
  />
{/if}
