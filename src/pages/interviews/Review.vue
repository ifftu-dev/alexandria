<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useInterviews } from '@/composables/useInterviews'
import { usePanel, type PanelInterview, type PanelRecommendation } from '@/composables/usePanel'
import { AppAlert, AppBadge, AppButton, AppTabs, AppTextarea, EmptyState } from '@/components/ui'
import PanelIntegrity from '@/components/organisations/PanelIntegrity.vue'
import type { InterviewCriterion, InterviewSentScorecard } from '@/types'
import { errorMessage } from '@/utils/errorMessage'

type PrimaryTab = 'scorecard' | 'summary' | 'transcript' | 'notes' | 'integrity' | 'privacy'
type EvidenceTab = 'transcript' | 'summary' | 'integrity' | 'notes'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const interviewId = computed(() => String(route.params.id))
const { activeInterview, loading, error, getInterview, generateSummary, saveReview } = useInterviews()

const initialLoading = ref(true)
const activeTab = ref<PrimaryTab>('summary')
const evidenceTab = ref<EvidenceTab>('transcript')
const summary = ref('')
const conclusion = ref('')
const saved = ref(false)
const anonymizeExport = ref(true)
const includePrivateNotes = ref(false)

const panelApi = usePanel()
const panel = ref<PanelInterview | null>(null)
const ratings = ref<Record<string, number | null>>({})
const recommendation = ref<PanelRecommendation | ''>('')
const scorecardNotes = ref('')
const sentScorecard = ref<InterviewSentScorecard | null>(null)
const editingScorecard = ref(true)
const scorecardError = ref<string | null>(null)
const sending = ref(false)

const recommendations: PanelRecommendation[] = ['strong_yes', 'yes', 'no', 'strong_no']
const ratingSteps = [1, 2, 3, 4] as const

const bundle = computed(() => (activeInterview.value?.session.id === interviewId.value ? activeInterview.value : null))
const isPanelSeat = computed(() => !!bundle.value?.panel_seat)
const panelOrganization = computed(() => bundle.value?.panel_seat?.organization ?? '')
const scorecardLocked = computed(() => sentScorecard.value !== null && !editingScorecard.value)
const coveredCount = computed(() => bundle.value?.criteria.filter(item => item.status === 'covered').length ?? 0)

const primaryTabs = computed(() => {
  if (isPanelSeat.value) {
    const tabs: Array<{ key: PrimaryTab; label: string; count?: number }> = [
      { key: 'scorecard', label: t('interviews.review.tabs.scorecard') },
      { key: 'summary', label: t('interviews.review.tabs.summary') },
      { key: 'transcript', label: t('interviews.review.tabs.transcript'), count: bundle.value?.transcript.length },
      { key: 'notes', label: t('interviews.review.tabs.notes'), count: bundle.value?.notes.length },
    ]
    tabs.push({ key: 'integrity', label: t('interviews.review.tabs.integrity') })
    tabs.push({ key: 'privacy', label: t('interviews.review.tabs.privacy') })
    return tabs
  }
  return [
    { key: 'summary', label: t('interviews.review.tabs.summary') },
    { key: 'transcript', label: t('interviews.review.tabs.transcript'), count: bundle.value?.transcript.length },
    { key: 'privacy', label: t('interviews.review.tabs.privacy') },
  ]
})

const evidenceTabs = computed(() => [
  { key: 'transcript', label: t('interviews.review.tabs.transcript'), count: bundle.value?.transcript.length },
  { key: 'summary', label: t('interviews.review.tabs.summary') },
  { key: 'integrity', label: t('interviews.review.tabs.integrity') },
  { key: 'notes', label: t('interviews.review.tabs.notes'), count: bundle.value?.notes.length },
])

