<script setup lang="ts">
import { ref, onMounted, onUnmounted, computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listen } from '@tauri-apps/api/event'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles } from '@/composables/useProfiles'
import { AppButton, StatusBadge, EmptyState, ProvenanceBadge } from '@/components/ui'
import CourseTeachingByline from '@/components/course/CourseTeachingByline.vue'
import { courseLead, personName } from '@/utils/byline'
import PresenceDot from '@/components/ui/PresenceDot.vue'
import { usePresence } from '@/composables/usePresence'
import { useSkillAtlas } from '@/composables/useSkillAtlas'
import EnrollPluginDialog, {
  type RequiredPlugin,
  type PluginProgress,
} from '@/components/course/EnrollPluginDialog.vue'
import CourseCopyingNote from '@/components/course/CourseCopyingNote.vue'
import CourseCreditsCard from '@/components/course/CourseCreditsCard.vue'
import { COMMAND_ICONS, named, provideCommands } from '@/composables/useCommands'
import { useQuickNote } from '@/composables/useQuickNote'
import LeaveCourseDialog from '@/components/course/LeaveCourseDialog.vue'
import { useNetwork } from '@/composables/useNetwork'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useCourseDownloads } from '@/composables/useCourseDownloads'
import { parseDownloadError } from '@/utils/pluginDownload'
import { sanitizeSvg } from '@/utils/sanitize'
import { bloomRank } from '@/utils/bloom'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import type {
  Course,
  CourseCopying,
  Chapter,
  Element,
  Enrollment,
  ElementProgress,
} from '@/types'

const { t } = useI18n()
const { presenceFor } = usePresence()
/** The lead first, then co-instructors, each with their online dot. */
const teachingTeam = computed(() => {
  if (!course.value) return []
  return [courseLead(course.value), ...(course.value.co_instructors ?? [])].map((person, i) => ({
    key: person.did ?? `${i}`,
    name: personName(person) ?? t('settings.presence.team.instructor'),
    lead: i === 0,
    dot: presenceFor(person.did, 'team'),
  }))
})
const { invoke } = useLocalApi()
const route = useRoute()
const router = useRouter()
const { stakeAddress } = useProfiles()
const { staffCourses } = useAccountStatus()
const { metered, refresh: refreshNetwork } = useNetwork()
const { deferUntilWifi, installCoursePlugins } = useCourseDownloads()

const course = ref<Course | null>(null)
usePhoneTopBar(() => ({
  title: course.value && course.value.id === route.params.id ? course.value.title : t('courses.index.title'),
}))
const chapters = ref<Chapter[]>([])
const elements = ref<Record<string, Element[]>>({})
const enrollment = ref<Enrollment | null>(null)
const progressByElement = ref<Record<string, ElementProgress>>({})
const atlas = useSkillAtlas()
const resolvedSkills = computed(() => {
  const nodes = new Map(atlas.model.value?.nodes.map(node => [node.skill.id, node]))
  return (course.value?.skill_ids ?? []).map(id => {
    const node = nodes.get(id)
    return { id, name: node?.skill.name ?? id, bloomLevel: node?.skill.bloom_level, earned: node?.status === 'earned', earnedRank: node?.earnedBloom?.rank ?? null, known: !!node }
  })
})
/** What a council has to say about this course. */
const copying = ref<CourseCopying | null>(null)
const previewPlugins = ref<RequiredPlugin[]>([])
let disposed = false
const thumbnailUrl = ref<string | null>(null)
const activeTypeFilter = ref<string>('all')
const collapsedChapters = ref<Record<string, boolean>>({})
const descriptionExpanded = ref(false)
const copiedField = ref<'author' | 'cid' | null>(null)
let copyTimer: ReturnType<typeof setTimeout> | null = null

const hasLongDescription = computed(() => (course.value?.description?.trim().length ?? 0) > 160)

const loading = ref(true)
const enrolling = ref(false)
const enrollmentError = ref('')
const needsDocument = computed(() => !!course.value && !course.value.content_cid)
/** Only the author, or a teacher they let edit it, can change a course. */
const canEdit = computed(() => !!course.value && (course.value.author_address === stakeAddress.value
  || staffCourses.value.some(c => c.course_id === course.value?.id && c.capabilities.can_edit_course)))
const ownDraft = computed(() => course.value?.status === 'draft' && course.value.author_address === stakeAddress.value)

const orderedElements = computed<Element[]>(() => {
  const list: Element[] = []
  for (const ch of chapters.value) {
    const chElems = elements.value[ch.id] ?? []
    for (const el of chElems) list.push(el)
  }
  return list
})

const totalElements = computed(() => orderedElements.value.length)

const elementTypeCounts = computed(() => {
  const counts: Record<string, number> = {}
  for (const el of orderedElements.value) {
    counts[el.element_type] = (counts[el.element_type] || 0) + 1
  }
  return counts
})

const distinctElementTypes = computed(() => Object.keys(elementTypeCounts.value))

const totalDurationSeconds = computed(() => {
  let sum = 0
  for (const el of orderedElements.value) {
    if (el.duration_seconds && el.duration_seconds > 0) sum += el.duration_seconds
  }
  return sum
})

const completedCount = computed(() => {
  let done = 0
  for (const el of orderedElements.value) {
    if (progressByElement.value[el.id]?.status === 'completed') done++
  }
  return done
})

const progressPercent = computed(() => {
  if (totalElements.value === 0) return 0
  return Math.round((completedCount.value / totalElements.value) * 100)
})

const nextElementId = computed<string | null>(() => {
  if (enrollment.value?.status !== 'active') return null
  const firstIncomplete = orderedElements.value.find(
    el => progressByElement.value[el.id]?.status !== 'completed',
  )
  return firstIncomplete?.id ?? null
})

