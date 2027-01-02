<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import AppButton from '@/components/ui/AppButton.vue'
import AppInput from '@/components/ui/AppInput.vue'
import AppTextarea from '@/components/ui/AppTextarea.vue'
import ConfirmDialog from '@/components/ui/ConfirmDialog.vue'
import { useCourseNotes } from '@/composables/useCourseNotes'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import type { CourseNote, CourseNoteAnchorKind } from '@/types'
import { vFormulaText } from '@/utils/formulas'

export interface SubscreenAnchorOption {
  slug: string
  label: string
}

const props = defineProps<{
  open: boolean
  courseId: string
  elementId: string | null
  elementTitle: string | null
  isVideo: boolean
  videoTimestamp: number | null
  videoDuration: number | null
  videoChapterTitle: string | null
  subscreenOptions: SubscreenAnchorOption[]
  notes: CourseNote[]
}>()

const emit = defineEmits<{
  close: []
  jump: [note: CourseNote]
}>()

const { t } = useI18n()
const router = useRouter()
const courseNotes = useCourseNotes()
const chat = useChat()
const { restricted: chatRestricted } = useChatAvailability()

const titleInput = ref('')
const bodyInput = ref('')
const saving = ref(false)
const saveError = ref<string | null>(null)
const anchorMode = ref<'auto' | 'element'>('auto')
const selectedSubscreen = ref<string>('')

const editingId = ref<string | null>(null)
const editTitle = ref('')
const editBody = ref('')
const deletingId = ref<string | null>(null)
const bodyRef = ref<HTMLElement | null>(null)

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

const hereNotes = computed(() =>
  props.notes.filter((n) => props.elementId && n.element_id === props.elementId),
)
const otherNotes = computed(() =>
  props.notes.filter((n) => !props.elementId || n.element_id !== props.elementId),
)

const activeAnchorPreview = computed(() => {
  if (props.isVideo && anchorMode.value === 'auto' && props.videoTimestamp != null) {
    const ts = formatTimestamp(props.videoTimestamp)
    return props.videoChapterTitle ? `${ts} · ${props.videoChapterTitle}` : ts
  }
  if (!props.isVideo && anchorMode.value === 'auto' && selectedSubscreen.value) {
    const opt = props.subscreenOptions.find((o) => o.slug === selectedSubscreen.value)
    if (opt) return `§ ${opt.label}`
  }
  return props.elementTitle || t('learn.notes.thisLesson')
})

watch(() => props.open, (isOpen) => {
  if (isOpen) {
    saveError.value = null
    anchorMode.value = 'auto'
    void nextTick(() => {
      const textarea = bodyRef.value?.querySelector('textarea')
      textarea?.focus()
    })
  }
})

watch(() => props.subscreenOptions, (opts) => {
  if (selectedSubscreen.value && !opts.some((o) => o.slug === selectedSubscreen.value)) {
    selectedSubscreen.value = ''
  }
})

async function createNote() {
  const body = bodyInput.value.trim()
  if (!body || saving.value) return
  saving.value = true
  saveError.value = null
  try {
    let anchorKind: CourseNoteAnchorKind = props.elementId ? 'element' : 'course'
    let anchorLabel: string | null = null
    let anchorSubscreen: string | null = null
    let videoTs: number | null = null

    if (props.isVideo && anchorMode.value === 'auto' && props.videoTimestamp != null) {
      anchorKind = 'video_timestamp'
      videoTs = Math.max(0, Math.floor(props.videoTimestamp))
      anchorLabel = props.videoChapterTitle ?? null
    } else if (!props.isVideo && anchorMode.value === 'auto' && selectedSubscreen.value) {
      const opt = props.subscreenOptions.find((o) => o.slug === selectedSubscreen.value)
      if (opt) {
        anchorKind = 'subscreen'
        anchorSubscreen = opt.slug
        anchorLabel = opt.label
      }
    }

    await courseNotes.create({
      course_id: props.courseId,
      element_id: props.elementId,
      title: titleInput.value.trim() || null,
      body,
      anchor_kind: anchorKind,
      anchor_label: anchorLabel,
      anchor_subscreen: anchorSubscreen,
      video_timestamp_seconds: videoTs,
      video_duration_seconds: videoTs != null ? props.videoDuration : null,
    })
    titleInput.value = ''
    bodyInput.value = ''
  } catch (e) {
    saveError.value = String(e)
  } finally {
    saving.value = false
  }
}

function startEdit(note: CourseNote) {
  editingId.value = note.id
  editTitle.value = note.title ?? ''
  editBody.value = note.body
}

async function saveEdit() {
  if (!editingId.value || !editBody.value.trim()) return
  saving.value = true
  saveError.value = null
  try {
    await courseNotes.update(editingId.value, editTitle.value.trim() || null, editBody.value.trim())
    editingId.value = null
  } catch (e) {
    saveError.value = String(e)
  } finally {
    saving.value = false
  }
}

