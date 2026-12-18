<script setup lang="ts">
/**
 * The search palette. The field is a combobox: focus stays in it while Up
 * and Down move the highlight it names. With an empty field it shows what is
 * remembered (Recent searches, Jump back in) as grids whose rows have two
 * cells, the text and a remove button; Right Arrow (Left in right-to-left)
 * reaches the remove cell, and Shift+Delete or Shift+Backspace removes the
 * highlighted row. Search results are a listbox.
 */
import { computed, nextTick, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useModalFocus } from '@/composables/useModalFocus'
import { useRouter } from 'vue-router'
import { useOmniSearch, type HistoryCell } from '@/composables/useOmniSearch'
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { AppButton, MotionList } from '@/components/ui'
import OmniRowContent from './OmniRowContent.vue'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import { useChatEntry } from '@/composables/useDisplayChoices'

const router = useRouter()
const { t, locale } = useI18n()
const { registerAction } = useKeyboardShortcuts()
const {
  isOpen,
  query,
  loading,
  selectedIndex,
  activeCell,
  announcement,
  undoAvailable,
  visibleItems,
  groupedItems,
  correctedQuery, packOffer, dismissPackOffer, installOfferedPack,
  highlight,
  setCell,
  open,
  close,
  setQuery,
  navigate,
  select,
  selectAt,
  remove,
  clearAll,
  undo,
} = useOmniSearch()

// With chat set to live inside search, the palette offers to ask whatever was typed.
const chat = useChat()
const chatEntry = useChatEntry()
const { restricted: chatRestricted } = useChatAvailability()
const showAsk = computed(() => chatEntry.value === 'search' && !chatRestricted.value)

// The question lands in a new chat's message field, ready to send. The chat
// loads first, so its stored draft cannot land on top of the question.
async function askChat() {
  const text = query.value.trim()
  close()
  if (text) {
    await chat.ensureLoaded()
    await chat.newChat()
    chat.setDraft(text)
  }
  chat.setOpen(true)
}

const dialog = ref<HTMLElement | null>(null)
const layer = useModalFocus(() => isOpen.value, dialog, close)
const inputRef = ref<HTMLInputElement | null>(null)
const listRef = ref<HTMLElement | null>(null)
const offerRef = ref<HTMLElement | null>(null)
const offerSize = computed(() => t('speech.packs.megabytes', {
  value: new Intl.NumberFormat(locale.value, { maximumFractionDigits: 1 })
    .format((packOffer.value?.bytes ?? 0) / 1_000_000),
}))

watch(packOffer, value => {
  if (!value && isOpen.value && offerRef.value?.contains(document.activeElement)) inputRef.value?.focus()
})

const id = useId()

/** The field is empty and remembered rows are showing. */
const historyMode = computed(() => !query.value.trim() && visibleItems.value.length > 0)

const showEmptyHint = computed(
  () => isOpen.value && query.value.trim().length === 0 && visibleItems.value.length === 0,
)

const showNoResults = computed(
  () =>
    isOpen.value &&
    query.value.trim().length > 0 &&
    !loading.value &&
    visibleItems.value.length === 0,
)

const sections = computed(() => {
  let index = 0
  return groupedItems.value.map(group => ({
    key: group.type,
    rows: group.items.map(item => ({ item, index: index++ })),
  }))
})

const rowId = (index: number) => `${id}-row-${index}`
const cellId = (index: number, cell: HistoryCell) => `${id}-cell-${index}-${cell}`
const headerId = (key: string) => `${id}-${key}-label`
const popupId = (key: string) => `${id}-${key}`

const popupIds = computed(() => {
  if (!visibleItems.value.length) return undefined
  return historyMode.value ? sections.value.map(s => popupId(s.key)).join(' ') : popupId('results')
})
const activeDescendant = computed(() => {
  if (!visibleItems.value[selectedIndex.value]) return undefined
  return historyMode.value ? cellId(selectedIndex.value, activeCell.value) : rowId(selectedIndex.value)
})

