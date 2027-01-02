<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useInterviews } from '@/composables/useInterviews'
import { useLocalApi } from '@/composables/useLocalApi'
import { useSponsor } from '@/composables/useSponsor'
import { AppAlert, AppButton, AppInput, AppModal, AppTabs, AppTextarea, EmptyState } from '@/components/ui'
import { useI18n } from 'vue-i18n'
import type { CreateInterviewRequest, InterviewBundle, InterviewParticipantRole, InterviewSession, InterviewStatus } from '@/types'

const route = useRoute()
const router = useRouter()
const { t } = useI18n()
const { interviews, loading, error, listInterviews, createInterview, deleteInterview } = useInterviews()
const sponsor = useSponsor()

const defaultCriteria = () => t('interviews.index.defaultCriteria')

const showCreate = ref(false)
const showDelete = ref<string | null>(null)
const title = ref('')
const objective = ref('')
const candidateName = ref('')
const interviewerName = ref('')
const criteriaText = ref(defaultCriteria())
const durationMinutes = ref('45')
const retentionDays = ref('30')
const sentinelEnabled = ref(true)
const recordAudio = ref(false)
const recordVideo = ref(false)
const roleAssessmentId = ref('')

type Segment = 'upcoming' | 'in_progress' | 'completed'

function segmentOf(status: InterviewStatus): Segment {
  if (status === 'live') return 'in_progress'
  if (status === 'completed') return 'completed'
  return 'upcoming'
}

const segment = ref<Segment>('upcoming')
const grouped = computed(() => {
  const groups: Record<Segment, InterviewSession[]> = { upcoming: [], in_progress: [], completed: [] }
  for (const item of interviews.value) groups[segmentOf(item.status)].push(item)
  return groups
})
const segmentTabs = computed(() => (['upcoming', 'in_progress', 'completed'] as const).map(key => ({
  key, label: t(`interviews.index.segments.${key}`), count: grouped.value[key].length,
})))
const visibleInterviews = computed(() => grouped.value[segment.value])

/**
 * Each row's candidate and coverage come from the interview's bundle, read
 * once per interview after the list arrives. A row whose read fails just
 * leaves them out.
 */
interface RowDetail { candidate: string | null, covered: number, total: number }
const { invoke } = useLocalApi()
const details = ref<Record<string, RowDetail>>({})
const requested = new Set<string>()

watch(interviews, (list) => {
  for (const { id } of list) {
    if (requested.has(id)) continue
    requested.add(id)
    invoke<InterviewBundle | null>('interview_get', { id }).then((bundle) => {
      if (!bundle) return
      details.value = { ...details.value, [id]: {
        candidate: bundle.participants.find(item => item.role === 'candidate')?.display_name ?? null,
        covered: bundle.criteria.filter(item => item.status === 'covered').length,
        total: bundle.criteria.length,
      } }
    }).catch(() => undefined)
  }
}, { immediate: true })

function coverageLabel(interview: InterviewSession): string {
  const detail = details.value[interview.id]
  if (!detail || detail.total === 0) return ''
  if (segmentOf(interview.status) === 'upcoming') return t('interviews.index.coverage.planned', { count: detail.total }, detail.total)
  return t('interviews.index.coverage.covered', { covered: detail.covered, count: detail.total }, detail.total)
}

/** True until the first list arrives; the shared `loading` also covers creating and deleting. */
const listing = ref(true)

// The palette's "Start a new interview" opens the form, here or from another page.
watch(() => route.query.new, wanted => {
  if (!wanted) return
  showCreate.value = true
  void router.replace({ query: { ...route.query, new: undefined } })
}, { immediate: true })

onMounted(() => {
  listInterviews().catch(() => undefined).finally(() => { listing.value = false })
  sponsor.listRoleAssessments().catch(() => undefined)
})

watch(roleAssessmentId, (id) => {
  const assessment = sponsor.roleAssessments.value.find(item => item.id === id)
  if (!assessment) return
  if (!title.value.trim()) title.value = t('interviews.index.defaultAssessmentTitle', { role: assessment.role_title })
  if (!objective.value.trim() && assessment.job_description) objective.value = assessment.job_description
})

