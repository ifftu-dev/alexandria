<script setup lang="ts">
// Saved: course notes and the questions kept for recall, each leading back to
// its lesson, then the notes and flashcards saved from chats.
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, EmptyState } from '@/components/ui'
import ChatSavedView from '@/components/chat/ChatSavedView.vue'
import HubList from './HubList.vue'
import HubRow from './HubRow.vue'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import { useCourseNotes } from '@/composables/useCourseNotes'
import { useLearnerNotebook } from '@/composables/useLearnerNotebook'
import { useWorkspaces } from '@/composables/useWorkspaces'
import type { CourseNote, SavedRecallQuestion } from '@/types'

/** The latest few of each; the notebook holds and searches them all. */
const LIMIT = 10
const NOTE_ICON = 'M6 3h12v18l-6-4-6 4z'
const QUESTION_ICON = 'M9 9a3 3 0 114 2.8c-.7.3-1 .9-1 1.7M12 17h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z'

const { t } = useI18n()
const courseNotes = useCourseNotes()
const notebook = useLearnerNotebook()
const { includesCourse } = useWorkspaces()
const chat = useChat()
const { restricted: chatRestricted } = useChatAvailability()

const notes = ref<CourseNote[]>([])
const questions = ref<SavedRecallQuestion[]>([])
const loading = ref(true)
const failed = ref(false)
const chatFailed = ref(false)

async function load() {
  failed.value = false
  try {
    [notes.value, questions.value] = await Promise.all([courseNotes.listAll(), notebook.questions()])
  } catch {
    failed.value = true
  } finally {
    loading.value = false
  }
}
onMounted(load)
watch(courseNotes.revision, load)

const shownNotes = computed(() => notes.value.filter((note) => includesCourse(note.course_id)).slice(0, LIMIT))
const shownQuestions = computed(() => questions.value.filter((q) => !q.course_id || includesCourse(q.course_id)).slice(0, LIMIT))
const showChat = computed(() => !chatRestricted.value && chat.savedArtifacts.value.length > 0)
const nothing = computed(() => !shownNotes.value.length && !shownQuestions.value.length && !showChat.value && !chatFailed.value)

function noteLink(note: CourseNote) {
  return {
    name: 'learn',
    params: { id: note.course_id },
    query: {
      ...note.element_id ? { element: note.element_id } : {},
      ...note.video_timestamp_seconds !== null ? { t: String(note.video_timestamp_seconds) } : {},
      ...note.anchor_subscreen ? { section: note.anchor_subscreen } : {},
    },
  }
}
function questionLink(question: SavedRecallQuestion) {
  return question.course_id && question.element_id
    ? { name: 'learn', params: { id: question.course_id }, query: { element: question.element_id } }
    : { name: 'learner-notebook' }
}

// ChatSavedView reads the list itself once shown; this decides whether to show it.
async function loadChat() {
  chatFailed.value = false
  if (chatRestricted.value) return
  try {
    await chat.refreshSaved()
  } catch {
    chatFailed.value = true
  }
}
onMounted(loadChat)
</script>

<template>
  <div class="mx-auto max-w-3xl space-y-6">
    <div v-if="loading" class="space-y-3" aria-busy="true">
      <div v-for="i in 3" :key="i" class="h-14 animate-pulse rounded-xl bg-muted" />
    </div>
    <div v-else-if="failed" role="alert" class="py-10 text-center">
      <p class="mb-3 text-sm text-muted-foreground">{{ t('common.pageLoadFailed') }}</p>
      <AppButton variant="outline" @click="load">{{ t('common.actions.retry') }}</AppButton>
    </div>
    <template v-else>
      <EmptyState v-if="nothing" illustration="inbox" data-testid="saved-empty" :title="t('nav.learn.savedEmptyTitle')" :description="t('nav.learn.savedEmptyBody')" />
      <HubList v-if="shownNotes.length" :title="t('nav.learn.notes')" data-testid="saved-notes">
        <HubRow
          v-for="note in shownNotes"
          :key="note.id"
          :to="noteLink(note)"
          :icon="NOTE_ICON"
          :title="note.title || note.body.split('\n')[0]!.slice(0, 120)"
          :detail="[note.course_title, note.element_title].filter(Boolean).join(' · ')"
        />
      </HubList>
      <HubList v-if="shownQuestions.length" :title="t('learn.notebook.recall')" data-testid="saved-questions">
        <HubRow
          v-for="question in shownQuestions"
          :key="question.id"
          :to="questionLink(question)"
          :icon="QUESTION_ICON"
          :title="question.question_text"
          :detail="question.lesson_title"
        />
      </HubList>
      <HubList>
        <HubRow to="/learning/notebook" :title="t('learn.notebook.title')" :detail="t('learn.notebook.subtitle')" :icon="NOTE_ICON" data-testid="saved-notebook" />
      </HubList>
    </template>
    <div v-if="chatFailed && !failed" role="alert" class="flex flex-wrap items-center justify-between gap-3 text-sm text-muted-foreground">
      <span>{{ t('common.pageLoadFailed') }}</span>
      <AppButton variant="outline" size="sm" class="min-h-11" @click="loadChat">{{ t('common.actions.retry') }}</AppButton>
    </div>
    <section v-if="showChat" class="space-y-2" aria-labelledby="saved-chat-heading" data-testid="saved-chat">
      <h2 id="saved-chat-heading" class="text-base font-semibold text-foreground">{{ t('nav.learn.fromChats') }}</h2>
      <div class="card"><ChatSavedView /></div>
    </section>
  </div>
</template>
