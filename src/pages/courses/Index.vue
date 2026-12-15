<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles } from '@/composables/useProfiles'
import { useSettings } from '@/composables/useSettings'
import { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } from '@/composables/useWorkspaces'
import { AppButton, MotionList } from '@/components/ui'
import CourseCard from '@/components/course/CourseCard.vue'
import OpenPackageFileButton from '@/components/course/package/OpenPackageFileButton.vue'
import WorkspaceSwitcherBar from '@/components/workspaces/WorkspaceSwitcherBar.vue'
import type { Course, SkillDetail } from '@/types'

const { t } = useI18n()
const { invoke } = useLocalApi()
const { activeProfileId } = useProfiles()
const route = useRoute()
const router = useRouter()
const {
  activeWorkspaceId,
  activeWorkspace,
  switchWorkspace,
  includesCourse,
} = useWorkspaces()
const skillId = computed(() => typeof route.query.skillId === 'string' ? route.query.skillId : '')
const skillName = ref('')
const workspaceActionError = ref<string | null>(null)
const loadError = ref<'settings' | 'courses' | null>(null)
let loadSeq = 0

const courses = ref<Course[]>([])
const loading = ref(true)
// Kind filter: 'all' | 'course' | 'tutorial'. Persisted in sessionStorage
// so navigating away and back doesn't reset the user's selection.
const kindFilter = ref<'all' | 'course' | 'tutorial'>(
  (sessionStorage.getItem('courses-kind-filter') as 'all' | 'course' | 'tutorial') || 'all',
)

function setKindFilter(k: 'all' | 'course' | 'tutorial') {
  kindFilter.value = k
  sessionStorage.setItem('courses-kind-filter', k)
}

watch(skillId, async (id, _previous, onCleanup) => {
  let current = true
  onCleanup(() => { current = false })
  skillName.value = ''
  if (!id) return
  // Atlas entry must include courses and tutorials, regardless of the last browse preference.
  kindFilter.value = 'all'
  const detail = await invoke<SkillDetail>('get_skill', { skillId: id }).catch(() => null)
  if (current) skillName.value = detail?.skill.name ?? id
}, { immediate: true })

const workspaceCourses = computed(() =>
  courses.value.filter((course) => includesCourse(course.id)),
)
const skillCourses = computed(() => skillId.value
  ? workspaceCourses.value.filter(course => course.skill_ids?.includes(skillId.value))
  : workspaceCourses.value)
const filteredCourses = computed(() =>
  kindFilter.value === 'all'
    ? skillCourses.value
    : skillCourses.value.filter((c) => c.kind === kindFilter.value),
)
const unfilteredMatchingCount = computed(() => {
  const bySkill = skillId.value
    ? courses.value.filter((course) => course.skill_ids?.includes(skillId.value))
    : courses.value
  return kindFilter.value === 'all'
    ? bySkill.length
    : bySkill.filter((c) => c.kind === kindFilter.value).length
})

const counts = computed(() => ({
  all: skillCourses.value.length,
  course: skillCourses.value.filter((c) => c.kind === 'course').length,
  tutorial: skillCourses.value.filter((c) => c.kind === 'tutorial').length,
}))

watch(activeWorkspaceId, () => {
  workspaceActionError.value = null
})

async function showAllLearning() {
  workspaceActionError.value = null
  try {
    await switchWorkspace(ALL_LEARNING_WORKSPACE_ID)
  } catch {
    workspaceActionError.value = t('settings.workspaces.actionError')
  }
}

async function loadCoursesPage() {
  const seq = ++loadSeq
  const profileAtStart = activeProfileId.value
  loading.value = true
  loadError.value = null
  try {
    try {
      await useSettings().initialize()
    } catch (e) {
      if (seq !== loadSeq || activeProfileId.value !== profileAtStart) return
      console.error('Failed to initialize workspace settings on courses page:', e)
      courses.value = []
      loadError.value = 'settings'
      return
    }
    if (seq !== loadSeq || activeProfileId.value !== profileAtStart) return

    await invoke<number>('hydrate_catalog_courses', { limit: 200 }).catch((e) => {
      console.warn('Catalog hydration skipped:', e)
      return 0
    })
    if (seq !== loadSeq || activeProfileId.value !== profileAtStart) return

    const loaded = await invoke<Course[]>('list_courses')
    if (seq !== loadSeq || activeProfileId.value !== profileAtStart) return
    courses.value = loaded
  } catch (e) {
    if (seq !== loadSeq || activeProfileId.value !== profileAtStart) return
    console.error('Failed to load courses:', e)
    courses.value = []
    loadError.value = 'courses'
  } finally {
    if (seq === loadSeq && activeProfileId.value === profileAtStart) {
      loading.value = false
    }
  }
}