async function confirmDelete() {
  const id = deletingId.value
  deletingId.value = null
  if (!id) return
  try {
    await courseNotes.remove(id)
  } catch (e) {
    saveError.value = String(e)
  }
}

function openFullNotebook() {
  emit('close')
  void router.push({
    name: 'learner-notebook',
    query: props.elementId ? { course: props.courseId, element: props.elementId } : { course: props.courseId },
  })
}
</script>

<template>
  <Teleport to="body">
    <Transition
      enter-active-class="transition-opacity duration-(--duration-fast) ease-out"
      enter-from-class="opacity-0"
      leave-active-class="transition-opacity duration-(--duration-fast) ease-in"
      leave-to-class="opacity-0"
    >
      <div
        v-if="open"
        class="fixed inset-0 z-[110] flex justify-end bg-black/45 backdrop-blur-[1px]"
        @click.self="emit('close')"
      >
        <aside
          class="flex h-full w-full max-w-md flex-col border-s border-border bg-card shadow-2xl"
          role="dialog"
          aria-modal="true"
          :aria-label="t('learn.notes.drawerTitle')"
        >
          <!-- Header -->
          <div class="flex items-center justify-between gap-2 border-b border-border px-4 py-3">
            <div class="min-w-0">
              <h2 class="text-sm font-semibold text-foreground">{{ t('learn.notes.drawerTitle') }}</h2>
              <p class="truncate text-xs text-muted-foreground">
                {{ t('learn.notes.courseCount', { count: notes.length }) }}
              </p>
            </div>
            <div class="flex items-center gap-1">
              <button
                v-if="!chatRestricted && notes.length > 0"
                type="button"
                class="rounded-md border border-border px-2 py-1 text-xs font-medium text-foreground transition-colors hover:bg-muted"
                :title="t('learn.notes.attachCourseToChat')"
                @click="void chat.attachNotebook(courseId); emit('close')"
              >
                {{ t('learn.notes.askAiCourse') }}
              </button>
              <button
                type="button"
                class="rounded-md px-2 py-1 text-xs font-medium text-primary hover:bg-primary/10"
                @click="openFullNotebook"
              >
                {{ t('learn.notes.openFullNotebook') }}
              </button>
              <button
                type="button"
                class="rounded-md p-1.5 text-muted-foreground hover:bg-muted hover:text-foreground"
                :aria-label="t('common.actions.close')"
                @click="emit('close')"
              >
                <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
                </svg>
              </button>
            </div>
          </div>

          <!-- Quick Capture Form -->
          <form class="space-y-2.5 border-b border-border bg-muted/20 p-4" @submit.prevent="createNote">
            <!-- Contextual Anchor Pill -->
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="inline-flex items-center gap-1.5 rounded-full bg-primary/12 px-2.5 py-0.5 text-[11px] font-medium text-primary">
                <span class="h-1.5 w-1.5 rounded-full bg-primary" />
                {{ activeAnchorPreview }}
              </span>

              <div v-if="isVideo && videoTimestamp != null" class="flex items-center gap-1 text-[11px]">
                <button
                  type="button"
                  class="rounded px-2 py-0.5 transition-colors"
                  :class="anchorMode === 'auto' ? 'bg-primary text-primary-foreground font-medium' : 'text-muted-foreground hover:bg-muted'"
                  @click="anchorMode = 'auto'"
                >
                  {{ formatTimestamp(videoTimestamp) }}
                </button>
                <button
                  type="button"
                  class="rounded px-2 py-0.5 transition-colors"
                  :class="anchorMode === 'element' ? 'bg-primary text-primary-foreground font-medium' : 'text-muted-foreground hover:bg-muted'"
                  @click="anchorMode = 'element'"
                >
                  {{ t('learn.notes.anchorWholeLesson') }}
                </button>
              </div>
              <select
                v-else-if="!isVideo && subscreenOptions.length > 0"
                v-model="selectedSubscreen"
                class="max-w-[12rem] rounded-md border border-border bg-background px-2 py-1 text-[11px] text-foreground"
                :aria-label="t('learn.notes.anchorSectionLabel')"
              >
                <option value="">{{ t('learn.notes.anchorWholeLesson') }}</option>
                <option v-for="opt in subscreenOptions" :key="opt.slug" :value="opt.slug">
                  § {{ opt.label }}
                </option>
              </select>
            </div>

            <AppInput
              v-model="titleInput"
              :placeholder="t('learn.notes.titlePlaceholder')"
              size="sm"
            />
            <div ref="bodyRef">
              <AppTextarea
                v-model="bodyInput"
                :placeholder="t('learn.notes.bodyPlaceholder')"
                :rows="3"
              />
            </div>

            <p v-if="saveError" role="alert" class="text-xs text-error">{{ saveError }}</p>

            <div class="flex items-center justify-end gap-2">
              <AppButton type="submit" size="sm" :loading="saving" :disabled="!bodyInput.trim()">
                {{ t('learn.notes.saveNote') }}
              </AppButton>
            </div>
          </form>

          <!-- Notes Feed -->
          <div class="flex-1 overflow-y-auto p-4 space-y-4">
            <div v-if="notes.length === 0" class="py-10 text-center">
              <p class="text-sm font-medium text-foreground">{{ t('learn.notes.emptyTitle') }}</p>
              <p class="mt-1 text-xs text-muted-foreground">{{ t('learn.notes.emptyBody') }}</p>
            </div>

            <template
              v-for="group in [
                { key: 'here', label: t('learn.notes.thisLesson'), list: hereNotes },
                { key: 'other', label: t('learn.notes.otherLessons'), list: otherNotes },
              ]"
              :key="group.key"
            >
              <section v-if="group.list.length > 0" class="space-y-2">
                <h3 class="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                  {{ group.label }} ({{ group.list.length }})
                </h3>

                <article
                  v-for="note in group.list"
                  :key="note.id"
                  class="rounded-xl border border-border bg-background/60 p-3 space-y-2"
                >
                  <template v-if="editingId === note.id">
                    <AppInput v-model="editTitle" :placeholder="t('learn.notes.titlePlaceholder')" size="sm" />
                    <AppTextarea v-model="editBody" :rows="3" />
                    <div class="flex justify-end gap-1.5">
                      <AppButton size="xs" variant="ghost" @click="editingId = null">{{ t('common.actions.cancel') }}</AppButton>
                      <AppButton size="xs" :loading="saving" :disabled="!editBody.trim()" @click="saveEdit">{{ t('common.actions.save') }}</AppButton>
                    </div>
                  </template>

                  <template v-else>
                    <div class="flex items-start justify-between gap-2">
                      <div class="min-w-0 flex-1">
                        <p class="text-xs font-semibold text-foreground leading-snug">
                          {{ note.title || t('learn.notes.untitled') }}
                        </p>
                        <div class="mt-1 flex flex-wrap items-center gap-1.5">
                          <button
                            v-if="note.video_timestamp_seconds != null"
                            type="button"
                            class="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2 py-0.5 font-mono text-[10px] font-semibold text-emerald-600 dark:text-emerald-400 hover:bg-emerald-500/25"
                            @click="emit('jump', note)"
                          >
                            ▶ {{ formatTimestamp(note.video_timestamp_seconds) }}
                            <span v-if="note.anchor_label" class="font-sans font-normal truncate max-w-[9rem]">· {{ note.anchor_label }}</span>
                          </button>
                          <button
                            v-else-if="note.anchor_subscreen && note.anchor_label"
                            type="button"
                            class="inline-flex items-center gap-1 rounded-full bg-primary/12 px-2 py-0.5 text-[10px] font-medium text-primary hover:bg-primary/20"
                            @click="emit('jump', note)"
                          >
                            § {{ note.anchor_label }}
                          </button>
                          <button
                            v-else-if="group.key === 'other' && note.element_title"
                            type="button"
                            class="inline-flex items-center gap-1 rounded-full bg-muted px-2 py-0.5 text-[10px] font-medium text-muted-foreground hover:text-foreground"
                            @click="emit('jump', note)"
                          >
                            {{ note.element_title }}
                          </button>
                        </div>
                      </div>
                    </div>

                    <p class="whitespace-pre-wrap text-xs text-foreground/90 leading-relaxed" v-formula-text="note.body" />

                    <div class="flex flex-wrap items-center gap-3 pt-1 text-[11px] text-muted-foreground">
                      <button
                        v-if="!chatRestricted"
                        type="button"
                        class="font-medium text-primary hover:underline"
                        @click="void chat.attachNote(note.id); emit('close')"
                      >
                        {{ t('learn.notes.attachToChat') }}
                      </button>
                      <button type="button" class="hover:text-foreground" @click="startEdit(note)">
                        {{ t('common.actions.edit') }}
                      </button>
                      <button type="button" class="hover:text-error" @click="deletingId = note.id">
                        {{ t('learn.notes.delete') }}
                      </button>
                    </div>
                  </template>
                </article>
              </section>
            </template>
          </div>

          <ConfirmDialog
            :open="deletingId !== null"
            :title="t('learn.notes.deleteTitle')"
            :message="t('learn.notes.deleteBody')"
            :confirm-label="t('learn.notes.delete')"
            confirm-variant="danger"
            @confirm="confirmDelete"
            @cancel="deletingId = null"
          />
        </aside>
      </div>
    </Transition>
  </Teleport>
</template>
