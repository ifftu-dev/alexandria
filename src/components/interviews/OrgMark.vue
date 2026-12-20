<script setup lang="ts">
/**
 * An organisation's mark on a row this device already holds (an accepted
 * interview, a panel seat, an answer): its initial in a tile, and its name.
 *
 * Unlike OrgBadge it claims no domain proof. The name was checked when the
 * invitation was answered or the seat opened; the row only remembers it.
 */
import { computed } from 'vue'

const props = defineProps<{ name: string; size?: 'sm' | 'md' }>()

const initial = computed(() => props.name.trim().charAt(0).toLocaleUpperCase() || '?')
</script>

<template>
  <span
    class="inline-flex shrink-0 items-center justify-center rounded-lg bg-primary/10 font-semibold text-primary-text"
    :class="size === 'sm' ? 'h-9 w-9 text-sm' : 'h-11 w-11 text-base'"
    aria-hidden="true"
  >{{ initial }}</span>
</template>