const { openQuickNote } = useQuickNote()
provideCommands(() => {
  const here = course.value
  if (!here || !enrollment.value) return []
  const next = orderedElements.value.find(el => el.id === nextElementId.value)
  return [
    next && {
      id: 'continue', group: here.title, icon: COMMAND_ICONS.resume,
      title: t('omni.do.continueWith', { title: next.title }), words: named('courses.detail.continueLearning').words,
      run: () => openLesson(next.id),
    },
    { id: 'course-note', group: here.title, icon: COMMAND_ICONS.note, run: () => openQuickNote(here.id), ...named('omni.do.noteOnCourse', 'omni.words.note') },
    enrollment.value.status === 'completed' && { id: 'leave', group: here.title, icon: COMMAND_ICONS.leave, run: askToLeave, ...named('omni.do.leaveCourse') },
  ]
})

const earnedSkillCount = computed(() => resolvedSkills.value.filter(s => s.earned).length)

const formattedCreatedDate = computed(() => {
  if (!course.value?.created_at) return ''
  const parsed = new Date(course.value.created_at)
  return Number.isNaN(parsed.getTime()) ? '' : parsed.toLocaleDateString()
})

const hasFilteredElements = computed(() => {
  if (activeTypeFilter.value === 'all') return true
  return orderedElements.value.some(el => el.element_type === activeTypeFilter.value)
})

function filteredChapterElements(chapterId: string): Element[] {
  const list = elements.value[chapterId] ?? []
  if (activeTypeFilter.value === 'all') return list
  return list.filter(el => el.element_type === activeTypeFilter.value)
}

function chapterDurationSeconds(chapterId: string): number {
  let sum = 0
  for (const el of elements.value[chapterId] ?? []) {
    if (el.duration_seconds && el.duration_seconds > 0) sum += el.duration_seconds
  }
  return sum
}

function formatDuration(seconds: number | null | undefined): string {
  if (!seconds || seconds <= 0) return ''
  const hrs = Math.floor(seconds / 3600)
  const mins = Math.floor((seconds % 3600) / 60)
  const secs = Math.floor(seconds % 60)
  if (hrs > 0) return `${hrs}h ${mins}m`
  if (mins >= 10) return `${mins}m`
  if (mins > 0) return `${mins}:${String(secs).padStart(2, '0')}`
  return `0:${String(secs).padStart(2, '0')}`
}

function formatTotalDuration(seconds: number): string {
  if (seconds <= 0) return ''
  const minutes = Math.max(1, Math.round(seconds / 60))
  const hrs = Math.floor(minutes / 60)
  const mins = minutes % 60
  if (hrs > 0) return mins ? `${hrs}h ${mins}m` : `${hrs}h`
  return `${mins}m`
}

function toggleChapter(chapterId: string) {
  collapsedChapters.value = {
    ...collapsedChapters.value,
    [chapterId]: !collapsedChapters.value[chapterId],
  }
}

function openLesson(elementId: string) {
  if (!course.value || enrollment.value?.status !== 'active') return
  router.push({ path: `/learn/${course.value.id}`, query: { element: elementId } })
}

async function copyText(text: string, field: 'author' | 'cid') {
  try {
    await navigator.clipboard.writeText(text)
    copiedField.value = field
    if (copyTimer) clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copiedField.value = null
    }, 1800)
  } catch {
    // Clipboard may be unavailable in restricted contexts
  }
}

async function loadProgressForEnrollment(enr: Enrollment | null) {
  if (!enr) {
    progressByElement.value = {}
    return
  }
  const rows = await invoke<ElementProgress[]>('get_progress', { enrollmentId: enr.id }).catch(() => [])
  if (disposed || enrollment.value?.id !== enr.id) return
  const map: Record<string, ElementProgress> = {}
  for (const row of rows ?? []) map[row.element_id] = row
  progressByElement.value = map
}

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

    // Keep longer syllabuses compact on first visit.
    if (chs.length > 4) {
      const initialCollapsed: Record<string, boolean> = {}
      chs.forEach((ch, idx) => {
        if (idx >= 3) initialCollapsed[ch.id] = true
      })
      collapsedChapters.value = initialCollapsed
    }

    for (const ch of chs) {
      if (disposed) return
      elements.value[ch.id] = await invoke<Element[]>('list_elements', { chapterId: ch.id }).catch(() => [])
    }

    if (disposed) return
    if (c?.skill_ids?.length) void atlas.ensureLoaded()
    if (c) {
      void invoke<CourseCopying>('council_course', { courseId })
        .then(found => { if (!disposed) copying.value = found ?? null })
        .catch(() => { /* The page works without it. */ })
    }
    if (c?.content_cid) {
      void invoke<RequiredPlugin[]>('course_required_plugins', { courseId })
        .then(list => { previewPlugins.value = list ?? [] })
        .catch(() => { previewPlugins.value = [] })
    }
    if (c && !c.thumbnail_svg && c.thumbnail_cid) {
      void invoke<number[]>('content_resolve_bytes', { identifier: c.thumbnail_cid })
        .then(bytes => {
          if (!disposed && bytes?.length) {
            thumbnailUrl.value = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: 'image/png' }))
          }
        })
        .catch(() => { /* Keep the built-in cover. */ })
    }
    await loadProgressForEnrollment(enrollment.value)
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

