<script setup lang="ts">
import { ref, onMounted, onUnmounted, computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listen } from '@tauri-apps/api/event'
import type { UnlistenFn } from '@tauri-apps/api/event'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles } from '@/composables/useProfiles'
import { AppButton, StatusBadge, EmptyState, ProvenanceBadge } from '@/components/ui'
import EnrollPluginDialog, {
  type RequiredPlugin,
  type PluginProgress,
} from '@/components/course/EnrollPluginDialog.vue'
import LeaveCourseDialog from '@/components/course/LeaveCourseDialog.vue'
import { useNetwork } from '@/composables/useNetwork'
import { useCourseDownloads } from '@/composables/useCourseDownloads'
import { parseDownloadError } from '@/utils/pluginDownload'
import type { Course, Chapter, Element, Enrollment } from '@/types'

const { t } = useI18n()
const { invoke } = useLocalApi()
const route = useRoute()
const router = useRouter()
const { stakeAddress } = useProfiles()
const { metered, refresh: refreshNetwork } = useNetwork()
const { deferUntilWifi } = useCourseDownloads()

const course = ref<Course | null>(null)
usePhoneTopBar(() => ({
  title: course.value && course.value.id === route.params.id ? course.value.title : t('courses.index.title'),
}))
const chapters = ref<Chapter[]>([])
const elements = ref<Record<string, Element[]>>({})
const enrollment = ref<Enrollment | null>(null)
const loading = ref(true)
const enrolling = ref(false)
const enrollmentError = ref('')
const needsDocument = computed(() => !!course.value && !course.value.content_cid)
const ownDraft = computed(() => course.value?.status === 'draft' && course.value.author_address === stakeAddress.value)

const totalElements = computed(() => {
  let count = 0
  for (const elems of Object.values(elements.value)) {
    count += elems.length
  }
  return count
})

const elementTypeCounts = computed(() => {
  const counts: Record<string, number> = {}
  for (const elems of Object.values(elements.value)) {
    for (const el of elems) {
      counts[el.element_type] = (counts[el.element_type] || 0) + 1
    }
  }
  return counts
})

onMounted(async () => {
  const courseId = route.params.id as string
  try {
    const c = await invoke<Course | null>('get_course', { courseId })
    // Tutorials have no meaningful detail/enroll step — clicking one should
    // start playing immediately. The player's explicit Back to course action
    // opens the overview so the learner can leave the full-screen task.
    if (c?.kind === 'tutorial' && route.query.overview !== '1') {
      router.replace(`/learn/${courseId}`)
      return
    }
    const [chs, enrollments] = await Promise.all([
      invoke<Chapter[]>('list_chapters', { courseId }).catch(() => []),
      invoke<Enrollment[]>('list_enrollments').catch(() => []),
    ])
    course.value = c
    chapters.value = chs
    // An active run wins over an earlier completed or left one.
    const forCourse = enrollments.filter(e => e.course_id === courseId)
    enrollment.value = forCourse.find(e => e.status === 'active') ?? forCourse[0] ?? null

    // Load elements for each chapter
    for (const ch of chs) {
      elements.value[ch.id] = await invoke<Element[]>('list_elements', { chapterId: ch.id }).catch(() => [])
    }
  } catch (e) {
    console.error('Failed to load course:', e)
  } finally {
    loading.value = false
  }
})

// --- Enrollment pre-flight: install course-required plugins first ---
const pluginDialogOpen = ref(false)
const requiredPlugins = ref<RequiredPlugin[]>([])
const installing = ref(false)
const installProgress = ref<Record<string, PluginProgress>>({})
const installError = ref<string | null>(null)
let unlistenProgress: UnlistenFn | null = null

/** A first enrolment, or starting a finished run again. */
async function startRun(): Promise<Enrollment> {
  if (!course.value) throw new Error('no course')
  const previous = enrollment.value
  if (previous && previous.status !== 'active') {
    return invoke<Enrollment>('restart_course', { enrollmentId: previous.id })
  }
  return invoke<Enrollment>('enroll', { courseId: course.value.id })
}

