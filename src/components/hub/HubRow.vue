<script setup lang="ts">
// One line of a grouped list: an icon (or the `lead` slot), what it opens and
// an optional detail beneath. Rows sit inside a `HubList`.
import { RouterLink, type RouteLocationRaw } from 'vue-router'

// Attributes such as test ids belong to the link, not its list item.
defineOptions({ inheritAttrs: false })

defineProps<{
  to: RouteLocationRaw
  title: string
  detail?: string | null
  /** Heroicons 24px outline path; empty draws the concentric Goals target. */
  icon?: string
}>()
</script>

<template>
  <li>
    <RouterLink v-bind="$attrs" :to="to" class="hub-row pressable">
      <slot name="lead">
        <span class="hub-row__icon" aria-hidden="true">
          <svg class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">
            <path v-if="icon" :d="icon" />
            <template v-else>
              <circle cx="12" cy="12" r="8.25" />
              <circle cx="12" cy="12" r="4.5" />
              <circle cx="12" cy="12" r="0.75" fill="currentColor" />
            </template>
          </svg>
        </span>
      </slot>
      <span class="hub-row__text">
        <span class="block text-sm font-medium text-foreground">{{ title }}</span>
        <span v-if="detail" class="mt-0.5 block text-xs text-muted-foreground">{{ detail }}</span>
      </span>
      <svg class="size-4 shrink-0 text-muted-foreground rtl:-scale-x-100" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m9 5 7 7-7 7" /></svg>
    </RouterLink>
  </li>
</template>

<style scoped>
.hub-row {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  min-height: 3.5rem;
  padding: 0.625rem 0.875rem;
  --press-scale: 0.985;
}
@media (hover: hover) {
  .hub-row:hover { background: color-mix(in srgb, var(--app-muted) 60%, transparent); }
}
.hub-row:focus-visible { outline: 2px solid var(--app-primary); outline-offset: -2px; }
.hub-row__icon {
  display: grid;
  place-items: center;
  flex: none;
  width: 2.25rem;
  height: 2.25rem;
  border-radius: 0.625rem;
  background: color-mix(in srgb, var(--app-primary) 10%, transparent);
  color: var(--app-primary-ink);
}
.hub-row__text { flex: 1; min-width: 0; overflow-wrap: anywhere; }
</style>
