<script setup lang="ts">
// Asking for a draft: the author picks the draft kind (and question for a
// hint ladder) plus one of their own model connections, sees where the
// request goes and what leaves the device, then asks. A stored draft for the
// same input and model comes back without a second request.
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useStudio } from '@/composables/useStudio'
import { AppButton } from '@/components/ui'
import { draftDestination } from './destination'
import type { DraftKind, StudioDocument, StudioRun } from '@/types'

interface QuizQuestionChoice {
  id: string
  label: string
}

const props = defineProps<{
  courseId: string
  elementId: string
  kind?: DraftKind
  elementType?: string
  contentInline?: string | null
}>()
const emit = defineEmits<{ drafted: [draft: StudioDocument<StudioRun>]; close: [] }>()
const { t } = useI18n()
const { invoke } = useLocalApi()
const studio = useStudio()
const connectionId = ref('')
const selectedKind = ref<DraftKind>('summary')
const selectedItem = ref('')
const imageDraft = computed(() => props.kind === 'image_description')
const images = ref<{ index: number; alt: string }[]>([])
const loadedImages = ref(false)
const imageIndex = ref<number | null>(null)
const selected = computed(() => images.value.find(image => image.index === imageIndex.value))
const busy = ref(false)
const error = ref('')

const availableKinds = computed<DraftKind[]>(() => {
  if (props.kind) return [props.kind]
  if (props.elementType === 'quiz') return ['hint_ladder']
  if (props.elementType === 'text') return ['summary', 'quiz', 'flashcards', 'activity_plan']
  return []
})

const quizQuestions = computed<QuizQuestionChoice[]>(() => {
  if (props.elementType !== 'quiz' || !props.contentInline) return []
  try {
    const parsed = JSON.parse(props.contentInline) as { questions?: unknown[] }
    if (!Array.isArray(parsed?.questions)) return []
    const items: QuizQuestionChoice[] = []
    for (const [index, raw] of parsed.questions.entries()) {
      if (!raw || typeof raw !== 'object') continue
      const record = raw as Record<string, unknown>
      const id = typeof record.id === 'string' ? record.id : ''
      const text = typeof record.question === 'string'
        ? record.question.trim()
        : typeof record.prompt === 'string'
          ? record.prompt.trim()
          : ''
      if (!id) continue
      items.push({ id, label: text ? `${index + 1}. ${text}` : t('instructor.studio.drafts.questionNumber', { number: index + 1 }) })
    }
    return items
  } catch {
    return []
  }
})

watch(availableKinds, (kinds) => {
  if (!kinds.includes(selectedKind.value)) selectedKind.value = kinds[0] ?? 'summary'
}, { immediate: true })

watch(quizQuestions, (questions) => {
  if (!questions.some(q => q.id === selectedItem.value)) selectedItem.value = questions[0]?.id ?? ''
}, { immediate: true })

const usable = computed(() => studio.connections.value.filter(item => item.value.enabled && item.value.capability === 'text'))
const chosen = computed(() => usable.value.find(item => item.id === connectionId.value)?.value ?? null)
watch(usable, (list) => { if (!list.some(item => item.id === connectionId.value)) connectionId.value = list[0]?.id ?? '' }, { immediate: true })
onMounted(async () => {
  try {
    if (imageDraft.value) {
      images.value = await invoke('studio_list_lesson_images', { courseId: props.courseId, elementId: props.elementId })
      loadedImages.value = true
    }
    await studio.refresh()
  } catch (e) { error.value = String(e) }
})

const needsQuestion = computed(() => selectedKind.value === 'hint_ladder')
const canAsk = computed(() => Boolean(chosen.value) && (!imageDraft.value || Boolean(chosen.value?.supports_images && selected.value)) && (!needsQuestion.value || Boolean(selectedItem.value)))

