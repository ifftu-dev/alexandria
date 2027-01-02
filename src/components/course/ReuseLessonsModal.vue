<script setup lang="ts">
// Copies lessons of someone else's course into one of your own, credited.
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles } from '@/composables/useProfiles'
import { AppButton, AppModal, AppSpinner } from '@/components/ui'
import { creditLine } from '@/utils/credits'
import type { Course, ReusableLesson } from '@/types'

const props = defineProps<{ course: Course }>()
const emit = defineEmits<{ close: [] }>()

const { invoke } = useLocalApi()
const { stakeAddress } = useProfiles()
const router = useRouter()

const lessons = ref<ReusableLesson[] | null>(null)
const ownCourses = ref<Course[]>([])
const chosen = ref<string[]>([])
/** The course to copy into; empty for a new one. */
const target = ref('')
const copying = ref(false)
const error = ref('')

const picked = computed(() => (lessons.value ?? []).filter(lesson => chosen.value.includes(lesson.id)))

onMounted(async () => {
  try {
    const [found, courses] = await Promise.all([
      invoke<ReusableLesson[]>('reusable_lessons', { courseId: props.course.id }),
      invoke<Course[]>('list_courses', {}),
    ])
    lessons.value = found
    ownCourses.value = courses.filter(c => c.author_address === stakeAddress.value && c.kind === 'course')
    target.value = ownCourses.value.find(c => c.status === 'draft')?.id ?? ''
    const [only, ...others] = found.filter(lesson => !lesson.refusal)
    if (only && !others.length) chosen.value = [only.id]
  } catch (e) {
    lessons.value = []
    error.value = String(e)
  }
})

async function copy() {
  copying.value = true
  error.value = ''
  try {
    const id = await invoke<string>('reuse_lessons', {
      courseId: props.course.id,
      lessonIds: picked.value.map(lesson => lesson.id),
      targetCourseId: target.value || null,
    })
    await router.push(`/instructor/composer/${id}`)
  } catch (e) {
    error.value = String(e)
  } finally {
    copying.value = false
  }
}
</script>

<template>
  <AppModal open :title="$t('credits.reuse.open')" max-width="34rem" @close="emit('close')">
    <div v-if="!lessons" class="flex justify-center py-8"><AppSpinner /></div>
    <div v-else class="space-y-5">
      <fieldset>
        <legend class="mb-2 text-sm font-medium">{{ $t('credits.reuse.lessons') }}</legend>
        <label
          v-for="lesson in lessons"
          :key="lesson.id"
          class="flex items-center gap-3 border-b border-border/60 py-2.5 text-sm"
          :class="{ 'text-muted-foreground': lesson.refusal }"
        >
          <input v-model="chosen" type="checkbox" :value="lesson.id" :disabled="lesson.refusal !== null || copying" class="h-4 w-4 accent-primary">
          <span class="min-w-0 flex-1 break-words">{{ lesson.title }}<span v-if="lesson.refusal" class="block text-xs">{{ $t(`credits.reuse.refusal.${lesson.refusal}`) }}</span></span>
          <span v-if="!lesson.refusal && lesson.credit.licence" class="shrink-0 text-xs text-muted-foreground">{{ $t(`credits.licence.${lesson.credit.licence}.name`) }}</span>
        </label>
      </fieldset>
      <label class="block text-sm font-medium">{{ $t('credits.reuse.into') }}
        <select v-model="target" class="input mt-1.5 w-full" :disabled="copying">
          <option v-for="own in ownCourses" :key="own.id" :value="own.id">{{ own.status === 'draft' ? $t('credits.reuse.draft', { title: own.title }) : own.title }}</option>
          <option value="">{{ $t('credits.reuse.newCourse') }}</option>
        </select>
      </label>
      <div v-if="picked.length" class="rounded-lg bg-muted/50 p-3 text-sm">
        <p class="font-medium">{{ $t('credits.reuse.added') }}</p>
        <p v-for="lesson in picked" :key="lesson.id" class="mt-0.5 break-words text-muted-foreground">
          {{ $t('credits.reuse.credit', { lesson: lesson.title, credit: creditLine(lesson.credit, $t), use: $t(`credits.use.${lesson.credit.use}`) }) }}
        </p>
      </div>
      <p v-if="error" role="alert" class="text-sm text-error">{{ error.includes('reuse_unavailable') ? $t('credits.reuse.unavailable') : error }}</p>
      <div class="flex justify-end gap-2">
        <AppButton variant="ghost" @click="emit('close')">{{ $t('common.actions.cancel') }}</AppButton>
        <AppButton :disabled="!picked.length" :loading="copying" @click="copy">{{ $t('credits.reuse.copy', { count: picked.length }, picked.length) }}</AppButton>
      </div>
    </div>
  </AppModal>
</template>
