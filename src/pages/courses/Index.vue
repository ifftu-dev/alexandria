<script setup lang="ts">
import { useCatalogArrivals } from '@/composables/useCatalogArrivals'
import { ref, computed, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles } from '@/composables/useProfiles'
import { useSettings } from '@/composables/useSettings'
import { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } from '@/composables/useWorkspaces'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useMode } from '@/composables/useMode'
import { AppButton, EmptyState, MotionList } from '@/components/ui'
import CourseCard from '@/components/course/CourseCard.vue'
import OpenPackageFileButton from '@/components/course/package/OpenPackageFileButton.vue'
import WorkspaceContext from '@/components/workspaces/WorkspaceContext.vue'
import type { Course, SkillDetail } from '@/types'

/** `kind` embeds one kind's catalogue in the Learn hub, which has its own heading and tabs. */
const props = defineProps<{ kind?: 'course' | 'tutorial' }>()
const { t } = useI18n()
const { invoke } = useLocalApi()
const { activeProfileId } = useProfiles()
const { isInstructor } = useAccountStatus()
const { isInstructorMode } = useMode()
const canCompose = computed(() => isInstructor.value && isInstructorMode.value)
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
useCatalogArrivals(rows => { courses.value = rows })
const loading = ref(true)
// Kind filter: 'all' | 'course' | 'tutorial'. Persisted in sessionStorage
// so navigating away and back doesn't reset the user's selection.
const kindFilter = ref<'all' | 'course' | 'tutorial'>(
  (sessionStorage.getItem('courses-kind-filter') as 'all' | 'course' | 'tutorial') || 'all',
)

const activeKind = computed(() => props.kind ?? kindFilter.value)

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
  activeKind.value === 'all'
    ? skillCourses.value
    : skillCourses.value.filter((c) => c.kind === activeKind.value),
)
const unfilteredMatchingCount = computed(() => {
  const bySkill = skillId.value
    ? courses.value.filter((course) => course.skill_ids?.includes(skillId.value))
    : courses.value
  return activeKind.value === 'all'
    ? bySkill.length
    : bySkill.filter((c) => c.kind === activeKind.value).length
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
    <div class="flex flex-wrap items-center justify-between gap-3 mb-4">
      <div v-if="!kind">
        <h1 class="page-title">{{ $t('courses.index.title') }}</h1>
        <p class="text-sm text-muted-foreground">
          {{ $t('courses.index.subtitle') }}
        </p>
      </div>
      <div class="flex flex-wrap gap-2">
        <OpenPackageFileButton v-if="courses.length || loadError" />
        <AppButton variant="ghost" v-if="canCompose && courses.length" size="sm" @click="router.push('/instructor/composer/new?kind=tutorial')">
          <svg class="w-4 h-4 me-1" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M8 5v14l11-7z" />
          </svg>
          {{ $t('courses.index.newTutorial') }}
        </AppButton>
        <AppButton variant="primary" v-if="canCompose && courses.length" size="sm" @click="router.push('/instructor/composer/new?kind=course')">
          <svg class="w-4 h-4 me-1" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M12 4v16m8-8H4" />
          </svg>
          {{ $t('courses.index.newCourse') }}
        </AppButton>
      </div>
    </div>

    <WorkspaceContext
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
    <div v-if="!kind" class="flex items-center gap-2 mb-6">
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

    <EmptyState
      v-else-if="activeWorkspace && workspaceCourses.length === 0 && courses.length > 0"
      data-testid="courses-workspace-empty"
      illustration="books"
      :title="$t('settings.workspaces.filteredEmptyCoursesTitle', { workspace: activeWorkspace.name })"
      :description="$t('settings.workspaces.filteredEmptyCoursesBody')"
    >
      <template #action>
        <AppButton data-testid="courses-workspace-show-all" @click="showAllLearning">
          {{ $t('settings.workspaces.switchAllLearning') }}
        </AppButton>
        <AppButton variant="outline" @click="router.push('/settings/personalization?group=workspaces')">
          {{ $t('settings.workspaces.manageItems') }}
        </AppButton>
      </template>
    </EmptyState>

    <EmptyState
      v-else-if="!filteredCourses.length"
      :illustration="activeKind === 'tutorial' ? 'video' : 'books'"
      :title="skillId ? $t('courses.index.emptySkill') : activeKind === 'tutorial' ? $t('courses.index.emptyTutorialsTitle') : $t('courses.index.emptyCoursesTitle')"
      :description="skillId ? '' : activeKind === 'tutorial' && canCompose ? $t('courses.index.emptyTutorialsBody') : $t('courses.index.emptyCoursesBody')"
    >
      <template #action>
        <AppButton
          v-if="activeWorkspace && unfilteredMatchingCount > 0"
          data-testid="courses-workspace-show-all"
          @click="showAllLearning"
        >
          {{ $t('settings.workspaces.switchAllLearning') }}
        </AppButton>
        <AppButton v-else-if="!kind && kindFilter !== 'all' && skillCourses.length" @click="setKindFilter('all')">
          {{ $t('courses.dashboard.browseCourses') }}
        </AppButton>
        <AppButton v-else-if="skillId" @click="router.push('/skills')">{{ $t('goals.index.browseSkills') }}</AppButton>
        <AppButton
          v-else-if="canCompose"
          @click="router.push('/instructor/composer/new?kind=' + (activeKind === 'tutorial' ? 'tutorial' : 'course'))"
        >
          {{ activeKind === 'tutorial' ? $t('courses.index.createFirstTutorial') : $t('courses.index.createFirstCourse') }}
        </AppButton>
        <AppButton v-if="canCompose && !skillId && !courses.length && kindFilter === 'all'" variant="outline" @click="router.push('/instructor/composer/new?kind=tutorial')">
          {{ $t('courses.index.newTutorial') }}
        </AppButton>
        <OpenPackageFileButton v-if="!courses.length" :prominent="!canCompose && !skillId" />
      </template>
    </EmptyState>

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