function statusDot(status: InterviewStatus): string {
  if (status === 'live') return 'bg-success'
  if (status === 'ready') return 'bg-primary'
  return 'bg-muted-foreground/60'
}

/** The moment that matters for the row: when it ended, started, or was planned. */
function timeLabel(interview: InterviewSession): string {
  if (interview.status === 'completed') return t('interviews.index.time.ended', { time: formatDate(interview.ended_at ?? interview.started_at ?? interview.created_at) })
  if (interview.status === 'live') return t('interviews.index.time.started', { time: formatDate(interview.started_at ?? interview.created_at) })
  return t('interviews.index.time.created', { time: formatDate(interview.created_at) })
}

function openInterview(interview: InterviewSession) {
  void router.push(interview.status === 'completed' ? `/interviews/${interview.id}/review` : `/interviews/${interview.id}`)
}

function resetForm() {
  title.value = ''
  objective.value = ''
  candidateName.value = ''
  criteriaText.value = defaultCriteria()
  durationMinutes.value = '45'
  retentionDays.value = '30'
  sentinelEnabled.value = true
  recordAudio.value = false
  recordVideo.value = false
  roleAssessmentId.value = ''
}

async function submitCreate() {
  if (!title.value.trim() || !candidateName.value.trim()) return
  const participants: CreateInterviewRequest['participants'] = [
    {
      display_name: candidateName.value.trim(),
      role: 'candidate' satisfies InterviewParticipantRole,
    },
  ]
  if (interviewerName.value.trim()) {
    participants.unshift({
      display_name: interviewerName.value.trim(),
      role: 'interviewer' satisfies InterviewParticipantRole,
    })
  }
  const bundle = await createInterview({
    title: title.value.trim(),
    objective: objective.value.trim() || undefined,
    role_assessment_id: roleAssessmentId.value || undefined,
    duration_minutes: Number(durationMinutes.value),
    retention_days: Number(retentionDays.value),
    record_audio: recordAudio.value,
    record_video: recordVideo.value,
    sentinel_enabled: sentinelEnabled.value,
    participants,
    criteria: criteriaText.value.split('\n').map(item => item.trim()).filter(Boolean),
  })
  showCreate.value = false
  resetForm()
  await router.push(`/interviews/${bundle.session.id}`)
}

async function confirmDelete() {
  if (!showDelete.value) return
  await deleteInterview(showDelete.value)
  showDelete.value = null
}

function formatDate(value: string) {
  return new Date(value).toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  })
}
</script>

