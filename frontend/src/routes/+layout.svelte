<script lang="ts">
  import '../app.css';
  import { app, logout, pull, startSyncLoop, isOwner, tanggal } from '$lib/app.svelte';
  import { page } from '$app/stores';
  import { goto } from '$app/navigation';
  import { onMount } from 'svelte';

  let { children } = $props();

  // Four tabs at the bottom: that is where the cashier thumb is, not the top corner.
  // F1–F4 still work for anyone on a laptop with a keyboard-wedge scanner.
  const menu = [
    { href: '/', label: 'Kasir', ikon: 'cash', key: 'F1' },
    { href: '/produk', label: 'Produk', ikon: 'box', key: 'F2' },
    { href: '/kasbon', label: 'Kasbon', ikon: 'wallet', key: 'F3' },
    { href: '/laporan', label: 'Rekap', ikon: 'receipt', key: 'F4', ownerOnly: true }
  ];

  let tampil = $derived(menu.filter((m) => !m.ownerOnly || isOwner()));

  // Profile menu. Signing out used to be one tap in the corner; a mistap while
  // the cashier was busy signed them straight out. Two taps now, and it shows
  // who is using this device.
  let menuProfil = $state(false);
  const PERAN: Record<string, string> = {
    owner: 'Pemilik toko',
    kasir: 'Kasir',
    gudang: 'Gudang'
  };
  /** Name initials for the avatar: "Pak Budi" becomes "PB". */
  let inisial = $derived(
    (app.user?.name ?? '?')
      .split(/\s+/)
      .slice(0, 2)
      .map((x) => x[0] ?? '')
      .join('')
      .toUpperCase()
  );

  onMount(() => {
    if (!app.token) {
      void goto('/login');
      return;
    }
    void pull();
    const stopSync = startSyncLoop();

    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        menuProfil = false;
        return;
      }
      const m = tampil.find((x) => x.key === e.key);
      if (!m) return;
      e.preventDefault();
      void goto(m.href);
    };
    addEventListener('keydown', onKey);
    return () => {
      removeEventListener('keydown', onKey);
      stopSync();
    };
  });
</script>

