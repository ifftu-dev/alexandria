<script setup lang="ts">
// Instructor's authored courses & tutorials, with entry points into
// the composer.
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useProfiles } from '@/composables/useProfiles'
import { AppButton, EmptyState, StatusBadge, MotionList } from '@/components/ui'
import PersonByline from '@/components/ui/PersonByline.vue'
import { courseLead } from '@/utils/byline'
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

/** The assigned course's team, from the local copy when there is one. */
function assignedTeam(courseId: string, ownerDid: string) {
  const course = courses.value.find(c => c.id === courseId)
  return course
    ? { lead: courseLead(course), co: course.co_instructors ?? [] }
    : { lead: { did: ownerDid }, co: [] }
}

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

    <section v-if="assigned.length" class="grid gap-3 sm:grid-cols-2">
      <RouterLink v-for="row in assigned" :key="row.course_id" :to="{ path: '/instructor/inbox', query: { course: row.course_id } }" class="rounded-xl border border-border bg-card p-4">
        <strong>{{ row.course_title }}</strong>
        <div class="mt-1 text-xs text-muted-foreground"><PersonByline v-bind="assignedTeam(row.course_id, row.owner_did)" bare /></div>
        <span class="block text-sm text-primary">{{ $t('nav.primary.inbox') }}</span>
      </RouterLink>
    </section>
    <div v-if="isInstructor" class="rounded-xl border border-border bg-card p-4">
      <p class="mb-3 text-sm text-muted-foreground">{{ $t('instructor.myCourses.examplesNote') }}</p>
      <AppButton variant="outline" size="sm" :disabled="importing" @click="loadExamples">{{ importing ? $t('common.actions.loading') : $t('instructor.myCourses.loadExamples') }}</AppButton>
      <AppButton class="ms-2" variant="outline" size="sm" :disabled="importing" @click="loadPluginShowcase">{{ importing ? $t('common.actions.loading') : $t('instructor.myCourses.loadPluginShowcase') }}</AppButton>
      <p class="mt-2 text-sm text-muted-foreground">{{ $t('instructor.myCourses.pluginShowcaseNote') }}</p>
      <p v-if="importError" role="alert" class="mt-2 text-sm text-error">{{ importError }}</p>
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

    <MotionList
      v-else
      appear
      class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3"
    >
      <button
        v-for="course in mine"
        :key="course.id"
        class="pressable rounded-xl border border-border bg-card p-5 text-start hover:border-primary/50 [--press-scale:0.985]"
        @click="router.push(`/instructor/composer/${course.id}`)"
      >
        <div class="mb-2 flex items-center gap-2">
          <StatusBadge :status="course.status" />
          <span class="rounded-full bg-muted px-2 py-0.5 text-[10px] font-medium uppercase tracking-wide text-muted-foreground">
            {{ course.kind }}
          </span>
        </div>
        <h3 class="font-semibold text-foreground line-clamp-1">{{ course.title }}</h3>
        <div class="mt-1 text-xs text-muted-foreground"><PersonByline :lead="courseLead(course)" :co="course.co_instructors" bare /></div>
        <p v-if="course.description" class="mt-1 text-sm text-muted-foreground line-clamp-2">
          {{ course.description }}
        </p>
        <p class="mt-2 text-xs text-muted-foreground">{{ $t('instructor.myCourses.updated', { date: course.updated_at.slice(0, 10) }) }}</p>
      </button>
    </MotionList>
  </div>
</template>