watch(activeProfileId, (nextProfileId, prevProfileId) => {
  if (nextProfileId === prevProfileId) return
  loadSeq++
  courses.value = []
  loadError.value = null
  workspaceActionError.value = null
  if (nextProfileId !== null) {
    void loadCoursesPage()
  } else {
    loading.value = false
  }
})

onMounted(() => {
  void loadCoursesPage()
})
</script>

<template>
  <div>
    <div class="flex items-center justify-between mb-4">
      <div>
        <h1 class="text-xl font-bold">{{ $t('courses.index.title') }}</h1>
        <p class="text-sm text-muted-foreground">
          {{ $t('courses.index.subtitle') }}
        </p>
      </div>
      <div class="flex gap-2">
        <OpenPackageFileButton />
        <AppButton variant="ghost" size="sm" @click="$router.push('/instructor/tutorials/new')">
          <svg class="w-4 h-4 me-1" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M8 5v14l11-7z" />
          </svg>
          {{ $t('courses.index.newTutorial') }}
        </AppButton>
        <AppButton variant="primary" size="sm" @click="$router.push('/instructor/courses/new')">
          <svg class="w-4 h-4 me-1" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M12 4v16m8-8H4" />
          </svg>
          {{ $t('courses.index.newCourse') }}
        </AppButton>
      </div>
    </div>

    <WorkspaceSwitcherBar
      test-id-prefix="courses"
      :shown="workspaceCourses.length"
      :total="courses.length"
    />
    <p v-if="workspaceActionError" role="alert" class="mb-4 text-xs text-destructive">
      {{ workspaceActionError }}
    </p>

    <div v-if="skillId" class="mb-4 flex flex-wrap items-center gap-3">
      <p>{{ $t('courses.index.learningFor', { name: skillName || skillId }) }}</p>
      <AppButton variant="ghost" size="sm" @click="router.push('/courses')">
        {{ $t('courses.dashboard.browseCourses') }}
      </AppButton>
    </div>

    <!-- Kind filter chips -->
    <div class="flex items-center gap-2 mb-6">
      <button
        v-for="opt in (['all', 'course', 'tutorial'] as const)"
        :key="opt"
        type="button"
        :aria-pressed="kindFilter === opt"
        :class="[
          'pressable text-xs font-medium px-3 py-1.5 rounded-full',
          kindFilter === opt
            ? 'bg-primary text-primary-foreground'
            : 'bg-muted text-muted-foreground hover:bg-muted/70',
        ]"
        @click="setKindFilter(opt)"
      >
        {{ opt === 'all' ? $t('courses.index.filterAll') : opt === 'course' ? $t('courses.index.filterCourses') : $t('courses.index.filterTutorials') }}
        <span class="ms-1 opacity-70">{{ counts[opt] }}</span>
      </button>
    </div>

    <!-- Loading skeleton (shadow only, no border) -->
    <div v-if="loading" class="grid gap-6 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
      <div v-for="i in 8" :key="i" class="animate-pulse overflow-hidden rounded-xl bg-card shadow-sm">
        <div class="aspect-[16/9] bg-muted" />
        <div class="p-4 space-y-2">
          <div class="flex gap-2">
            <div class="h-4 w-16 rounded bg-muted" />
            <div class="h-4 w-12 rounded bg-muted" />
          </div>
          <div class="h-5 w-4/5 rounded bg-muted" />
          <div class="h-4 w-full rounded bg-muted" />
          <div class="flex gap-2 pt-2">
            <div class="h-5 w-5 rounded-full bg-muted" />
            <div class="h-3 w-20 rounded bg-muted" />
          </div>
        </div>
      </div>
    </div>

    <!-- Load error state -->
    <div
      v-else-if="loadError"
      role="alert"
      data-testid="courses-load-error"
      class="rounded-xl border border-destructive/30 bg-destructive/10 p-10 text-center"
    >
      <p class="text-sm font-medium text-destructive">
        {{ loadError === 'settings' ? $t('settings.workspaces.loadSettingsError') : $t('settings.workspaces.loadItemsError') }}
      </p>
      <AppButton
        variant="outline"
        size="sm"
        class="mt-4"
        data-testid="courses-retry-btn"
        @click="loadCoursesPage"
      >
        {{ $t('common.actions.retry') }}
      </AppButton>
    </div>

    <!-- Workspace-filtered empty state -->
    <div
      v-else-if="activeWorkspace && workspaceCourses.length === 0 && courses.length > 0"
      data-testid="courses-workspace-empty"
      class="rounded-xl border border-dashed border-border bg-card p-16 text-center"
    >
      <p class="text-sm font-medium text-foreground">
        {{ $t('settings.workspaces.filteredEmptyCoursesTitle', { workspace: activeWorkspace.name }) }}
      </p>
      <p class="mt-1 text-xs text-muted-foreground max-w-sm mx-auto">
        {{ $t('settings.workspaces.filteredEmptyCoursesBody') }}
      </p>
      <div class="mt-5 flex flex-wrap justify-center gap-2">
        <AppButton
          variant="primary"
          size="sm"
          data-testid="courses-workspace-show-all"
          @click="showAllLearning"
        >
          {{ $t('settings.workspaces.switchAllLearning') }}
        </AppButton>
        <AppButton
          variant="outline"
          size="sm"
          @click="router.push('/settings/personalization?group=workspaces')"
        >
          {{ $t('settings.workspaces.manageItems') }}
        </AppButton>
      </div>
    </div>

    <!-- Empty state (shadow, no border) -->
    <div
      v-else-if="filteredCourses.length === 0"
      class="rounded-xl bg-card p-16 text-center shadow-sm"
    >
      <div class="mx-auto mb-4 flex h-14 w-14 items-center justify-center rounded-full bg-primary/10">
        <svg class="h-7 w-7 text-primary" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
          <path stroke-linecap="round" stroke-linejoin="round" d="M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253" />
        </svg>
      </div>
      <p class="text-sm font-medium text-foreground">
        {{ skillId ? $t('courses.index.emptySkill') : kindFilter === 'tutorial' ? $t('courses.index.emptyTutorialsTitle') : $t('courses.index.emptyCoursesTitle') }}
      </p>
      <p v-if="!skillId" class="mt-1 text-xs text-muted-foreground max-w-sm mx-auto">
        <template v-if="kindFilter === 'tutorial'">
          {{ $t('courses.index.emptyTutorialsBody') }}
        </template>
        <template v-else>
          {{ $t('courses.index.emptyCoursesBody') }}
        </template>
      </p>
      <div class="mt-5 flex flex-wrap justify-center gap-2">
        <AppButton
          v-if="activeWorkspace && unfilteredMatchingCount > 0"
          variant="primary"
          size="sm"
          data-testid="courses-workspace-show-all"
          @click="showAllLearning"
        >
          {{ $t('settings.workspaces.switchAllLearning') }}
        </AppButton>
        <AppButton
          v-if="!skillId"
          :variant="activeWorkspace && unfilteredMatchingCount > 0 ? 'outline' : 'primary'"
          size="sm"
          @click="$router.push(
            kindFilter === 'tutorial'
              ? '/instructor/tutorials/new'
              : '/instructor/courses/new'
          )"
        >
          {{ kindFilter === 'tutorial' ? $t('courses.index.createFirstTutorial') : $t('courses.index.createFirstCourse') }}
        </AppButton>
      </div>
    </div>

    <!-- Course grid (gap-6, 4 columns max) -->
    <MotionList
      v-else
      appear
      class="grid gap-6 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4"
      data-catalog-grid
    >
      <CourseCard
        v-for="course in filteredCourses"
        :key="course.id"
        :course="course"
      />
    </MotionList>
  </div>
</template>