{#if app.token}
  <!-- Phone-width frame (480 px) centred on screen, following
       storeflow-product-mobile: this app is used on a phone, so on a laptop it
       shows as a phone screen rather than stretching across the monitor. -->
  <div class="mx-auto flex min-h-screen w-full max-w-[480px] flex-col bg-surface shadow-[0_0_28px_rgba(0,0,0,0.07)]">
    <!-- Orange gradient header with a rounded bottom, following
         ui_kasir_toko_plastik.html. The thin circle in the top-right corner is
         pure CSS, not an extra image. The text is large and bold, so it stays
         readable on the bright gradient. -->
    <header
      class="pt-safe fixed top-0 left-1/2 z-40 w-full max-w-[480px] -translate-x-1/2 overflow-hidden
             rounded-b-[28px] text-white shadow-[0_6px_20px_rgba(169,71,23,0.18)] print:hidden"
      style="background: linear-gradient(130deg, #f05b0b, #ff8b36);"
    >
      <div
        class="pointer-events-none absolute -top-[120px] -right-[100px] h-[260px] w-[260px] rounded-full
               border border-white/25 shadow-[0_0_0_35px_rgba(255,255,255,0.05),0_0_0_75px_rgba(255,255,255,0.04)]"
        aria-hidden="true"
      ></div>

      <div class="relative mx-auto flex h-[74px] max-w-[480px] items-center justify-between gap-space-sm px-gutter">
        <div class="flex min-w-0 items-center gap-space-md">
          <span
            class="flex h-11 w-11 shrink-0 items-center justify-center rounded-full bg-white text-primary"
            aria-hidden="true"
          >
            <span class="ikon h-[22px] w-[22px]" style="--ikon: url('/assets/icons/logo-bag.svg');"></span>
          </span>
          <div class="flex min-w-0 flex-col">
            <span class="truncate font-display text-label-lg leading-tight">Toko Plastik & Bahan Kue</span>
            <span class="mt-0.5 flex items-center gap-1 text-label-sm">
              <span class="h-1.5 w-1.5 shrink-0 rounded-full {app.online ? 'bg-[#b7ffbd]' : 'bg-white/70'}"></span>
              <span class="truncate {app.online ? 'text-[#b7ffbd]' : 'text-white/80'}">
                {app.online ? 'Online' : 'Offline'}
              </span>
              <span class="truncate text-white/90">
                · {app.user?.name ?? ''}
                {#if app.queue.length}· {app.queue.length} antre{/if}
              </span>
            </span>
          </div>
        </div>

        <div class="relative shrink-0">
          <button
            class="flex h-10 w-10 items-center justify-center rounded-[15px] bg-white/25 text-label-md
                   font-bold text-white transition hover:bg-white/35"
            aria-label="Profil dan keluar"
            aria-expanded={menuProfil}
            onclick={() => (menuProfil = !menuProfil)}
          >
            {inisial}
          </button>

          {#if menuProfil}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div class="fixed inset-0 z-10" onclick={() => (menuProfil = false)}></div>
            <div class="menu-pop w-56">
              <div class="border-b border-outline-variant px-space-md pt-space-sm pb-space-md">
                <p class="truncate text-label-lg">{app.user?.name ?? '—'}</p>
                <p class="text-label-sm text-on-surface-variant">
                  {PERAN[app.user?.role ?? ''] ?? app.user?.role ?? '—'}
                </p>
                <p class="mt-space-sm text-label-sm {app.online ? 'text-on-surface-variant' : 'text-error'}">
                  {#if app.queue.length}
                    {app.queue.length} transaksi menunggu terkirim
                  {:else if app.cache.pulled_at}
                    Tersinkron {tanggal(app.cache.pulled_at)}
                  {:else}
                    Belum pernah tersinkron
                  {/if}
                </p>
              </div>
              <button
                class="menu-item text-error"
                onclick={() => {
                  menuProfil = false;
                  logout();
                  goto('/login');
                }}
              >
                ⏏ Keluar
              </button>
            </div>
          {/if}
        </div>
      </div>
    </header>

    <main class="mx-auto w-full max-w-[480px] flex-1 pt-[74px] pb-[86px] print:pt-0 print:pb-0">
      {@render children()}
    </main>

    {#if app.lastError}
      <p
        class="fixed bottom-[82px] left-1/2 z-30 w-[calc(100%-32px)] max-w-[448px] -translate-x-1/2 rounded-lg
               bg-error-container px-space-md py-1 text-center text-label-sm text-on-error-container print:hidden"
      >
        {app.lastError}
        <button class="underline" onclick={() => (app.lastError = '')}>tutup</button>
      </p>
    {/if}

    <nav
      class="pb-safe fixed bottom-0 left-1/2 z-40 w-full max-w-[480px] -translate-x-1/2 rounded-t-[20px]
             border-t border-outline-variant bg-surface-container-lowest/95
             shadow-[0_-4px_16px_rgba(30,30,40,0.06)] backdrop-blur-xl print:hidden"
    >
      <div
        class="mx-auto grid h-[68px] max-w-[480px] items-center px-space-xs"
        style="grid-template-columns: repeat({tampil.length}, minmax(0, 1fr))"
      >
        {#each tampil as m (m.href)}
          {@const aktif = $page.url.pathname === m.href}
          <a
            href={m.href}
            aria-current={aktif ? 'page' : undefined}
            class="relative flex h-full flex-col items-center justify-center gap-1 py-1 transition-colors
                   {aktif ? 'text-primary' : 'text-on-surface-variant hover:text-on-surface'}"
          >
            <span class="ikon h-5 w-5" style="--ikon: url('/assets/icons/{m.ikon}.svg');" aria-hidden="true"></span>
            <span class="text-label-sm {aktif ? 'font-bold' : ''}">{m.label}</span>
            {#if aktif}
              <span class="absolute top-0 h-0.5 w-7 rounded-full bg-primary"></span>
            {/if}
          </a>
        {/each}
      </div>
    </nav>
  </div>
{:else}
  {@render children()}
{/if}
