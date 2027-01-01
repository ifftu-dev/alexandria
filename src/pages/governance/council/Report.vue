<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { EmptyState } from '@/components/ui'
import TestCouncilNote from './TestCouncilNote.vue'
import PersonAvatar from './PersonAvatar.vue'
import ReportPanel from './ReportPanel.vue'
import { personById, personName, useCouncils } from './useCouncils'
import type { CouncilReportAction } from '@/types'

const SHOWN = 2
const route = useRoute()
const { t, locale } = useI18n()
const { view, now, councils, failure, busy, act } = useCouncils()

const council = computed(() => councils.value.find(c => c.reports.some(x => x.id === route.params.id)))
const r = computed(() => council.value?.reports.find(x => x.id === route.params.id))
const person = (id: string) => (council.value ? personById(council.value, id) : undefined)
const author = computed(() => person(r.value?.course.author_id ?? ''))
const reporter = computed(() => person(r.value?.source.author_id ?? ''))
/** Before the council is asked, only the two authors have the report. */
const between = computed(() => r.value?.stage === 'reply' || r.value?.stage === 'withdrawn')
const closed = computed(() => r.value?.stage === 'ruled' || r.value?.stage === 'no_ruling')
const privacy = computed(() => {
  if (!r.value || r.value.public) return ''
  if (between.value) return t('governance.case.privateTwo', { name: personName(t, author.value?.is_you ? reporter.value : author.value) })
  return t(closed.value ? 'governance.case.privateClosed' : 'governance.case.privateCouncil')
})
const steps = ['report', 'reply', 'review', 'ruling'] as const
const at = computed(() => {
  switch (r.value?.stage) {
    case 'reply': return 1
    case 'review': case 'opening': return 2
    case 'appeal': return 3
    default: return 4
  }
})
const showAll = ref(false)
const matches = computed(() => (showAll.value ? r.value?.matches : r.value?.matches.slice(0, SHOWN)) ?? [])
const day = (seconds: number) => new Date(seconds * 1000).toLocaleDateString(locale.value, { month: 'short', day: 'numeric' })
const said = computed(() => [
  { person: reporter.value, role: t('governance.case.reportedIt'), body: r.value?.statement },
  { person: author.value, role: t('governance.case.author'), body: r.value?.reply },
].filter(s => s.body))
/** The new version matters while someone still has to judge it. */
const showsFix = computed(() => !!r.value?.fixed_at && !r.value.fix_accepted && r.value.stage !== 'withdrawn')
async function run(action: CouncilReportAction) {
  if (!council.value || !r.value) return
  try { await act(council.value.id, r.value.id, action) } catch { /* failure is shown */ }
}
</script>
<template>
  <div class="mx-auto max-w-6xl">
    <router-link :to="{ path: '/community', query: { council: council?.id } }" class="page-back mb-3 inline-flex items-center gap-2 text-xs text-muted-foreground hover:text-foreground"><span class="rtl:-scale-x-100" aria-hidden="true">←</span> {{ $t('nav.primary.community') }}</router-link>
    <p v-if="failure" role="alert" class="mb-4 rounded-xl bg-error/10 p-3 text-sm text-error">{{ $t(failure) }}</p>
    <EmptyState v-if="view && !(council && r)" illustration="vote" compact :title="$t('governance.case.notFound')" />
    <template v-else-if="council && r">
      <TestCouncilNote v-if="!between" class="mb-4" />
      <div class="flex flex-col gap-4 lg:grid lg:grid-cols-[minmax(0,1fr)_19rem] lg:items-start lg:gap-6">
        <div class="contents min-w-0 lg:block lg:space-y-4">
          <article class="order-1 rounded-xl bg-card p-4 shadow-sm sm:p-6">
            <p class="text-xs font-medium text-muted-foreground">{{ $t('governance.kind.report') }}</p>
            <h1 class="mt-1.5 break-words text-xl font-bold leading-snug sm:text-2xl">{{ $t('governance.case.question', { course: r.course.title, source: r.source.title }) }}</h1>
            <p class="mt-2 text-sm text-muted-foreground">{{ $t('governance.case.about', { author: personName(t, author), reporter: personName(t, reporter) }) }}</p>
            <p v-if="privacy" class="mt-3 flex items-start gap-2 text-xs text-muted-foreground"><svg class="mt-px h-3.5 w-3.5 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></svg>{{ privacy }}</p>
            <ol v-if="r.stage !== 'withdrawn'" class="mt-5 flex items-center gap-2 text-xs" :aria-label="$t('governance.stage.label')">
              <template v-for="(s, i) in steps" :key="s">
                <li class="flex items-center gap-1.5 font-medium" :aria-label="$t(`governance.case.step.${s}`)" :aria-current="i === at ? 'step' : undefined" :class="i === at ? 'text-primary' : i < at ? 'text-foreground' : 'text-muted-foreground'"><span class="flex h-5 w-5 items-center justify-center rounded-full text-[10px] font-bold" :class="i === at ? 'bg-primary text-primary-foreground' : i < at ? 'bg-success/15 text-green-700 dark:text-green-400' : 'bg-foreground/10'">{{ i < at ? '✓' : i + 1 }}</span><span :class="i === Math.min(at, 3) ? '' : 'hidden sm:inline'">{{ $t(`governance.case.step.${s}`) }}</span></li>
                <li v-if="i < 3" class="h-px min-w-2 flex-1 bg-border" aria-hidden="true" />
              </template>
            </ol>
          </article>

          <section v-if="showsFix" class="order-3 rounded-xl bg-card p-4 shadow-sm sm:p-6">
            <h2 class="text-sm font-semibold">{{ $t('governance.case.newVersion') }} <span class="font-normal text-muted-foreground">· {{ day(r.fixed_at!) }}</span></h2>
            <div v-for="l in r.fixed_lessons" :key="l.id" class="mt-3 max-h-96 overflow-y-auto rounded-lg bg-muted/40 p-3"><p class="text-xs font-semibold">{{ l.title }}</p><p v-for="(p, i) in l.paragraphs" :key="i" class="mt-1.5 break-words text-sm leading-6">{{ p }}</p></div>
            <p v-if="r.removed_lessons.length" class="mt-3 break-words text-sm text-muted-foreground">{{ $t('governance.case.removedLessons', { lessons: r.removed_lessons.join(', ') }) }}</p>
          </section>

          <section class="order-3 rounded-xl bg-card p-4 shadow-sm sm:p-6">
            <h2 class="text-sm font-semibold">{{ $t('governance.case.passages') }} <span class="font-normal text-muted-foreground">· {{ r.matches.length }}</span></h2>
            <div v-for="(m, i) in matches" :key="i" class="mt-3 grid gap-2 sm:grid-cols-2 sm:gap-3">
              <div class="rounded-lg bg-muted/40 p-3"><p class="text-xs font-semibold">{{ r.course.title }}</p><p class="text-xs text-muted-foreground">{{ $t('governance.case.where', { lesson: m.lesson, paragraph: m.paragraph, date: day(r.course.published_at) }) }}</p><p class="mt-1.5 break-words text-sm leading-6">{{ m.text }}</p></div>
              <div class="rounded-lg bg-muted/40 p-3"><p class="text-xs font-semibold">{{ r.source.title }}</p><p class="text-xs text-muted-foreground">{{ $t('governance.case.where', { lesson: m.source_lesson, paragraph: m.source_paragraph, date: day(r.source.published_at) }) }}</p><p class="mt-1.5 break-words text-sm leading-6">{{ m.source_text }}</p></div>
            </div>
            <button v-if="matches.length < r.matches.length" type="button" class="mt-3 text-xs font-medium text-primary hover:underline" @click="showAll = true">{{ $t('governance.case.showMore', { count: r.matches.length - matches.length }) }}</button>
          </section>

          <section class="order-4 rounded-xl bg-card p-4 shadow-sm sm:p-6">
            <h2 class="text-sm font-semibold">{{ said.length > 1 ? $t('governance.case.bothSides') : $t('governance.case.says', { name: personName(t, reporter) }) }}</h2>
            <div v-for="s in said" :key="s.role" class="mt-3 flex gap-3"><PersonAvatar :person="s.person" :size="28" /><div class="min-w-0"><p class="text-sm font-semibold">{{ personName(t, s.person) }} <span class="ms-1 text-xs font-normal text-muted-foreground">{{ s.role }}</span></p><p class="whitespace-pre-wrap break-words text-sm leading-6 text-foreground/90">{{ s.body }}</p></div></div>
          </section>
        </div>

        <aside class="contents lg:block lg:space-y-4">
          <ReportPanel :key="r.id" class="order-2" :council="council" :report="r" :now="now" :busy="busy" @act="run" />
          <section v-if="r.reviews.length" class="order-5 rounded-xl bg-card p-4 shadow-sm sm:p-5">
            <h2 class="text-sm font-semibold">{{ $t('governance.case.reviewers') }}</h2>
            <ul class="mt-1 divide-y divide-border/50">
              <li v-for="x in r.reviews" :key="x.person_id" class="py-2.5">
                <div class="flex flex-wrap items-center gap-x-2.5"><PersonAvatar :person="person(x.person_id)" :size="26" /><span class="min-w-0 flex-auto truncate text-sm">{{ personName(t, person(x.person_id)) }}<span v-if="person(x.person_id)?.is_you" class="text-muted-foreground"> ({{ $t('governance.you') }})</span></span><span class="text-xs font-medium text-muted-foreground" :class="{ 'ps-9': x.finding }">{{ x.finding ? $t(`governance.finding.${x.finding}`) : $t(x.signed ? 'governance.case.signed' : 'governance.ballot.notYet') }}</span></div>
                <p v-if="x.reason" class="mt-1 break-words ps-9 text-xs leading-relaxed text-muted-foreground">{{ x.reason }}</p>
              </li>
            </ul>
          </section>
        </aside>
      </div>
    </template>
  </div>
</template>
