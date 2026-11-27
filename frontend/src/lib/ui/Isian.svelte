<script lang="ts">
  /** Text field with an icon, focus state, error state, and a show/hide button
   *  for secrets. Used by the sign-in screen; generic enough to reuse in other
   *  forms. */
  let {
    value = $bindable(''),
    ikon,
    label,
    placeholder = '',
    type = 'text',
    inputmode = 'text',
    autocomplete,
    rahasia = false,
    error = '',
    disabled = false,
    labelSamar = false,
    id
  }: {
    value?: string;
    ikon: string;
    label: string;
    placeholder?: string;
    type?: 'text' | 'password';
    inputmode?: 'text' | 'numeric';
    autocomplete?: AutoFill;
    rahasia?: boolean;
    error?: string;
    disabled?: boolean;
    /** The label stays for screen readers but is not shown: used by the sign-in
     *  screen, which keeps only the icon and the placeholder inside the box. */
    labelSamar?: boolean;
    id: string;
  } = $props();

  let lihat = $state(false);
  let jenis = $derived(rahasia && !lihat ? 'password' : type === 'password' ? 'text' : type);
</script>

<div class="space-y-1">
  <label class={labelSamar ? 'sr-only' : 'label'} for={id}>{label}</label>
  <div
    class="flex h-13 items-center gap-space-sm rounded-lg border bg-surface-variant/90 px-space-md transition
           focus-within:bg-surface-container-lowest focus-within:ring-4
           {error
             ? 'border-error focus-within:border-error focus-within:ring-error-container'
             : 'border-outline-variant focus-within:border-primary focus-within:ring-primary-fixed'}
           {disabled ? 'opacity-60' : ''}"
  >
    <span class="shrink-0 text-lg" aria-hidden="true">{ikon}</span>
    <input
      {id}
      class="h-full w-full bg-transparent text-body-lg outline-none placeholder:text-on-surface-variant"
      type={jenis}
      {placeholder}
      {inputmode}
      {autocomplete}
      {disabled}
      aria-invalid={!!error}
      aria-describedby={error ? `${id}-galat` : undefined}
      bind:value
    />
    {#if rahasia}
      <button
        type="button"
        class="shrink-0 rounded-sm px-1 text-body-sm font-semibold text-primary"
        aria-pressed={lihat}
        onclick={() => (lihat = !lihat)}
      >
        {lihat ? 'Sembunyi' : 'Lihat'}
      </button>
    {/if}
  </div>
  {#if error}
    <!-- An error is not marked by colour alone: there is an icon and a sentence. -->
    <p id="{id}-galat" class="flex items-center gap-1 text-body-sm text-error">
      <span aria-hidden="true">⚠</span>{error}
    </p>
  {/if}
</div>
