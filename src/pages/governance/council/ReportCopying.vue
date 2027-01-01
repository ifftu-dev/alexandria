<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { AppButton, EmptyState } from '@/components/ui'
import { spanLength } from '@/utils/shortAge'
import { errorKey, useCouncils } from './useCouncils'
import type { CouncilCitableCourse, CouncilReportOptions } from '@/types'

/** A paragraph of one lesson, both counted from 0. */
interface Spot { lesson: number; paragraph: number }
type Side = 'theirs' | 'mine'

const MAX_MATCHES = 10
const route = useRoute()
const router = useRouter()
const { t, locale } = useI18n()
const { failure, busy, reportOptions, report } = useCouncils()

const courseId = computed(() => String(route.params.id))
const options = ref<CouncilReportOptions | null>(null)
const loadFailure = ref('')
const ownId = ref('')
const lesson = ref<Record<Side, number>>({ theirs: 0, mine: 0 })
const picked = ref<Record<Side, Spot | null>>({ theirs: null, mine: null })
const pairs = ref<Record<Side, Spot>[]>([])
const statement = ref('')

onMounted(async () => {
  try {
    options.value = await reportOptions(courseId.value)
    ownId.value = options.value.own[0]?.id ?? ''
  } catch (e) { loadFailure.value = errorKey(e) }
})
// One report compares two courses.
watch(ownId, () => { lesson.value.mine = 0; picked.value.mine = null; pairs.value = [] })

