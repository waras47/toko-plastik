<script lang="ts">
  /** Customer form: used in Kasbon (add/edit) and on the Kasir screen
   *  (quick add when a new buyer asks for regular pricing or credit). */
  import { app, isOwner, rupiah, saveCustomer, type Customer } from '$lib/app.svelte';

  let {
    customer = null,
    onsaved,
    onclose
  }: { customer?: Customer | null; onsaved: (c: Customer) => void; onclose: () => void } = $props();

  let name = $state(customer?.name ?? '');
  let phone = $state(customer?.phone_wa ?? '');
  let tier = $state<string | null>(customer?.price_tier_id ?? null);
  let limit = $state(customer?.credit_limit ?? 0);
  let busy = $state(false);
  let error = $state('');

  async function simpan() {
    busy = true;
    error = '';
    try {
      onsaved(
        await saveCustomer({
          id: customer?.id,
          name,
          phone_wa: phone.trim() || null,
          price_tier_id: tier,
          credit_limit: limit
        })
      );
    } catch (e) {
      error = (e as Error).message;
    } finally {
      busy = false;
    }
  }
</script>

<div class="modal-wrap">
  <div class="modal max-w-sm">
    <div class="flex items-start justify-between gap-space-sm">
      <h2 class="text-headline-md">{customer ? 'Ubah Pelanggan' : 'Pelanggan Baru'}</h2>
      <button class="icon-btn -mt-1 -mr-1 shrink-0 bg-surface-container" aria-label="Tutup" onclick={onclose}>
        ✕
      </button>
    </div>

    <label class="block text-body-sm">Nama (wajib)
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input mt-1 w-full" bind:value={name} autofocus placeholder="Bu Sri Warung" />
    </label>

    <label class="block text-body-sm">No. WhatsApp
      <input class="input mt-1 w-full" bind:value={phone} inputmode="numeric" placeholder="08xxxxxxxxxx" />
      <span class="text-on-surface-variant">Tanpa nomor, tombol tagih via WA tidak muncul.</span>
    </label>

    <label class="block text-body-sm">Tingkat harga
      <select class="input mt-1 w-full" bind:value={tier}>
        <option value={null}>Ikut harga eceran</option>
        {#each app.cache.price_tiers as t (t.id)}
          <option value={t.id}>{t.name}</option>
        {/each}
      </select>
    </label>

    {#if isOwner()}
      <label class="block text-body-sm">Batas kasbon (0 = tanpa batas)
        <input class="input mt-1 w-full text-right" type="number" min="0" step="1000" bind:value={limit} />
      </label>
    {:else}
      <p class="text-body-sm text-on-surface-variant">
        Batas kasbon {limit > 0 ? rupiah(limit) : 'belum diatur'} — hanya owner yang boleh mengubahnya.
      </p>
    {/if}

    {#if error}<p class="rounded-xl bg-error-container px-3 py-2 text-body-md text-error">{error}</p>{/if}

    <div class="flex gap-2">
      <button class="btn-secondary flex-1" onclick={onclose}>Tutup</button>
      <button class="btn-primary flex-1" disabled={busy || name.trim().length < 2} onclick={simpan}>
        {busy ? 'Menyimpan…' : 'Simpan'}
      </button>
    </div>
  </div>
</div>
