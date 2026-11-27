<script lang="ts">
  import { api, rupiah, tanggal, uuidv7, type Customer } from '$lib/app.svelte';
  import PelangganModal from '$lib/PelangganModal.svelte';
  import { onMount } from 'svelte';

  let daftar = $state<any[]>([]);
  let hanyaBerhutang = $state(true);
  let q = $state('');
  let detail = $state<any | null>(null);
  let bayar = $state(0);
  let metode = $state('cash');
  let error = $state('');
  let notice = $state('');
  let busy = $state(false);
  let memuat = $state(true);
  // null = closed, 'baru' = new customer, Customer = edit that customer.
  let form = $state<'baru' | Customer | null>(null);

  async function muat() {
    error = '';
    memuat = true;
    try {
      daftar = await api<any[]>(`/customers?with_debt=${hanyaBerhutang}&q=${encodeURIComponent(q)}`);
    } catch (e) { error = (e as Error).message; } finally { memuat = false; }
  }
  onMount(muat);
  $effect(() => { void hanyaBerhutang; void q; void muat(); });

  async function buka(id: string) {
    error = '';
    try {
      detail = await api<any>(`/customers/${id}/credits`);
      bayar = 0;
    } catch (e) { error = (e as Error).message; }
  }

  async function simpanBayar() {
    if (!detail) return;
    busy = true; error = '';
    try {
      const res = await api<{ debt: number }>(`/customers/${detail.customer.id}/credit-payments`, {
        method: 'POST',
        body: JSON.stringify({ id: uuidv7(), amount: bayar, method: metode })
      });
      notice = `Pembayaran tercatat, sisa hutang ${rupiah(res.debt)}`;
      await buka(detail.customer.id);
      await muat();
    } catch (e) { error = (e as Error).message; } finally { busy = false; }
  }

  async function pelangganTersimpan(c: Customer) {
    form = null;
    notice = `Pelanggan ${c.name} tersimpan`;
    // A new customer has no debt yet, so the "only those in debt" filter would
    // hide them. Open the filter so the saved record is visible.
    hanyaBerhutang = false;
    await muat();
    if (detail?.customer.id === c.id) await buka(c.id);
  }

  let totalHutang = $derived(daftar.reduce((a, c) => a + (c.debt ?? 0), 0));
</script>

<svelte:head><title>Kasbon</title></svelte:head>

<!-- Laid out like the Produk screen: one search row, one action row (a single
     primary + one filter), then the list heading with a count. All four used to
     crowd into one `flex-wrap` row and broke into four ragged lines at 480 px. -->
     empat baris compang-camping di layar 430 px. -->
<div class="space-y-space-sm px-gutter-sm pt-space-sm">
  <label class="search">
    <span class="ikon h-4 w-4 text-on-surface-variant" style="--ikon: url('/assets/icons/search.svg');" aria-hidden="true"></span>
    <input placeholder="Cari pelanggan…" aria-label="Cari pelanggan" bind:value={q} />
  </label>

  <div class="flex items-center gap-space-sm">
    <button class="btn-primary h-10 flex-1 px-space-md text-label-md" onclick={() => (form = 'baru')}>
      <span class="ikon h-4 w-4" style="--ikon: url('/assets/icons/plus.svg');" aria-hidden="true"></span>
      Tambah Pelanggan
    </button>
    <button
      class="h-10 flex-1 px-space-md text-label-md {hanyaBerhutang ? 'btn-primary' : 'btn-accent'}"
      aria-pressed={hanyaBerhutang}
      onclick={() => (hanyaBerhutang = !hanyaBerhutang)}
    >
      <span class="ikon h-4 w-4" style="--ikon: url('/assets/icons/wallet.svg');" aria-hidden="true"></span>
      Berhutang saja
    </button>
  </div>

  <!-- The number the owner looks for most: standing on its own, not a badge
       tucked at the end of a toolbar. -->
  <div class="flex items-center justify-between rounded-lg bg-primary-fixed px-space-md py-space-sm">
    <span class="text-label-md text-on-primary-fixed">Total hutang berjalan</span>
    <span class="text-stock text-on-primary-fixed">{rupiah(totalHutang)}</span>
  </div>
