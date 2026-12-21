<script setup lang="ts">
import StudyPlannerPanel from '@/components/learn/StudyPlannerPanel.vue'
import RevisionDeckPanel from '@/components/learn/RevisionDeckPanel.vue'
import LearningAnalyticsPanel from '@/components/learn/LearningAnalyticsPanel.vue'
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import LearnerPlanner from '@/components/guardian/LearnerPlanner.vue'
import NotebookTransparency from '@/components/guardian/NotebookTransparency.vue'
import NotebookShare from '@/components/guardian/NotebookShare.vue'
import AppButton from '@/components/ui/AppButton.vue'
import AppInput from '@/components/ui/AppInput.vue'
import AppTextarea from '@/components/ui/AppTextarea.vue'
import ConfirmDialog from '@/components/ui/ConfirmDialog.vue'
import { useLearnerNotebook } from '@/composables/useLearnerNotebook'
import { useLearningInsights } from '@/composables/useLearningInsights'
import { useCourseNotes } from '@/composables/useCourseNotes'
import { useGuardian } from '@/composables/useGuardian'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import type { CourseNote, SavedRecallQuestion } from '@/types'

type FilterTab = 'all' | 'video_timestamp' | 'subscreen' | 'recall'

const { t } = useI18n()
const route = useRoute()
const notebook = useLearnerNotebook()
const insights = useLearningInsights()
const courseNotes = useCourseNotes()
const { guardians, loaded: guardiansLoaded, refreshLinks } = useGuardian()
const { isMinor } = useAccountStatus()
const chat = useChat()
const { restricted: chatRestricted } = useChatAvailability()

const notes = ref<CourseNote[]>([])
const questions = ref<SavedRecallQuestion[]>([])
const draft = ref('')
const busy = ref(false)
const error = ref('')

// Filters & search
const activeTab = ref<FilterTab>('all')
const searchQuery = ref('')
const selectedCourseFilter = ref<string>('')

// Quick note composer (when opened with ?course=... or creating a note on an existing course)
const newNoteOpen = ref(false)
const newNoteTitle = ref('')
const newNoteBody = ref('')
const newNoteCourseId = ref('')
const noteSaving = ref(false)

// Inline edit / delete
const editingId = ref<string | null>(null)
const editTitle = ref('')
const editBody = ref('')
const deletingId = ref<string | null>(null)

const course = computed(() => (typeof route.query.course === 'string' ? route.query.course : ''))
const element = computed(() => (typeof route.query.element === 'string' ? route.query.element : ''))

// Children & profiles with linked guardians get the guardian sharing,
// transparency, and family planner layer right inside this same notebook.
const showGuardianLayer = computed(() => isMinor.value || guardians.value.length > 0)

function formatTimestamp(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return '0:00'
  const total = Math.floor(seconds)
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  return h > 0
    ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
    : `${m}:${String(s).padStart(2, '0')}`
}

const courseOptions = computed(() => {
  const seen = new Map<string, string>()
  for (const n of notes.value) {
    if (!seen.has(n.course_id)) {
      seen.set(n.course_id, n.course_title || n.course_id)
    }
  }
  return Array.from(seen.entries()).map(([id, title]) => ({ id, title }))
})

const filteredNotes = computed(() => {
  const q = searchQuery.value.trim().toLowerCase()
  return notes.value.filter((n) => {
    if (selectedCourseFilter.value && n.course_id !== selectedCourseFilter.value) return false
    if (activeTab.value === 'video_timestamp' && n.video_timestamp_seconds == null) return false
    if (activeTab.value === 'subscreen' && !n.anchor_subscreen) return false
    if (q) {
      const hay = `${n.title ?? ''} ${n.body} ${n.course_title ?? ''} ${n.element_title ?? ''} ${n.anchor_label ?? ''}`.toLowerCase()
      if (!hay.includes(q)) return false
    }
    return true
  })
})

const videoNoteCount = computed(() => notes.value.filter((n) => n.video_timestamp_seconds != null).length)
const subscreenNoteCount = computed(() => notes.value.filter((n) => !!n.anchor_subscreen).length)

function noteLink(note: CourseNote) {
  const query: Record<string, string> = {}
  if (note.element_id) query.element = note.element_id
  if (note.video_timestamp_seconds != null) query.t = String(note.video_timestamp_seconds)
  if (note.anchor_subscreen) query.section = note.anchor_subscreen
  return { name: 'learn', params: { id: note.course_id }, query }
}

async function refresh(action?: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    await action?.()
    const [nextNotes, nextQuestions] = await Promise.all([
      courseNotes.listAll().catch(() => [] as CourseNote[]),
      notebook.questions().catch(() => [] as SavedRecallQuestion[]),
    ])
    notes.value = Array.isArray(nextNotes) ? nextNotes : []
    questions.value = Array.isArray(nextQuestions) ? nextQuestions : []
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}