async function enroll() {
  if (!course.value) return
  enrolling.value = true
  enrollmentError.value = ''
  try {
    if (needsDocument.value && ownDraft.value) {
      await invoke('prepare_local_course', { courseId: course.value.id })
      course.value = await invoke<Course>('get_course', { courseId: course.value.id })
    }
    const plugins = await invoke<RequiredPlugin[]>('course_required_plugins', {
      courseId: course.value.id,
    })

    // No plugins, or all already installed → enroll directly, no dialog.
    if (plugins.length === 0 || plugins.every(p => p.installed)) {
      enrollment.value = await startRun()
      return
    }

    // Otherwise show the pre-flight dialog: what downloads, and on mobile
    // data whether it waits for Wi-Fi.
    await refreshNetwork()
    requiredPlugins.value = plugins
    installProgress.value = {}
    installError.value = null
    pluginDialogOpen.value = true
  } catch (e) {
    enrollmentError.value = String(e)
    console.error('Failed to enroll:', e)
  } finally {
    enrolling.value = false
  }
}

async function confirmEnrollWithPlugins() {
  if (!course.value || installing.value) return
  installing.value = true
  installError.value = null

  unlistenProgress = await listen<{ plugin_id: string } & PluginProgress>(
    'plugin-install-progress',
    (event) => {
      const { plugin_id, step, index, total } = event.payload
      installProgress.value = {
        ...installProgress.value,
        [plugin_id]: { step, index, total },
      }
    },
  )

  try {
    try {
      await invoke('install_course_plugins', { courseId: course.value.id })
    } catch (e) {
      // Enrolment never waits on a download: offline or short of space, each
      // activity says so and downloads once it can.
      if (!parseDownloadError(e)) throw e
    }
    enrollment.value = await startRun()
    pluginDialogOpen.value = false
  } catch (e) {
    installError.value = String(e)
    console.error('Failed to install course plugins:', e)
  } finally {
    installing.value = false
    if (unlistenProgress) {
      unlistenProgress()
      unlistenProgress = null
    }
  }
}

/** "Enroll, download on Wi-Fi": enroll now, download once unmetered. */
async function enrollAndDownloadOnWifi() {
  if (!course.value || installing.value) return
  installing.value = true
  installError.value = null
  try {
    enrollment.value = await startRun()
    deferUntilWifi(course.value.id)
    pluginDialogOpen.value = false
  } catch (e) {
    installError.value = String(e)
  } finally {
    installing.value = false
  }
}

// --- Leaving a finished course frees the plugins only it used ---
const leaveDialogOpen = ref(false)
const leavePluginNames = ref<string[]>([])
const leaving = ref(false)
const leaveError = ref<string | null>(null)

async function askToLeave() {
  if (!course.value) return
  leaveError.value = null
  try {
    const plugins = await invoke<RequiredPlugin[]>('course_required_plugins', { courseId: course.value.id })
    leavePluginNames.value = plugins.map(p => p.name)
  } catch {
    leavePluginNames.value = []
  }
  leaveDialogOpen.value = true
}

async function confirmLeave() {
  if (!enrollment.value || leaving.value) return
  leaving.value = true
  leaveError.value = null
  try {
    enrollment.value = await invoke<Enrollment>('leave_course', { enrollmentId: enrollment.value.id })
    leaveDialogOpen.value = false
  } catch (e) {
    leaveError.value = String(e)
  } finally {
    leaving.value = false
  }
}

function cancelEnroll() {
  if (installing.value) return
  pluginDialogOpen.value = false
}

onUnmounted(() => {
  if (unlistenProgress) unlistenProgress()
})

