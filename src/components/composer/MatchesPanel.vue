<script setup lang="ts">
// Passages the course shares with other courses, side by side. It warns and
// never blocks: the author credits, edits or publishes as it is.
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton, AppSpinner } from '@/components/ui'
import { creditLine } from '@/utils/credits'
import { timeAgo } from '@/utils/timeAgo'
import type { CourseMatches, Element, LessonMatch, SourceUse } from '@/types'

const props = defineProps<{ courseId: string; lessons: Element[] }>()
const emit = defineEmits<{ credited: [Element]; edit: [Element] }>()

/** Matches open at once. A much-copied course would bury the rest of the page. */
const SHOWN = 3

const { t, locale } = useI18n()
const { invoke } = useLocalApi()
const found = ref<CourseMatches | null>(null)
const checking = ref(false)
const failed = ref(false)
const error = ref('')
const saving = ref<LessonMatch | null>(null)
const all = ref(false)

const open = computed(() => found.value?.matches.filter(match => !match.credited) ?? [])
const shown = computed(() => all.value ? open.value : open.value.slice(0, SHOWN))
const credited = computed(() => found.value?.matches.filter(match => match.credited) ?? [])
const compared = computed(() => {
  const { compared: count, updated_at } = found.value ?? { compared: 0, updated_at: null }
  if (!count || updated_at === null) return t('credits.matches.nothingYet')
  return t('credits.matches.compared', { count, when: timeAgo(updated_at, locale.value) }, count)
})

async function check() {
  if (checking.value) return
  checking.value = true
  failed.value = false
  error.value = ''
  try {
    found.value = await invoke<CourseMatches>('course_matches', { courseId: props.courseId })
  } catch {
    failed.value = true
  } finally {
    checking.value = false
  }
}

async function credit(match: LessonMatch, use: SourceUse) {
  const lesson = props.lessons.find(item => item.id === match.lesson_id)
  if (!lesson || saving.value) return
  saving.value = match
  error.value = ''
  try {
    const sources = [...lesson.sources ?? [], { ...match.credit, use }]
    emit('credited', await invoke<Element>('update_element', { elementId: lesson.id, req: { sources } }))
    // A credit that names the course covers all of its lessons.
    for (const other of found.value?.matches ?? []) {
      const same = match.credit.ref ? other.course_id === match.course_id : other.credit.title === match.credit.title
      if (other.lesson_id === match.lesson_id && same) other.credited = true
    }
  } catch (e) {
    error.value = String(e)
  } finally {
    saving.value = null
  }
}

function edit(match: LessonMatch) {
  const lesson = props.lessons.find(item => item.id === match.lesson_id)
  if (lesson) emit('edit', lesson)
}

onMounted(check)
defineExpose({ check, open })
</script>

<template>
  <section class="rounded-xl border border-border bg-card p-4 sm:p-5" :aria-busy="checking" data-matches-panel>
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0 flex-1 basis-60">
        <h3 class="font-semibold">{{ $t('credits.matches.heading') }}</h3>
        <p v-if="found" class="mt-1 text-sm text-muted-foreground">{{ compared }}</p>
        <p v-if="found?.waiting" class="mt-1 text-xs text-muted-foreground">{{ $t('credits.matches.waiting', { count: found.waiting }, found.waiting) }}</p>
      </div>
      <AppButton variant="outline" size="sm" :loading="checking" @click="check">{{ $t('credits.matches.again') }}</AppButton>
    </div>

    <p v-if="failed" role="alert" class="mt-3 text-sm text-error">{{ $t('credits.matches.failed') }}</p>
    <div v-else-if="!found" class="flex items-center gap-2 py-4 text-sm text-muted-foreground" role="status"><AppSpinner />{{ $t('credits.matches.checking') }}</div>
    <template v-else>
      <p v-if="found.compared && !found.matches.length" class="mt-4 text-sm" data-no-matches>{{ $t('credits.matches.none') }}</p>
      <article
        v-for="match in shown"
        :key="`${match.lesson_id} ${match.credit.ref?.lesson_id ?? match.course_id} ${match.credit.title}`"
        class="mt-4 rounded-lg bg-muted/40 p-3 sm:p-4"
        data-open-match
      >
        <h4 class="break-words text-sm font-semibold">{{ $t('credits.matches.uncredited', { lesson: match.lesson_title }, match.total) }}</h4>
        <div v-for="(passage, index) in match.passages" :key="index" class="mt-3 grid gap-3 sm:grid-cols-2 sm:gap-4">
          <div v-for="side in (['ours', 'theirs'] as const)" :key="side" class="min-w-0">
            <p v-if="!index" class="mb-1 break-words text-xs font-medium text-muted-foreground">{{ side === 'ours' ? $t('credits.matches.yours') : creditLine(match.credit, $t) }}</p>
            <p class="break-words text-sm leading-6" dir="auto"><span class="text-muted-foreground">{{ passage[side].before }}</span><mark class="match">{{ passage[side].passage }}</mark><span class="text-muted-foreground">{{ passage[side].after }}</span></p>
          </div>
        </div>
        <p v-if="match.total > match.passages.length" class="mt-2 text-xs text-muted-foreground">{{ $t('credits.matches.morePassages', { count: match.total - match.passages.length }, match.total - match.passages.length) }}</p>
        <div class="mt-4 flex flex-wrap gap-2">
          <AppButton size="sm" :loading="saving === match" :disabled="saving !== null" @click="credit(match, match.credit.use)">{{ $t('credits.add') }}</AppButton>
          <AppButton size="sm" variant="outline" :disabled="saving !== null" @click="credit(match, 'permission')">{{ $t('credits.matches.permission') }}</AppButton>
          <AppButton size="sm" variant="ghost" :disabled="saving !== null" @click="edit(match)">{{ $t('credits.matches.edit') }}</AppButton>
        </div>
      </article>
      <AppButton v-if="open.length > shown.length" variant="ghost" size="sm" class="mt-3" @click="all = true">{{ $t('credits.matches.showAll', { count: open.length }) }}</AppButton>
      <ul v-if="credited.length" class="mt-2 divide-y divide-border/60">
        <li v-for="(match, index) in credited" :key="index" class="flex items-center gap-3 px-1 py-3 text-sm" data-credited-match>
          <span class="text-success-text" aria-hidden="true">✓</span>
          <i18n-t keypath="credits.matches.matches" tag="span" scope="global" class="min-w-0 flex-1 break-words text-muted-foreground">
            <template #lesson><span class="text-foreground">{{ match.lesson_title }}</span></template>
            <template #source>{{ creditLine(match.credit, $t) }}</template>
          </i18n-t>
          <span class="shrink-0 text-xs text-muted-foreground">{{ $t('credits.matches.credited') }}</span>
        </li>
      </ul>
      <p v-if="error" role="alert" class="mt-3 text-sm text-error">{{ error }}</p>
      <p class="mt-3 text-xs text-muted-foreground">{{ $t('credits.matches.note') }}</p>
    </template>
  </section>
</template>

<style scoped>
.match {
  padding-block: 0.1em;
  border-radius: 3px;
  background: color-mix(in srgb, var(--app-primary) 20%, transparent);
  color: inherit;
  box-decoration-break: clone;
}
</style>