async function save() {
  await refresh(async () => {
    await notebook.saveQuestion(course.value, element.value, draft.value)
    draft.value = ''
  })
}
async function reviewRecall(id: string, retire: boolean) {
  await refresh(() => notebook.reviewQuestion(id, retire))
}


async function createNote() {
  const targetCourse = newNoteCourseId.value || course.value || courseOptions.value[0]?.id || ''
  if (!targetCourse || !newNoteBody.value.trim() || noteSaving.value) return
  noteSaving.value = true
  error.value = ''
  try {
    await courseNotes.create({
      course_id: targetCourse,
      element_id: targetCourse === course.value && element.value ? element.value : null,
      title: newNoteTitle.value.trim() || null,
      body: newNoteBody.value.trim(),
    })
    newNoteTitle.value = ''
    newNoteBody.value = ''
    newNoteOpen.value = false
    notes.value = await courseNotes.listAll().catch(() => notes.value)
  } catch (e) {
    error.value = String(e)
  } finally {
    noteSaving.value = false
  }
}

function startEdit(note: CourseNote) {
  editingId.value = note.id
  editTitle.value = note.title ?? ''
  editBody.value = note.body
}

async function saveEdit() {
  if (!editingId.value || !editBody.value.trim()) return
  noteSaving.value = true
  error.value = ''
  try {
    await courseNotes.update(editingId.value, editTitle.value.trim() || null, editBody.value.trim())
    editingId.value = null
    notes.value = await courseNotes.listAll().catch(() => notes.value)
  } catch (e) {
    error.value = String(e)
  } finally {
    noteSaving.value = false
  }
}

async function confirmDelete() {
  const id = deletingId.value
  deletingId.value = null
  if (!id) return
  try {
    await courseNotes.remove(id)
    notes.value = await courseNotes.listAll().catch(() => notes.value)
  } catch (e) {
    error.value = String(e)
  }
}

watch(() => courseNotes.revision.value, () => {
  void courseNotes.listAll().then((list) => {
    notes.value = Array.isArray(list) ? list : []
  }).catch(() => {})
})

onMounted(() => {
  if (course.value) {
    selectedCourseFilter.value = course.value
    newNoteCourseId.value = course.value
  }
  if (!guardiansLoaded.value) void refreshLinks()
  void refresh()
  void insights.refresh()
})
</script>