function elementTypeIcon(elementType: string): string {
  switch (elementType) {
    case 'video': return 'M14.752 11.168l-3.197-2.132A1 1 0 0010 9.87v4.263a1 1 0 001.555.832l3.197-2.132a1 1 0 000-1.664z'
    case 'text': return 'M4 6h16M4 12h16M4 18h7'
    case 'pdf': return 'M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z'
    case 'downloadable': return 'M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-4l-4 4m0 0l-4-4m4 4V4'
    case 'quiz': case 'assessment': case 'objective_single_mcq': case 'objective_multi_mcq': case 'subjective_mcq':
      return 'M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z'
    case 'essay': return 'M11 5H6a2 2 0 00-2 2v11a2 2 0 002 2h11a2 2 0 002-2v-5m-1.414-9.414a2 2 0 112.828 2.828L11.828 15H9v-2.828l8.586-8.586z'
    case 'interactive': return 'M13 10V3L4 14h7v7l9-11h-7z'
    default: return 'M7 21h10a2 2 0 002-2V9.414a1 1 0 00-.293-.707l-5.414-5.414A1 1 0 0012.586 3H7a2 2 0 00-2 2v14a2 2 0 002 2z'
  }
}

function elementTypeLabel(elementType: string): string {
  switch (elementType) {
    case 'video': return t('courses.detail.elementTypes.video')
    case 'text': return t('courses.detail.elementTypes.text')
    case 'pdf': return t('courses.detail.elementTypes.pdf')
    case 'downloadable': return t('courses.detail.elementTypes.downloadable')
    case 'quiz': return t('courses.detail.elementTypes.quiz')
    case 'assessment': return t('courses.detail.elementTypes.assessment')
    case 'objective_single_mcq': return t('courses.detail.elementTypes.singleChoice')
    case 'objective_multi_mcq': return t('courses.detail.elementTypes.multipleChoice')
    case 'subjective_mcq': return t('courses.detail.elementTypes.subjective')
    case 'essay': return t('courses.detail.elementTypes.essay')
    case 'interactive': return t('courses.detail.elementTypes.interactive')
    case 'plugin': return t('instructor.elementTypes.plugin')
    default: return elementType
  }
}
</script>