const status = computed(() => {
  const said = announcement.value
  if (!said) return ''
  return said.kind === 'removed' ? t('omni.removed', { title: said.title }) : t('omni.cleared')
})

function onInput(e: Event) {
  const target = e.target as HTMLInputElement
  setQuery(target.value)
}

function keepFocus() {
  inputRef.value?.focus({ preventScroll: true })
}

function onKeydown(e: KeyboardEvent) {
  if (!isOpen.value) return
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    navigate(1)
    void scrollSelectedIntoView()
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    navigate(-1)
    void scrollSelectedIntoView()
  } else if ((e.key === 'ArrowRight' || e.key === 'ArrowLeft') && historyMode.value) {
    // The remove cell sits at the inline end: the right in left-to-right, the left in right-to-left.
    e.preventDefault()
    const rtl = !!dialog.value && getComputedStyle(dialog.value).direction === 'rtl'
    setCell((e.key === 'ArrowRight') !== rtl ? 'remove' : 'item')
  } else if ((e.key === 'Delete' || e.key === 'Backspace') && e.shiftKey && historyMode.value) {
    e.preventDefault()
    void remove()
  } else if (e.key === 'Enter') {
    e.preventDefault()
    if (historyMode.value && activeCell.value === 'remove') {
      void remove()
      return
    }
    const route = select()
    if (route) void router.push(route)
  }
}

function onClickItem(index: number) {
  const route = selectAt(index)
  if (route) void router.push(route)
  else keepFocus()
}

function onRemove(index: number) {
  void remove(index)
  keepFocus()
}

function onClearAll() {
  void clearAll()
  keepFocus()
}

function onUndo() {
  void undo()
  keepFocus()
}

// Search shortcut (default Cmd+F) — dispatched by useKeyboardShortcuts.
registerAction('search', () => {
  if (isOpen.value) close()
  else open()
})
// "/" focus-search (no modifier) — also dispatched by useKeyboardShortcuts.
registerAction('focus-search', () => {
  if (!isOpen.value) open()
})

async function scrollSelectedIntoView() {
  await nextTick()
  const container = listRef.value
  if (!container) return
  const el = container.querySelector<HTMLElement>('[data-omni-selected="true"]')
  if (el) el.scrollIntoView({ block: 'nearest' })
}

watch(isOpen, async (val) => {
  if (val) {
    await nextTick()
    inputRef.value?.focus()
    inputRef.value?.select()
  }
})

// Global keydown listener is managed by useKeyboardShortcuts — no
// manual addEventListener needed here.
</script>

