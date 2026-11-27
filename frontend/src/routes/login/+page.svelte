<script lang="ts">
  import { login } from '$lib/app.svelte';
  import { goto } from '$app/navigation';
  import Isian from '$lib/ui/Isian.svelte';
  import Centang from '$lib/ui/Centang.svelte';

  const INGAT = 'toko.ingat';

  let username = $state(localStorage.getItem(INGAT) ?? '');
  let secret = $state('');
  let ingat = $state(!!localStorage.getItem(INGAT));
  let busy = $state(false);
  let sukses = $state(false);
  let error = $state('');
  let catatan = $state('');
  let galatUser = $state('');
  let galatSandi = $state('');

  // Cashier and warehouse sign in with a PIN, the owner with a password. Which
  // one is guessed from the username: only the owner uses a password.
  let usePin = $derived(username.trim() !== 'owner');
  let labelRahasia = $derived(usePin ? 'PIN' : 'Kata sandi');

  function periksa(): boolean {
    galatUser = username.trim() ? '' : 'Nama pengguna belum diisi.';
    galatSandi = secret ? '' : `${labelRahasia} belum diisi.`;
    return !galatUser && !galatSandi;
  }

  async function submit(e: Event) {
    e.preventDefault();
    error = '';
    catatan = '';
    if (!periksa()) return;

    busy = true;
    try {
      await login(username.trim(), secret, usePin);
      if (ingat) localStorage.setItem(INGAT, username.trim());
      else localStorage.removeItem(INGAT);
      sukses = true;
      await goto('/');
    } catch (err) {
      error = (err as Error).message;
      secret = '';
    } finally {
      busy = false;
    }
  }
</script>

<svelte:head><title>Masuk · Toko Plastik &amp; Bahan Kue</title></svelte:head>

<!-- Sign-in screen follows index.html: designed for the phone first. One full
     screen with a cream gradient, contents stacked from the top — brand,
     illustration, then the form. From `sm` up it shrinks into a phone-width
     card floating on a dark background. The cream background, decorative
     circles, and button gradient are written inline: used on this screen only,
     so they need not become tokens in app.css that other pages carry. -->
<div class="flex min-h-[100svh] justify-center bg-[#101116] sm:p-space-xl">
  <main
    class="relative isolate flex min-h-[100svh] w-full max-w-[430px] flex-col overflow-hidden
           sm:min-h-[min(844px,calc(100svh_-_48px))] sm:w-[390px] sm:max-w-none sm:rounded-[28px]
           sm:shadow-[0_22px_80px_rgba(0,0,0,0.42)]"
    style="padding: max(28px, env(safe-area-inset-top)) 25px max(22px, env(safe-area-inset-bottom));
      background:
        radial-gradient(ellipse at 2% 29%, rgba(255, 225, 193, 0.66) 0 70px, transparent 71px),
        radial-gradient(ellipse at 100% 13%, rgba(255, 231, 207, 0.72) 0 92px, transparent 93px),
        linear-gradient(180deg, #ffffff 0%, #fffaf5 100%);"
    aria-labelledby="judul-masuk"
  >
    <!-- Two decorative circles, half of each off screen. -->
    <div class="pointer-events-none absolute -top-[110px] -right-[55px] -z-10 h-[180px] w-[180px] rounded-full bg-[#ffeedb]" aria-hidden="true"></div>
    <div class="pointer-events-none absolute -bottom-[165px] -left-[95px] -z-10 h-[220px] w-[220px] rounded-full bg-[#f9d9b6]" aria-hidden="true"></div>

    <header class="shrink-0 text-center">
      <img
        class="mx-auto mb-space-sm h-14 w-14 rounded-[15px] shadow-[0_7px_16px_rgba(186,83,0,0.19)]"
        src="/assets/illustrations/logo.svg"
        alt=""
        width="64"
        height="64"
      />
      <h1 id="judul-masuk" class="text-headline-lg tracking-tight">
        Toko Plastik &amp;<br />Bahan Kue
      </h1>
      <p class="mt-space-xs text-body-sm text-on-surface-variant">
        Kelola stok, layani pelanggan,<br />lebih mudah dan praktis
      </p>
    </header>

    <img
      class="mx-auto mb-space-xs block w-full max-w-[350px] shrink-0 object-contain"
      style="height: clamp(135px, 22vh, 215px);"
      src="/assets/illustrations/login-illustration.webp"
      alt="Ilustrasi kantong kertas, wadah plastik, rolling pin, dan cupcake"
      width="620"
      height="413"
      fetchpriority="high"
    />

    <form class="mx-auto w-full max-w-[360px] space-y-space-sm" onsubmit={submit} novalidate>
      <Isian
        id="masuk-user"
        ikon="👤"
        label="Nama pengguna"
        labelSamar
        placeholder="Nama pengguna"
        autocomplete="username"
        bind:value={username}
        error={galatUser}
        disabled={busy}
      />

      <Isian
        id="masuk-rahasia"
        ikon="🔒"
        label={labelRahasia}
        labelSamar
        placeholder={labelRahasia}
        rahasia
        inputmode={usePin ? 'numeric' : 'text'}
        autocomplete="current-password"
        bind:value={secret}
        error={galatSandi}
        disabled={busy}
      />

      <div class="flex items-center justify-between gap-space-sm py-space-xs text-label-sm">
        <Centang bind:checked={ingat} label="Ingat saya" />
        <button
          type="button"
          class="font-semibold text-primary"
          onclick={() => (catatan = `${labelRahasia} hanya bisa disetel ulang oleh pemilik toko. Hubungi beliau untuk dibuatkan yang baru.`)}
        >
          Lupa {labelRahasia.toLowerCase()}?
        </button>
      </div>

      {#if error}
        <p class="flex items-start gap-space-sm rounded-lg bg-error-container px-space-md py-space-sm text-body-sm text-on-error-container" role="alert">
          <span aria-hidden="true">⚠</span>{error}
        </p>
      {/if}
      {#if catatan}
        <p class="rounded-lg bg-primary-fixed px-space-md py-space-sm text-body-sm text-on-primary-fixed">
          {catatan}
        </p>
      {/if}
      {#if sukses}
        <p class="flex items-center gap-space-sm rounded-lg bg-secondary-container px-space-md py-space-sm text-body-sm text-on-secondary-container">
          <span aria-hidden="true">✓</span>Berhasil masuk, membuka kasir…
        </p>
      {/if}

      <button
        class="btn-primary h-13 w-full shadow-[0_5px_12px_rgba(183,78,0,0.13)] hover:brightness-105"
        style="background: linear-gradient(100deg, #d26808, #b84f00);"
        disabled={busy || sukses}
      >
        {#if busy}
          <span class="h-4 w-4 animate-spin rounded-full border-2 border-on-primary/40 border-t-on-primary"></span>
          Memeriksa…
        {:else}
          Masuk <span aria-hidden="true">➜</span>
        {/if}
      </button>
    </form>
  </main>
</div>
