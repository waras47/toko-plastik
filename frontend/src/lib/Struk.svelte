<script lang="ts">
  /** One receipt view for two paths: the cashier after payment, and a reprint of
   *  an old note from Rekap. The text is already laid out in 32 columns by
   *  `receipt.ts`; this component shows it as a paper note on screen, prints it,
   *  and sends it over WhatsApp.
   *
   *  No thermal printer is wired up yet, so this on-screen sheet is the note:
   *  the cashier shows it to the buyer, sends it over WhatsApp, or prints it to
   *  any printer/PDF through the browser print dialog. */
  let {
    text,
    wa = null,
    judul = 'Nota',
    onclose
  }: { text: string; wa?: string | null; judul?: string; onclose: () => void } = $props();

  let disalin = $state(false);
  async function salin() {
    try {
      await navigator.clipboard.writeText(text);
      disalin = true;
      setTimeout(() => (disalin = false), 1500);
    } catch {
      // Browser without clipboard permission: let it go, the text can still be selected.
    }
  }
</script>

<div class="modal-wrap">
  <div class="modal max-w-sm">
    <div class="flex items-start justify-between gap-space-sm">
      <div>
        <h2 class="text-headline-md">{judul}</h2>
        <p class="text-label-sm text-on-surface-variant">Belum ada mesin nota — ini notanya di layar</p>
      </div>
      <button class="icon-btn -mt-1 -mr-1 shrink-0 bg-surface-container" aria-label="Tutup" onclick={onclose}>
        ✕
      </button>
    </div>

    <!-- Note sheet: white, 58 mm wide, with a torn edge top and bottom so it
         reads as paper rather than a plain text box. -->
    <div class="struk-kertas mx-auto w-full max-w-[280px] px-space-md py-space-lg shadow-[0_2px_10px_rgba(16,24,40,0.12)]">
      <pre class="struk-print overflow-x-auto font-mono text-[11px] leading-[1.45] whitespace-pre text-[#252b36]">{text}</pre>
    </div>

    <div class="grid grid-cols-2 gap-space-sm">
      <button class="btn-secondary" onclick={() => window.print()}>🖨 Cetak / PDF</button>
      <button class="btn-secondary" onclick={salin}>{disalin ? '✓ Tersalin' : '📋 Salin teks'}</button>
      {#if wa}
        <a class="btn-secondary col-span-2" href={wa} target="_blank" rel="noreferrer">📤 Kirim lewat WhatsApp</a>
      {/if}
      <button class="btn-primary col-span-2" onclick={onclose}>Selesai</button>
    </div>
  </div>
</div>

<style>
  /* Torn paper edge, drawn with radial gradients — no extra image file that
     would have to be precached. */
  .struk-kertas {
    --gerigi: 6px;
    background:
      radial-gradient(circle at 50% 0, transparent var(--gerigi), #fff calc(var(--gerigi) + 0.5px)) top left /
        calc(var(--gerigi) * 2) var(--gerigi) repeat-x,
      radial-gradient(circle at 50% 100%, transparent var(--gerigi), #fff calc(var(--gerigi) + 0.5px)) bottom left /
        calc(var(--gerigi) * 2) var(--gerigi) repeat-x,
      #fff;
    background-clip: padding-box;
  }

  /* Print the receipt only, 58 mm wide. Uses visibility, not display: the parent
     stays in the layout, so any page can print a receipt without marking every
     one of its sections with print:hidden. */
  @media print {
    :global(body *) {
      visibility: hidden;
    }
    .struk-print {
      visibility: visible;
    }
    .struk-print {
      position: absolute;
      top: 0;
      left: 0;
      width: 58mm;
      margin: 0;
      padding: 0;
      background: #fff;
      font-size: 9pt;
    }
  }
</style>