<template>
  <div>
    <!-- Loading skeleton -->
    <div v-if="loading" class="animate-pulse space-y-6">
      <div class="flex items-start justify-between">
        <div class="space-y-2">
          <div class="flex gap-2">
            <div class="h-5 w-16 rounded-full bg-muted" />
            <div class="h-5 w-10 rounded bg-muted" />
          </div>
          <div class="h-7 w-80 rounded bg-muted" />
          <div class="h-4 w-96 rounded bg-muted" />
        </div>
        <div class="h-10 w-28 rounded-lg bg-muted" />
      </div>
      <div class="card p-5 space-y-3">
        <div class="h-5 w-24 rounded bg-muted" />
        <div v-for="i in 3" :key="i" class="h-16 rounded-lg bg-muted/30" />
      </div>
    </div>

    <EmptyState
      v-else-if="!course"
      :title="t('courses.detail.notFoundTitle')"
      :description="t('courses.detail.notFoundBody')"
    />

    <div v-else class="max-w-4xl">
      <!-- Header -->
      <div class="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between sm:gap-6 mb-8">
        <div class="min-w-0">
          <div class="flex items-center gap-2 mb-2">
            <StatusBadge :status="course.status" />
            <span class="text-xs text-muted-foreground">v{{ course.version }}</span>
            <ProvenanceBadge :provenance="course.provenance" />
          </div>
          <h1 class="text-2xl font-bold tracking-tight">{{ course.title }}</h1>
          <p v-if="course.description" class="text-sm text-muted-foreground mt-2 max-w-2xl">
            {{ course.description }}
          </p>

          <!-- Stats pills -->
          <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5 mt-4">
            <span class="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
              <svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M19 11H5m14 0a2 2 0 012 2v6a2 2 0 01-2 2H5a2 2 0 01-2-2v-6a2 2 0 012-2m14 0V9a2 2 0 00-2-2M5 11V9a2 2 0 012-2m0 0V5a2 2 0 012-2h6a2 2 0 012 2v2M7 7h10" />
              </svg>
              {{ $t('courses.detail.chaptersCount', { count: chapters.length }, chapters.length) }}
            </span>
            <span class="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
              <svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z" />
              </svg>
              {{ $t('courses.detail.lessonsCount', { count: totalElements }, totalElements) }}
            </span>
            <span v-if="course.tags?.length" class="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
              <svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M7 7h.01M7 3h5c.512 0 1.024.195 1.414.586l7 7a2 2 0 010 2.828l-7 7a2 2 0 01-2.828 0l-7-7A1.994 1.994 0 013 12V7a4 4 0 014-4z" />
              </svg>
              {{ $t('courses.detail.tagsCount', { count: course.tags.length }, course.tags.length) }}
            </span>
          </div>
        </div>

        <div class="shrink-0 flex flex-col gap-2 w-full sm:w-auto">
          <AppButton
            v-if="!enrollment"
            :loading="enrolling"
            :disabled="needsDocument && !ownDraft"
            variant="primary"
            class="w-full sm:w-auto"
            @click="enroll"
          >
            <svg class="w-4 h-4 shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
              <path stroke-linecap="round" stroke-linejoin="round" d="M12 4v16m8-8H4" />
            </svg>
            {{ needsDocument && ownDraft ? $t('courses.detail.prepareAndEnroll') : $t('courses.detail.enroll') }}
          </AppButton>
          <AppButton
            v-else-if="enrollment.status === 'active'"
            variant="primary"
            class="w-full sm:w-auto"
            @click="router.push(`/learn/${course.id}`)"
          >
            <svg class="w-4 h-4 shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
              <path stroke-linecap="round" stroke-linejoin="round" d="M14.752 11.168l-3.197-2.132A1 1 0 0010 9.87v4.263a1 1 0 001.555.832l3.197-2.132a1 1 0 000-1.664z" />
            </svg>
            {{ $t('courses.detail.continueLearning') }}
          </AppButton>
          <template v-else>
            <div class="flex justify-end">
              <span
                class="badge"
                :class="enrollment.status === 'completed' ? 'badge-success' : 'badge-secondary'"
                data-testid="enrollment-status"
              >
                {{ enrollment.status === 'completed' ? $t('courses.leave.statusCompleted') : $t('courses.leave.statusLeft') }}
              </span>
            </div>
            <AppButton
              :loading="enrolling"
              variant="primary"
              class="w-full sm:w-auto"
              data-testid="restart-course"
              @click="enroll"
            >
              <svg class="w-4 h-4 shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15" />
              </svg>
              {{ $t('courses.leave.restart') }}
            </AppButton>
            <AppButton
              v-if="enrollment.status === 'completed'"
              variant="ghost"
              size="sm"
              data-testid="leave-course"
              @click="askToLeave"
            >
              {{ $t('courses.leave.leaveCourse') }}
            </AppButton>
          </template>
          <AppButton
            variant="ghost"
            size="sm"
            @click="router.push({ name: 'composer', params: { id: course.id } })"
          >
            {{ $t('courses.detail.editCourse') }}
          </AppButton>
        </div>
      </div>

      <p v-if="enrollmentError" role="alert" class="mb-4 text-sm text-error">{{ enrollmentError }}</p>
      <p v-if="needsDocument" class="mb-4 text-sm text-muted-foreground">{{ ownDraft ? $t('courses.detail.localPreparationNote') : $t('courses.detail.awaitingPublication') }}</p>

      <!-- Tags -->
      <div v-if="course.tags?.length" class="flex flex-wrap gap-2 mb-6">
        <span
          v-for="tag in course.tags"
          :key="tag"
          class="badge badge-secondary"
        >
          {{ tag }}
        </span>
      </div>

      <!-- Element type breakdown -->
      <div v-if="Object.keys(elementTypeCounts).length > 0" class="flex flex-wrap gap-2 mb-6">
        <span
          v-for="(count, type) in elementTypeCounts"
          :key="type"
          class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-muted/50 text-xs text-muted-foreground"
        >
          <svg class="w-3 h-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" :d="elementTypeIcon(type as string)" />
          </svg>
          {{ elementTypeLabel(type as string) }}
          <span class="font-medium tabular-nums text-foreground">{{ count }}</span>
        </span>
      </div>

      <!-- Chapters with elements -->
      <div v-if="chapters.length > 0" class="space-y-4 mb-8">
        <h2 class="text-base font-semibold">{{ $t('courses.detail.courseContent') }}</h2>
        <div
          v-for="(chapter, index) in chapters"
          :key="chapter.id"
          class="card overflow-hidden"
        >
          <!-- Chapter header -->
          <div class="flex items-center gap-3 px-5 py-4 bg-muted/20">
            <span class="flex h-7 w-7 items-center justify-center rounded-full bg-primary/10 text-xs font-semibold text-primary">
              {{ index + 1 }}
            </span>
            <div class="min-w-0">
              <h3 class="text-sm font-semibold truncate">{{ chapter.title }}</h3>
              <p v-if="chapter.description" class="text-xs text-muted-foreground truncate">
                {{ chapter.description }}
              </p>
            </div>
            <span v-if="elements[chapter.id]?.length" class="ms-auto text-xs text-muted-foreground shrink-0">
              {{ $t('courses.detail.lessonsCount', { count: elements[chapter.id]?.length ?? 0 }, elements[chapter.id]?.length ?? 0) }}
            </span>
          </div>

          <!-- Elements list -->
          <div v-if="elements[chapter.id]?.length" class="divide-y divide-border/50">
            <div
              v-for="el in elements[chapter.id]"
              :key="el.id"
              class="flex items-center gap-3 px-5 py-3"
            >
              <span class="flex h-6 w-6 items-center justify-center rounded bg-muted shrink-0">
                <svg class="w-3.5 h-3.5 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" :d="elementTypeIcon(el.element_type)" />
                </svg>
              </span>
              <span class="text-sm truncate">{{ el.title }}</span>
              <span class="ms-auto badge badge-secondary text-[10px]">
                {{ elementTypeLabel(el.element_type) }}
              </span>
            </div>
          </div>
          <div v-else class="px-5 py-3 text-xs text-muted-foreground italic">
            {{ $t('courses.detail.noLessons') }}
          </div>
        </div>
      </div>

      <!-- Details card -->
      <div class="card p-5">
        <h2 class="text-base font-semibold mb-4">{{ $t('courses.detail.details') }}</h2>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div>
            <div class="text-xs text-muted-foreground mb-0.5">{{ $t('courses.detail.author') }}</div>
            <div class="text-sm text-foreground">
              <span v-if="course.author_name" class="font-medium">{{ course.author_name }}</span>
              <span v-else class="font-mono break-all">{{ course.author_address || $t('courses.detail.unknown') }}</span>
            </div>
            <div v-if="course.author_name && course.author_address" class="text-xs font-mono text-muted-foreground mt-0.5 break-all">
              {{ course.author_address }}
            </div>
          </div>
          <div v-if="course.skill_ids?.length">
            <div class="text-xs text-muted-foreground mb-0.5">{{ $t('courses.detail.linkedSkills') }}</div>
            <div class="text-sm text-foreground">
              {{ $t('courses.detail.skillsCount', { count: course.skill_ids.length }, course.skill_ids.length) }}
            </div>
          </div>
          <div>
            <div class="text-xs text-muted-foreground mb-0.5">{{ $t('courses.detail.created') }}</div>
            <div class="text-sm text-foreground">
              {{ new Date(course.created_at).toLocaleDateString() }}
            </div>
          </div>
          <div v-if="course.content_cid" class="sm:col-span-2">
            <details>
              <summary class="cursor-pointer text-xs text-muted-foreground">{{ $t('common.advanced.toggle') }}</summary>
              <div class="mt-2 text-xs text-muted-foreground mb-0.5">{{ $t('courses.detail.contentId') }}</div>
              <div class="text-sm font-mono text-foreground break-all">
                {{ course.content_cid }}
              </div>
            </details>
          </div>
        </div>
      </div>
    </div>

    <LeaveCourseDialog
      :open="leaveDialogOpen"
      :course-title="course?.title ?? ''"
      :plugin-names="leavePluginNames"
      :leaving="leaving"
      :error="leaveError"
      @leave="confirmLeave"
      @keep="leaveDialogOpen = false"
    />
    <EnrollPluginDialog
      :open="pluginDialogOpen"
      :plugins="requiredPlugins"
      :installing="installing"
      :progress="installProgress"
      :error="installError"
      :metered="metered"
      @continue="confirmEnrollWithPlugins"
      @defer="enrollAndDownloadOnWifi"
      @cancel="cancelEnroll"
    />
  </div>
</template>