<template>
  <Teleport to="body">
    <Transition name="motion-fade">
      <div
        v-if="isOpen"
        data-modal-layer
        :style="{ '--modal-depth': layer }"
        class="omni-backdrop fixed inset-0 flex items-start justify-center bg-black/40 backdrop-blur-sm px-4 pt-[15vh]"
        @click.self="close"
      >
        <Transition name="motion-pop" appear>
          <div
            v-if="isOpen"
            ref="dialog"
            class="omni-dialog card overflow-hidden w-full max-w-[40rem] shadow-lg flex flex-col"
            role="dialog"
            aria-modal="true"
            :aria-label="$t('omni.ariaLabel')"
          >
            <!-- Search input -->
            <div class="flex items-center gap-3 px-4 h-12 flex-shrink-0 border-b border-border">
              <svg class="w-4 h-4 text-muted-foreground flex-shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z" />
              </svg>
              <input
                ref="inputRef"
                :value="query"
                type="text"
                role="combobox"
                dir="auto"
                autocomplete="off"
                aria-autocomplete="list"
                :aria-haspopup="historyMode ? 'grid' : 'listbox'"
                :aria-label="$t('omni.ariaLabel')"
                :aria-expanded="visibleItems.length > 0"
                :aria-controls="popupIds"
                :aria-activedescendant="activeDescendant"
                :placeholder="$t('omni.placeholder')"
                class="flex-1 min-w-0 bg-transparent outline-none text-sm text-foreground placeholder:text-muted-foreground"
                @input="onInput"
                @keydown="onKeydown"
              />
              <span v-if="loading" class="text-xs text-muted-foreground">{{ $t('omni.searching') }}</span>
              <kbd class="hidden sm:inline-flex items-center gap-0.5 px-1.5 h-5 text-[10px] font-mono text-muted-foreground bg-muted/50 border border-border rounded">
                esc
              </kbd>
              <!-- On a phone the palette fills the screen, so it carries its own way out. -->
              <button type="button" class="omni-cancel pressable sm:hidden text-sm text-primary" @click="close">
                {{ $t('common.actions.cancel') }}
              </button>
            </div>

            <p v-if="correctedQuery" role="status" class="px-4 pt-3 text-sm text-muted-foreground">
              {{ t('omni.correctedQuery', { query: correctedQuery }) }}
            </p>

            <button
              v-if="showAsk"
              type="button"
              class="omni-ask pressable flex items-center gap-3 px-4 min-h-11 text-start text-sm text-primary border-b border-border hover:bg-muted/50"
              data-testid="omni-ask"
              @click="askChat"
            >
              <svg class="w-4 h-4 flex-shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M8 10h8M8 14h5m-9 6 2.5-3H18a2 2 0 0 0 2-2V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v14Z" />
              </svg>
              <span class="min-w-0 truncate">{{ query.trim() ? t('omni.ask', { query: query.trim() }) : t('omni.askEmpty') }}</span>
            </button>

            <div class="omni-body flex flex-col min-h-0">
              <!-- Empty hint (no query, no recents) -->
              <div v-if="showEmptyHint" class="px-4 py-8 text-center">
                <p class="text-sm text-muted-foreground">
                  {{ $t('omni.emptyHint') }}
                </p>
                <p class="mt-2 text-xs text-muted-foreground/70">
                  {{ $t('omni.tryLabel') }} <span class="font-mono">{{ $t('omni.example1') }}</span>, <span class="font-mono">{{ $t('omni.example2') }}</span>, <span class="font-mono">{{ $t('omni.example3') }}</span>
                </p>
              </div>

              <!-- No results -->
              <div v-else-if="showNoResults" class="px-4 py-8 text-center">
                <p class="text-sm text-muted-foreground">
                  {{ $t('omni.noResults', { query }) }}
                </p>
              </div>

              <!-- Remembered rows: one grid per group, each row a text cell and a remove cell. -->
              <div
                v-else-if="historyMode"
                ref="listRef"
                class="omni-list overflow-y-auto py-2"
              >
                <section v-for="(section, sectionIndex) in sections" :key="section.key" class="mb-1">
                  <div class="flex items-center justify-between gap-3 ps-4 pe-2 pt-1">
                    <p :id="headerId(section.key)" class="py-1 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground">
                      {{ $t(`omni.${section.key}`) }}
                    </p>
                    <button
                      v-if="sectionIndex === 0"
                      type="button"
                      class="omni-clear pressable rounded px-2 text-xs font-medium text-primary hover:bg-muted/60"
                      @mousedown.prevent
                      @click="onClearAll"
                    >
                      {{ $t('omni.clearAll') }}
                    </button>
                  </div>
                  <MotionList :id="popupId(section.key)" role="grid" :aria-labelledby="headerId(section.key)">
                    <div
                      v-for="{ item, index } in section.rows"
                      :id="rowId(index)"
                      :key="item.id"
                      role="row"
                      :data-omni-selected="index === selectedIndex"
                      class="omni-row w-full flex items-center ps-4 pe-2 cursor-pointer"
                      :class="index === selectedIndex ? 'bg-primary/10 text-foreground' : 'hover:bg-muted/40 text-foreground'"
                      @mousedown.prevent
                      @click="onClickItem(index)"
                      @mousemove="highlight(index)"
                    >
                      <div :id="cellId(index, 'item')" role="gridcell" class="pressable flex-1 min-w-0 flex items-center gap-3 py-2 *:pointer-events-none">
                        <OmniRowContent :item="item" />
                      </div>
                      <div :id="cellId(index, 'remove')" role="gridcell" class="flex-shrink-0">
                        <button
                          type="button"
                          tabindex="-1"
                          class="omni-remove pressable"
                          :data-omni-cell-active="index === selectedIndex && activeCell === 'remove'"
                          :aria-label="$t('omni.removeLabel', { title: item.title })"
                          @click.stop="onRemove(index)"
                        >
                          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true">
                            <path stroke-linecap="round" d="M4 4l8 8M12 4l-8 8" />
                          </svg>
                        </button>
                      </div>
                    </div>
                  </MotionList>
                </section>
              </div>

              <!-- Results list -->
              <div
                v-else-if="visibleItems.length > 0"
                :id="popupId('results')"
                role="listbox"
                :aria-label="$t('omni.ariaLabel')"
                ref="listRef"
                class="omni-list overflow-y-auto py-2"
              >
                <div v-for="section in sections" :key="section.key" role="group" :aria-labelledby="headerId(section.key)" class="mb-1">
                  <p aria-hidden="true" :id="headerId(section.key)" class="px-4 pt-2 pb-1 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground">
                    {{ section.key === 'ranked' ? t('omni.ariaLabel') : $t(`omni.${section.key}`) }}
                  </p>
                  <!-- A result's children take no pointer: WebKit drops :active when a press lands on a clipped (truncated) child. -->
                  <TransitionGroup name="motion-rise" appear>
                    <button
                      v-for="{ item, index } in section.rows"
                      :id="rowId(index)"
                      :key="item.id"
                      type="button"
                      role="option"
                      tabindex="-1"
                      :aria-selected="index === selectedIndex"
                      :data-omni-selected="index === selectedIndex"
                      class="pressable w-full flex items-center gap-3 px-4 py-2 text-start *:pointer-events-none"
                      :class="
                        index === selectedIndex
                          ? 'bg-primary/10 text-foreground'
                          : 'hover:bg-muted/40 text-foreground'
                      "
                      @click="onClickItem(index)"
                      @mousemove="highlight(index)"
                    >
                      <OmniRowContent :item="item" />
                      <span v-if="item.meaning" class="shrink-0 text-end text-xs text-muted-foreground">{{ t('omni.onDevice') }}</span>
                    </button>
                  </TransitionGroup>
                </div>
              </div>
            </div>

            <section v-if="packOffer" ref="offerRef" class="flex flex-wrap items-center gap-2 border-t border-border px-4 py-3" :aria-label="t('settings.searchPack.title')">
              <p role="status" class="grow basis-52 text-sm text-foreground">
                <template v-if="packOffer.stage === 'metered'">{{ t('settings.searchPack.metered', { size: offerSize }) }}</template>
                <template v-else-if="packOffer.stage === 'unknown_cost'">{{ t('settings.searchPack.unknownCost', { size: offerSize }) }}</template>
                <template v-else-if="packOffer.stage === 'installing'">{{ t('settings.searchPack.downloading') }}</template>
                <template v-else>{{ t('omni.packOffer', { size: offerSize }) }}</template>
              </p>
              <AppButton :aria-disabled="packOffer.stage === 'installing'" size="sm" @click="installOfferedPack">
                {{ packOffer.stage === 'metered' ? t('settings.searchPack.useData') : t('speech.packs.download') }}
              </AppButton>
              <AppButton variant="outline" size="sm" @click="dismissPackOffer">
                {{ packOffer.stage === 'available' ? t('omni.noThanks') : t('common.actions.close') }}
              </AppButton>
            </section>

            <!-- Clear all leaves Undo here for a few seconds, or until the palette closes. -->
            <div v-if="undoAvailable" class="omni-undo flex items-center justify-between gap-3 ps-4 pe-2 py-1.5 flex-shrink-0 border-t border-border text-sm">
              <span class="text-foreground">{{ $t('omni.cleared') }}</span>
              <button type="button" class="omni-undo-button pressable rounded px-3 font-medium text-primary hover:bg-muted/60" @mousedown.prevent @click="onUndo">
                {{ $t('omni.undo') }}
              </button>
            </div>

            <!-- Removals and clearing are announced without moving focus. -->
            <div role="status" class="sr-only">{{ status }}</div>

            <!-- Footer: keyboard hints, where the history lives, the result count -->
            <div class="omni-footer flex flex-wrap items-center justify-between gap-x-3 gap-y-1 px-4 py-2 min-h-9 flex-shrink-0 border-t border-border text-[11px] text-muted-foreground">
              <div class="flex flex-wrap items-center gap-x-3 gap-y-1 pointer-coarse:hidden">
                <span class="flex items-center gap-1">
                  <kbd class="inline-flex items-center px-1 h-4 font-mono text-[10px] bg-muted/50 border border-border rounded">↑</kbd>
                  <kbd class="inline-flex items-center px-1 h-4 font-mono text-[10px] bg-muted/50 border border-border rounded">↓</kbd>
                  {{ $t('omni.hintNavigate') }}
                </span>
                <span class="flex items-center gap-1">
                  <kbd class="inline-flex items-center px-1 h-4 font-mono text-[10px] bg-muted/50 border border-border rounded">↵</kbd>
                  {{ $t('omni.hintSelect') }}
                </span>
                <span v-if="historyMode" class="omni-remove-hint flex items-center gap-1">
                  <kbd class="inline-flex items-center px-1 h-4 font-mono text-[10px] bg-muted/50 border border-border rounded">⇧</kbd>
                  <kbd class="inline-flex items-center px-1 h-4 font-mono text-[10px] bg-muted/50 border border-border rounded">⌫</kbd>
                  {{ $t('omni.hintRemove') }}
                </span>
              </div>
              <div class="flex items-center gap-x-3 ms-auto">
                <span v-if="!historyMode && query.trim()">{{ $t('omni.resultCount', visibleItems.length) }}</span>
                <span class="omni-device">{{ $t('omni.deviceOnly') }}</span>
              </div>
            </div>
          </div>
        </Transition>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.omni-list { max-height: 60vh; }