<template>
  <div class="space-y-6 pb-10">
    <header class="flex items-start justify-between gap-4">
      <div class="min-w-0 phone:hidden">
        <h1 class="page-title">{{ $t('interviews.index.title') }}</h1>
        <p class="mt-2 hidden text-muted-foreground sm:block">{{ $t('interviews.index.subtitle') }}</p>
      </div>
      <AppButton class="min-h-11 shrink-0 max-sm:w-full sm:min-h-0" @click="showCreate = true">{{ $t('interviews.index.new') }}</AppButton>
    </header>

    <AppAlert v-if="error" variant="error">{{ error }}</AppAlert>

    <div v-if="listing && interviews.length === 0" role="status" :aria-label="$t('interviews.index.loading')" class="space-y-4">
      <div class="h-12 w-full animate-pulse rounded-lg bg-muted-foreground/8 sm:max-w-md" />
      <div class="card divide-y divide-border overflow-hidden p-0">
        <div v-for="i in 4" :key="i" class="flex h-[4.5rem] animate-pulse items-center gap-4 px-4 md:px-5">
          <div class="min-w-0 flex-1 space-y-2">
            <div class="h-4 w-48 max-w-full rounded bg-muted-foreground/15" />
            <div class="h-3 w-64 max-w-full rounded bg-muted-foreground/8" />
          </div>
          <div class="h-9 w-24 rounded-md bg-muted-foreground/10" />
        </div>
      </div>
    </div>

    <EmptyState
      illustration="calendar"
      v-else-if="interviews.length === 0"
      :title="$t('interviews.index.emptyTitle')"
      :description="$t('interviews.index.emptyDescription')"
    >
      <template #action><AppButton class="min-h-11" size="sm" @click="showCreate = true">{{ $t('interviews.index.create') }}</AppButton></template>
    </EmptyState>

    <section v-else class="space-y-4">
      <AppTabs v-model="segment" :tabs="segmentTabs" />
      <ul v-if="visibleInterviews.length" class="interview-list card divide-y divide-border overflow-hidden p-0">
        <li v-for="interview in visibleInterviews" :key="interview.id" data-testid="interview-row" class="interview-row">
          <h3 class="row-title text-sm font-semibold text-foreground">{{ interview.title }}</h3>
          <p class="row-meta text-xs text-muted-foreground md:text-sm">
            <span data-testid="interview-status" class="inline-flex shrink-0 items-center gap-1.5 font-medium text-foreground">
              <span class="h-2 w-2 shrink-0 rounded-full" :class="statusDot(interview.status)" aria-hidden="true" />{{ $t(`interviews.index.status.${interview.status}`) }}
            </span>
            <span class="truncate">{{ details[interview.id]?.candidate ?? '' }}</span>
            <span class="tabular-nums">{{ timeLabel(interview) }}</span>
            <span class="tabular-nums">{{ coverageLabel(interview) }}</span>
          </p>
          <AppButton
            class="row-action min-h-11 md:min-h-9"
            size="sm"
            :variant="interview.status === 'completed' ? 'outline' : 'primary'"
            @click="openInterview(interview)"
          >
            {{ $t(`interviews.index.action.${segmentOf(interview.status)}`) }}
          </AppButton>
          <button
            type="button"
            class="row-delete inline-flex h-11 w-11 items-center justify-center rounded-md text-muted-foreground hover:bg-destructive/10 hover:text-destructive md:h-9 md:w-9"
            :aria-label="$t('interviews.index.deleteNamed', { title: interview.title })"
            @click="showDelete = interview.id"
          >
            <svg class="h-4 w-4" aria-hidden="true" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M14.74 9l-.35 9m-4.78 0L9.26 9m9.97-3.21c.34.05.68.1 1.02.16m-1.02-.16L18.07 20.7A2.25 2.25 0 0115.82 22H8.18a2.25 2.25 0 01-2.24-2.05L4.77 5.79m14.46 0a48.1 48.1 0 00-3.48-.4m-12 .56c.34-.06.68-.11 1.02-.16m0 0a48.1 48.1 0 013.48-.4m7.5 0V4.48c0-1.18-.91-2.16-2.09-2.2a52 52 0 00-3.32 0c-1.18.04-2.09 1.02-2.09 2.2v.91m7.5 0a48.7 48.7 0 00-7.5 0" /></svg>
          </button>
        </li>
      </ul>
      <EmptyState v-else :title="$t(`interviews.index.segmentEmpty.${segment}`)" />
    </section>

    <AppModal :open="showCreate" :title="$t('interviews.index.prepareTitle')" max-width="44rem" @close="showCreate = false">
      <form class="space-y-5" @submit.prevent="submitCreate">
        <div class="grid gap-4 sm:grid-cols-2">
          <label class="sm:col-span-2"><span class="label text-xs text-muted-foreground">{{ $t('interviews.index.roleAssessment') }}</span><select v-model="roleAssessmentId" class="input"><option value="">{{ $t('interviews.index.standalone') }}</option><option v-for="assessment in sponsor.roleAssessments.value" :key="assessment.id" :value="assessment.id">{{ assessment.role_title }} · {{ $te(`interviews.index.assessmentStatus.${assessment.status}`) ? $t(`interviews.index.assessmentStatus.${assessment.status}`) : $t('interviews.common.unknown') }}</option></select></label>
          <div class="sm:col-span-2"><AppInput v-model="title" :label="$t('interviews.index.titleLabel')" :placeholder="$t('interviews.index.titlePlaceholder')" /></div>
          <AppInput v-model="candidateName" :label="$t('interviews.index.candidateLabel')" :placeholder="$t('interviews.index.candidatePlaceholder')" />
          <AppInput v-model="interviewerName" :label="$t('interviews.index.interviewerLabel')" :placeholder="$t('interviews.index.interviewerPlaceholder')" />
          <div class="sm:col-span-2"><AppTextarea v-model="objective" :label="$t('interviews.index.objectiveLabel')" :placeholder="$t('interviews.index.objectivePlaceholder')" :rows="2" /></div>
          <div class="sm:col-span-2"><AppTextarea v-model="criteriaText" :label="$t('interviews.index.criteriaLabel')" :rows="5" /></div>
          <AppInput v-model="durationMinutes" :label="$t('interviews.index.durationLabel')" type="number" />
          <AppInput v-model="retentionDays" :label="$t('interviews.index.retentionLabel')" type="number" />
        </div>

        <div class="rounded-xl border border-border bg-muted/25 p-4">
          <p class="text-sm font-semibold text-foreground">{{ $t('interviews.index.recordTitle') }}</p>
          <p class="mt-1 text-xs leading-relaxed text-muted-foreground">{{ $t('interviews.index.recordDescription') }}</p>
          <div class="mt-4">
            <label class="flex items-center gap-2 text-sm text-foreground"><input v-model="sentinelEnabled" type="checkbox" class="accent-primary" /> {{ $t('interviews.index.sentinelSignals') }}</label>
          </div>
        </div>

        <div class="flex justify-end gap-2">
          <AppButton class="min-h-11" type="button" variant="outline" @click="showCreate = false">{{ $t('interviews.common.cancel') }}</AppButton>
          <AppButton class="min-h-11" type="submit" :loading="loading" :disabled="!title.trim() || !candidateName.trim()">{{ $t('interviews.index.createPlan') }}</AppButton>
        </div>
      </form>
    </AppModal>

    <AppModal :open="Boolean(showDelete)" :title="$t('interviews.index.deleteConfirmTitle')" max-width="28rem" @close="showDelete = null">
      <p class="text-sm leading-relaxed text-muted-foreground">{{ $t('interviews.index.deleteConfirmDescription') }}</p>
      <template #footer>
        <div class="flex justify-end gap-2">
          <AppButton class="min-h-11" variant="outline" @click="showDelete = null">{{ $t('interviews.common.cancel') }}</AppButton>
          <AppButton class="min-h-11" variant="danger" @click="confirmDelete">{{ $t('interviews.index.deleteLocal') }}</AppButton>
        </div>
      </template>
    </AppModal>
  </div>
