<script setup lang="ts">
// Find on this page: marks every match in the page's text without touching
// the page, and steps through them. The webview has no find bar of its own.
import { computed, nextTick, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { anyModalOpen } from '@/composables/useModalFocus'
import { findInPage } from '@/utils/findInPage'

const { t } = useI18n()
const route = useRoute()
const open = ref(false)
const query = ref('')
const matches = ref<Range[]>([])
const at = ref(0)
const field = ref<HTMLInputElement | null>(null)
let returnTo: HTMLElement | null = null

const status = computed(() => {
  if (!query.value.trim()) return ''
  return matches.value.length ? t('omni.find.count', { current: at.value + 1, total: matches.value.length }) : t('omni.find.none')
})

useKeyboardShortcuts().registerAction('find', async () => {
  if (anyModalOpen()) return
  if (!open.value) returnTo = document.activeElement instanceof HTMLElement ? document.activeElement : null
  open.value = true
  await nextTick()
  field.value?.focus()
  field.value?.select()
  search()
})

function search() {
  const page = document.querySelector('main')
  matches.value = page ? findInPage(page, query.value) : []
  at.value = 0
  mark()
}

function step(by: 1 | -1) {
  const total = matches.value.length
  if (!total) return
  // The page may have changed since; a match whose text is gone is no longer one.
  if (matches.value.some(range => !range.startContainer.isConnected)) return search()
  at.value = (at.value + by + total) % total
  mark()
}

function mark() {
  const current = matches.value[at.value]
  if (typeof Highlight !== 'undefined') {
    CSS.highlights.set('find-match', new Highlight(...matches.value))
    CSS.highlights.set('find-current', new Highlight(...current ? [current] : []))
  }
  current?.startContainer.parentElement?.scrollIntoView({ block: 'center' })
}

function clear() {
  matches.value = []
  if (typeof Highlight === 'undefined') return
  CSS.highlights.delete('find-match')
  CSS.highlights.delete('find-current')
}

function close() {
  open.value = false
  clear()
  if (returnTo?.isConnected) returnTo.focus({ preventScroll: true })
  returnTo = null
}

watch(() => route.path, () => { if (open.value) close() })
onUnmounted(clear)
</script>

<template>
  <form
    v-if="open"
    role="search"
    data-testid="find-on-page"
    class="find card fixed flex items-center gap-1 p-1.5 ps-3 shadow-lg"
    @submit.prevent="step(1)"
    @keydown.esc.stop.prevent="close"
  >
    <input
      ref="field"
      v-model="query"
      type="text"
      dir="auto"
      autocomplete="off"
      spellcheck="false"
      class="field-bare min-w-0 flex-1 bg-transparent text-sm text-foreground placeholder:text-muted-foreground"
      :aria-label="t('omni.find.label')"
      :placeholder="t('omni.find.label')"
      @input="search"
      @keydown.shift.enter.prevent="step(-1)"
    >
    <span role="status" class="shrink-0 px-1 text-xs tabular-nums text-muted-foreground">{{ status }}</span>
    <button type="button" class="find-button" :disabled="!matches.length" :aria-label="t('omni.find.previous')" @click="step(-1)">
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 15l6-6 6 6" /></svg>
    </button>
    <button type="submit" class="find-button" :disabled="!matches.length" :aria-label="t('omni.find.next')">
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg>
    </button>
    <button type="button" class="find-button" :aria-label="t('common.actions.close')" @click="close">
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" /></svg>
    </button>
  </form>
</template>

<style scoped>
.find {
  top: calc(var(--sat, env(safe-area-inset-top)) + 3.75rem);
  inset-inline-end: 1rem;
  width: min(24rem, calc(100vw - 2rem));
  z-index: 40;
}
.find-button {
  display: grid;
  flex: none;
  place-items: center;
  width: 2rem;
  height: 2rem;
  border-radius: 0.5rem;
  color: var(--app-muted-foreground);
}
.find-button:hover:not(:disabled) { color: var(--app-foreground); background: var(--app-muted); }
.find-button:disabled { opacity: 0.4; }
.find-button svg { width: 1rem; height: 1rem; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
@media (pointer: coarse) { .find-button { width: 2.75rem; height: 2.75rem; } }
</style>

<style>
::highlight(find-match) { background-color: #ffe27a; color: #1c1a10; }
::highlight(find-current) { background-color: #ff9a3c; color: #1c1a10; }
</style>
