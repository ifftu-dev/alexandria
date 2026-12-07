<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import { useGuardian } from '@/composables/useGuardian'
import { useLearnerNotebook } from '@/composables/useLearnerNotebook'
import type { NotebookWork, OneTimeShareInput, OneTimeSharePreview, ShareHelpStyle } from '@/types'
import SharedDrawing from './SharedDrawing.vue'
import { drawingSummary, gridSize } from './sharedDrawing'

const props = defineProps<{ lessonId?: string }>()
const { t } = useI18n()
const { guardians, refreshLinks, previewOneTimeShare, sendOneTimeShare } = useGuardian()
const notebook = useLearnerNotebook()
const items = ref<NotebookWork[]>([])
const key = ref('')
const itemKey = (item: NotebookWork) => item.kind + ':' + item.id
const item = computed(() => items.value.find(i => itemKey(i) === key.value))
const activity = computed(() => item.value?.kind === 'activity' || item.value?.kind === 'lesson')
const adults = computed(() => guardians.value.filter(g => ['active','paused'].includes(g.status)))
const selected = ref<string[]>([])
const words = ref('')
const style = ref<ShareHelpStyle | ''>('')
const styles = ['let_me_try_first', 'work_it_out_with_me'] as const
const responses = ['come_back_later', 'ask_for_help', 'done_for_today'] as const
const response = ref<typeof responses[number] | ''>('')
const pixels = ref<boolean[]>(Array(gridSize * gridSize).fill(false))
const drawingTitle = ref('')
// The sealed protocol accepts titles up to 200 UTF-8 bytes on the receiving device.
const titleTooLong = computed(() => new TextEncoder().encode(drawingTitle.value.trim()).length > 200)
const reviewed = ref<{ input: OneTimeShareInput; preview: OneTimeSharePreview } | null>(null)
const busy = ref(false)
const sent = ref(false)
const error = ref('')

const input = computed<OneTimeShareInput | null>(() => {
  const ids = selected.value.filter(id => adults.value.some(a => a.id === id))
  if (!ids.length) return null
  const extras = { recipient_link_ids: ids, learner_words: words.value.trim() || null, help_style: style.value || null }
  if (key.value === 'drawing') {
    if (!drawingTitle.value.trim() || titleTooLong.value || !pixels.value.some(Boolean)) return null
    return { ...extras, item_kind: 'drawing', title: drawingTitle.value.trim(), summary: drawingSummary(pixels.value) }
  }
  const source = item.value
  if (!source) return null
  if (source.kind === 'activity' || source.kind === 'lesson') {
    if (!response.value) return null
    return { ...extras, item_kind: 'activity_response', source_id: source.id, title: source.title,
      summary: t('learn.notebook.' + response.value), help_style: null }
  }
  return { ...extras, item_kind: source.kind, source_id: source.id, title: source.title,
    summary: source.kind === 'note' ? source.body ?? '' : t('learn.notebook.score', { score: Math.round((source.score ?? 0) * 100) }) }
})

watch(key, () => { words.value = ''; style.value = ''; response.value = ''; selected.value = [] }, { flush: 'sync' })
watch(input, () => { reviewed.value = null; sent.value = false }, { flush: 'sync' })
async function load() {
  try {
    await refreshLinks()
    items.value = await notebook.work()
    if (items.value.some(i => i.kind === 'lesson' && i.id === props.lessonId)) key.value = 'lesson:' + props.lessonId
  } catch (e) { error.value = String(e) }
}
onMounted(load)

async function preview() {
  const snapshot = input.value
  if (!snapshot || busy.value) return
  busy.value = true
  error.value = ''
  try {
    const result = await previewOneTimeShare(snapshot)
    if (input.value === snapshot) reviewed.value = { input: snapshot, preview: result }
  } catch (e) { error.value = String(e) }
  finally { busy.value = false }
}
async function send() {
  if (!reviewed.value || busy.value) return
  busy.value = true
  error.value = ''
  try {
    await sendOneTimeShare(reviewed.value.input)
    selected.value = []
    reviewed.value = null
    words.value = ''
    sent.value = true
  } catch (e) {
    reviewed.value = null
    error.value = String(e)
  } finally { busy.value = false }
}
</script>

