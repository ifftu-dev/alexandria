<script setup lang="ts">
// An online status dot pinned to an avatar's corner (or inline with `inline`).
// Green is open now, amber was seen within the hour, grey earlier: the same
// dot language as the guardian activation tracker.
import type { Presence } from '@/utils/presence'

defineProps<{ state: Presence, size?: 'xs' | 'sm' | 'md', inline?: boolean }>()
</script>

<template>
  <span
    class="presence-dot"
    :class="[`presence-dot--${state.kind}`, `presence-dot--${size ?? 'sm'}`, { 'presence-dot--inline': inline }]"
    role="img"
    :aria-label="state.label"
    :title="state.label"
    data-testid="presence-dot"
  />
</template>

<style scoped>
.presence-dot {
  position: absolute;
  inset-inline-end: -2px;
  bottom: -2px;
  border-radius: 9999px;
  box-shadow: 0 0 0 2px var(--presence-ring, var(--app-card));
  pointer-events: auto;
}
.presence-dot--inline { position: static; display: inline-block; flex-shrink: 0; box-shadow: none; }
.presence-dot--xs { width: 0.5rem; height: 0.5rem; }
.presence-dot--sm { width: 0.625rem; height: 0.625rem; }
.presence-dot--md { width: 0.75rem; height: 0.75rem; }
.presence-dot--open { background: var(--app-success); }
.presence-dot--recent { background: var(--app-warning); }
.presence-dot--earlier { background: color-mix(in srgb, var(--app-muted-foreground) 70%, transparent); }
</style>