/** List again what the course needs, on the page and in the dialog. */
async function refreshPlugins(courseId: string) {
  try {
    const plugins = await invoke<RequiredPlugin[]>('course_required_plugins', { courseId })
    previewPlugins.value = plugins
    requiredPlugins.value = plugins
  } catch (e) {
    console.warn('Could not refresh the course plugins:', e)
  }
}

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
    previewPlugins.value = plugins

    // No plugins, or all already installed → enroll directly, no dialog.
    if (plugins.length === 0 || plugins.every(p => p.installed)) {
      enrollment.value = await startRun()
      await loadProgressForEnrollment(enrollment.value)
      return
    }

    requiredPlugins.value = plugins
    installProgress.value = {}
    installError.value = null

    // Nothing to download or warn about → nothing to ask: set the plugins up
    // behind the button. A failure opens the dialog with it and a retry.
    if (plugins.every(p => p.available && (p.installed || p.size_bytes === 0))) {
      await confirmEnrollWithPlugins()
      if (!installError.value) return
    }

    // Otherwise show the pre-flight dialog: what downloads, and on mobile
    // data whether it waits for Wi-Fi.
    await refreshNetwork()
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
  const courseId = course.value.id
  installing.value = true
  installError.value = null
  // A retry is a new batch, without what the last one finished.
  installProgress.value = {}

  // Owned by this run alone, so closing the page meanwhile neither leaks the
  // listener nor stops it twice.
  let stopListening: (() => void) | null = null
  try {
    stopListening = await listen<{ course_id: string; plugin_id: string } & PluginProgress>(
      'plugin-install-progress',
      (event) => {
        const { course_id, plugin_id, step, index, total } = event.payload
        // A deferred download can be installing another course's plugins.
        if (course_id !== courseId) return
        installProgress.value = {
          ...installProgress.value,
          [plugin_id]: { step, index, total },
        }
      },
    )
    try {
      await installCoursePlugins(courseId)
    } catch (e) {
      // Enrolment never waits on a download: offline or short of space, each
      // activity says so and downloads once it can.
      if (!parseDownloadError(e)) throw e
    }
    enrollment.value = await startRun()
    await loadProgressForEnrollment(enrollment.value)
    pluginDialogOpen.value = false
  } catch (e) {
    installError.value = String(e)
    console.error('Failed to install course plugins:', e)
  } finally {
    stopListening?.()
    // Also after a failure: some may have installed before it.
    await refreshPlugins(courseId)
    installing.value = false
  }
}

