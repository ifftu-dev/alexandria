<script setup lang="ts">
// A workspace's icon in its own highlight, whichever workspace is open.
import { computed } from 'vue'
import { accentFor } from '@/composables/useAppearance'
import { WORKSPACES, type WorkspaceId } from '@/workspaces/registry'

const props = defineProps<{ id: WorkspaceId; /** Sits on a tinted tile, for lists and cards. */ tile?: boolean }>()
const tint = computed(() => `var(--tint-${accentFor(props.id)})`)
</script>

<template>
  <span
    v-if="tile"
    class="flex size-10 shrink-0 items-center justify-center rounded-lg"
    :style="{ color: tint, background: `color-mix(in srgb, ${tint} 14%, transparent)` }"
    aria-hidden="true"
  >
    <svg class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path :d="WORKSPACES[id].icon" /></svg>
  </span>
  <svg v-else :style="{ color: tint }" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path :d="WORKSPACES[id].icon" /></svg>
</template>