</div>

{#if notice}
  <p class="mx-gutter-sm mt-space-sm rounded-lg bg-secondary-container px-space-md py-space-sm text-body-md text-on-secondary-container">
    {notice}
  </p>
{/if}
{#if error}
  <p class="mx-gutter-sm mt-space-sm rounded-lg bg-error-container px-space-md py-space-sm text-body-md text-on-error-container" role="alert">
    {error}
  </p>
{/if}

<div class="mt-space-md flex items-center justify-between px-gutter-sm">
  <h2 class="text-headline-sm">{hanyaBerhutang ? 'Pelanggan Berhutang' : 'Daftar Pelanggan'}</h2>
  <span class="text-label-sm text-on-surface-variant">{daftar.length} pelanggan</span>
</div>

<!-- One card per customer: a four-column table is unreadable on a phone. -->
<ul class="mt-space-sm space-y-space-sm px-gutter-sm pb-space-xl">
  {#each daftar as c (c.id)}
    <li class="tile flex items-center gap-space-sm">
      <button class="min-w-0 flex-1 text-left" onclick={() => buka(c.id)}>
        <span class="block truncate text-headline-sm">{c.name}</span>
        <span class="block truncate text-label-sm text-on-surface-variant">
          {c.tier_name ?? 'eceran'}{c.phone_wa ? ` · ${c.phone_wa}` : ''}
        </span>
        <span class="mt-space-xs block text-stock {c.debt > 0 ? 'text-primary' : 'text-on-surface-variant'}">
          {rupiah(c.debt)}
        </span>
      </button>
      <button
        class="icon-btn h-9 w-9 shrink-0 text-on-surface-variant"
        aria-label="Ubah data {c.name}"
        onclick={() => (form = c)}
      >
        <span class="ikon h-4 w-4" style="--ikon: url('/assets/icons/edit.svg');" aria-hidden="true"></span>
      </button>
    </li>
  {:else}
    <li class="tile py-space-xl text-center text-on-surface-variant">
      {memuat ? 'Memuat data pelanggan…' : 'Belum ada pelanggan. Tekan Tambah Pelanggan untuk menambah.'}
    </li>
  {/each}
</ul>

<!-- A single customer detail opens as a full sheet: on a phone there is no room
     for a second column beside the list. -->
{#if detail}
  <div class="sheet">
    <div class="sheet-head">
      <h2 class="font-display text-headline-md">Rincian Kasbon</h2>
      <button class="icon-btn bg-surface-container" aria-label="Tutup" onclick={() => (detail = null)}>✕</button>
    </div>
    <div class="sheet-body">
      <!-- Identity stacks instead of two columns: at 480 px a long name and the
           debt figure crowd each other if forced side by side. -->
      <div class="tile space-y-space-sm">
        <div class="flex items-start gap-space-sm">
          <div class="min-w-0 flex-1">
            <h3 class="truncate text-headline-sm">{detail.customer.name}</h3>
            <p class="truncate text-label-sm text-on-surface-variant">
              {detail.customer.phone_wa ?? 'tanpa nomor WA'}
            </p>
          </div>
          <button
            class="icon-btn h-9 w-9 shrink-0 text-on-surface-variant"
            aria-label="Ubah data pelanggan"
            onclick={() => (form = detail.customer)}
          >
            <span class="ikon h-4 w-4" style="--ikon: url('/assets/icons/edit.svg');" aria-hidden="true"></span>
          </button>
        </div>
        <div class="flex items-end justify-between gap-space-sm border-t border-outline-variant pt-space-sm">
          <div>
            <div class="text-label-sm text-on-surface-variant">Hutang</div>
            <div class="text-numeric text-primary">{rupiah(detail.customer.debt)}</div>
          </div>
          <div class="text-right text-label-sm text-on-surface-variant">
            {detail.customer.credit_limit > 0
              ? `batas ${rupiah(detail.customer.credit_limit)}`
              : 'tanpa batas kasbon'}
          </div>
        </div>
      </div>

      {#if detail.wa}
        <a class="btn-outline w-full" href={detail.wa.url} target="_blank" rel="noreferrer">Tagih via WA</a>
      {/if}

      <!-- Five columns do not fit at 480 px: every invoice becomes a small card
           with three figures side by side, the same pattern as the price row on
           the Produk screen. -->
      <div>
        <h3 class="mb-space-sm text-label-lg">Nota kasbon <span class="font-normal text-on-surface-variant">· tertua dibayar lebih dulu</span></h3>
        <ul class="space-y-space-sm">
          {#each detail.invoices as inv (inv.id)}
            <li class="tile p-0 {inv.remaining === 0 ? 'opacity-60' : ''}">
              <div class="flex items-center justify-between gap-space-sm px-space-md py-space-sm">
                <span class="truncate font-mono text-label-md">{inv.invoice_no}</span>
                <span class="shrink-0 text-label-sm text-on-surface-variant">{tanggal(inv.created_at)}</span>
              </div>
              <div class="grid grid-cols-3 gap-px border-t border-outline-variant bg-outline-variant">
                <div class="bg-surface-container-lowest px-space-md py-space-sm">
                  <div class="text-label-sm text-on-surface-variant">Nilai</div>
                  <div class="text-label-lg">{rupiah(inv.amount)}</div>
                </div>
                <div class="bg-surface-container-lowest px-space-md py-space-sm">
                  <div class="text-label-sm text-on-surface-variant">Dibayar</div>
                  <div class="text-label-lg">{rupiah(inv.paid)}</div>
                </div>
                <div class="bg-surface-container-lowest px-space-md py-space-sm">
                  <div class="text-label-sm text-on-surface-variant">Sisa</div>
                  <div class="text-label-lg {inv.remaining > 0 ? 'text-primary' : ''}">{rupiah(inv.remaining)}</div>
                </div>
              </div>
            </li>
          {:else}
            <li class="tile py-space-lg text-center text-body-md text-on-surface-variant">
              Belum ada nota kasbon.
            </li>
          {/each}
        </ul>
      </div>

      {#if detail.customer.debt > 0}
        <!-- Fields stack downwards instead of a `flex-wrap` that breaks at
             random: two full-width fields, then two buttons on one row. -->
        <div class="tile space-y-space-sm">
          <h3 class="text-label-lg">Terima pembayaran / cicilan</h3>
          <div>
            <label class="label" for="kasbon-jumlah">Jumlah</label>
            <input
              id="kasbon-jumlah"
              class="input text-right"
              type="number"
              min="0"
              max={detail.customer.debt}
              bind:value={bayar}
            />
          </div>
          <div>
            <label class="label" for="kasbon-metode">Metode</label>
            <select id="kasbon-metode" class="input" bind:value={metode}>
              <option value="cash">Tunai</option>
              <option value="transfer">Transfer</option>
              <option value="qris">QRIS</option>
            </select>
          </div>
          <div class="flex gap-space-sm pt-space-xs">
            <button class="btn-secondary flex-1" onclick={() => (bayar = detail.customer.debt)}>Lunasi</button>
            <button class="btn-primary flex-1" disabled={busy || bayar <= 0} onclick={simpanBayar}>Simpan</button>
          </div>
        </div>
      {/if}

      {#if detail.payments.length}
        <div>
          <h3 class="mb-space-sm text-label-lg">Riwayat pembayaran</h3>
          <ul class="tile space-y-space-sm p-space-md">
            {#each detail.payments as p (p.id)}
              <li class="flex items-start justify-between gap-space-sm border-b border-outline-variant pb-space-sm last:border-0 last:pb-0">
                <span class="min-w-0 flex-1">
                  <span class="block text-body-md">{tanggal(p.paid_at)} · {p.method}</span>
                  <span class="block truncate text-label-sm text-on-surface-variant">{p.by}</span>
                </span>
                <span class="shrink-0 text-label-lg">{rupiah(p.amount)}</span>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </div>
  </div>
{/if}

{#if form}
  {#key form === 'baru' ? 'baru' : form.id}
    <PelangganModal
      customer={form === 'baru' ? null : form}
      onclose={() => (form = null)}
      onsaved={pelangganTersimpan}
    />
  {/key}
{/if}