<template>
  <section class="space-y-3 rounded-xl border border-border p-4">
    <h2 class="text-lg font-semibold">{{ $t('learn.notebook.show') }}</h2>
    <fieldset :disabled="busy || !!reviewed" class="min-w-0 space-y-3">
      <label class="block">{{ $t('learn.notebook.chooseItem') }}
        <select v-model="key" data-source class="input block w-full">
          <option value="">{{ $t('learn.notebook.chooseItem') }}</option>
          <option value="drawing">{{ $t('learn.notebook.drawing') }}</option>
          <option v-for="source in items" :key="itemKey(source)" :value="itemKey(source)">
            {{ $t('learn.notebook.' + source.kind) }} · {{ source.title }}
            {{ source.kind === 'attempt' ? $t('learn.notebook.score', { score: Math.round((source.score ?? 0) * 100) }) : source.body?.slice(0, 60) }}
          </option>
        </select>
      </label>
      <template v-if="key === 'drawing'">
        <label class="block">{{ $t('learn.notebook.drawingTitle') }} <input v-model="drawingTitle" maxlength="120" class="input block w-full" /></label>
        <p v-if="titleTooLong" role="alert">{{ $t('learn.notebook.shorterTitle') }}</p>
        <div class="grid w-64 max-w-full grid-cols-6 gap-0.5">
          <button v-for="(on, i) in pixels" :key="i" type="button" class="aspect-square border border-border"
            :class="on ? 'bg-foreground' : 'bg-background'" :aria-pressed="on"
            :aria-label="$t('learn.notebook.cell', { row: Math.floor(i / gridSize) + 1, col: i % gridSize + 1 })" @click="pixels[i] = !on" />
        </div>
      </template>
      <template v-if="key">
        <fieldset v-if="activity">
          <legend>{{ $t('learn.notebook.response') }}</legend>
          <label v-for="choice in responses" :key="choice" class="block py-1">
            <input v-model="response" type="radio" :value="choice" /> {{ $t('learn.notebook.' + choice) }}
          </label>
        </fieldset>
        <label v-else class="block">{{ $t('learn.notebook.helpStyle') }}
          <select v-model="style" class="input block w-full">
            <option value="">{{ $t('learn.notebook.just_showing') }}</option>
            <option v-for="choice in styles" :key="choice" :value="choice">{{ $t('learn.notebook.' + choice) }}</option>
          </select>
        </label>
        <label class="block">{{ $t('learn.notebook.words') }} <textarea v-model="words" maxlength="1000" class="input block w-full" /></label>
        <fieldset>
          <legend>{{ $t('learn.notebook.recipients') }}</legend>
          <p v-if="!adults.length">{{ $t('learn.notebook.noAdults') }}</p>
          <label v-for="adult in adults" :key="adult.id" class="block break-words py-1">
            <input v-model="selected" type="checkbox" :value="adult.id" /> {{ adult.peer_display_name || adult.peer_did }}
          </label>
        </fieldset>
      </template>
    </fieldset>
    <AppButton v-if="!reviewed && key" data-preview :disabled="!input || busy" @click="preview">{{ $t('learn.notebook.preview') }}</AppButton>
    <div v-if="reviewed" data-reviewed class="space-y-3" aria-live="polite">
      <article v-for="adult in reviewed.preview.recipients" :key="adult.link_id" class="space-y-1 rounded-lg border border-border p-3">
        <h3 class="font-semibold">{{ adult.display_name }}</h3>
        <p>{{ reviewed.preview.title }}</p>
        <SharedDrawing v-if="reviewed.preview.item_kind === 'drawing'" :title="reviewed.preview.title" :summary="reviewed.preview.summary" />
        <p v-else class="whitespace-pre-wrap break-words">{{ reviewed.preview.summary }}</p>
        <p v-if="reviewed.preview.help_style">{{ $t('learn.notebook.' + reviewed.preview.help_style) }}</p>
        <p class="whitespace-pre-wrap break-words">{{ reviewed.preview.learner_words }}</p>
      </article>
      <div class="flex flex-wrap gap-2">
        <AppButton data-send :disabled="busy" @click="send">{{ $t('learn.notebook.send') }}</AppButton>
        <AppButton variant="outline" :disabled="busy" @click="reviewed = null">{{ $t('common.actions.cancel') }}</AppButton>
      </div>
    </div>
    <p v-if="error" role="alert">{{ error }}</p>
    <p v-if="sent" role="status">{{ $t('learn.notebook.queued') }}</p>
  </section>
</template>
