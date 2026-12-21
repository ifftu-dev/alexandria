<script setup lang="ts">
// Instructor's authored courses & tutorials, with entry points into
// the composer.
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useProfiles } from '@/composables/useProfiles'
import { AppButton, EmptyState, MotionList } from '@/components/ui'
import PersonByline from '@/components/ui/PersonByline.vue'
import CourseTeachingByline from '@/components/course/CourseTeachingByline.vue'
import CourseThumb from '@/components/course/CourseThumb.vue'
import { teachingProfilePath } from '@/utils/byline'
import type { Course } from '@/types'

const { invoke } = useLocalApi()
const router = useRouter()
const { stakeAddress } = useProfiles()

const { isInstructor, staffCourses } = useAccountStatus()
const assigned = computed(() => staffCourses.value.filter(row => !isInstructor.value || row.capabilities.role !== 'owner'))
const courses = ref<Course[]>([])
const loading = ref(true)
const importing = ref(false)
const importError = ref('')

async function loadExamples() {
  importing.value = true
  importError.value = ''
  try {
    await invoke<number>('import_demo_courses')
    courses.value = await invoke<Course[]>('list_courses', { status: null })
  } catch (e) { importError.value = String(e) }
  finally { importing.value = false }
}

async function loadPluginShowcase() {
  importing.value = true
  importError.value = ''
  try {
    const courseId = await invoke<string>('import_plugin_demo_course')
    await invoke('install_course_plugins', { courseId })
    courses.value = await invoke<Course[]>('list_courses', { status: null })
  } catch (e) { importError.value = String(e) }
  finally { importing.value = false }
}

type Filter = 'all' | 'draft' | 'published'
const FILTERS: readonly Filter[] = ['all', 'draft', 'published']
const filter = ref<Filter>('all')
const countFor = (f: Filter) => f === 'all' ? mine.value.length : mine.value.filter(c => c.status === f).length
const shown = computed(() => filter.value === 'all' ? mine.value : mine.value.filter(c => c.status === filter.value))
const localCourse = (id: string) => courses.value.find(c => c.id === id)
const STATUSES = ['draft', 'published', 'archived']

const mine = computed(() =>
  courses.value
    .filter(c => isInstructor.value && c.author_address === stakeAddress.value)
    .sort((a, b) => b.updated_at.localeCompare(a.updated_at)),
)

