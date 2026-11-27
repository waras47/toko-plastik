<script lang="ts">
  import { api, rupiah, tanggal, isOwner } from '$lib/app.svelte';
  import Struk from '$lib/Struk.svelte';
  import { onMount } from 'svelte';

  const hariIni = new Date(Date.now() + 7 * 3600_000).toISOString().slice(0, 10);
  let tanggalPilih = $state(hariIni);
  let d = $state<any | null>(null);
  let transaksi = $state<any[]>([]);
  let error = $state('');
  let memuat = $state(true);
  let alasan = $state('');
  let voidId = $state<string | null>(null);
  // Reprint: the receipt went missing, the printer jammed, or the buyer asks for the note a day later.
  let struk = $state<{ text: string; wa: string | null; invoice: string } | null>(null);

  async function muat() {
    error = '';
    memuat = true;
    try {
      d = await api<any>(`/reports/daily?date=${tanggalPilih}`);
      transaksi = await api<any[]>(`/sales?date=${tanggalPilih}`);
    } catch (e) { error = (e as Error).message; } finally { memuat = false; }
  }
  onMount(muat);
  $effect(() => { void tanggalPilih; void muat(); });

  async function batalkan() {
    if (!voidId) return;
    try {
      await api(`/sales/${voidId}/void`, { method: 'POST', body: JSON.stringify({ reason: alasan }) });
      voidId = null; alasan = '';
      await muat();
    } catch (e) { error = (e as Error).message; }
  }

  async function cetakUlang(s: any) {
    error = '';
    try {
      const d = await api<{ text: string; wa_url: string | null }>(`/sales/${s.id}/receipt`);
      struk = { text: d.text, wa: d.wa_url, invoice: s.invoice_no };
    } catch (e) { error = (e as Error).message; }
  }

  const METODE: Record<string, string> = { cash: 'Tunai', transfer: 'Transfer', qris: 'QRIS', credit: 'Kasbon' };
</script>

<svelte:head><title>Laporan harian</title></svelte:head>

<div class="mb-3 flex flex-wrap items-end gap-2 px-gutter pt-space-sm">
  <label class="text-body-md">Tanggal
    <input class="input mt-1 w-44" type="date" bind:value={tanggalPilih} max={hariIni} />
  </label>
  <button class="icon-btn bg-surface-container-lowest self-end" title="Muat ulang" aria-label="Muat ulang" onclick={muat}>↻</button>
</div>

