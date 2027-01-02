<script setup lang="ts">
// Says that most of a course is also in another one without credit, and shows
// the passages. It never says who wrote them first. `compareWith` opens the
// passages shared with that course, which a notification links to.
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppModal, AppSpinner } from '@/components/ui'
import SharedPassages from './SharedPassages.vue'
import { creditLine } from '@/utils/credits'
import type { CourseOverlap, LessonMatch } from '@/types'

const props = defineProps<{ courseId: string; courseTitle: string; compareWith?: string; quiet?: boolean }>()
const { locale } = useI18n()
const { invoke } = useLocalApi()
const overlap = ref<CourseOverlap | null>(null)
const open = ref(false)
const failed = ref(false)
const matches = ref<LessonMatch[] | null>(null)

const day = (at: number) => new Date(at * 1000).toLocaleDateString(locale.value, { month: 'short', day: 'numeric', year: 'numeric' })

async function compare(otherId: string) {
  open.value = true
  failed.value = false
  matches.value = null
  try {
    matches.value = await invoke<LessonMatch[]>('course_overlap_passages', { courseId: props.courseId, otherId })
  } catch { failed.value = true }
}

onMounted(async () => {
  if (props.compareWith) void compare(props.compareWith)
  overlap.value = await invoke<CourseOverlap | null>('course_overlap', { courseId: props.courseId }).catch(() => null)
})
</script>

<template>
  <section v-if="overlap && !quiet" class="flex items-start gap-3 rounded-xl border border-border bg-card p-4" role="note" data-course-match-note>
    <svg class="mt-0.5 h-5 w-5 shrink-0 text-muted-foreground" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><rect x="3" y="3" width="12" height="14" rx="2" /><path d="M9 21h10a2 2 0 002-2V8" stroke-linecap="round" /><path d="M6.500 8h5M6.500 11.500h5" stroke-linecap="round" /></svg>
    <div class="min-w-0 text-sm">
      <p class="font-semibold">{{ $t('credits.overlap.title') }}</p>
      <i18n-t :keypath="overlap.other_author ? 'credits.overlap.bodyBy' : 'credits.overlap.body'" tag="p" scope="global" class="mt-0.5 break-words text-muted-foreground">
        <template #course><router-link :to="`/courses/${overlap.other_id}`" class="font-medium text-primary hover:underline">{{ overlap.other_title }}</router-link></template>
        <template #author>{{ overlap.other_author }}</template>
      </i18n-t>
      <p class="mt-1 break-words text-xs text-muted-foreground">{{ $t('credits.overlap.firstSeen', { other: overlap.other_title, otherDate: day(overlap.other_first_seen), date: day(overlap.first_seen) }) }}</p>
      <p class="mt-2"><button type="button" class="font-medium text-primary hover:underline" @click="compare(overlap.other_id)">{{ $t('credits.overlap.compare') }}</button></p>
    </div>
  </section>
  <AppModal :open="open" :title="$t('credits.overlap.passages')" max-width="52rem" @close="open = false">
    <div data-course-match-passages>
      <p v-if="failed" role="alert" class="text-sm text-error">{{ $t('credits.overlap.failed') }}</p>
      <div v-else-if="!matches" class="flex items-center gap-2 py-4 text-sm text-muted-foreground" role="status"><AppSpinner />{{ $t('credits.overlap.comparing') }}</div>
      <p v-else-if="!matches.length" class="text-sm">{{ $t('credits.overlap.none') }}</p>
      <template v-else>
        <p class="text-sm text-muted-foreground">{{ $t('credits.overlap.neutral') }}</p>
        <article v-for="(match, index) in matches" :key="index" class="mt-4 rounded-lg bg-muted/40 p-3 sm:p-4">
          <h3 class="break-words text-sm font-semibold">{{ match.lesson_title }}</h3>
          <SharedPassages :passages="match.passages" :total="match.total" :ours="courseTitle" :theirs="creditLine(match.credit, $t)" />
        </article>
      </template>
    </div>
  </AppModal>
</template>
