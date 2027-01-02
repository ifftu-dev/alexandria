<script setup lang="ts">
/**
 * The skill graph's search: a combobox whose popup lists the best matches as
 * the learner types, so a skill is found and jumped to without leaving the
 * keyboard or hunting for its dot. Up and Down move through the matches (the
 * owner previews the one they rest on), Enter chooses it, or the first match
 * when none is marked, and Escape closes the popup, then clears the query.
 * The owner filters and ranks; the query stays the owner's state, because it
 * also narrows the full list and fades the graph.
 */
import { computed, ref, useId, watch } from 'vue'

export interface AtlasSearchResult { id: string; name: string; detail: string; color: string }

const props = withDefaults(defineProps<{
  modelValue: string
  results: readonly AtlasSearchResult[]
  /** How many skills match in all; the popup says how many it leaves to the full list. */
  total: number
  label: string
  /** Shows the label only to assistive technology, and as the placeholder. */
  labelHidden?: boolean
  emptyText: string
  /** Names how many more matches the full list holds. */
  moreText: (count: number) => string
  /** A hint of the key that focuses the field. */
  shortcut?: string
}>(), { labelHidden: false, shortcut: '' })
const emit = defineEmits<{ 'update:modelValue': [query: string]; choose: [id: string]; preview: [id: string | null] }>()

const inputId = useId(), listId = useId()
const input = ref<HTMLInputElement>()
const focused = ref(false)
/** Closed by Escape or a choice, until the learner types or returns to the field. */
const dismissed = ref(false)
const active = ref(-1)
const open = computed(() => focused.value && !dismissed.value && props.modelValue.trim() !== '')
const activeId = computed(() => open.value && active.value >= 0 ? `${listId}-${active.value}` : undefined)
watch(() => props.results, () => { active.value = -1 })
watch([open, active], () => emit('preview', open.value ? props.results[active.value]?.id ?? null : null))

function typed(event: Event): void {
  dismissed.value = false
  emit('update:modelValue', (event.target as HTMLInputElement).value)
}
function move(step: 1 | -1): void {
  const count = props.results.length
  if (!count) return
  dismissed.value = false
  active.value = active.value < 0 ? (step > 0 ? 0 : count - 1) : (active.value + step + count) % count
}
function choose(id: string): void {
  dismissed.value = true
  emit('choose', id)
}
function keyDown(event: KeyboardEvent): void {
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    if (!props.modelValue.trim()) return
    event.preventDefault()
    move(event.key === 'ArrowDown' ? 1 : -1)
  } else if (event.key === 'Enter') {
    const result = props.results[Math.max(0, active.value)]
    if (!open.value || !result) return
    event.preventDefault()
    choose(result.id)
  } else if (event.key === 'Escape') {
    if (open.value) dismissed.value = true
    else if (props.modelValue) emit('update:modelValue', '')
    else return
    // The popup or the query took this Escape: it does not also close a dialog or clear the selection.
    event.preventDefault()
    event.stopPropagation()
  }
}
function focus(): void {
  input.value?.focus()
  input.value?.select()
}
defineExpose({ focus })
</script>

<template>
  <div class="atlas-search">
    <label :for="inputId" :class="{ 'sr-only': labelHidden }">{{ label }}</label>
    <div class="search-field">
      <svg class="search-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><circle cx="7" cy="7" r="4.5" /><path d="M10.5 10.5 14 14" stroke-linecap="round" /></svg>
      <input :id="inputId" ref="input" type="search" role="combobox" autocomplete="off" autocapitalize="off" spellcheck="false" :value="modelValue" :placeholder="labelHidden ? label : undefined"
        aria-autocomplete="list" :aria-expanded="open" :aria-controls="listId" :aria-activedescendant="activeId"
        @input="typed" @keydown="keyDown" @focus="focused = true; dismissed = false" @blur="focused = false">
      <kbd v-if="shortcut && !modelValue" class="search-key" aria-hidden="true">{{ shortcut }}</kbd>
    </div>
    <div v-show="open" class="search-popup">
      <ul :id="listId" role="listbox" :aria-label="label">
        <!-- Pressing an option must not blur the field, or the popup closes before the click. -->
        <li v-for="(result, index) in results" :id="`${listId}-${index}`" :key="result.id" role="option" :aria-selected="index === active" :class="{ 'is-active': index === active }" :style="{ '--field': result.color }"
          @pointerdown.prevent @pointermove="active = index" @click="choose(result.id)">
          <i class="field-dot" aria-hidden="true" /><span class="result-name" dir="auto">{{ result.name }}</span><small>{{ result.detail }}</small>
        </li>
      </ul>
      <p v-if="!results.length" class="search-note">{{ emptyText }}</p>
      <p v-else-if="total > results.length" class="search-note">{{ moreText(total - results.length) }}</p>
    </div>
  </div>
</template>

<style scoped>
.atlas-search { position: relative; display: flex; flex-direction: column; gap: 6px; min-width: 0; }
.atlas-search label { font-size: 12px; color: var(--app-muted-foreground); }
.search-field { position: relative; display: flex; align-items: center; }
.search-icon { position: absolute; inset-inline-start: 11px; width: 15px; height: 15px; color: var(--app-muted-foreground); pointer-events: none; }
.search-field input { width: 100%; min-height: 44px; padding: 8px 36px; border: 1px solid var(--app-input); border-radius: 9px; background: var(--app-card); color: var(--app-foreground); font: inherit; font-size: 14px; min-width: 0; }
.search-key { position: absolute; inset-inline-end: 9px; min-width: 20px; padding: 1px 6px; border: 1px solid var(--app-border); border-radius: 5px; background: var(--app-muted); color: var(--app-muted-foreground); font: inherit; font-size: 11px; line-height: 1.5; text-align: center; pointer-events: none; }
.search-popup { position: absolute; z-index: 5; inset-block-start: calc(100% + 6px); inset-inline: 0; max-height: min(60vh, 420px); overflow: auto; padding: 4px; border: 1px solid var(--app-border); border-radius: 12px; background: var(--app-card); box-shadow: 0 10px 28px color-mix(in srgb, var(--app-foreground) 14%, transparent); }
.search-popup ul { list-style: none; margin: 0; padding: 0; }
.search-popup li { display: flex; align-items: center; gap: 9px; min-height: 40px; padding: 6px 10px; border-radius: 8px; cursor: pointer; }
.search-popup li.is-active { background: var(--app-muted); box-shadow: inset 0 0 0 1px var(--app-primary); }
.field-dot { display: inline-block; flex-shrink: 0; width: 9px; height: 9px; border-radius: 50%; background: var(--field); }
.result-name { min-width: 0; font-size: 13px; font-weight: 550; overflow-wrap: anywhere; }
.search-popup small { margin-inline-start: auto; flex-shrink: 0; max-width: 45%; color: var(--app-muted-foreground); font-size: 11px; text-align: end; }
.search-note { margin: 0; padding: 8px 10px; color: var(--app-muted-foreground); font-size: 12px; }
@media (pointer: coarse) { .search-key { display: none; } }
</style>