/** "Enroll, download on Wi-Fi": enroll now, download once unmetered. */
async function enrollAndDownloadOnWifi() {
  if (!course.value || installing.value) return
  installing.value = true
  installError.value = null
  try {
    enrollment.value = await startRun()
    await loadProgressForEnrollment(enrollment.value)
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
    // Leaving removes the plugins only this course used.
    if (course.value) await refreshPlugins(course.value.id)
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
  disposed = true
  if (copyTimer) clearTimeout(copyTimer)
  if (thumbnailUrl.value) URL.revokeObjectURL(thumbnailUrl.value)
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

function elementTypeTone(elementType: string): string {
  switch (elementType) {
    case 'video':
      return 'cd-icon--video'
    case 'text':
    case 'pdf':
    case 'downloadable':
      return 'cd-icon--reading'
    case 'quiz':
    case 'assessment':
    case 'objective_single_mcq':
    case 'objective_multi_mcq':
    case 'subjective_mcq':
    case 'essay':
      return 'cd-icon--assessment'
    case 'interactive':
    case 'plugin':
      return 'cd-icon--interactive'
    default:
      return 'cd-icon--neutral'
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
  <div class="cd-page mx-auto max-w-[96rem] pb-24 [overflow-wrap:anywhere] md:pb-8">
    <!-- Loading skeleton -->
    <div v-if="loading" class="animate-pulse space-y-5">
      <div class="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
        <div class="flex items-start gap-4">
          <div class="h-16 w-16 rounded-xl bg-muted shrink-0" />
          <div class="space-y-2">
            <div class="flex gap-2">
              <div class="h-5 w-16 rounded-full bg-muted" />
              <div class="h-5 w-10 rounded bg-muted" />
            </div>
            <div class="h-7 w-72 max-w-full rounded bg-muted" />
            <div class="h-4 w-96 max-w-full rounded bg-muted" />
          </div>
        </div>
        <div class="flex gap-2">
          <div class="h-9 w-24 rounded-lg bg-muted" />
          <div class="h-9 w-36 rounded-lg bg-muted" />
        </div>
      </div>
      <div class="grid grid-cols-2 lg:grid-cols-4 gap-3">
        <div v-for="i in 4" :key="i" class="h-16 rounded-xl bg-muted/40" />
      </div>
      <div class="grid grid-cols-1 lg:grid-cols-[minmax(0,1.55fr)_minmax(280px,0.9fr)] gap-5">
        <div class="card p-5 space-y-3">
          <div class="h-5 w-32 rounded bg-muted" />
          <div v-for="i in 4" :key="i" class="h-12 rounded-lg bg-muted/30" />
        </div>
        <div class="space-y-4">
          <div class="card p-5 h-44 bg-muted/20" />
          <div class="card p-5 h-32 bg-muted/20" />
        </div>
      </div>
    </div>

    <EmptyState
      v-else-if="!course"
      :title="t('courses.detail.notFoundTitle')"
      :description="t('courses.detail.notFoundBody')"
    />

    <div v-else class="space-y-4 md:space-y-5">
      <!-- Top Breadcrumb (desktop only — phone top bar already provides Back) -->
      <div class="hidden md:block">
        <button
          type="button"
          class="inline-flex items-center gap-1.5 text-xs font-medium text-muted-foreground hover:text-foreground transition-colors duration-(--duration-fast)"
          @click="router.push('/courses')"
        >
          <svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
            <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
          </svg>
          {{ $t('courses.detail.backToCourses') }}
        </button>
      </div>

      <!-- Workspace Header (Mobile M2 full-width 16:9 banner; Desktop Option C split header) -->
      <header class="flex flex-col gap-3.5 md:gap-4 lg:flex-row lg:items-start lg:justify-between">
        <div class="flex flex-col md:flex-row md:items-start gap-3 md:gap-4 min-w-0 flex-1">
          <!-- 16:9 Course Cover (full-width banner on mobile, compact 16:9 thumb on desktop) -->
          <div class="cd-cover shrink-0" aria-hidden="true">
            <div v-if="course.thumbnail_svg" class="cd-cover__media" v-html="sanitizeSvg(course.thumbnail_svg)" />
            <img v-else-if="thumbnailUrl" :src="thumbnailUrl" alt="" class="cd-cover__media object-cover" />
            <div v-else class="cd-cover__fallback">
              <div class="cd-cover__grid" />
              <svg class="relative z-10 w-7 h-7 md:w-6 md:h-6 text-primary" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8">
                <path
                  v-if="elementTypeCounts.video"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  d="M14.752 11.168l-3.197-2.132A1 1 0 0010 9.87v4.263a1 1 0 001.555.832l3.197-2.132a1 1 0 000-1.664z"
                />
                <path
                  v-else
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  d="M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253"
                />
              </svg>
            </div>
          </div>

          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-2 mb-1.5">
              <StatusBadge :status="course.status" />
              <span class="text-xs font-mono text-muted-foreground">v{{ course.version }}</span>
              <ProvenanceBadge :provenance="course.provenance" />
              <span
                v-if="enrollment && enrollment.status !== 'active'"
                class="badge"
                :class="enrollment.status === 'completed' ? 'badge-success' : 'badge-secondary'"
                data-testid="enrollment-status"
              >
                {{ enrollment.status === 'completed' ? $t('courses.leave.statusCompleted') : $t('courses.leave.statusLeft') }}
              </span>
            </div>
            <h1 class="text-xl md:text-2xl 2xl:text-3xl font-bold tracking-tight text-foreground">{{ course.title }}</h1>
            <div v-if="course.description" class="mt-1.5 max-w-2xl">
              <p
                class="text-sm text-muted-foreground leading-relaxed"
                :class="{ 'line-clamp-3': hasLongDescription && !descriptionExpanded }"
              >
                {{ course.description }}
              </p>
              <button
                v-if="hasLongDescription"
                type="button"
                class="mt-1 text-xs font-medium text-primary hover:underline"
                :aria-expanded="descriptionExpanded"
                @click="descriptionExpanded = !descriptionExpanded"
              >
                {{ descriptionExpanded ? $t('courses.detail.showLess') : $t('courses.detail.showMore') }}
              </button>
            </div>
          </div>
        </div>

        <!-- Paired Action Cluster (matched heights, single-line primary CTA first on mobile) -->
        <div class="cd-actions flex flex-wrap items-center gap-2 w-full lg:w-auto lg:max-w-[44%] lg:justify-end">
          <AppButton v-if="copying?.ruling?.blocks_you && enrollment?.status !== 'active'" disabled class="flex-1 lg:flex-none whitespace-nowrap lg:order-3">{{ $t('governance.courseRuling.closed') }}</AppButton>
          <AppButton
            v-else-if="!enrollment"
            :loading="enrolling"
            :disabled="needsDocument && !ownDraft"
            variant="primary"
            class="flex-1 lg:flex-none whitespace-nowrap lg:order-3"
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
            class="flex-1 lg:flex-none whitespace-nowrap lg:order-3"
            @click="router.push(`/learn/${course.id}`)"
          >
            <svg class="w-4 h-4 shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
              <path stroke-linecap="round" stroke-linejoin="round" d="M14.752 11.168l-3.197-2.132A1 1 0 0010 9.87v4.263a1 1 0 001.555.832l3.197-2.132a1 1 0 000-1.664z" />
            </svg>
            {{ $t('courses.detail.continueLearning') }}
          </AppButton>
          <AppButton
            v-else
            :loading="enrolling"
            variant="primary"
            class="flex-1 lg:flex-none whitespace-nowrap lg:order-3"
            data-testid="restart-course"
            @click="enroll"
          >
            <svg class="w-4 h-4 shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
              <path stroke-linecap="round" stroke-linejoin="round" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15" />
            </svg>
            {{ $t('courses.leave.restart') }}
          </AppButton>

          <AppButton
            v-if="canEdit"
            variant="secondary"
            class="shrink-0 whitespace-nowrap lg:order-1"
            @click="router.push({ name: 'composer', params: { id: course.id } })"
          >
            {{ $t('courses.detail.editCourse') }}
          </AppButton>

          <AppButton
            v-if="enrollment && enrollment.status === 'completed'"
            variant="ghost"
            class="shrink-0 whitespace-nowrap lg:order-2"
            data-testid="leave-course"
            @click="askToLeave"
          >
            {{ $t('courses.leave.leaveCourse') }}
          </AppButton>
        </div>
      </header>

      <p v-if="enrollmentError" role="alert" class="rounded-lg border border-error/30 bg-error/10 px-3.5 py-2.5 text-sm text-error">
        {{ enrollmentError.includes('course.stopped_by_council') ? $t('governance.courseRuling.closed') : enrollmentError }}
      </p>
      <CourseCopyingNote v-if="copying?.ruling" :ruling="copying.ruling" />

      <!-- Mobile Compact Metadata Strip (keeps Course Content above the fold) -->
      <section class="flex flex-wrap items-center gap-1.5 md:hidden" :aria-label="$t('courses.detail.details')">
        <span
          v-if="enrollment && enrollment.status === 'active'"
          class="cd-mpill cd-mpill--success tabular-nums"
        >
          <strong class="text-success-text">{{ progressPercent }}%</strong>
          <span>({{ completedCount }}/{{ totalElements }})</span>
        </span>
        <span class="cd-mpill tabular-nums">
          {{ $t('courses.detail.lessonsCount', { count: totalElements }, totalElements) }}
        </span>
        <span class="cd-mpill tabular-nums">
          {{ $t('courses.detail.chaptersCount', { count: chapters.length }, chapters.length) }}
        </span>
        <span v-if="course.skill_ids?.length" class="cd-mpill tabular-nums">
          {{ $t('courses.detail.skillsCount', { count: course.skill_ids.length }, course.skill_ids.length) }}
        </span>
        <span v-if="totalDurationSeconds > 0" class="cd-mpill tabular-nums">
          {{ $t('courses.detail.totalDuration', { duration: formatTotalDuration(totalDurationSeconds) }) }}
        </span>
      </section>

      <!-- Desktop 4-Cell Summary Strip -->
      <section class="hidden md:grid grid-cols-2 lg:grid-cols-4 gap-3" :aria-label="$t('courses.detail.details')">
        <!-- Cell 1: Lessons & Format -->
        <div class="cd-kpi">
          <div class="cd-kpi__label">{{ $t('courses.detail.lessonsKpi') }}</div>
          <div class="cd-kpi__value tabular-nums">
            {{ $t('courses.detail.lessonsCount', { count: totalElements }, totalElements) }}
          </div>
          <div class="cd-kpi__sub truncate">
            <template v-if="distinctElementTypes.length">
              <span v-for="(type, idx) in distinctElementTypes" :key="type">
                <span v-if="idx > 0" aria-hidden="true"> · </span>
                {{ elementTypeCounts[type] }} {{ elementTypeLabel(type) }}
              </span>
            </template>
            <span v-else>{{ $t('courses.detail.chaptersCount', { count: chapters.length }, chapters.length) }}</span>
          </div>
        </div>

        <!-- Cell 2: Linked Skills (or Chapters when course has no linked skills) -->
        <div class="cd-kpi">
          <template v-if="course.skill_ids?.length">
            <div class="cd-kpi__label">{{ $t('courses.detail.skillsKpi') }}</div>
            <div class="cd-kpi__value tabular-nums">
              {{ $t('courses.detail.skillsCount', { count: course.skill_ids.length }, course.skill_ids.length) }}
            </div>
            <div class="cd-kpi__sub">
              <span v-if="earnedSkillCount > 0" class="text-success-text font-medium">
                {{ $t('courses.detail.earnedCount', { count: earnedSkillCount }) }}
              </span>
              <span v-else-if="totalDurationSeconds > 0">
                {{ $t('courses.detail.totalDuration', { duration: formatTotalDuration(totalDurationSeconds) }) }}
              </span>
              <span v-else>{{ $t('courses.detail.chaptersCount', { count: chapters.length }, chapters.length) }}</span>
            </div>
          </template>
          <template v-else>
            <div class="cd-kpi__label">{{ $t('courses.detail.courseContent') }}</div>
            <div class="cd-kpi__value tabular-nums">
              {{ $t('courses.detail.chaptersCount', { count: chapters.length }, chapters.length) }}
            </div>
            <div class="cd-kpi__sub">
              <span v-if="totalDurationSeconds > 0">
                {{ $t('courses.detail.totalDuration', { duration: formatTotalDuration(totalDurationSeconds) }) }}
              </span>
              <span v-else>{{ $t('courses.detail.lessonsCount', { count: totalElements }, totalElements) }}</span>
            </div>
          </template>
        </div>

        <!-- Cell 3: Author -->
        <div class="cd-kpi">
          <div class="cd-kpi__label">{{ $t('courses.detail.author') }}</div>
          <div class="cd-kpi__value flex min-w-0">
            <CourseTeachingByline :course="course" />
          </div>
          <div class="cd-kpi__sub flex items-center gap-2">
            <span v-if="formattedCreatedDate">{{ formattedCreatedDate }}</span>
            <button
              v-if="course.author_address"
              type="button"
              class="text-primary hover:underline text-[11px] font-medium"
              @click="copyText(course.author_address, 'author')"
            >
              {{ copiedField === 'author' ? $t('courses.detail.copied') : $t('courses.detail.copyAddress') }}
            </button>
          </div>
        </div>

        <!-- Cell 4: Progress / State -->
        <div class="cd-kpi">
          <div class="cd-kpi__label">
            {{ enrollment ? $t('courses.detail.progressKpi') : $t('courses.detail.statusKpi') }}
          </div>
          <template v-if="enrollment && enrollment.status === 'active'">
            <div class="cd-kpi__value tabular-nums text-success-text">
              {{ progressPercent }}%
            </div>
            <div class="mt-1.5 space-y-1">
              <div class="cd-progress-track">
                <div class="cd-progress-fill" :style="{ width: `${progressPercent}%` }" />
              </div>
              <div class="cd-kpi__sub tabular-nums">
                {{ $t('courses.detail.progressSummary', { completed: completedCount, total: totalElements }) }}
              </div>
            </div>
          </template>
          <template v-else-if="enrollment && enrollment.status === 'completed'">
            <div class="cd-kpi__value text-success-text">{{ $t('courses.leave.statusCompleted') }}</div>
            <div class="cd-kpi__sub tabular-nums">
              {{ $t('courses.detail.progressSummary', { completed: totalElements, total: totalElements }) }}
            </div>
          </template>
          <template v-else-if="enrollment">
            <div class="cd-kpi__value">{{ $t('courses.leave.statusLeft') }}</div>
            <div class="cd-kpi__sub">{{ $t('courses.leave.restart') }}</div>
          </template>
          <template v-else>
            <div class="cd-kpi__value">
              {{ course.status === 'draft' ? $t('courses.detail.localDraft') : $t('courses.detail.publishedStatus') }}
            </div>
            <div class="cd-kpi__sub">
              <span v-if="totalDurationSeconds > 0">
                {{ $t('courses.detail.totalDuration', { duration: formatTotalDuration(totalDurationSeconds) }) }}
              </span>
              <span v-else>{{ $t('courses.detail.chaptersCount', { count: chapters.length }, chapters.length) }}</span>
            </div>
          </template>
        </div>
      </section>

      <!-- 2-Column Workspace Body -->
      <div class="grid grid-cols-1 lg:grid-cols-[minmax(0,1.55fr)_minmax(280px,0.9fr)] gap-5 items-start">
        <!-- Left Column: Filterable Syllabus -->
        <section class="space-y-3 min-w-0">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-baseline gap-2.5">
              <h2 class="text-base font-semibold text-foreground">{{ $t('courses.detail.courseContent') }}</h2>
              <span class="text-xs text-muted-foreground tabular-nums">
                {{ $t('courses.detail.chaptersCount', { count: chapters.length }, chapters.length) }}
              </span>
            </div>

            <!-- Type Filter Pills (when course has >1 element type) -->
            <div v-if="distinctElementTypes.length > 1" class="flex flex-wrap items-center gap-1.5" role="group" :aria-label="$t('courses.detail.courseContent')">
              <button
                type="button"
                class="cd-filter-pill"
                :class="{ 'is-active': activeTypeFilter === 'all' }"
                :aria-pressed="activeTypeFilter === 'all'"
                @click="activeTypeFilter = 'all'"
              >
                {{ $t('courses.detail.filterAll') }}
              </button>
              <button
                v-for="type in distinctElementTypes"
                :key="type"
                type="button"
                class="cd-filter-pill"
                :class="{ 'is-active': activeTypeFilter === type }"
                :aria-pressed="activeTypeFilter === type"
                @click="activeTypeFilter = type"
              >
                {{ elementTypeLabel(type) }}
                <span class="opacity-75 tabular-nums">{{ elementTypeCounts[type] }}</span>
              </button>
            </div>
          </div>

          <div v-if="chapters.length === 0" class="card p-6 text-sm text-muted-foreground text-center">
            {{ $t('courses.detail.noLessons') }}
          </div>

          <div v-else-if="!hasFilteredElements" class="card p-6 text-sm text-muted-foreground text-center">
            {{ $t('courses.detail.noMatchingLessons') }}
          </div>

          <div v-else class="space-y-3">
            <div
              v-for="(chapter, index) in chapters"
              :key="chapter.id"
              class="card overflow-hidden"
            >
              <!-- Collapsible Chapter Header -->
              <button
                type="button"
                class="cd-chapter-header w-full text-start"
                :aria-expanded="!collapsedChapters[chapter.id]"
                :aria-label="`${chapter.title} — ${$t('courses.detail.toggleChapter')}`"
                @click="toggleChapter(chapter.id)"
              >
                <span class="flex h-6 w-6 items-center justify-center rounded-full bg-primary/12 text-xs font-semibold text-primary shrink-0 tabular-nums">
                  {{ index + 1 }}
                </span>
                <div class="min-w-0 flex-1">
                  <h3 class="text-sm font-semibold text-foreground truncate">{{ chapter.title }}</h3>
                  <p v-if="chapter.description" class="text-xs text-muted-foreground truncate mt-0.5">
                    {{ chapter.description }}
                  </p>
                </div>
                <span class="text-xs text-muted-foreground shrink-0 tabular-nums flex items-center gap-2">
                  <span>
                    {{ $t('courses.detail.lessonsCount', { count: filteredChapterElements(chapter.id).length }, filteredChapterElements(chapter.id).length) }}
                  </span>
                  <span v-if="chapterDurationSeconds(chapter.id) > 0" class="hidden sm:inline opacity-75">
                    {{ formatTotalDuration(chapterDurationSeconds(chapter.id)) }}
                  </span>
                  <svg
                    class="w-3.5 h-3.5 transition-transform duration-(--duration-fast)"
                    :class="{ '-rotate-90': collapsedChapters[chapter.id] }"
                    fill="none"
                    viewBox="0 0 24 24"
                    stroke="currentColor"
                    stroke-width="2"
                    aria-hidden="true"
                  >
                    <path stroke-linecap="round" stroke-linejoin="round" d="M19 9l-7 7-7-7" />
                  </svg>
                </span>
              </button>

              <!-- Lesson Rows -->
              <div v-if="!collapsedChapters[chapter.id]">
                <div v-if="filteredChapterElements(chapter.id).length" class="divide-y divide-border/50">
                  <component
                    :is="enrollment?.status === 'active' ? 'button' : 'div'"
                    v-for="el in filteredChapterElements(chapter.id)"
                    :key="el.id"
                    :type="enrollment?.status === 'active' ? 'button' : undefined"
                    class="cd-lesson-row w-full text-start"
                    :class="{ 'is-clickable': enrollment?.status === 'active', 'is-next': nextElementId === el.id }"
                    @click="openLesson(el.id)"
                  >
                    <span class="cd-icon shrink-0" :class="elementTypeTone(el.element_type)" aria-hidden="true">
                      <svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                        <path stroke-linecap="round" stroke-linejoin="round" :d="elementTypeIcon(el.element_type)" />
                      </svg>
                    </span>

                    <span class="text-sm text-foreground truncate flex-1 min-w-0">{{ el.title }}</span>

                    <span
                      v-if="progressByElement[el.id]?.status === 'completed'"
                      class="cd-done-chip shrink-0"
                      :aria-label="$t('courses.leave.statusCompleted')"
                    >
                      <svg class="w-3 h-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="3" aria-hidden="true">
                        <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
                      </svg>
                    </span>
                    <span
                      v-else-if="nextElementId === el.id"
                      class="badge badge-primary text-[10px] shrink-0"
                    >
                      {{ $t('courses.detail.upNext') }}
                    </span>

                    <span class="text-xs text-muted-foreground shrink-0 tabular-nums">
                      {{ formatDuration(el.duration_seconds) || elementTypeLabel(el.element_type) }}
                    </span>
                  </component>
                </div>
                <div v-else class="px-4 py-3 text-xs text-muted-foreground italic">
                  {{ activeTypeFilter === 'all' ? $t('courses.detail.noLessons') : $t('courses.detail.noMatchingLessons') }}
                </div>
              </div>
            </div>
          </div>
        </section>

        <!-- Right Column: Skills, Required Tools, About & Provenance -->
        <aside class="space-y-4 min-w-0">
          <!-- Teaching team, each with their online dot -->
          <div class="card p-4 space-y-3" data-testid="teaching-team">
            <h2 class="text-sm font-semibold text-foreground">{{ $t('settings.presence.team.title') }}</h2>
            <ul class="space-y-2.5">
              <li v-for="member in teachingTeam" :key="member.key" class="flex items-center gap-3 min-w-0">
                <span class="relative grid size-8 shrink-0 place-items-center rounded-full bg-primary/15 text-xs font-semibold text-primary">
                  {{ member.name.replace(/^@/, '').charAt(0).toUpperCase() }}
                  <PresenceDot v-if="member.dot" :state="member.dot" size="sm" />
                </span>
                <span class="min-w-0 flex-1">
                  <span class="block truncate text-sm font-medium text-foreground">{{ member.name }}</span>
                  <span class="block truncate text-xs text-muted-foreground">{{ member.lead ? $t('settings.presence.team.lead') : $t('settings.presence.team.co') }}<template v-if="member.dot"> · {{ member.dot.label }}</template></span>
                </span>
              </li>
            </ul>
          </div>
          <!-- Linked Skills Card -->
          <div v-if="course.skill_ids?.length" class="card p-4 space-y-3">
            <div class="flex items-center justify-between gap-2">
              <h2 class="text-sm font-semibold text-foreground">{{ $t('courses.detail.linkedSkills') }}</h2>
            </div>

            <div class="space-y-1.5">
              <button
                v-for="skill in resolvedSkills"
                :key="skill.id"
                type="button"
                class="cd-skill-row w-full text-start"
                @click="router.push(`/skills/${skill.id}`)"
              >
                <span
                  class="cd-skill-dot shrink-0"
                  :class="skill.earned ? 'is-earned' : 'is-ready'"
                  aria-hidden="true"
                />
                <span class="flex min-w-0 flex-1 flex-col gap-1">
                  <span class="truncate text-xs font-medium text-foreground">{{ skill.name }}</span>
                  <BloomSteps v-if="skill.known" size="sm" :earned="skill.earnedRank" :aim="skill.bloomLevel ? bloomRank(skill.bloomLevel) : null" />
                </span>
              </button>
            </div>
          </div>

          <!-- Required Plugins Card -->
          <div v-if="previewPlugins.length > 0" class="card p-4 space-y-2.5">
            <h2 class="text-sm font-semibold text-foreground">{{ $t('courses.detail.pluginsTitle') }}</h2>
            <div class="space-y-2">
              <div
                v-for="plugin in previewPlugins"
                :key="plugin.plugin_id"
                class="flex items-center justify-between gap-2 text-xs"
              >
                <span class="font-medium text-foreground truncate">{{ plugin.name }}</span>
                <span
                  class="badge shrink-0 text-[10px]"
                  :class="plugin.installed ? 'badge-success' : 'badge-secondary'"
                >
                  {{ plugin.installed
                    ? $t('courses.detail.pluginInstalled')
                    : !plugin.available
                      ? $t('courses.enrollPlugins.status.unavailable')
                      : plugin.size_bytes > 0
                        ? $t('courses.detail.pluginDownloadNeeded')
                        : $t('courses.enrollPlugins.status.noDownload') }}
                </span>
              </div>
            </div>
          </div>

          <CourseCreditsCard :course="course" :lessons="orderedElements" :own="course.author_address === stakeAddress" />

          <!-- About & Provenance Card -->
          <div class="card p-4 space-y-3">
            <h2 class="text-sm font-semibold text-foreground">{{ $t('courses.detail.aboutTitle') }}</h2>

            <!-- Local Draft / Awaiting Publication Callout -->
            <p
              v-if="!enrollment && needsDocument"
              class="rounded-lg border border-border/70 bg-muted/40 px-3 py-2 text-xs text-muted-foreground leading-relaxed"
            >
              {{ ownDraft ? $t('courses.detail.localPreparationNote') : $t('courses.detail.awaitingPublication') }}
            </p>

            <!-- Tags -->
            <div v-if="course.tags?.length" class="flex flex-wrap gap-1.5">
              <span
                v-for="tag in course.tags"
                :key="tag"
                class="badge badge-secondary text-[11px]"
              >
                {{ tag }}
              </span>
            </div>

            <!-- Metadata rows -->
            <dl class="space-y-2 text-xs pt-1 border-t border-border/50">
              <div class="flex items-center justify-between gap-3">
                <dt class="text-muted-foreground">{{ $t('courses.detail.author') }}</dt>
                <dd class="flex min-w-0 justify-end text-foreground font-medium">
                  <CourseTeachingByline :course="course" />
                </dd>
              </div>
              <div v-if="formattedCreatedDate" class="flex items-center justify-between gap-3">
                <dt class="text-muted-foreground">{{ $t('courses.detail.created') }}</dt>
                <dd class="text-foreground tabular-nums">{{ formattedCreatedDate }}</dd>
              </div>
            </dl>

            <!-- Expandable Advanced / Content ID -->
            <details v-if="course.content_cid || course.author_address" class="pt-1 border-t border-border/50">
              <summary class="cursor-pointer text-xs text-muted-foreground hover:text-foreground transition-colors duration-(--duration-fast)">
                {{ $t('common.advanced.toggle') }}
              </summary>
              <div class="mt-2.5 space-y-2.5">
                <div v-if="course.author_address">
                  <div class="flex items-center justify-between gap-2 mb-0.5">
                    <span class="text-[11px] text-muted-foreground">{{ $t('courses.detail.author') }}</span>
                    <button
                      type="button"
                      class="text-[11px] text-primary hover:underline"
                      @click="copyText(course.author_address, 'author')"
                    >
                      {{ copiedField === 'author' ? $t('courses.detail.copied') : $t('courses.detail.copyAddress') }}
                    </button>
                  </div>
                  <div class="text-[11px] font-mono text-foreground break-all bg-muted/40 rounded px-2 py-1.5">
                    {{ course.author_address }}
                  </div>
                </div>

                <div v-if="course.content_cid">
                  <div class="flex items-center justify-between gap-2 mb-0.5">
                    <span class="text-[11px] text-muted-foreground">{{ $t('courses.detail.contentId') }}</span>
                    <button
                      type="button"
                      class="text-[11px] text-primary hover:underline"
                      @click="copyText(course.content_cid, 'cid')"
                    >
                      {{ copiedField === 'cid' ? $t('courses.detail.copied') : $t('courses.detail.copyAddress') }}
                    </button>
                  </div>
                  <div class="text-[11px] font-mono text-foreground break-all bg-muted/40 rounded px-2 py-1.5">
                    {{ course.content_cid }}
                  </div>
                </div>
              </div>
            </details>
          </div>
          <p v-if="copying?.report" class="px-1 text-xs"><router-link :to="`/community/reports/${copying.report.report_id}`" class="font-medium text-primary hover:underline">{{ $t('governance.report.open') }}</router-link></p>
          <p v-else-if="copying?.can_report" class="px-1 text-xs text-muted-foreground">{{ $t('governance.report.ask') }} <router-link :to="`/courses/${course.id}/report`" class="font-medium text-primary hover:underline">{{ $t('governance.report.title') }}</router-link></p>
        </aside>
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

<style scoped>
.cd-cover {
  width: 100%;
  aspect-ratio: 16 / 9;
  max-height: 11.5rem;
  border-radius: 0.75rem;
  overflow: hidden;
  border: 1px solid color-mix(in srgb, var(--app-border) 80%, transparent);
  background: var(--app-card);
}

@media (min-width: 768px) {
  .cd-cover {
    width: clamp(7.5rem, 11vw, 12rem);
    max-height: none;
  }
}

.cd-cover__media {
  width: 100%;
  height: 100%;
  display: block;
}

.cd-cover__media :deep(svg) {
  width: 100%;
  height: 100%;
  display: block;
}

.cd-mpill {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  padding: 0.25rem 0.6rem;
  border-radius: 0.5rem;
  font-size: 0.72rem;
  font-weight: 500;
  background: var(--app-card);
  border: 1px solid color-mix(in srgb, var(--app-border) 75%, transparent);
  color: var(--app-muted-foreground);
}

.cd-mpill--success {
  border-color: color-mix(in srgb, var(--app-success) 40%, transparent);
  background: color-mix(in srgb, var(--app-success) 10%, var(--app-card));
}

.cd-cover__fallback {
  position: relative;
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  background:
    radial-gradient(circle at 20% 20%, color-mix(in srgb, var(--app-primary) 26%, transparent), transparent 60%),
    radial-gradient(circle at 80% 80%, color-mix(in srgb, var(--app-success) 20%, transparent), transparent 60%),
    var(--app-muted);
}

.cd-cover__grid {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, color-mix(in srgb, var(--app-foreground) 6%, transparent) 1px, transparent 1px),
    linear-gradient(to bottom, color-mix(in srgb, var(--app-foreground) 6%, transparent) 1px, transparent 1px);
  background-size: 14px 14px;
}

.cd-kpi {
  background: var(--app-card);
  border: 1px solid color-mix(in srgb, var(--app-border) 70%, transparent);
  border-radius: 0.75rem;
  padding: 0.75rem 0.9rem;
  min-width: 0;
}

.cd-kpi__label {
  font-size: 0.7rem;
  font-weight: 500;
  color: var(--app-muted-foreground);
  margin-bottom: 0.25rem;
}

.cd-kpi__value {
  font-size: 0.9rem;
  font-weight: 600;
  color: var(--app-foreground);
  line-height: 1.3;
}

.cd-kpi__sub {
  font-size: 0.72rem;
  color: var(--app-muted-foreground);
  margin-top: 0.2rem;
}

.cd-progress-track {
  height: 0.35rem;
  border-radius: 9999px;
  background: var(--app-muted);
  overflow: hidden;
}

.cd-progress-fill {
  height: 100%;
  border-radius: 9999px;
  background: var(--app-success);
  transition: width var(--duration-base) ease;
}

.cd-filter-pill {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  padding: 0.2rem 0.65rem;
  border-radius: 9999px;
  font-size: 0.72rem;
  font-weight: 500;
  border: 1px solid color-mix(in srgb, var(--app-border) 80%, transparent);
  background: var(--app-card);
  color: var(--app-muted-foreground);
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease, border-color var(--duration-fast) ease;
}

.cd-filter-pill:hover {
  color: var(--app-foreground);
  border-color: color-mix(in srgb, var(--app-primary) 45%, var(--app-border));
}

.cd-filter-pill.is-active {
  background: var(--app-primary);
  border-color: var(--app-primary);
  color: var(--app-primary-foreground);
}

.cd-chapter-header {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  padding: 0.85rem 1rem;
  background: color-mix(in srgb, var(--app-muted) 45%, transparent);
  transition: background var(--duration-fast) ease;
}

.cd-chapter-header:hover {
  background: color-mix(in srgb, var(--app-muted) 75%, transparent);
}

.cd-lesson-row {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  padding: 0.7rem 1rem;
  transition: background var(--duration-fast) ease;
}

.cd-lesson-row.is-clickable {
  cursor: pointer;
}

.cd-lesson-row.is-clickable:hover {
  background: color-mix(in srgb, var(--app-muted) 55%, transparent);
}

.cd-lesson-row.is-next {
  background: color-mix(in srgb, var(--app-primary) 7%, transparent);
}

.cd-icon {
  width: 1.6rem;
  height: 1.6rem;
  border-radius: 0.45rem;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.cd-icon--video {
  background: color-mix(in srgb, var(--app-primary) 15%, transparent);
  color: var(--app-primary-ink);
}

.cd-icon--reading {
  background: color-mix(in srgb, var(--app-success) 15%, transparent);
  color: var(--app-success);
}

.cd-icon--assessment {
  background: color-mix(in srgb, var(--app-warning) 16%, transparent);
  color: var(--app-warning);
}

.cd-icon--interactive {
  background: color-mix(in srgb, var(--app-accent) 16%, transparent);
  color: var(--app-primary-ink);
}

.cd-icon--neutral {
  background: var(--app-muted);
  color: var(--app-muted-foreground);
}

.cd-done-chip {
  width: 1.15rem;
  height: 1.15rem;
  border-radius: 9999px;
  background: color-mix(in srgb, var(--app-success) 18%, transparent);
  color: var(--app-success);
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.cd-skill-row {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  padding: 0.45rem 0.55rem;
  border-radius: 0.5rem;
  transition: background var(--duration-fast) ease;
}

.cd-skill-row:hover {
  background: color-mix(in srgb, var(--app-muted) 65%, transparent);
}

.cd-skill-dot {
  width: 0.45rem;
  height: 0.45rem;
  border-radius: 9999px;
}

.cd-skill-dot.is-earned {
  background: var(--app-success);
}

.cd-skill-dot.is-ready {
  background: var(--app-primary);
}

.cd-actions > button {
  min-height: 44px;
  max-width: 100%;
  white-space: normal;
}
@media (pointer: coarse) {
  .cd-filter-pill, .cd-skill-row { min-height: 44px; }
}
</style>