</template>

<style scoped>
/* Title over its summary, the action and delete beside both. When the list has
   the room, the summary's parts become columns; the sidebar takes a share of
   the window, so the list measures itself. */
.interview-list { container: interview-list / inline-size; }
.interview-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto auto;
  align-items: center;
  column-gap: 0.75rem;
  row-gap: 0.125rem;
  min-height: 4.5rem;
  padding: 0.75rem 1rem;
}
.row-title { grid-column: 1; grid-row: 1; }
.row-meta {
  grid-column: 1;
  grid-row: 2;
  display: flex;
  flex-wrap: wrap;
  column-gap: 0.75rem;
  min-width: 0;
}
.row-action { grid-column: 2; grid-row: 1 / span 2; }
.row-delete { grid-column: 3; grid-row: 1 / span 2; }
@container interview-list (width < 30rem) {
  /* The summary may take two lines; the 44px buttons already give the title room. */
  .interview-row { padding-block: 0.5rem; }
  .row-action, .row-delete { grid-row: 1; }
  .row-meta { grid-column: 1 / -1; }
}

.row-meta > :empty { display: none; }

@container interview-list (width >= 60rem) {
  .interview-row {
    grid-template-columns: minmax(0, 2fr) 7rem minmax(0, 1fr) auto auto 7.5rem auto;
    column-gap: 1rem;
    padding: 0.875rem 1.25rem;
  }
  .row-title { font-size: 1rem; }
  .row-meta { display: contents; }
  .row-meta > :empty { display: block; }
  .row-meta > * { grid-row: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .row-action, .row-delete { grid-row: 1; grid-column: auto; }
}
</style>
