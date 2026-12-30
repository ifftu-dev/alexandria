<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import { usePhoneLayout } from '@/composables/usePhoneLayout'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { useChatEntry } from '@/composables/useDisplayChoices'
import { useNavigationLayout } from '@/composables/useNavigationLayout'
import ChatPanel from './ChatPanel.vue'
import { isFullScreenTaskRoute } from '@/layouts/shellRoutes'

/**
 * Mounts chat once in the app shell, outside the routed page, so the thread,
 * the draft, and a response that is still writing survive navigation.
 *
 * Desktop: a resizable panel docked beside the page, or an expanded
 * workspace. Narrow windows and phones: a sheet, opened from wherever the
 * `ui.chat_entry` setting puts it (the raised Ask tab, search, or the
 * floating button here). Only the learner tab bar carries the Ask tab, so
 * instructor and guardian bars fall back to the floating button. Hidden
 * removes every shell entry, the desktop shortcut too; the lesson player
 * keeps its own chat button. While an assessment is in progress nothing here is mounted at all.
 */

const WIDTH_KEY = 'alexandria.chat.panelWidth'
const { t } = useI18n()
const route = useRoute()
const chat = useChat()
const { restricted } = useChatAvailability()
const { registerAction } = useKeyboardShortcuts()

const width = ref(390)
try {
  const stored = Number(localStorage.getItem(WIDTH_KEY))
  if (stored >= 320 && stored <= 720) width.value = stored
} catch {
  /* presentation preference only */
}

const chatEntry = useChatEntry()
const { askTab } = useNavigationLayout()
const floatingEntry = computed(() =>
  chatEntry.value === 'floating' || (chatEntry.value === 'tab' && !askTab.value),
)
registerAction('toggle-chat', () => {
  if (!restricted.value && chatEntry.value !== 'hidden') chat.toggle()
})
// Hiding chat closes it where it is open.
watch(chatEntry, (entry) => {
  if (entry === 'hidden' && chat.panelOpen.value) chat.setOpen(false)
})

const phone = usePhoneLayout()
/** Setup forms keep their last field and button clear of the floating button. */
const onSetupForm = computed(() => route.name === 'local-child-create' || route.name === 'profile-handover')

// Page changes can start an assessment elsewhere in the app; check again.
watch(
  () => route.fullPath,
  () => {
    if (chat.panelOpen.value) void chat.refreshStatus().catch(() => {})
  },
)

const fabPlacement = computed(() => {
  if (isFullScreenTaskRoute(route.name)) return 'chat-fab--call'
  if (route.name === 'classroom') return 'chat-fab--composer'
  return 'chat-fab'
})

let dragStart = 0
let widthStart = 0
function startResize(event: PointerEvent) {
  dragStart = event.clientX
  widthStart = width.value
  const target = event.currentTarget as HTMLElement
  target.setPointerCapture(event.pointerId)
}
function resize(event: PointerEvent) {
  if (!(event.currentTarget as HTMLElement).hasPointerCapture(event.pointerId)) return
  const rtl = document.documentElement.dir === 'rtl'
  const delta = (dragStart - event.clientX) * (rtl ? -1 : 1)
  width.value = Math.max(320, Math.min(720, widthStart + delta))
}
function endResize() {
  try {
    localStorage.setItem(WIDTH_KEY, String(width.value))
  } catch {
    /* ignore */
  }
}
function resizeByKey(event: KeyboardEvent) {
  const step = event.key === 'ArrowLeft' ? 24 : event.key === 'ArrowRight' ? -24 : 0
  if (!step) return
  event.preventDefault()
  width.value = Math.max(320, Math.min(720, width.value + step))
  endResize()
}
</script>

<template>
  <template v-if="!restricted">
    <!-- Docked, desktop -->
    <aside
      v-if="!phone && chat.panelOpen.value && !chat.expanded.value"
      class="relative flex h-full flex-none border-s border-border"
      :style="{ width: `${width}px` }"
    >
      <div
        class="absolute inset-y-0 -start-1 z-10 w-2 cursor-col-resize focus:outline-none focus-visible:bg-ring/30"
        role="separator"
        aria-orientation="vertical"
        :aria-valuenow="width"
        aria-valuemin="320"
        aria-valuemax="720"
        tabindex="0"
        @pointerdown="startResize"
        @pointermove="resize"
        @pointerup="endResize"
        @keydown="resizeByKey"
      />
      <ChatPanel class="w-full" variant="docked" @close="chat.setOpen(false)" />
    </aside>

    <!-- Expanded workspace, desktop -->
    <div
      v-if="!phone && chat.panelOpen.value && chat.expanded.value"
      class="fixed inset-x-0 bottom-0 top-12 z-30 flex justify-center bg-background"
    >
      <ChatPanel class="w-full" variant="expanded" @close="chat.setOpen(false)" />
    </div>

    <!-- Narrow windows and phones -->
    <button
      v-if="phone && floatingEntry && !onSetupForm && route.name !== 'learn' && !chat.panelOpen.value"
      type="button"
      class="fixed end-4 z-40 grid h-12 w-12 place-items-center rounded-full bg-primary text-primary-foreground shadow-lg"
      :class="['hide-with-keyboard', fabPlacement]"
      :aria-label="t('chat.panel.open')"
      data-testid="chat-fab"
      @click="chat.setOpen(true)"
    >
      <svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M4 5h16v11H8l-4 4z" /></svg>
    </button>
    <div v-if="phone && chat.panelOpen.value" class="fixed inset-0 z-50 flex flex-col justify-end bg-black/40" @click.self="chat.setOpen(false)">
      <div class="flex h-[94%] flex-col overflow-hidden rounded-t-[1.75rem] bg-background shadow-2xl">
        <div class="mx-auto mt-2 h-1.5 w-10 flex-none rounded-full bg-border" aria-hidden="true" />
        <ChatPanel class="min-h-0 flex-1" variant="sheet" @close="chat.setOpen(false)" />
      </div>
    </div>
  </template>
</template>

<style scoped>
.chat-fab { bottom: calc(4.25rem + var(--sab, env(safe-area-inset-bottom))); }
.chat-fab--call { bottom: calc(5.25rem + var(--sab, env(safe-area-inset-bottom))); }
.chat-fab--composer { bottom: calc(8.5rem + var(--sab, env(safe-area-inset-bottom))); }
</style>
