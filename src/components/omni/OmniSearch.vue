<script setup lang="ts">
/**
 * The palette. Go to finds a place; Commands runs something; typing `>`
 * first moves from one to the other. The field is a combobox: focus stays in
 * it while Up and Down move the highlight it names. With an empty field Go to
 * shows where to continue and what is remembered (Jump back in, Recent
 * searches) as grids whose remembered rows have two cells, the text and a
 * remove button; Right Arrow (Left in right-to-left) reaches the remove cell,
 * and Shift+Delete or Shift+Backspace removes the highlighted row. Search
 * results and commands are a listbox.
 */
import { computed, nextTick, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { anyModalOpen, useModalFocus } from '@/composables/useModalFocus'
import { useRouter } from 'vue-router'
import { useOmniSearch, type HistoryCell, type PaletteMode, type PaletteOutcome } from '@/composables/useOmniSearch'
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { AppButton, EmptyState, MotionList } from '@/components/ui'
import { useAppCommands } from '@/composables/useAppCommands'
import OmniRowContent from './OmniRowContent.vue'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import { usePhoneShell } from '@/composables/usePhoneLayout'
import { useChatEntry } from '@/composables/useDisplayChoices'

const router = useRouter()
const { t, locale } = useI18n()
const { registerAction, activeKeys } = useKeyboardShortcuts()
const {
  isOpen,
  mode,
  step,
  offline,
  blocked,
  setBlocked,
  show,
  back,
  remembers,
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
useAppCommands()

// Neither list opens during an assessment or interview. The backend knows of
// one in progress on another page, so it is asked again each time.
watch(chatRestricted, setBlocked, { immediate: true })
watch(isOpen, opened => { if (opened) void chat.refreshStatus() })
const showAsk = computed(() => mode.value === 'go' && chatEntry.value === 'search' && !chatRestricted.value)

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

/** Go to with an empty field: where to continue, and what is remembered. */
const historyMode = computed(() => mode.value === 'go' && !query.value.trim() && visibleItems.value.length > 0)
const nothing = computed(() => !loading.value && visibleItems.value.length === 0)
const phone = usePhoneShell()
const clearable = computed(() => groupedItems.value.findIndex(group => group.remembered))
const placeholder = computed(() => {
  if (step.value) return step.value.placeholder
  if (mode.value === 'commands') return t('omni.commandPlaceholder')
  return phone.value ? t('omni.placeholderShort') : t('omni.placeholder')
})

const sections = computed(() => {
  let index = 0
  return groupedItems.value.map((group, at) => ({
    key: `${group.type}-${at}`,
    label: group.label,
    remembered: group.remembered,
    rows: group.items.map(item => ({ item, index: index++ })),
  }))
})

// A command that joins the list late leaves the highlight on the row it was on.
watch(visibleItems, (rows, before) => {
  const at = mode.value === 'commands' && selectedIndex.value > 0
    ? rows.findIndex(row => row.id === before[selectedIndex.value]?.id) : -1
  if (at > 0) highlight(at)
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
  if (!said) return [t(mode.value === 'go' ? 'omni.goTo' : 'omni.commands'), t('omni.resultCount', visibleItems.value.length)].join(' · ')
  return said.kind === 'removed' ? t('omni.removed', { title: said.title }) : t('omni.cleared')
})

function onInput(e: Event) {
  const target = e.target as HTMLInputElement
  setQuery(target.value)
  // `>` changes the list and leaves the field without it.
  if (target.value !== query.value) target.value = query.value
}

function keepFocus() {
  inputRef.value?.focus({ preventScroll: true })
}

function onKeydown(e: KeyboardEvent) {
  if (!isOpen.value || e.isComposing) return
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
  } else if (e.key === 'Backspace' && !query.value && mode.value === 'commands') {
    e.preventDefault()
    onBack()
  } else if (e.key === 'Enter') {
    e.preventDefault()
    if (historyMode.value && activeCell.value === 'remove') {
      void remove()
      return
    }
    void follow(select())
  }
}

/** Does what was chosen, once the palette has closed and given focus back. */
async function follow(outcome: PaletteOutcome) {
  if (outcome === null) {
    keepFocus()
    void scrollSelectedIntoView()
    return
  }
  await nextTick()
  const from = router.currentRoute?.value.fullPath
  if (typeof outcome === 'string') await router.push(outcome)
  else await outcome()
  await nextTick()
  // A new page is read from its heading, unless it placed focus itself.
  if (router.currentRoute?.value.fullPath === from || document.activeElement?.closest('main, [role="dialog"]')) return
  const page = document.querySelector('main')
  const heading = page?.querySelector<HTMLElement>('h1, h2') ?? page
  if (!heading) return
  heading.tabIndex = -1
  heading.focus({ preventScroll: true })
}

function onClickItem(index: number) {
  void follow(selectAt(index))
}

function onMode(next: PaletteMode) {
  show(next)
  keepFocus()
}

function onBack() {
  back()
  keepFocus()
  void scrollSelectedIntoView()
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

/** Opens this list, moves to it from the other one, or closes it when it is already showing. */
function toggle(next: PaletteMode) {
  if (isOpen.value && mode.value === next && !step.value) close()
  else if (isOpen.value) onMode(next)
  // Another dialog keeps the keys to itself.
  else if (!anyModalOpen()) open(next)
}
registerAction('search', () => toggle('go'))
registerAction('commands', () => toggle('commands'))
// "/" outside a field.
registerAction('focus-search', () => {
  if (!isOpen.value && !anyModalOpen()) open()
})

async function scrollSelectedIntoView() {
  await nextTick()
  const container = listRef.value
  if (!container) return
  if (selectedIndex.value === 0) container.scrollTop = 0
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
        v-if="isOpen && !blocked"
        data-modal-layer
        :style="{ '--modal-depth': layer }"
        class="omni-backdrop fixed inset-0 flex items-start justify-center bg-black/40 backdrop-blur-sm px-4 pt-[10vh]"
        @click.self="close"
      >
        <Transition name="motion-pop" appear>
          <div
            v-if="isOpen"
            ref="dialog"
            class="omni-dialog card overflow-hidden w-full max-w-[40rem] flex flex-col"
            role="dialog"
            aria-modal="true"
            :aria-label="mode === 'go' ? t('omni.goTo') : t('omni.commands')"
          >
            <div class="omni-bar flex items-center gap-3 flex-shrink-0">
              <button v-if="step" type="button" class="omni-plain pressable" :aria-label="t('omni.backToCommands')" @click="onBack">
                <svg class="w-5 h-5 rtl:-scale-x-100" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
                </svg>
              </button>
              <svg v-else class="w-5 h-5 flex-shrink-0 text-muted-foreground" :class="{ 'rtl:-scale-x-100': mode === 'commands' }" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" :d="mode === 'go' ? 'M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z' : 'M5 6l6 6-6 6m8 0h6'" />
              </svg>
              <input
                ref="inputRef"
                :value="query"
                type="text"
                role="combobox"
                dir="auto"
                autocomplete="off"
                autocapitalize="off"
                spellcheck="false"
                aria-autocomplete="list"
                :aria-haspopup="historyMode ? 'grid' : 'listbox'"
                :aria-label="placeholder"
                :aria-expanded="visibleItems.length > 0"
                :aria-controls="popupIds"
                :aria-activedescendant="activeDescendant"
                :placeholder="placeholder"
                class="omni-field field-bare flex-1 min-w-0 bg-transparent text-foreground placeholder:text-muted-foreground"
                @input="onInput"
                @keydown="onKeydown"
              />
              <span v-if="loading" class="text-xs text-muted-foreground max-sm:hidden">{{ $t('omni.searching') }}</span>
              <button v-if="query" type="button" class="omni-plain pressable" :aria-label="t('omni.clearText')" @mousedown.prevent @click="setQuery(''); keepFocus()">
                <svg class="w-4 h-4" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true">
                  <path stroke-linecap="round" d="M4 4l8 8M12 4l-8 8" />
                </svg>
              </button>
              <kbd class="omni-key max-sm:hidden">esc</kbd>
              <!-- On a phone the palette fills the screen, so it carries its own way out. -->
              <button type="button" class="omni-cancel pressable sm:hidden text-sm text-primary" @click="close">
                {{ $t('common.actions.cancel') }}
              </button>
            </div>

            <div class="omni-modes flex items-center flex-shrink-0 border-b border-border">
              <button v-if="step" type="button" @click="onBack">
                {{ t('omni.commands') }} <span aria-hidden="true">›</span> <span class="text-foreground">{{ step.command.title }}</span>
              </button>
              <template v-else>
                <button v-for="one in (['go', 'commands'] as const)" :key="one" type="button" :aria-pressed="mode === one" @click="onMode(one)">
                  {{ one === 'go' ? t('omni.goTo') : t('omni.commands') }}
                  <kbd v-if="activeKeys(one === 'go' ? 'search' : 'commands')" class="omni-key" aria-hidden="true">{{ activeKeys(one === 'go' ? 'search' : 'commands') }}</kbd>
                </button>
              </template>
              <span v-if="offline && mode === 'go'" class="ms-auto text-xs text-muted-foreground">{{ t('omni.offline') }}</span>
            </div>

            <p v-if="correctedQuery" role="status" class="px-5 pt-3 text-sm text-muted-foreground">
              {{ t('omni.correctedQuery', { query: correctedQuery }) }}
            </p>

            <button
              v-if="showAsk"
              type="button"
              class="omni-ask pressable flex items-center gap-3 px-5 min-h-11 text-start text-sm text-primary border-b border-border hover:bg-muted/50"
              data-testid="omni-ask"
              @click="askChat"
            >
              <svg class="w-4 h-4 flex-shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M8 10h8M8 14h5m-9 6 2.5-3H18a2 2 0 0 0 2-2V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v14Z" />
              </svg>
              <span class="min-w-0 truncate">{{ query.trim() ? t('omni.ask', { query: query.trim() }) : t('omni.askEmpty') }}</span>
            </button>

            <div class="omni-body flex flex-col min-h-0">
              <div v-if="nothing" class="overflow-y-auto px-5 py-6">
                <EmptyState v-if="!query.trim()" compact illustration="books" :description="t('omni.emptyHint')">
                  <template #action><AppButton @click="close(); router.push('/learn')">{{ t('omni.do.findCourse') }}</AppButton></template>
                </EmptyState>
                <EmptyState
                  v-else
                  compact
                  illustration="search"
                  :title="mode === 'go' ? t('omni.noResults', { query }) : t('omni.noCommands')"
                  :description="mode === 'go' && offline ? t('omni.tryOnDevice') : t('omni.tryFewer')"
                >
                  <template #action><AppButton @click="setQuery(''); keepFocus()">{{ mode === 'go' ? t('omni.clearText') : t('omni.showAll') }}</AppButton></template>
                </EmptyState>
              </div>

              <!-- Where to continue, and remembered rows: one grid per group, each remembered row a text cell and a remove cell. -->
              <div v-else-if="historyMode" ref="listRef" class="omni-list overflow-y-auto">
                <section v-for="(section, sectionIndex) in sections" :key="section.key">
                  <div class="omni-label">
                    <p :id="headerId(section.key)">{{ section.label }}</p>
                    <button
                      v-if="sectionIndex === clearable"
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
                      class="omni-row w-full flex items-center cursor-pointer"
                      @mousedown.prevent
                      @click="onClickItem(index)"
                      @mousemove="highlight(index)"
                    >
                      <div :id="cellId(index, 'item')" role="gridcell" class="pressable flex-1 min-w-0 flex items-center gap-3 *:pointer-events-none">
                        <OmniRowContent :item="item" />
                      </div>
                      <div v-if="section.remembered" :id="cellId(index, 'remove')" role="gridcell" class="flex-shrink-0">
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

              <!-- Results and commands -->
              <div
                v-else-if="visibleItems.length > 0"
                :id="popupId('results')"
                role="listbox"
                :aria-label="mode === 'go' ? t('omni.goTo') : t('omni.commands')"
                ref="listRef"
                class="omni-list overflow-y-auto"
              >
                <div v-for="section in sections" :key="section.key" role="group" :aria-labelledby="headerId(section.key)">
                  <p aria-hidden="true" :id="headerId(section.key)" class="omni-label">{{ section.label }}</p>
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
                      class="omni-row pressable w-full flex items-center gap-3 text-start *:pointer-events-none"
                      @click="onClickItem(index)"
                      @mousemove="highlight(index)"
                    >
                      <OmniRowContent :item="item" />
                      <span v-if="item.meaning" class="shrink-0 text-end text-xs text-muted-foreground">{{ t('omni.onDevice') }}</span>
                      <span v-if="item.type === 'command' && item.subtitle" class="shrink-0 truncate text-xs text-muted-foreground">{{ item.subtitle }}</span>
                      <kbd v-if="item.keys" class="omni-key">{{ item.keys }}</kbd>
                      <span v-else-if="item.asks" aria-hidden="true" class="shrink-0 text-lg leading-none text-muted-foreground">›</span>
                      <span v-else-if="index === selectedIndex" aria-hidden="true" class="shrink-0 text-primary max-sm:hidden">↵</span>
                    </button>
                  </TransitionGroup>
                </div>
              </div>
            </div>

            <section v-if="packOffer && mode === 'go'" ref="offerRef" class="flex flex-wrap items-center gap-2 border-t border-border px-4 py-3" :aria-label="t('settings.searchPack.title')">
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
            <div class="omni-footer flex flex-wrap items-center justify-between gap-x-4 gap-y-1 px-5 py-2 flex-shrink-0 border-t border-border text-xs text-muted-foreground" :class="{ 'max-sm:hidden': mode === 'commands' && !query.trim() }">
              <div class="flex flex-wrap items-center gap-x-4 gap-y-1 max-sm:hidden pointer-coarse:hidden">
                <span class="flex items-center gap-1"><kbd class="omni-key">↑</kbd><kbd class="omni-key">↓</kbd> {{ $t('omni.hintNavigate') }}</span>
                <span class="flex items-center gap-1"><kbd class="omni-key">↵</kbd> {{ mode === 'go' ? $t('omni.hintOpen') : $t('omni.hintSelect') }}</span>
                <span v-if="historyMode && remembers(selectedIndex)" class="omni-remove-hint flex items-center gap-1"><kbd class="omni-key">⇧</kbd><kbd class="omni-key">⌫</kbd> {{ $t('omni.hintRemove') }}</span>
                <span v-if="step || mode === 'commands' && !query" class="flex items-center gap-1"><kbd class="omni-key">⌫</kbd> {{ $t('omni.hintBack') }}</span>
                <span v-else-if="mode === 'go'" class="flex items-center gap-1"><kbd class="omni-key">&gt;</kbd> {{ $t('omni.hintCommands') }}</span>
              </div>
              <div class="flex items-center gap-x-3 ms-auto">
                <span v-if="query.trim()">{{ $t('omni.resultCount', visibleItems.length) }}</span>
                <span v-else-if="mode === 'go'" class="omni-device">{{ $t('omni.deviceOnly') }}</span>
              </div>
            </div>
          </div>
        </Transition>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.omni-dialog { max-height: 80dvh; border-radius: 1rem; box-shadow: 0 24px 72px rgb(0 0 0 / 0.33), 0 3px 12px rgb(0 0 0 / 0.13); }
.omni-bar { height: 58px; padding-inline: 20px; }
.omni-field { font-size: 1rem; }
.omni-plain { display: grid; flex: none; place-items: center; width: 28px; height: 28px; margin-inline: -4px; color: var(--app-muted-foreground); }
.omni-plain:hover { color: var(--app-foreground); }
.omni-key {
  flex: none; padding: 2px 5px;
  border: 1px solid var(--app-border); border-radius: 5px;
  background: var(--app-background); color: var(--app-muted-foreground);
  font: 11px var(--font-mono);
}
.omni-modes { gap: 22px; padding-inline: 20px; }
.omni-modes button {
  display: flex; align-items: center; gap: 8px; height: 41px;
  border-bottom: 2px solid transparent;
  color: var(--app-muted-foreground); font-size: 13px; font-weight: 550;
}
.omni-modes button[aria-pressed='true'] { border-color: var(--app-primary); color: var(--app-primary-ink); }
.omni-list { padding: 0 9px 10px; overscroll-behavior: contain; scroll-padding: 28px; }
.omni-label {
  display: flex; align-items: center; justify-content: space-between;
  padding: 12px 11px 5px;
  color: var(--app-muted-foreground); font-size: 11px; font-weight: 600; letter-spacing: 0.05em; text-transform: uppercase;
}
.omni-row { min-height: 46px; padding: 6px 12px; border-radius: 9px; color: var(--app-foreground); }
.omni-row[data-omni-selected='true'] {
  background: color-mix(in srgb, var(--app-primary) 11%, var(--app-card));
  box-shadow: inset 3px 0 var(--app-primary);
}
[dir='rtl'] .omni-row[data-omni-selected='true'] { box-shadow: inset -3px 0 var(--app-primary); }
.omni-clear { min-height: 24px; margin-block: -4px; letter-spacing: normal; text-transform: none; }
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
  .omni-row { min-height: 48px; padding-inline-end: 0; }
  .omni-modes button { height: 44px; }
  .omni-plain { width: 44px; height: 44px; margin-inline: -12px; }
  .omni-label:has(button) { padding-block: 0; }
  .omni-remove { width: 44px; height: 44px; opacity: 1; }
  .omni-clear { min-height: 44px; padding-inline: 12px; }
  .omni-undo-button { min-height: 44px; }
}

/* On a phone the palette fills the screen. */
@media (max-width: 639px) {
  .omni-backdrop { padding: 0; }
  .omni-dialog {
    max-width: none; height: 100dvh; max-height: none; border: 0; border-radius: 0;
    padding-top: var(--sat, env(safe-area-inset-top));
    padding-inline: var(--sal, env(safe-area-inset-left)) var(--sar, env(safe-area-inset-right));
  }
  .omni-body { flex: 1 1 auto; }
  .omni-list { flex: 1 1 auto; padding-bottom: max(20px, var(--sab, env(safe-area-inset-bottom))); }
  .omni-bar { height: 56px; }
  .omni-bar, .omni-modes { padding-inline: 15px; }
  .omni-modes { gap: 18px; }
  .omni-modes button { height: 44px; font-size: 14px; }
  .omni-key { display: none; }
  .omni-footer { padding-bottom: max(0.5rem, var(--sab, env(safe-area-inset-bottom))); }
  .omni-cancel { min-height: 44px; padding-inline: 4px; }
}
</style>