async function ask() {
  if (busy.value || !canAsk.value) return
  busy.value = true; error.value = ''
  try {
    const args: Record<string, unknown> = {
      courseId: props.courseId,
      elementId: props.elementId,
      kind: selectedKind.value,
      connectionId: connectionId.value,
    }
    if (imageDraft.value) args.imageIndex = imageIndex.value
    if (needsQuestion.value) args.item = selectedItem.value
    let draft = selectedKind.value === 'activity_plan'
      ? await invoke<StudioDocument<StudioRun>>('studio_plan_assessment', { courseId: props.courseId, elementId: props.elementId, connectionId: connectionId.value })
      : await invoke<StudioDocument<StudioRun>>('studio_prepare_draft', args)
    if (!imageDraft.value && draft.value.status === 'prepared') {
      draft = await invoke<StudioDocument<StudioRun>>('studio_send_draft', { runId: draft.id, revision: draft.revision })
    }
    emit('drafted', draft)
  } catch (e) { error.value = String(e) } finally { busy.value = false }
}
</script>

<template>
  <form class="space-y-4 rounded-xl border border-border p-4 sm:p-5" data-draft-setup @submit.prevent="ask">
    <header>
      <h2 class="font-semibold">{{ t(imageDraft ? 'instructor.studio.drafts.draftImage' : `instructor.studio.drafts.setupTitles.${selectedKind}`) }}</h2>
      <p v-if="!imageDraft" class="mt-1 text-sm text-muted-foreground">{{ t(`instructor.studio.drafts.setupHelps.${selectedKind}`) }}</p>
    </header>
    <p v-if="!usable.length" class="text-sm text-muted-foreground">{{ t('instructor.studio.drafts.noConnections') }}</p>
    <template v-else>
      <label v-if="availableKinds.length > 1" class="block text-sm">
        <span class="mb-2 block">{{ t('instructor.studio.drafts.draftType') }}</span>
        <select v-model="selectedKind" class="w-full rounded-lg border border-border bg-background p-2" data-draft-kind>
          <option v-for="kind in availableKinds" :key="kind" :value="kind">
            {{ t(`instructor.studio.drafts.kinds.${kind}`) }}
          </option>
        </select>
      </label>
      <template v-if="needsQuestion">
        <p v-if="!quizQuestions.length" class="text-sm text-muted-foreground">
          {{ t('instructor.studio.drafts.noQuestionsForHints') }}
        </p>
        <label v-else class="block text-sm">
          <span class="mb-2 block">{{ t('instructor.studio.drafts.question') }}</span>
          <select v-model="selectedItem" required class="w-full rounded-lg border border-border bg-background p-2" data-draft-item>
            <option v-for="q in quizQuestions" :key="q.id" :value="q.id">{{ q.label }}</option>
          </select>
        </label>
      </template>
      <label class="block text-sm">
        <span class="mb-2 block">{{ t('instructor.studio.drafts.connection') }}</span>
        <select v-model="connectionId" required class="w-full rounded-lg border border-border bg-background p-2" data-draft-connection>
          <option v-for="item in usable" :key="item.id" :value="item.id">{{ item.value.name }}</option>
        </select>
      </label>
      <template v-if="imageDraft">
        <p v-if="loadedImages && !images.length" role="status" class="text-sm">{{ t('instructor.studio.drafts.embeddedOnly') }}</p>
        <label v-else class="block text-sm">{{ t('instructor.studio.drafts.lessonImage') }}
          <select v-model="imageIndex" required class="mt-2 w-full rounded-lg border border-border bg-background p-2">
            <option disabled :value="null">—</option>
            <option v-for="image in images" :key="image.index" :value="image.index">{{ t('instructor.studio.drafts.imageNumber', { n: image.index + 1 }) }} {{ image.alt }}</option>
          </select>
        </label>
        <p v-if="chosen && !chosen.supports_images" role="status" class="text-sm">{{ t('instructor.studio.drafts.noImages') }}</p>
      </template>
      <p v-if="chosen" class="rounded-lg bg-primary/5 p-3 text-sm" data-draft-destination>{{ draftDestination(chosen, t, selectedKind) }}</p>
    </template>
    <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
    <div class="flex flex-wrap gap-2">
      <AppButton type="submit" :loading="busy" :disabled="!canAsk">{{ t(imageDraft ? 'instructor.studio.drafts.preview' : 'instructor.studio.drafts.ask') }}</AppButton>
      <AppButton type="button" variant="ghost" @click="emit('close')">{{ t('common.actions.cancel') }}</AppButton>
    </div>
  </form>
</template>