function hydrateScorecard(sent: InterviewSentScorecard | null) {
  sentScorecard.value = sent
  if (!sent) {
    editingScorecard.value = true
    return
  }
  const nextRatings: Record<string, number | null> = {}
  for (const item of sent.ratings) {
    nextRatings[item.criterion] = item.rating
  }
  ratings.value = nextRatings
  recommendation.value = sent.recommendation
  scorecardNotes.value = sent.notes
  editingScorecard.value = false
}

onMounted(async () => {
  try {
    const loaded = await getInterview(interviewId.value)
    if (!loaded) return
    if (loaded.panel_seat) {
      activeTab.value = 'scorecard'
      hydrateScorecard(loaded.panel_seat.sent_scorecard)
      void panelApi.status(loaded.session.id).then(status => { panel.value = status }).catch(() => {})
    }
    summary.value = loaded.session.summary ?? await generateSummary(loaded.session.id)
    conclusion.value = loaded.session.conclusion ?? ''
  } catch {
    // useInterviews exposes the local read error.
  } finally {
    initialLoading.value = false
  }
})

function goBack() {
  if (isPanelSeat.value || route.path.startsWith('/panel/')) {
    const state = window.history.state as { back?: string | null } | null
    if (state?.back) {
      router.back()
      return
    }
  }
  router.push('/interviews')
}

function setPrimaryTab(key: string) {
  activeTab.value = key as PrimaryTab
}

function setEvidenceTab(key: string) {
  evidenceTab.value = key as EvidenceTab
}

function toggleRating(label: string, step: number) {
  if (scorecardLocked.value) return
  ratings.value[label] = ratings.value[label] === step ? null : step
}

function clearRating(label: string) {
  if (scorecardLocked.value) return
  ratings.value[label] = null
}

function selectRecommendation(choice: PanelRecommendation) {
  if (scorecardLocked.value) return
  recommendation.value = choice
}

function onRecommendationKeydown(event: KeyboardEvent, index: number) {
  if (scorecardLocked.value) return
  const rtl = (event.currentTarget as HTMLElement | null)?.closest('[dir]')?.getAttribute('dir') === 'rtl'
  const step = {
    ArrowRight: rtl ? -1 : 1,
    ArrowLeft: rtl ? 1 : -1,
    ArrowDown: 1,
    ArrowUp: -1,
  }[event.key] ?? 0
  if (!step) return
  event.preventDefault()
  const next = (index + step + recommendations.length) % recommendations.length
  const choice = recommendations[next]
  if (!choice) return
  recommendation.value = choice
  const group = (event.currentTarget as HTMLElement | null)?.closest('[role="radiogroup"]')
  group?.querySelectorAll<HTMLElement>('[role="radio"]')[next]?.focus()
}

function startEditingScorecard() {
  scorecardError.value = null
  editingScorecard.value = true
}

function cancelEditingScorecard() {
  scorecardError.value = null
  hydrateScorecard(sentScorecard.value)
}

/** What the panelist chooses to send the organisation. The transcript and
 *  notes stay here; only coverage, ratings, a recommendation and these notes go. */
async function sendScorecard() {
  if (!bundle.value || sending.value || !isPanelSeat.value || !recommendation.value) return
  sending.value = true
  scorecardError.value = null
  try {
    const submitted = await panelApi.sendScorecard(
      interviewId.value,
      bundle.value.criteria.map(item => ({ criterion: item.label, rating: ratings.value[item.label] ?? null })),
      recommendation.value,
      scorecardNotes.value,
    )
    hydrateScorecard(submitted)
  } catch (cause) {
    scorecardError.value = errorMessage(cause)
  } finally {
    sending.value = false
  }
}

async function save() {
  await saveReview(interviewId.value, summary.value, conclusion.value)
  saved.value = true
  window.setTimeout(() => { saved.value = false }, 2000)
}

function formatTime(ms: number) {
  const total = Math.floor(ms / 1000)
  return `${String(Math.floor(total / 60)).padStart(2, '0')}:${String(total % 60).padStart(2, '0')}`
}

function formatSentTime(iso: string) {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso
  return new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).format(date)
}

