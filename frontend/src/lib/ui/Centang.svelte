<script lang="ts">
  /** Checkbox with a touch target wide enough for a thumb. */
  let {
    checked = $bindable(false),
    label
  }: { checked?: boolean; label: string } = $props();
</script>

<label class="flex cursor-pointer items-center gap-space-sm py-1 text-body-sm text-on-surface-variant">
  <input type="checkbox" class="h-4 w-4 accent-primary" bind:checked />
  {label}
</label>