{#if error}<p class="mx-gutter mb-2 rounded-xl bg-error-container px-3 py-2 text-body-md text-error">{error}</p>{/if}

{#if d}
  <div class="grid grid-cols-2 gap-3 px-gutter">
    {#each [
      ['Omzet', rupiah(d.omzet), 'text-secondary'],
      ['Transaksi', d.transaksi + ' nota', ''],
      ['Laba kotor', rupiah(d.laba_kotor), 'text-secondary'],
      ['Total kasbon berjalan', rupiah(d.kasbon_total), 'text-on-primary-fixed']
    ] as [label, value, cls]}
      <div class="card">
        <div class="text-body-sm uppercase text-on-surface-variant">{label}</div>
        <div class="mt-1 text-numeric font-bold {cls}">{value}</div>
      </div>
    {/each}
  </div>

  <div class="mt-3 grid gap-3 px-gutter">
    <div class="card">
      <h2 class="mb-2 font-bold">Kas masuk per metode</h2>
      <ul class="text-body-md">
        {#each d.per_metode as m}
          <li class="flex justify-between border-b border-outline-variant/50 py-1">
            <span>{METODE[m.method] ?? m.method}</span><span class="font-semibold">{rupiah(m.amount)}</span>
          </li>
        {:else}
          <li class="py-2 text-on-surface-variant/70">Belum ada transaksi.</li>
        {/each}
      </ul>
      <div class="mt-2 text-body-md text-on-surface-variant">
        Kasbon baru hari ini {rupiah(d.kasbon_baru)} · dibayar {rupiah(d.kasbon_dibayar)}
        {#if d.diskon > 0}· diskon {rupiah(d.diskon)}{/if}
        {#if d.dibatalkan > 0}· <span class="text-error">{d.dibatalkan} nota dibatalkan</span>{/if}
      </div>
    </div>

    <div class="card">
      <h2 class="mb-2 font-bold">Barang terlaris</h2>
      <ul class="text-body-md">
        {#each d.terlaris as t}
          <li class="flex justify-between border-b border-outline-variant/50 py-1">
            <span>{t.name} <span class="text-body-sm text-on-surface-variant/70">{t.qty_base.toLocaleString('id-ID')} {t.base_unit}</span></span>
            <span class="font-semibold">{rupiah(t.omzet)}</span>
          </li>
        {:else}
          <li class="py-2 text-on-surface-variant/70">Belum ada penjualan.</li>
        {/each}
      </ul>
    </div>
  </div>

  <section class="mt-3 px-gutter pb-space-lg">
    <h2 class="mb-space-sm font-display text-headline-sm">Daftar transaksi</h2>
    <ul class="space-y-space-xs">
      {#each transaksi as s (s.id)}
        <li
          class="tile {s.status === 'void' ? 'text-on-surface-variant/70' : ''}"
        >
          <div class="flex items-start justify-between gap-space-sm">
            <div class="min-w-0">
              <div class="font-mono text-label-md {s.status === 'void' ? 'line-through' : ''}">{s.invoice_no}</div>
              <div class="truncate text-label-sm text-on-surface-variant">
                {tanggal(s.created_at)} · {s.customer?.name ?? 'Umum'} · {s.cashier_name}
              </div>
              <div class="text-label-sm {s.status === 'void' ? 'text-error' : 'text-on-surface-variant'}">
                {s.status === 'void'
                  ? 'Dibatalkan: ' + (s.void_reason ?? '')
                  : s.status === 'credit'
                    ? 'Kasbon'
                    : 'Lunas'}
              </div>
            </div>
            <span class="shrink-0 text-right font-bold">{rupiah(s.total)}</span>
          </div>
          <div class="mt-space-xs flex flex-wrap justify-end gap-space-xs">
            <button class="btn-secondary h-9 px-space-md text-label-md" onclick={() => cetakUlang(s)}>🧾 Struk</button>
            {#if isOwner() && s.status !== 'void'}
              <button class="btn-ghost h-9 px-space-md text-label-md text-error" onclick={() => (voidId = s.id)}>
                Batalkan
              </button>
            {/if}
          </div>
        </li>
      {:else}
        <li class="tile py-space-xl text-center text-on-surface-variant">
          {memuat ? 'Memuat transaksi…' : 'Belum ada transaksi pada tanggal ini.'}
        </li>
      {/each}
    </ul>
  </section>
{/if}

{#if voidId}
  <div class="modal-wrap">
    <div class="modal max-w-sm">
      <div class="flex items-start justify-between gap-space-sm">
        <div class="min-w-0">
          <h2 class="text-headline-md">Batalkan Transaksi</h2>
        </div>
        <button class="icon-btn -mt-1 -mr-1 shrink-0 bg-surface-container" aria-label="Tutup" onclick={() => { voidId = null; alasan = ''; }}>
          ✕
        </button>
      </div>
      <p class="text-body-md text-on-surface-variant">Stok dikembalikan lewat mutasi baru dan aksi ini tercatat di audit log.</p>
      <input class="input" placeholder="Alasan pembatalan (wajib)" bind:value={alasan} />
      <div class="flex gap-2">
        <button class="btn-secondary flex-1" onclick={() => { voidId = null; alasan = ''; }}>Tutup</button>
        <button class="btn-danger flex-1" disabled={alasan.trim().length < 3} onclick={batalkan}>Batalkan nota</button>
      </div>
    </div>
  </div>
{/if}

{#if struk}
  <Struk
    text={struk.text}
    wa={struk.wa}
    judul={`Cetak ulang nota ${struk.invoice}`}
    onclose={() => (struk = null)}
  />
{/if}