const day = (at: number) => new Date(at * 1000).toLocaleDateString(locale.value, { month: 'short', day: 'numeric' })
const author = computed(() => options.value?.author_name ?? t('governance.someone'))
const own = computed(() => options.value?.own.find(c => c.id === ownId.value))
const sides = computed((): { key: Side; course: CouncilCitableCourse; by: string }[] => (options.value && own.value ? [
  { key: 'theirs', course: options.value.course, by: t('governance.report.theirs', { name: author.value, date: day(options.value.course.published_at) }) },
  { key: 'mine', course: own.value, by: t('governance.report.yours', { date: day(own.value.published_at) }) },
] : []))
const isPicked = (side: Side, paragraph: number) => picked.value[side]?.lesson === lesson.value[side] && picked.value[side]?.paragraph === paragraph
const used = (side: Side, paragraph: number) => pairs.value.some(p => p[side].lesson === lesson.value[side] && p[side].paragraph === paragraph)
const text = (side: Side, spot: Spot) => sides.value.find(s => s.key === side)?.course.lessons[spot.lesson]
const same = (a: Spot, b: Spot) => a.lesson === b.lesson && a.paragraph === b.paragraph
const canAdd = computed(() => {
  const { theirs, mine } = picked.value
  return !!theirs && !!mine && pairs.value.length < MAX_MATCHES && !pairs.value.some(p => same(p.theirs, theirs) && same(p.mine, mine))
})
function add() {
  const { theirs, mine } = picked.value
  if (!canAdd.value || !theirs || !mine) return
  pairs.value.push({ theirs, mine })
  picked.value = { theirs: null, mine: null }
}
async function send() {
  if (!options.value || !own.value) return
  const matches = pairs.value.map(p => ({ lesson_id: text('theirs', p.theirs)!.id, paragraph: p.theirs.paragraph, source_lesson_id: text('mine', p.mine)!.id, source_paragraph: p.mine.paragraph }))
  try {
    const id = await report(options.value.council_id, options.value.course.cid, own.value.cid, matches, statement.value)
    void router.replace(`/community/reports/${id}`)
  } catch { /* failure is shown */ }
}
</script>
<template>
  <div class="mx-auto max-w-5xl">
    <router-link :to="`/courses/${courseId}`" class="page-back mb-3 inline-flex items-center gap-2 text-xs text-muted-foreground hover:text-foreground"><span class="rtl:-scale-x-100" aria-hidden="true">←</span> {{ options?.course.title ?? $t('courses.index.title') }}</router-link>
    <h1 class="text-xl font-bold sm:text-2xl">{{ $t('governance.report.title') }}</h1>
    <p v-if="loadFailure" role="alert" class="mt-4 rounded-xl bg-error/10 p-3 text-sm text-error">{{ $t(loadFailure) }}</p>
    <template v-else-if="options">
      <EmptyState v-if="options.paused_until" class="mt-6" illustration="vote" compact :title="$t('governance.report.pausedTitle')" :description="$t('governance.report.pausedBody', { date: day(options.paused_until) })" />
      <EmptyState v-else-if="!own" class="mt-6" illustration="vote" compact :title="$t('governance.report.noneTitle')" :description="$t('governance.report.noneBody')" />
      <EmptyState v-else-if="!options.course.lessons.length" class="mt-6" illustration="vote" compact :title="$t('governance.report.noText')" />
      <template v-else>
        <p class="mt-1 text-sm text-muted-foreground">{{ $t('governance.report.intro', { name: author, left: spanLength(t, options.reply_secs) }) }}</p>
        <section class="mt-4 rounded-xl bg-card p-4 shadow-sm sm:p-6">
          <h2 class="text-sm font-semibold">{{ $t('governance.report.choose') }}</h2>
          <div class="mt-3 grid gap-5 sm:grid-cols-2 sm:gap-6">
            <div v-for="s in sides" :key="s.key" class="min-w-0">
              <select v-if="s.key === 'mine' && options.own.length > 1" v-model="ownId" class="input w-full font-semibold" style="font-size:.8125rem;padding:.4rem .65rem" :aria-label="$t('governance.report.yourCourse')"><option v-for="c in options.own" :key="c.id" :value="c.id">{{ c.title }}</option></select>
              <p v-else class="truncate text-sm font-semibold">{{ s.course.title }}</p>
              <p class="text-xs text-muted-foreground">{{ s.by }}</p>
              <select v-model="lesson[s.key]" class="input mt-2 w-full" style="font-size:.8125rem;padding:.4rem .65rem" :aria-label="$t('governance.report.lessonIn', { course: s.course.title })"><option v-for="(l, i) in s.course.lessons" :key="l.id" :value="i">{{ i + 1 }}. {{ l.title }}</option></select>
              <div class="mt-2 max-h-96 space-y-1.5 overflow-y-auto" role="radiogroup" :aria-label="$t('governance.report.passageIn', { course: s.course.title })">
                <button v-for="(p, i) in s.course.lessons[lesson[s.key]]?.paragraphs" :key="i" type="button" role="radio" :aria-checked="isPicked(s.key, i)" class="block w-full break-words rounded-lg border-2 px-3 py-2 text-start text-sm leading-6" :class="isPicked(s.key, i) ? 'border-primary bg-primary/10' : used(s.key, i) ? 'border-transparent bg-warning/15' : 'border-transparent bg-muted/40 hover:border-border'" @click="picked[s.key] = { lesson: lesson[s.key], paragraph: i }">{{ p }}</button>
              </div>
            </div>
          </div>
          <AppButton class="mt-4 w-full sm:w-auto" variant="outline" :disabled="!canAdd" @click="add">{{ $t('governance.report.add') }}</AppButton>
          <p v-if="pairs.length === MAX_MATCHES" class="mt-2 text-xs text-muted-foreground">{{ $t('governance.report.limit', { count: MAX_MATCHES }) }}</p>
        </section>
        <section class="mt-4 rounded-xl bg-card p-4 shadow-sm sm:p-6">
          <h2 class="text-sm font-semibold">{{ $t('governance.report.matches', { count: pairs.length }, pairs.length) }}</h2>
          <ul class="mt-1 divide-y divide-border/50">
            <li v-for="(p, i) in pairs" :key="i" class="flex items-start gap-3 py-2.5">
              <div class="min-w-0 flex-1"><p class="text-xs text-muted-foreground">{{ $t('governance.report.pair', { lesson: text('theirs', p.theirs)?.title, paragraph: p.theirs.paragraph + 1, source: text('mine', p.mine)?.title, own: p.mine.paragraph + 1 }) }}</p><p class="line-clamp-1 text-sm">{{ text('theirs', p.theirs)?.paragraphs[p.theirs.paragraph] }}</p></div>
              <button type="button" class="p-1 text-xs font-medium text-muted-foreground hover:text-foreground" @click="pairs.splice(i, 1)">{{ $t('governance.report.remove') }}</button>
            </li>
          </ul>
          <label class="mt-3 block text-sm font-medium">{{ $t('governance.report.what') }}<textarea v-model="statement" rows="3" maxlength="2000" class="input mt-1.5 w-full resize-y" style="font-size:.875rem;padding:.5rem .75rem" /></label>
          <p class="mt-2 text-xs text-muted-foreground">{{ $t('governance.report.becomesPublic') }}</p>
          <p v-if="failure" role="alert" class="mt-3 rounded-xl bg-error/10 p-3 text-sm text-error">{{ $t(failure) }}</p>
          <AppButton class="mt-3 w-full sm:w-auto" :loading="busy" :disabled="!pairs.length || !statement.trim()" @click="send">{{ $t('governance.report.send', { name: author }) }}</AppButton>
        </section>
      </template>
    </template>
  </div>
</template>