<template>
  <main class="mx-auto max-w-4xl space-y-6 p-4 md:p-6">
    <!-- Header -->
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div>
        <h1 class="text-2xl font-bold text-foreground">{{ $t('learn.notebook.title') }}</h1>
        <p class="mt-1 text-sm text-muted-foreground">{{ $t('learn.notebook.subtitle') }}</p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <AppButton
          v-if="!chatRestricted && notes.length > 0"
          variant="outline"
          size="sm"
          data-testid="attach-notebook-chat"
          @click="void chat.attachNotebook(selectedCourseFilter || null)"
        >
          {{ selectedCourseFilter ? t('learn.notes.attachCourseToChat') : t('learn.notes.attachAllToChat') }}
        </AppButton>
        <AppButton
          v-if="course || courseOptions.length > 0"
          size="sm"
          @click="newNoteOpen = !newNoteOpen"
        >
          {{ newNoteOpen ? t('common.actions.cancel') : t('learn.notes.newNote') }}
        </AppButton>
      </div>
    </div>

    <!-- Quick Note Composer -->
    <form v-if="newNoteOpen" class="space-y-3 rounded-xl border border-border bg-card p-4 shadow-sm" @submit.prevent="createNote">
      <div v-if="courseOptions.length > 1 || (!course && courseOptions.length > 0)" class="flex items-center gap-2">
        <label class="text-xs font-medium text-muted-foreground">{{ t('learn.notes.courseLabel') }}</label>
        <select
          v-model="newNoteCourseId"
          class="rounded-md border border-border bg-background px-2.5 py-1.5 text-xs text-foreground"
        >
          <option v-if="course && !courseOptions.some(c => c.id === course)" :value="course">{{ t('learn.notes.currentCourse') }}</option>
          <option v-for="c in courseOptions" :key="c.id" :value="c.id">{{ c.title }}</option>
        </select>
      </div>
      <AppInput v-model="newNoteTitle" :placeholder="t('learn.notes.titlePlaceholder')" size="sm" />
      <AppTextarea v-model="newNoteBody" :placeholder="t('learn.notes.bodyPlaceholder')" :rows="3" />
      <div class="flex justify-end gap-2">
        <AppButton type="button" variant="ghost" size="sm" @click="newNoteOpen = false">{{ t('common.actions.cancel') }}</AppButton>
        <AppButton type="submit" size="sm" :loading="noteSaving" :disabled="!newNoteBody.trim()">{{ t('learn.notes.saveNote') }}</AppButton>
      </div>
    </form>

    <!-- Search & Filter Tabs -->
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <div class="flex flex-wrap items-center gap-1.5" role="tablist">
        <button
          v-for="tab in [
            { id: 'all' as const, label: t('learn.notebook.tabAll'), count: notes.length },
            { id: 'video_timestamp' as const, label: t('learn.notebook.tabVideo'), count: videoNoteCount },
            { id: 'subscreen' as const, label: t('learn.notebook.tabSections'), count: subscreenNoteCount },
            { id: 'recall' as const, label: t('learn.notebook.recall'), count: questions.length },
          ]"
          :key="tab.id"
          type="button"
          role="tab"
          :aria-selected="activeTab === tab.id"
          class="inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-medium transition-colors"
          :class="activeTab === tab.id ? 'bg-primary text-primary-foreground' : 'bg-muted/60 text-muted-foreground hover:bg-muted hover:text-foreground'"
          @click="activeTab = tab.id"
        >
          <span>{{ tab.label }}</span>
          <span v-if="tab.count > 0" class="rounded-full bg-black/15 px-1.5 py-0.5 text-[10px] leading-none">
            {{ tab.count }}
          </span>
        </button>
      </div>

      <div v-if="activeTab !== 'recall'" class="flex items-center gap-2">
        <select
          v-if="courseOptions.length > 0"
          v-model="selectedCourseFilter"
          class="rounded-lg border border-border bg-card px-2.5 py-1.5 text-xs text-foreground"
          :aria-label="t('learn.notebook.filterCourse')"
        >
          <option value="">{{ t('learn.notebook.allCourses') }}</option>
          <option v-for="c in courseOptions" :key="c.id" :value="c.id">{{ c.title }}</option>
        </select>
        <input
          v-model="searchQuery"
          type="search"
          :placeholder="t('learn.notebook.searchPlaceholder')"
          class="w-44 sm:w-56 rounded-lg border border-border bg-card px-3 py-1.5 text-xs text-foreground placeholder:text-muted-foreground focus:outline-none focus:ring-2 focus:ring-primary/40"
        >
      </div>
    </div>

    <!-- Notes Grid / Feed -->
    <section v-if="activeTab !== 'recall'" class="space-y-3">
      <div v-if="!filteredNotes.length && !busy" class="rounded-xl border border-dashed border-border bg-card/40 p-8 text-center">
        <p class="text-sm font-medium text-foreground">{{ t('learn.notes.emptyTitle') }}</p>
        <p class="mt-1 text-xs text-muted-foreground">{{ t('learn.notes.emptyBody') }}</p>
      </div>

      <article
        v-for="note in filteredNotes"
        :key="note.id"
        class="rounded-xl border border-border bg-card p-4 space-y-2.5 transition-colors hover:border-border/90"
      >
        <template v-if="editingId === note.id">
          <AppInput v-model="editTitle" :placeholder="t('learn.notes.titlePlaceholder')" size="sm" />
          <AppTextarea v-model="editBody" :rows="3" />
          <div class="flex justify-end gap-2">
            <AppButton size="xs" variant="ghost" @click="editingId = null">{{ t('common.actions.cancel') }}</AppButton>
            <AppButton size="xs" :loading="noteSaving" :disabled="!editBody.trim()" @click="saveEdit">{{ t('common.actions.save') }}</AppButton>
          </div>
        </template>

        <template v-else>
          <div class="flex flex-wrap items-start justify-between gap-2">
            <div class="min-w-0 flex-1">
              <h2 class="text-sm font-semibold text-foreground leading-snug">
                {{ note.title || t('learn.notes.untitled') }}
              </h2>
              <p class="mt-0.5 text-xs text-muted-foreground">
                <span>{{ note.course_title || note.course_id }}</span>
                <template v-if="note.element_title"> · <span>{{ note.element_title }}</span></template>
              </p>
            </div>

            <!-- 1-click anchor jump chip -->
            <router-link
              v-if="note.video_timestamp_seconds != null"
              :to="noteLink(note)"
              class="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2.5 py-1 font-mono text-[11px] font-semibold text-emerald-600 dark:text-emerald-400 hover:bg-emerald-500/25"
            >
              ▶ {{ formatTimestamp(note.video_timestamp_seconds) }}
              <span v-if="note.anchor_label" class="font-sans font-normal">· {{ note.anchor_label }}</span>
            </router-link>
            <router-link
              v-else-if="note.anchor_subscreen && note.anchor_label"
              :to="noteLink(note)"
              class="inline-flex items-center gap-1 rounded-full bg-primary/12 px-2.5 py-1 text-[11px] font-medium text-primary hover:bg-primary/20"
            >
              § {{ note.anchor_label }}
            </router-link>
            <router-link
              v-else-if="note.element_id"
              :to="noteLink(note)"
              class="inline-flex items-center gap-1 rounded-full bg-muted px-2.5 py-1 text-[11px] font-medium text-foreground hover:bg-muted/80"
            >
              {{ t('learn.notes.openLesson') }}
            </router-link>
          </div>

          <p class="whitespace-pre-wrap text-sm text-foreground/90 leading-relaxed">{{ note.body }}</p>

          <div class="flex flex-wrap items-center gap-3 pt-1 text-xs text-muted-foreground">
            <button
              v-if="!chatRestricted"
              type="button"
              class="font-medium text-primary hover:underline"
              @click="void chat.attachNote(note.id)"
            >
              {{ t('learn.notes.attachToChat') }}
            </button>
            <button type="button" class="hover:text-foreground" @click="startEdit(note)">
              {{ t('common.actions.edit') }}
            </button>
            <button type="button" class="hover:text-error" @click="deletingId = note.id">
              {{ t('learn.notes.delete') }}
            </button>
            <span v-if="note.origin === 'chat'" class="ms-auto text-[11px]">{{ t('learn.notes.fromChat') }}</span>
          </div>
        </template>
      </article>
    </section>

    <!-- Recall Questions (shown in All and Recall tabs) -->
    <section
      v-if="activeTab === 'all' || activeTab === 'recall'"
      class="space-y-3 rounded-xl border border-border bg-card/50 p-4"
    >
      <h2 class="text-base font-semibold text-foreground">{{ $t('learn.notebook.recall') }}</h2>
      <p class="text-xs text-muted-foreground">{{ $t('learn.notebook.local') }}</p>
      <form v-if="course && element" class="space-y-2" @submit.prevent="save">
        <label class="block text-xs font-medium text-foreground">{{ $t('learn.notebook.question') }}
          <textarea v-model="draft" maxlength="1000" required class="input mt-1 block w-full rounded-lg border border-border bg-background p-2 text-sm" />
        </label>
        <AppButton type="submit" size="sm" :disabled="busy || !draft.trim()">{{ $t('common.actions.save') }}</AppButton>
      </form>
      <p v-if="!questions.length && !busy" class="text-xs text-muted-foreground">{{ $t('learn.notebook.emptyRecall') }}</p>
      <p v-if="questions.length" class="text-xs text-muted-foreground">{{ $t('learn.notebook.recallAloud') }}</p>
      <article v-for="q in questions" :key="q.id" class="space-y-2 border-t border-border py-3">
        <p class="break-words font-medium text-foreground">{{ q.question_text }}</p>
        <router-link
          v-if="q.course_id && q.element_id"
          class="inline-block text-xs font-medium text-primary hover:underline"
          :to="{ name: 'learn', params: { id: q.course_id }, query: { element: q.element_id } }"
        >
          {{ q.lesson_title }}
        </router-link>
        <div class="flex flex-wrap gap-2">
          <AppButton variant="outline" size="xs" :disabled="busy" @click="refresh(() => notebook.reviewQuestion(q.id, false))">{{ $t('learn.notebook.keep') }}</AppButton>
          <AppButton variant="outline" size="xs" :disabled="busy" @click="refresh(() => notebook.reviewQuestion(q.id, true))">{{ $t('learn.notebook.retire') }}</AppButton>
        </div>
      </article>
      <p v-if="error" role="alert" class="text-xs text-error">{{ error }}</p>
    </section>
    <StudyPlannerPanel
      :snapshots="insights.snapshots.value"
      :loading="insights.loading.value"
      :error="insights.error.value"
      @retry="insights.refresh()"
    />
    <RevisionDeckPanel
      :questions="questions"
      :snapshots="insights.snapshots.value"
      :busy="busy"
      :error="insights.error.value"
      @review-recall="reviewRecall"
      @retry="insights.refresh()"
    />
    <LearningAnalyticsPanel
      :snapshots="insights.snapshots.value"
      :recall-count="questions.length"
      :loading="insights.loading.value"
      :error="insights.error.value"
      @retry="insights.refresh()"
    />
    <NotebookShare :lesson-id="element" />
    <NotebookTransparency />
    <LearnerPlanner />

    <!-- Supervised / Guardian Layer (only for children or profiles with linked guardians) -->
    <template v-if="showGuardianLayer">
      <NotebookShare :lesson-id="element" />
      <NotebookTransparency />
      <LearnerPlanner />
    </template>

    <ConfirmDialog
      :open="deletingId !== null"
      :title="t('learn.notes.deleteTitle')"
      :message="t('learn.notes.deleteBody')"
      :confirm-label="t('learn.notes.delete')"
      confirm-variant="danger"
      @confirm="confirmDelete"
      @cancel="deletingId = null"
    />
  </main>
</template>
