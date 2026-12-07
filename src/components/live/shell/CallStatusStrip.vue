<script setup lang="ts">
import { ref, onMounted, onUnmounted } from 'vue'
defineProps<{ title: string, elapsed: string, planned?: number, connection: string, backLabel?: string }>()
defineEmits<{ back: [] }>()
const more = ref(false)
const menu = ref<HTMLElement>()
const toggle = ref<HTMLButtonElement>()
function outside(event: PointerEvent) {
  if (!menu.value?.contains(event.target as Node)) more.value = false
}
function dismiss() {
  more.value = false
  toggle.value?.focus()
}
// Choosing an item hands focus back to More before the item acts, so a
// dialog the item opens returns there when it closes.
onMounted(() => document.addEventListener('pointerdown', outside))
onUnmounted(() => document.removeEventListener('pointerdown', outside))
</script>

<template>
  <header class="flex shrink-0 items-center gap-2 border-b border-border bg-card px-2">
    <button class="grid size-11 place-items-center rounded-lg hover:bg-muted" :aria-label="backLabel || $t('interviews.session.back')" @click="$emit('back')">
      <svg aria-hidden="true" class="size-4 rtl:rotate-180" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path d="m15 19-7-7 7-7" /></svg>
    </button>
    <h1 class="min-w-0 flex-1 truncate text-sm font-semibold">{{ title }}</h1>
    <span class="font-mono text-xs tabular-nums">{{ elapsed }}<template v-if="planned"> / {{ planned }}:00</template></span>
    <span class="hidden rounded-full bg-muted px-2 py-1 text-xs sm:inline">{{ $t('interviews.shell.' + connection) }}</span>
    <slot name="chips" />
    <div v-if="$slots.more" ref="menu" class="relative" @keydown.esc="dismiss">
      <button ref="toggle" class="min-h-11 min-w-11 px-2 text-sm" :aria-expanded="more" @click="more = !more">{{ $t('interviews.shell.more') }}</button>
      <div v-if="more" class="absolute end-0 z-20 grid min-w-48 rounded-lg border border-border bg-card p-1 text-sm shadow-lg" @click.capture="dismiss">
        <slot name="more" />
      </div>
    </div>
  </header>
</template>