.omni-row { min-height: 40px; }
.omni-clear { min-height: 24px; }
.omni-undo-button { min-height: 32px; }
/* The remove control: a 16 px glyph in a target of at least 24 by 24 px, shown on hover and on the highlighted row. */
.omni-remove {
  display: inline-flex; align-items: center; justify-content: center;
  width: 28px; height: 28px; border-radius: 6px;
  color: var(--app-muted-foreground);
  opacity: 0;
}
.omni-remove svg { width: 16px; height: 16px; }
.omni-remove:hover { color: var(--app-foreground); background: color-mix(in srgb, var(--app-foreground) 8%, transparent); }
.omni-row:hover .omni-remove, .omni-row[data-omni-selected='true'] .omni-remove { opacity: 1; }
.omni-remove[data-omni-cell-active='true'] { color: var(--app-foreground); box-shadow: inset 0 0 0 2px var(--app-ring); }

/* Touch: the remove control is always there, rows are 44 px tall and the target is 44 by 44 px. */
@media (pointer: coarse) {
  .omni-row { min-height: 44px; padding-inline-end: 0; }
  .omni-remove { width: 44px; height: 44px; opacity: 1; }
  .omni-clear { min-height: 44px; padding-inline: 12px; }
  .omni-undo-button { min-height: 44px; }
}

/* On a phone the palette fills the screen. */
@media (max-width: 639px) {
  .omni-backdrop { padding: 0; }
  .omni-dialog {
    max-width: none; height: 100dvh; border: 0; border-radius: 0;
    padding-top: var(--sat, env(safe-area-inset-top));
    padding-inline: var(--sal, env(safe-area-inset-left)) var(--sar, env(safe-area-inset-right));
  }
  .omni-body { flex: 1 1 auto; }
  .omni-list { max-height: none; flex: 1 1 auto; }
  .omni-footer { padding-bottom: max(0.5rem, var(--sab, env(safe-area-inset-bottom))); }
  .omni-cancel { min-height: 44px; padding-inline: 4px; }
}
</style>
