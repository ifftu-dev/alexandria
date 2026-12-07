<script setup lang="ts">
import { computed } from 'vue'
import VideoGrid from '../VideoGrid.vue'
import { primarySpeakerIndex, stageLayout } from '@/utils/videoGrid'

const props = defineProps<{ count: number, phone: boolean, speaking?: readonly (boolean | null | undefined)[] }>()
const mode = computed(() => stageLayout(props.count, props.phone))
const primaryIndex = computed(() => primarySpeakerIndex(props.speaking ?? []))
</script>

<template>
  <VideoGrid v-if="mode === 'grid'" v-slot="{ tileStyle }" class="min-h-0 flex-1" :count="count">
    <slot :tile-style="tileStyle" :primary-index="0" />
  </VideoGrid>
  <div v-else class="stage relative min-h-0 flex-1 overflow-hidden" :class="mode" data-testid="video-grid">
    <slot :tile-style="{}" :primary-index="primaryIndex" />
  </div>
</template>

<style scoped>
.stage :deep(article) { min-width: 0; min-height: 0; }
.solo :deep(article), .inset :deep(article:first-child) { width: 100%; height: 100%; }
.inset :deep(article:last-child) { position: absolute; inset-block-end: .75rem; inset-inline-end: .75rem; width: min(25%, 12.5rem); max-height: 35%; }
.speaker-strip { display: flex; flex-wrap: nowrap; gap: .25rem; align-items: end; padding-block-start: .25rem; }
.speaker-strip :deep(article[data-primary="true"]),
.speaker-strip :deep(article:first-child:not([data-primary])) { position: absolute; inset: 0 0 24%; width: 100%; height: 76%; }
.speaker-strip :deep(article[data-primary="false"]),
.speaker-strip :deep(article:not(:first-child):not([data-primary])) { flex: 1; height: 23%; }
</style>
