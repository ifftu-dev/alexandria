<script setup lang="ts">
// Upcoming: calls open right now, the next accepted interview and sessions the
// learner planned. Classes carry no timetable, so none is shown for them.
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, EmptyState } from '@/components/ui'
import HomeInterviewCard from '@/components/interviews/HomeInterviewCard.vue'
import HubList from './HubList.vue'
import HubRow from './HubRow.vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useCandidateInterviews } from '@/composables/useCandidateInterviews'
import { useClassroom } from '@/composables/useClassroom'
import { useLocalApi } from '@/composables/useLocalApi'
import { getDestination } from '@/composables/useNavigationLayout'
import { useSetting } from '@/composables/useSettings'
import { useWorkspaces } from '@/composables/useWorkspaces'
import { callScreen } from '@/utils/callKinds'
import { parsePlannedSessions } from '@/utils/plannedSessions'
import type { ClassroomCall, TutoringSessionInfo } from '@/types'

/** A plan stays listed this long after its time, for a late start. */
const LATE_MS = 60 * 60 * 1000

const { t, locale } = useI18n()
const { invoke } = useLocalApi()
const { classrooms, lastError: classroomError, loadClassrooms } = useClassroom()
const { includesClassroom } = useWorkspaces()
const { isInstructor } = useAccountStatus()
const interviews = useCandidateInterviews()
const { hasSomething: hasInterviews, loaded: interviewsLoaded, problems: interviewProblems } = interviews
const planned = useSetting<unknown>('tutoring.planned_sessions')

const loading = ref(true)
const callsFailed = ref(false)
const sessions = ref<TutoringSessionInfo[]>([])
const inCall = ref<ReadonlySet<string>>(new Set())

async function load() {
  loading.value = true
  callsFailed.value = false
  await Promise.all([
    invoke<TutoringSessionInfo[]>('tutoring_list_sessions')
      .then((all) => { sessions.value = all }, () => { callsFailed.value = true }),
    loadClassrooms(),
  ])
  const open = await Promise.all(classrooms.value.map(async ({ id }) => {
    const call = await invoke<ClassroomCall | null>('classroom_get_active_call', { classroomId: id })
      .catch(() => { callsFailed.value = true; return null })
    return call ? [id] : []
  }))
  inCall.value = new Set(open.flat())
  loading.value = false
}
onMounted(load)

// The interview card reads its own list on opening.
function retry() {
  void load()
  void interviews.refresh()
}

const failed = computed(() => callsFailed.value || !!classroomError.value || interviewProblems.value.length > 0)
const classroomIcon = getDestination('classrooms')!.icon
const tutoringIcon = getDestination('tutoring')!.icon

const now = computed(() => [
  ...sessions.value.filter((s) => s.status === 'active').map((s) => ({
    id: s.id, to: callScreen(s), title: s.title, detail: t('tutoring.lobby.rejoinHint'), icon: tutoringIcon,
  })),
  ...classrooms.value.filter((c) => inCall.value.has(c.id) && includesClassroom(c.id)).map((c) => ({
    id: c.id, to: `/classrooms/${c.id}`, title: c.name, detail: t('classrooms.call.active'), icon: classroomIcon,
  })),
])
const time = computed(() => new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }))
// The planner that keeps these is part of Tutoring for instructors only.
const plans = computed(() => isInstructor.value
  ? (parsePlannedSessions(planned.value) ?? []).filter((plan) => Date.parse(plan.when) + LATE_MS > Date.now())
  : [])
const nothing = computed(() => !failed.value && interviewsLoaded.value && !now.value.length && !plans.value.length && !hasInterviews.value)
</script>

<template>
  <div class="mx-auto max-w-3xl space-y-6">
    <div v-if="loading" class="space-y-3" aria-busy="true">
      <div v-for="i in 2" :key="i" class="h-14 animate-pulse rounded-xl bg-muted" />
    </div>
    <template v-else>
      <div v-if="failed" role="alert" class="flex flex-wrap items-center justify-between gap-3 text-sm text-muted-foreground">
        <span>{{ t('common.pageLoadFailed') }}</span>
        <AppButton variant="outline" size="sm" class="min-h-11" @click="retry">{{ t('common.actions.retry') }}</AppButton>
      </div>
      <section v-if="now.length" data-testid="live-now" aria-labelledby="live-now-title" class="space-y-3">
        <h2 id="live-now-title" class="sr-only">{{ t('nav.live.now') }}</h2>
        <RouterLink
          v-for="call in now"
          :key="call.to"
          :to="call.to"
          class="live-call pressable"
        >
          <span class="flex items-center gap-2 text-xs font-semibold">
            <span class="size-2 rounded-full bg-emerald-200" aria-hidden="true" />
            {{ t('nav.live.now') }}
          </span>
          <svg class="live-signal" aria-hidden="true" viewBox="0 0 100 100" fill="none" stroke="currentColor">
            <circle v-for="radius in [26, 36, 46]" :key="radius" cx="50" cy="50" :r="radius" opacity=".22" />
            <svg x="36" y="36" width="28" height="28" viewBox="0 0 24 24" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.7">
              <path :d="call.icon" />
            </svg>
          </svg>
          <span class="mt-5 block text-xl font-semibold leading-tight">{{ call.title }}</span>
          <span class="mt-3 flex items-center justify-between gap-2 text-sm">
            {{ call.detail }}
            <svg class="size-8 shrink-0 rounded-full bg-white/15 p-1.5 rtl:-scale-x-100" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m9 5 7 7-7 7"/></svg>
          </span>
        </RouterLink>
      </section>
    </template>
    <HomeInterviewCard class="!mb-0" />
    <template v-if="!loading">
      <HubList v-if="plans.length" :title="t('nav.live.planned')" data-testid="live-planned">
        <HubRow v-for="plan in plans" :key="plan.id" to="/live?tab=tutoring" :title="plan.title" :detail="time.format(new Date(plan.when))" :icon="tutoringIcon" />
      </HubList>
      <EmptyState v-if="nothing" illustration="calendar" data-testid="live-empty" :title="t('nav.live.emptyTitle')" :description="t('nav.live.emptyBody')" />
    </template>
    <HubList :title="t('nav.live.join')" data-testid="live-join">
      <HubRow to="/live?tab=classes&action=join" :title="t('nav.primary.classes')" :detail="t('classrooms.join.open')" :icon="classroomIcon" data-testid="live-join-class" />
      <HubRow to="/live?tab=tutoring&action=join" :title="t('nav.primary.tutoring')" :detail="t('tutoring.actions.joinTitle')" :icon="tutoringIcon" data-testid="live-join-tutoring" />
    </HubList>
  </div>
</template>

<style scoped>
.live-call {
  position: relative;
  display: block;
  padding: 1.125rem;
  overflow: hidden;
  overflow-wrap: anywhere;
  border-radius: 1rem;
  background: linear-gradient(115deg, #0b514f, #083c42);
  color: white;
  --press-scale: 0.985;
}
.live-call > span { position: relative; pointer-events: none; }
.live-call > span:not(:last-child) { padding-inline-end: 4.25rem; }
.live-call:focus-visible { outline: 2px solid var(--app-ring); outline-offset: 3px; }
.live-signal {
  position: absolute;
  pointer-events: none;
  inset-inline-end: 0.25rem;
  top: 0;
  width: 5rem;
  color: #a7f3d0;
}
</style>