function displayedCoverage(criterion: Pick<InterviewCriterion, 'label' | 'status'>) {
  if (scorecardLocked.value) {
    return sentScorecard.value?.ratings.find(item => item.criterion === criterion.label)?.coverage ?? criterion.status
  }
  return criterion.status
}

function coverageBadgeVariant(status: string): 'success' | 'warning' | 'secondary' {
  if (status === 'covered') return 'success'
  if (status === 'partial') return 'warning'
  return 'secondary'
}

function coverageLabel(status: string) {
  if (status === 'covered' || status === 'partial' || status === 'not_covered') {
    return t(`interviews.review.coverageStatus.${status}`)
  }
  return t('interviews.common.unknown')
}

function sourceLabel(source: string) {
  if (source === 'local_stt' || source === 'remote_stt' || source === 'manual') {
    return t(`interviews.review.source.${source}`)
  }
  return t('interviews.common.unknown')
}

function exportJson() {
  if (!bundle.value) return
  const participantLabels = new Map(bundle.value.participants.map(item => [
    item.display_name,
    anonymizeExport.value ? item.pseudonym : item.display_name,
  ]))
  const payload = {
    schema_version: 1,
    exported_at: new Date().toISOString(),
    interview: {
      title: bundle.value.session.title,
      objective: bundle.value.session.objective,
      status: bundle.value.session.status,
      started_at: bundle.value.session.started_at,
      ended_at: bundle.value.session.ended_at,
      retention_expires_at: bundle.value.session.expires_at,
    },
    criteria: bundle.value.criteria.map(item => ({ label: item.label, status: item.status, notes: item.notes })),
    transcript: bundle.value.transcript.map(item => ({
      at_ms: item.start_ms,
      speaker: participantLabels.get(item.speaker_label) ?? item.speaker_label,
      text: item.text,
      source: item.source,
    })),
    summary: summary.value,
    conclusion: conclusion.value,
    private_notes: includePrivateNotes.value ? bundle.value.notes.map(item => item.text) : undefined,
  }
  const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' })
  const url = URL.createObjectURL(blob)
  const anchor = document.createElement('a')
  anchor.href = url
  anchor.download = `interview-${interviewId.value.slice(0, 8)}.json`
  anchor.click()
  URL.revokeObjectURL(url)
}
</script>

