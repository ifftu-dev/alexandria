<script setup lang="ts">
import { computed } from 'vue'
import type { DemoPerson } from '@/types'
const props = defineProps<{ person?: DemoPerson; size?: number }>()
const hues = [258, 172, 24, 330, 200, 140]
const named = computed(() => props.person?.display_name ?? props.person?.username ?? null)
const hue = computed(() => props.person?.is_you ? 245 : hues[[...(props.person?.id ?? '')].reduce((a, c) => a + c.charCodeAt(0), 0) % hues.length] ?? 258)
const px = computed(() => props.size ?? 28)
</script>
<template>
  <span class="inline-flex shrink-0 items-center justify-center rounded-full font-bold ring-2 ring-card demo-avatar" :style="{ width: `${px}px`, height: `${px}px`, fontSize: `${px * 0.4}px`, '--avatar-fill': `hsl(${hue} 55% 30%)` }" aria-hidden="true">
    <template v-if="named && !person?.is_you">{{ named.charAt(0).toUpperCase() }}</template>
    <svg v-else :style="{ width: `${px * 0.5}px`, height: `${px * 0.5}px` }" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"><circle cx="12" cy="8" r="3.5" /><path d="M5 21v-1.5a7 7 0 0 1 14 0V21" stroke-linecap="round" /></svg>
  </span>
</template>

<style scoped>
.demo-avatar {
  background: var(--avatar-fill);
  color: white;
  color: contrast-color(var(--avatar-fill));
}
</style>