onMounted(async () => {
  try {
    courses.value = await invoke<Course[]>('list_courses', { status: null })
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <div class="space-y-6">
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold text-foreground">{{ $t('instructor.myCourses.title') }}</h1>
        <p class="mt-1 text-sm text-muted-foreground">
          {{ $t('instructor.myCourses.subtitle') }}
        </p>
      </div>
      <div v-if="isInstructor && (mine.length || assigned.length)" class="flex flex-wrap gap-2">
        <AppButton size="sm" @click="router.push('/instructor/composer/new?kind=course')">
          {{ $t('instructor.myCourses.addCourse') }}
        </AppButton>
        <AppButton variant="outline" size="sm" @click="router.push('/instructor/composer/new?kind=tutorial')">
          {{ $t('instructor.myCourses.addTutorial') }}
        </AppButton>
      </div>
    </div>

    <section v-if="assigned.length" class="space-y-2" data-testid="assigned-courses">
      <h2 class="text-sm font-semibold text-muted-foreground">{{ $t('instructor.myCourses.assignedHeading') }}</h2>
      <div class="grid gap-3 sm:grid-cols-2">
        <article
          v-for="row in assigned"
          :key="row.course_id"
          class="pressable relative flex min-w-0 items-center gap-3 rounded-xl border border-border bg-card p-2.5 hover:border-primary/50"
        >
          <CourseThumb :course="localCourse(row.course_id) ?? { id: row.course_id }" class="w-28 sm:w-32" rounded="sm" />
          <div class="min-w-0 flex-1">
            <RouterLink
              :to="{ path: '/instructor/inbox', query: { course: row.course_id } }"
              class="course-card-link block truncate text-sm font-semibold leading-5 text-foreground"
            >{{ row.course_title }}</RouterLink>
            <CourseTeachingByline v-if="localCourse(row.course_id)" :course="localCourse(row.course_id)!" />
            <PersonByline
              v-else
              :lead="{ did: row.owner_did }"
              :teaching-to="row.owner_did ? teachingProfilePath(row.owner_did) : undefined"
              teaching
            />
            <span class="mt-1.5 flex flex-wrap items-center gap-2 text-xs">
              <span v-if="row.capabilities.role" class="rounded-full bg-muted px-2 py-0.5 text-muted-foreground">{{ $t('instructor.workspace.' + row.capabilities.role) }}</span>
              <span class="font-medium text-primary">{{ $t('nav.primary.inbox') }}</span>
            </span>
          </div>
        </article>
      </div>
    </section>

    <div v-if="!loading && mine.length" class="flex flex-wrap items-center gap-2" role="group" :aria-label="$t('instructor.myCourses.filterLabel')">
      <h2 class="me-2 text-sm font-semibold text-muted-foreground">{{ $t('instructor.myCourses.yoursHeading') }}</h2>
      <button
        v-for="f in FILTERS"
        :key="f"
        type="button"
        class="min-h-8 rounded-full border px-3 text-xs font-medium"
        :class="filter === f ? 'border-primary bg-primary/10 text-primary-text' : 'border-border text-muted-foreground hover:text-foreground'"
        :aria-pressed="filter === f"
        @click="filter = f"
      >{{ $t('instructor.myCourses.filter.' + f, { count: countFor(f) }) }}</button>
    </div>

    <div v-if="loading" class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
      <div v-for="i in 6" :key="i" class="h-32 animate-pulse rounded-xl bg-muted-foreground/8" />
    </div>

    <EmptyState
      illustration="books"
      v-else-if="!mine.length && !assigned.length"
      :title="$t('instructor.myCourses.emptyTitle')"
      :description="$t('instructor.myCourses.emptyDesc')"
    >
      <template #action v-if="isInstructor">
        <AppButton @click="router.push('/instructor/composer/new?kind=course')">{{ $t('instructor.myCourses.addCourse') }}</AppButton>
        <AppButton variant="outline" @click="router.push('/instructor/composer/new?kind=tutorial')">{{ $t('instructor.myCourses.addTutorial') }}</AppButton>
      </template>
    </EmptyState>

    <template v-else>
      <p v-if="mine.length && !shown.length" class="rounded-xl border border-dashed border-border px-4 py-3 text-sm text-muted-foreground">{{ $t('instructor.myCourses.filterEmpty') }}</p>
      <MotionList appear class="grid grid-cols-2 gap-3 sm:gap-4 lg:grid-cols-3">
        <article
          v-for="course in shown"
          :key="course.id"
          class="pressable relative min-w-0 overflow-hidden rounded-xl border border-border bg-card text-start hover:border-primary/50 [--press-scale:0.985]"
          data-testid="my-course"
        >
          <span class="relative block">
            <CourseThumb :course="course" rounded="none" class="w-full" />
            <span class="absolute start-2 top-2 flex flex-wrap items-center gap-1.5">
              <span class="mc-pill"><span class="mc-dot" :class="`mc-dot--${course.status}`" aria-hidden="true" />{{ STATUSES.includes(course.status) ? $t('instructor.myCourses.status.' + course.status) : course.status }}</span>
              <span v-if="course.kind === 'tutorial'" class="mc-pill uppercase tracking-wide">{{ $t('instructor.myCourses.tutorial') }}</span>
            </span>
          </span>
          <div class="p-3 sm:p-4">
            <h3 class="line-clamp-2 text-sm font-semibold text-foreground sm:line-clamp-1 sm:text-base">
              <RouterLink :to="`/instructor/composer/${course.id}`" class="course-card-link">{{ course.title }}</RouterLink>
            </h3>
            <CourseTeachingByline :course="course" class="mt-1" />
            <span class="mt-1.5 block text-xs text-muted-foreground">{{ $t('instructor.myCourses.updated', { date: course.updated_at.slice(0, 10) }) }}</span>
          </div>
        </article>
      </MotionList>
    </template>

    <div v-if="isInstructor && !loading" class="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-dashed border-border px-4 py-3 text-sm text-muted-foreground" data-testid="example-loaders">
      <span class="me-auto">{{ $t('instructor.myCourses.examplesRow') }}</span>
      <AppButton variant="ghost" size="sm" :disabled="importing" :title="$t('instructor.myCourses.examplesNote')" @click="loadExamples">{{ importing ? $t('common.actions.loading') : $t('instructor.myCourses.loadExamples') }}</AppButton>
      <AppButton variant="ghost" size="sm" :disabled="importing" :title="$t('instructor.myCourses.pluginShowcaseNote')" @click="loadPluginShowcase">{{ importing ? $t('common.actions.loading') : $t('instructor.myCourses.loadPluginShowcase') }}</AppButton>
      <p v-if="importError" role="alert" class="w-full text-sm text-error">{{ importError }}</p>
    </div>
  </div>
</template>

<style scoped>
.mc-pill {
  display: inline-flex;
  align-items: center;
  gap: .375rem;
  padding: .125rem .5rem;
  border-radius: 9999px;
  background: rgb(0 0 0 / .62);
  color: #fff;
  font-size: .6875rem;
  font-weight: 500;
  line-height: 1.25rem;
}
.mc-dot { width: .375rem; height: .375rem; border-radius: 9999px; background: #fcd34d; }
.mc-dot--published { background: #34d399; }
.mc-dot--archived { background: #cbd5e1; }
.course-card-link::after {
  content: '';
  position: absolute;
  inset: 0;
}
.course-card-link:focus-visible::after {
  outline: 2px solid var(--app-primary);
  outline-offset: -2px;
}
</style>