<template>
  <div v-if="initialLoading" class="mx-auto max-w-6xl space-y-5 pb-10" role="status" :aria-label="$t('interviews.review.loading')" data-testid="review-loading">
    <div class="flex items-start gap-3">
      <div class="h-11 w-11 shrink-0 animate-pulse rounded-lg bg-muted" />
      <div class="flex-1 space-y-2">
        <div class="h-5 w-28 animate-pulse rounded-full bg-muted" />
        <div class="h-8 w-64 max-w-full animate-pulse rounded-lg bg-muted" />
        <div class="h-4 w-96 max-w-full animate-pulse rounded bg-muted" />
      </div>
    </div>
    <div class="h-11 w-full animate-pulse rounded-lg bg-muted" />
    <div class="grid gap-5 lg:grid-cols-[minmax(0,1fr)_25rem]">
      <div class="card space-y-4 p-5">
        <div class="h-5 w-48 animate-pulse rounded bg-muted" />
        <div v-for="i in 3" :key="i" class="space-y-2 rounded-lg border border-border p-4">
          <div class="h-4 w-40 animate-pulse rounded bg-muted" />
          <div class="grid grid-cols-4 gap-2">
            <div v-for="j in 4" :key="j" class="h-11 animate-pulse rounded-lg bg-muted" />
          </div>
        </div>
      </div>
      <div class="card hidden space-y-3 p-5 lg:block">
        <div class="h-9 w-full animate-pulse rounded-lg bg-muted" />
        <div v-for="i in 4" :key="i" class="h-16 animate-pulse rounded-lg bg-muted" />
      </div>
    </div>
  </div>

  <div v-else-if="bundle" class="mx-auto max-w-6xl space-y-5 pb-10">
    <header class="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
      <div class="flex items-start gap-3">
        <button
          type="button"
          class="mt-0.5 inline-flex min-h-11 min-w-11 shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors duration-(--duration-fast) hover:bg-muted hover:text-foreground"
          :aria-label="$t('interviews.review.back')"
          data-testid="review-back"
          @click="goBack"
        >
          <svg class="h-5 w-5 rtl:rotate-180" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
            <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
          </svg>
        </button>
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <AppBadge variant="secondary">{{ $t('interviews.review.label') }}</AppBadge>
            <AppBadge v-if="isPanelSeat && panelOrganization" variant="primary">{{ panelOrganization }}</AppBadge>
            <span class="text-xs text-muted-foreground">
              {{ $t('interviews.review.criteriaCovered') }}: {{ coveredCount }}/{{ bundle.criteria.length }}
            </span>
            <span class="text-xs text-muted-foreground">
              · {{ $t('interviews.review.deletesLocally') }}: {{ new Date(bundle.session.expires_at).toLocaleDateString() }}
            </span>
          </div>
          <h1 class="mt-2 text-2xl font-bold tracking-tight text-foreground sm:text-3xl">{{ bundle.session.title }}</h1>
          <p class="mt-1 text-sm text-muted-foreground">{{ $t('interviews.review.subtitle') }}</p>
        </div>
      </div>
      <div class="flex shrink-0 flex-wrap gap-2">
        <AppButton variant="outline" class="min-h-11" @click="activeTab = 'privacy'">{{ $t('interviews.review.exportPrivacy') }}</AppButton>
        <AppButton class="min-h-11" :loading="loading" @click="save">{{ saved ? $t('interviews.review.saved') : $t('interviews.review.save') }}</AppButton>
      </div>
    </header>

    <AppAlert v-if="error" variant="error">{{ error }}</AppAlert>

    <div class="review-tablist-wrap overflow-x-auto">
      <AppTabs
        :tabs="primaryTabs"
        :model-value="activeTab"
        :aria-label="$t('interviews.review.sectionsLabel')"
        @update:model-value="setPrimaryTab"
      />
    </div>

    <!-- Panel seat: Scorecard-first two-pane layout -->
    <div v-if="isPanelSeat && activeTab === 'scorecard'" class="grid items-start gap-5 lg:grid-cols-[minmax(0,1fr)_25rem]">
      <section class="card p-5" data-testid="scorecard">
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div>
            <h2 class="text-base font-semibold text-foreground">{{ $t('interviews.panel.scorecardTitle', { org: panelOrganization }) }}</h2>
            <p class="mt-1 text-xs leading-relaxed text-muted-foreground">
              {{ scorecardLocked ? $t('interviews.panel.scorecardLockedHint', { org: panelOrganization }) : $t('interviews.panel.scorecardHint') }}
            </p>
          </div>
          <AppBadge v-if="sentScorecard" variant="success">
            {{ $t('interviews.panel.sentAt', { time: formatSentTime(sentScorecard.sent_at) }) }}
          </AppBadge>
        </div>

        <div class="mt-5 space-y-4">
          <div
            v-for="criterion in bundle.criteria"
            :key="criterion.id"
            class="rounded-xl border border-border p-4"
            data-testid="criterion-row"
          >
            <div class="flex flex-wrap items-start justify-between gap-2">
              <div class="min-w-0 flex-1 space-y-1">
                <p class="break-words text-sm font-medium text-foreground">{{ criterion.label }}</p>
                <div class="flex flex-wrap items-center gap-2">
                  <AppBadge :variant="coverageBadgeVariant(displayedCoverage(criterion))">
                    {{ coverageLabel(displayedCoverage(criterion)) }}
                  </AppBadge>
                  <span
                    v-if="ratings[criterion.label] == null"
                    class="text-xs text-muted-foreground"
                    data-testid="criterion-not-rated"
                  >
                    {{ $t('interviews.panel.notRated') }}
                  </span>
                </div>
              </div>
              <button
                v-if="ratings[criterion.label] != null && !scorecardLocked"
                type="button"
                class="min-h-11 rounded-lg px-3 text-xs font-medium text-muted-foreground transition-colors duration-(--duration-fast) hover:bg-muted hover:text-foreground"
                @click="clearRating(criterion.label)"
              >
                {{ $t('interviews.panel.clearRating') }}
              </button>
            </div>

            <div
              role="group"
              :aria-label="$t('interviews.panel.ratingFor', { criterion: criterion.label })"
              class="mt-3 grid grid-cols-2 gap-2 sm:grid-cols-4"
            >
              <button
                v-for="step in ratingSteps"
                :key="step"
                type="button"
                class="rating-segment pressable min-h-11 rounded-lg border px-2.5 py-2 text-center text-xs font-medium transition-colors duration-(--duration-fast)"
                :class="ratings[criterion.label] === step
                  ? 'border-primary bg-primary text-primary-foreground shadow-sm'
                  : 'border-border bg-background text-foreground hover:border-primary/50 hover:bg-muted/60'"
                :aria-pressed="ratings[criterion.label] === step"
                :disabled="scorecardLocked"
                @click="toggleRating(criterion.label, step)"
              >
                {{ $t(`interviews.panel.rating${step}`) }}
              </button>
            </div>
          </div>
        </div>

        <fieldset class="mt-6" :disabled="scorecardLocked">
          <legend class="text-sm font-semibold text-foreground">{{ $t('interviews.panel.recommendation') }}</legend>
          <div
            role="radiogroup"
            :aria-label="$t('interviews.panel.recommendation')"
            class="mt-3 grid grid-cols-2 gap-2 sm:grid-cols-4"
          >
            <button
              v-for="(choice, index) in recommendations"
              :key="choice"
              type="button"
              role="radio"
              :aria-checked="recommendation === choice"
              :aria-label="$t(`interviews.panel.recommend.${choice}`)"
              :disabled="scorecardLocked"
              class="pressable min-h-11 rounded-lg border px-3 py-2.5 text-center text-sm font-medium transition-colors duration-(--duration-fast)"
              :class="recommendation === choice
                ? 'border-primary bg-primary text-primary-foreground shadow-sm'
                : 'border-border bg-background text-foreground hover:border-primary/50 hover:bg-muted/60'"
              @click="selectRecommendation(choice)"
              @keydown="onRecommendationKeydown($event, index)"
            >
              {{ $t(`interviews.panel.recommend.${choice}`) }}
            </button>
          </div>
        </fieldset>

        <div class="mt-5">
          <AppTextarea
            v-model="scorecardNotes"
            :label="$t('interviews.panel.scorecardNotes')"
            :disabled="scorecardLocked"
            :rows="4"
          />
        </div>

        <AppAlert v-if="scorecardError" variant="error" class="mt-4">{{ scorecardError }}</AppAlert>

        <div
          class="scorecard-send-bar sticky bottom-0 z-10 -mx-5 -mb-5 mt-6 flex flex-wrap items-center justify-between gap-3 rounded-b-[var(--radius-lg)] border-t border-border bg-card/95 px-5 py-3.5 backdrop-blur-sm"
          data-testid="scorecard-send-bar"
        >
          <template v-if="scorecardLocked && sentScorecard">
            <div class="flex items-center gap-2 text-sm font-medium text-foreground">
              <span class="h-2.5 w-2.5 shrink-0 rounded-full bg-success" aria-hidden="true" />
              <span>{{ $t('interviews.panel.sentAt', { time: formatSentTime(sentScorecard.sent_at) }) }}</span>
            </div>
            <AppButton
              variant="outline"
              class="min-h-11"
              data-testid="scorecard-edit-again"
              @click="startEditingScorecard"
            >
              {{ $t('interviews.panel.editAndSendAgain') }}
            </AppButton>
          </template>
          <template v-else>
            <div class="flex flex-1 items-center justify-end gap-2">
              <AppButton
                v-if="sentScorecard"
                variant="outline"
                class="min-h-11"
                @click="cancelEditingScorecard"
              >
                {{ $t('interviews.panel.cancelEdit') }}
              </AppButton>
              <AppButton
                class="min-h-11 flex-1 sm:flex-none"
                :loading="sending"
                :disabled="!recommendation"
                data-testid="scorecard-send"
                @click="sendScorecard"
              >
                {{ $t('interviews.panel.sendScorecard', { org: panelOrganization }) }}
              </AppButton>
            </div>
          </template>
        </div>
      </section>

      <!-- Desktop evidence side pane -->
      <aside class="card hidden flex-col overflow-hidden lg:sticky lg:top-4 lg:flex lg:max-h-[calc(100dvh-2rem)]" data-testid="evidence-pane">
        <div class="review-tablist-wrap overflow-x-auto border-b border-border p-3">
          <AppTabs
            :tabs="evidenceTabs"
            :model-value="evidenceTab"
            :aria-label="$t('interviews.review.evidenceLabel')"
            @update:model-value="setEvidenceTab"
          />
        </div>
        <div class="flex-1 overflow-y-auto p-4">
          <div v-if="evidenceTab === 'transcript'" class="divide-y divide-border">
            <article v-for="segment in bundle.transcript" :key="segment.id" class="space-y-1 py-3 first:pt-0">
              <div class="flex items-center justify-between gap-2 text-xs">
                <span class="font-semibold text-primary">{{ segment.speaker_label }}</span>
                <span class="font-mono text-muted-foreground">{{ formatTime(segment.start_ms) }}</span>
              </div>
              <p class="text-sm leading-relaxed text-foreground">{{ segment.text }}</p>
            </article>
            <p v-if="bundle.transcript.length === 0" class="py-8 text-center text-sm text-muted-foreground">
              {{ $t('interviews.review.transcriptEmpty') }}
            </p>
          </div>

          <div v-else-if="evidenceTab === 'summary'" class="space-y-4">
            <p class="whitespace-pre-wrap text-sm leading-relaxed text-foreground">{{ summary }}</p>
            <div v-if="conclusion" class="rounded-lg border border-border bg-muted/40 p-3">
              <p class="text-xs font-medium text-muted-foreground">{{ $t('interviews.review.conclusionLabel') }}</p>
              <p class="mt-1 whitespace-pre-wrap text-sm text-foreground">{{ conclusion }}</p>
            </div>
          </div>

          <div v-else-if="evidenceTab === 'integrity'">
            <PanelIntegrity v-if="panel?.integrity?.requested" :integrity="panel.integrity" />
            <p v-else-if="!panel" class="py-8 text-center text-sm text-muted-foreground">
              {{ $t('interviews.review.integrityOffline', { org: panelOrganization }) }}
            </p>
            <p v-else class="py-8 text-center text-sm text-muted-foreground">
              {{ $t('interviews.review.integrityNotRequested') }}
            </p>
          </div>

          <div v-else class="space-y-3">
            <article
              v-for="note in bundle.notes"
              :key="note.id"
              class="rounded-lg border border-border bg-muted/30 p-3 text-sm leading-relaxed text-foreground"
            >
              {{ note.text }}
            </article>
            <p v-if="bundle.notes.length === 0" class="py-8 text-center text-sm text-muted-foreground">
              {{ $t('interviews.review.notesEmpty') }}
            </p>
          </div>
        </div>
      </aside>
    </div>

    <!-- Summary tab -->
    <div v-else-if="activeTab === 'summary'" class="grid gap-5 lg:grid-cols-[minmax(0,1fr)_22rem]">
      <section class="card p-5">
        <div class="flex items-center justify-between gap-3">
          <div>
            <h2 class="text-sm font-semibold text-foreground">{{ $t('interviews.review.summaryTitle') }}</h2>
            <p class="mt-1 text-xs text-muted-foreground">{{ $t('interviews.review.summaryHint') }}</p>
          </div>
          <AppButton class="min-h-11" size="xs" variant="outline" @click="generateSummary(interviewId).then(value => { summary = value })">
            {{ $t('interviews.review.regenerate') }}
          </AppButton>
        </div>
        <div class="mt-4"><AppTextarea v-model="summary" :rows="18" /></div>
        <div class="mt-5"><AppTextarea v-model="conclusion" :label="$t('interviews.review.conclusionLabel')" :placeholder="$t('interviews.review.conclusionPlaceholder')" :rows="5" /></div>
      </section>

      <aside class="space-y-4">
        <div v-if="panel?.integrity?.requested" class="card p-4">
          <PanelIntegrity :integrity="panel.integrity" />
        </div>
        <div class="card p-4">
          <h2 class="text-sm font-semibold text-foreground">{{ $t('interviews.review.coverage') }}</h2>
          <div class="mt-3 space-y-2">
            <div v-for="criterion in bundle.criteria" :key="criterion.id" class="flex items-center justify-between gap-2 rounded-lg border border-border px-3 py-2">
              <span class="min-w-0 flex-1 break-words text-xs text-foreground">{{ criterion.label }}</span>
              <AppBadge :variant="coverageBadgeVariant(criterion.status)">{{ coverageLabel(criterion.status) }}</AppBadge>
            </div>
          </div>
        </div>
        <div class="card p-4">
          <h2 class="text-sm font-semibold text-foreground">{{ $t('interviews.review.discipline') }}</h2>
          <ul class="mt-3 space-y-2 text-xs leading-relaxed text-muted-foreground">
            <li>• {{ $t('interviews.review.disciplineTimestamp') }}</li>
            <li>• {{ $t('interviews.review.disciplineSentinel') }}</li>
            <li>• {{ $t('interviews.review.disciplinePii') }}</li>
            <li>• {{ $t('interviews.review.disciplineSharing') }}</li>
          </ul>
        </div>
      </aside>
    </div>

    <!-- Transcript tab -->
    <section v-else-if="activeTab === 'transcript'" class="card overflow-hidden">
      <div class="border-b border-border p-4">
        <h2 class="text-sm font-semibold text-foreground">{{ $t('interviews.review.transcriptTitle') }}</h2>
        <p class="mt-1 text-xs text-muted-foreground">{{ $t('interviews.review.transcriptHint', { count: bundle.transcript.length }) }}</p>
      </div>
      <div class="divide-y divide-border">
        <article v-for="segment in bundle.transcript" :key="segment.id" class="grid gap-2 p-4 sm:grid-cols-[5rem_10rem_minmax(0,1fr)]">
          <span class="font-mono text-xs text-muted-foreground">{{ formatTime(segment.start_ms) }}</span>
          <div>
            <p class="text-xs font-semibold text-primary">{{ segment.speaker_label }}</p>
            <p class="mt-0.5 text-xs text-muted-foreground">{{ sourceLabel(segment.source) }}</p>
          </div>
          <p class="text-sm leading-relaxed text-foreground">{{ segment.text }}</p>
        </article>
        <p v-if="bundle.transcript.length === 0" class="p-8 text-center text-sm text-muted-foreground">{{ $t('interviews.review.transcriptEmpty') }}</p>
      </div>
    </section>

    <!-- Notes tab (panel seat mobile/tab access) -->
    <section v-else-if="activeTab === 'notes'" class="card p-5">
      <h2 class="text-sm font-semibold text-foreground">{{ $t('interviews.review.notesTitle') }}</h2>
      <div v-if="bundle.notes.length" class="mt-4 space-y-3">
        <article
          v-for="note in bundle.notes"
          :key="note.id"
          class="rounded-lg border border-border bg-muted/30 p-3.5 text-sm leading-relaxed text-foreground"
        >
          {{ note.text }}
        </article>
      </div>
      <p v-else class="py-8 text-center text-sm text-muted-foreground">{{ $t('interviews.review.notesEmpty') }}</p>
    </section>

    <!-- Integrity tab (panel seat mobile/tab access when requested) -->
    <section v-else-if="activeTab === 'integrity'" class="card p-5">
      <PanelIntegrity v-if="panel?.integrity?.requested" :integrity="panel.integrity" />
      <p v-else-if="!panel" class="py-8 text-center text-sm text-muted-foreground">{{ $t('interviews.review.integrityOffline', { org: panelOrganization }) }}</p>
      <p v-else class="py-8 text-center text-sm text-muted-foreground">{{ $t('interviews.review.integrityNotRequested') }}</p>
    </section>

    <!-- Privacy & export tab -->
    <section v-else class="grid gap-5 lg:grid-cols-[minmax(0,1fr)_22rem]">
      <div class="card p-5">
        <h2 class="text-sm font-semibold text-foreground">{{ $t('interviews.review.exportTitle') }}</h2>
        <p class="mt-2 text-sm leading-relaxed text-muted-foreground">{{ $t('interviews.review.exportHint') }}</p>
        <div class="mt-5 space-y-3">
          <label class="flex items-start gap-3 rounded-xl border border-border p-4">
            <input v-model="anonymizeExport" type="checkbox" class="mt-0.5 accent-primary" />
            <span>
              <strong class="block text-sm text-foreground">{{ $t('interviews.review.pseudonyms') }}</strong>
              <small class="mt-1 block text-xs text-muted-foreground">{{ $t('interviews.review.pseudonymsHint') }}</small>
            </span>
          </label>
          <label class="flex items-start gap-3 rounded-xl border border-border p-4">
            <input v-model="includePrivateNotes" type="checkbox" class="mt-0.5 accent-primary" />
            <span>
              <strong class="block text-sm text-foreground">{{ $t('interviews.review.includeNotes') }}</strong>
              <small class="mt-1 block text-xs text-muted-foreground">{{ $t('interviews.review.includeNotesHint') }}</small>
            </span>
          </label>
        </div>
        <AppButton class="mt-5 min-h-11" @click="exportJson">{{ $t('interviews.review.exportJson') }}</AppButton>
      </div>
      <aside class="card p-5">
        <h2 class="text-sm font-semibold text-foreground">{{ $t('interviews.review.retention') }}</h2>
        <p class="mt-2 text-sm text-muted-foreground">{{ $t('interviews.review.retentionHint', { count: bundle.session.retention_days }) }}</p>
        <div class="mt-4 rounded-lg bg-muted p-3">
          <p class="text-xs uppercase tracking-wide text-muted-foreground">{{ $t('interviews.review.expiry') }}</p>
          <p class="mt-1 font-mono text-xs text-foreground">{{ bundle.session.expires_at }}</p>
        </div>
        <p class="mt-4 text-xs leading-relaxed text-muted-foreground">{{ $t('interviews.review.expirySweep') }}</p>
      </aside>
    </section>
  </div>

  <div v-else class="mx-auto max-w-lg py-16" data-testid="review-not-found">
    <EmptyState illustration="search" :title="$t('interviews.review.notFoundTitle')" :description="error || $t('interviews.review.notFoundBody')">
      <template #action>
        <AppButton variant="outline" class="min-h-11" @click="goBack">
          {{ $t('interviews.review.backToPrevious') }}
        </AppButton>
      </template>
    </EmptyState>
  </div>
</template>

<style scoped>
.review-tablist-wrap :deep(.tabs) {
  min-width: max-content;
}

.review-tablist-wrap :deep(.tab) {
  min-height: 2.75rem;
  white-space: nowrap;
}

.scorecard-send-bar {
  padding-bottom: max(0.875rem, env(safe-area-inset-bottom));
}

.rating-segment:disabled {
  opacity: 0.72;
  cursor: default;
}
</style>
