<script setup lang="ts">
import PresenceSettings from '@/components/settings/PresenceSettings.vue'
import PresenceDot from '@/components/ui/PresenceDot.vue'
import { usePresence } from '@/composables/usePresence'
import type { ChildRules } from '@/utils/presence'
import { computed, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useGuardian, childAge } from '@/composables/useGuardian'
import { useSettleIn } from '@/composables/useMotion'
import { AppBadge, AppButton, AppModal, AppTabs, ConfirmDialog, EmptyState } from '@/components/ui'
import { formatDateTime } from '@/utils/formatDateTime'
import SafetyInbox from '@/components/guardian/SafetyInbox.vue'
import NotebookCover from '@/components/guardian/NotebookCover.vue'
import NotebookTime from '@/components/guardian/NotebookTime.vue'
import NotebookEvidence from '@/components/guardian/NotebookEvidence.vue'
import { useGuardianNotebookRefresh } from '@/composables/useGuardianNotebookRefresh'
import type { GuardianActivityItemRecord, GuardianNotebook, GuardianLinkInfo } from '@/types'
import GuardianRequests from '@/components/guardian/GuardianRequests.vue'
import PreferenceSourceBadge from '@/components/settings/PreferenceSourceBadge.vue'
import {
  GUARDIAN_CHILD_TAB_VALUES,
  ROLE_PREFERENCE_KEYS,
  normalizeChildViewOverrides,
  useRolePreference,
  type GuardianChildTab,
} from '@/utils/rolePreferences'

const { invoke } = useLocalApi()
const route = useRoute()
const { t, locale } = useI18n()
const linkId = route.params.linkId as string

const { links, refreshLinks, getNotebook, listActivityItems, childActivity, revokeLink } = useGuardian()

const link = computed<GuardianLinkInfo | null>(
  () => links.value.find(l => l.id === linkId && l.side === 'guardian' && l.status !== 'revoked') ?? null,
)

interface EnrollmentRow {
  id: string
  course_id: string
  enrolled_at: string
  completed_at: string | null
  status: string
}
interface ProgressRow {
  id: string
  enrollment_id: string
  element_id: string
  status: string
  score: number | null
  time_spent: number | null
  updated_at: string
}
interface SubmissionRow {
  id: string
  element_id: string | null
  score: number | null
  feedback?: string | null
  status?: string
  created_at: string
}
interface ClassroomRow {
  classroom_id: string
  classroom_name?: string | null
  role: string
  display_name: string | null
  joined_at: string
}
interface CourseRow {
  id: string
  title: string
  kind: string
}

const enrollments = ref<EnrollmentRow[]>([])
const progress = ref<ProgressRow[]>([])
const submissions = ref<SubmissionRow[]>([])
const irlSubmissions = ref<SubmissionRow[]>([])
const classrooms = ref<ClassroomRow[]>([])
const courses = ref<CourseRow[]>([])
const loading = ref(true)
const book = ref<GuardianNotebook | null>(null)
const history = ref<GuardianActivityItemRecord[]>([])
const openId = ref<string | null>(typeof route.query.evidence === 'string' ? route.query.evidence : null)
const evidence = computed(() => history.value.find(item => item.id === openId.value))
const readError = ref(false)
watch(() => evidence.value?.id, async () => {
  const item = evidence.value
  if (!item || item.link_id !== link.value?.id || item.item_kind !== 'help_request'
    || item.evidence_level !== 'help_request' || item.seen_at) return
  try {
    await invoke('safety_read', { route: 'family:' + item.link_id, id: item.source_entity_id })
  } catch { readError.value = true }
}, { flush: 'post' })
const revoking = ref(false)
const childOverridesPref = useRolePreference(
  ROLE_PREFERENCE_KEYS.GUARDIAN_CHILD_VIEW_OVERRIDES,
  normalizeChildViewOverrides,
)
const savedDefaultTab = computed<GuardianChildTab | undefined>(
  () => childOverridesPref.value.value[linkId]?.default_tab,
)
const effectiveDefaultTab = computed<GuardianChildTab>(() => savedDefaultTab.value ?? 'overview')
const hasDefaultTabOverride = computed(() => savedDefaultTab.value !== undefined)
const savingTabPref = ref(false)
const tabPrefError = ref('')
// 'privacy' holds the child's online status choices; it is never a default tab.
const selectedTab = ref<GuardianChildTab | 'privacy' | null>(null)
// `?request=<id>` opens the tab that holds the child's requests, for this
// visit only: the saved default tab stays as the guardian left it.
const requestId = computed(() => typeof route.query.request === 'string' ? route.query.request : null)
watch(requestId, (id) => { if (id) selectedTab.value = 'overview' }, { immediate: true })

const activeTab = computed<GuardianChildTab | 'privacy'>({
  get: () => selectedTab.value ?? effectiveDefaultTab.value,
  set: (value) => { selectedTab.value = value },
})

async function setChildDefaultTab(next: GuardianChildTab) {
  savingTabPref.value = true
  tabPrefError.value = ''
  try {
    await childOverridesPref.update((current) => {
      const all = { ...current }
      if (next === 'overview') {
        delete all[linkId]
      } else {
        all[linkId] = { ...(current[linkId] ?? {}), default_tab: next }
      }
      return Object.keys(all).length === 0 ? null : all
    })
    selectedTab.value = next
  } catch (e) {
    tabPrefError.value = String(e)
  } finally {
    savingTabPref.value = false
  }
}

async function resetChildDefaultTab() {
  await setChildDefaultTab('overview')
}

const tabs = computed(() => [
  { key: 'overview', label: t('guardian.detail.tabOverview') },
  { key: 'courses', label: t('guardian.detail.tabCourses') },
  { key: 'submissions', label: t('guardian.detail.tabSubmissions') },
  { key: 'classrooms', label: t('guardian.detail.tabClassrooms') },
  { key: 'privacy', label: t('guardian.detail.tabPrivacy') },
])
// The child's online dot, and a one-line summary of who sees it, linking to
// the Privacy tab.
const presence = usePresence()
const childDot = computed(() => (link.value ? presence.presenceFor(link.value.peer_did, 'guardian') : null))
const childRules = ref<ChildRules | null>(null)
watch(link, async (current) => {
  if (!current || current.status === 'pending' || childRules.value) return
  try { childRules.value = await presence.childRules(current.id) } catch { /* No summary until it loads. */ }
}, { immediate: true })
const statusSummary = computed(() => {
  const rules = childRules.value
  if (!rules) return null
  const who = rules.audience === 'shared' ? t('settings.presence.guardian.shared')
    : rules.audience === 'guardian' ? t('settings.presence.guardian.only') : t('settings.presence.who.nobody')
  const seen = rules.last_seen === 'hidden' ? t('settings.presence.header.hiddenLastSeen')
    : t('settings.presence.header.lastSeen', { format: t(`settings.presence.format.${rules.last_seen}`) })
  return `${t('settings.presence.header.status', { who })} · ${seen}`
})
const childName = computed(() => book.value?.display_name || link.value?.peer_display_name || t('guardian.detail.unnamedChild'))

// The chosen tab's content settles in where the last one stood. The tab
// itself changes at once; nothing waits for the motion.
const panel = ref<HTMLElement | null>(null)
const settlePanel = useSettleIn()
watch(activeTab, () => settlePanel(panel.value), { flush: 'post' })

const courseTitle = (courseId: string) =>
  courses.value.find(c => c.id === courseId)?.title ?? `${courseId.slice(0, 12)}…`

const progressByEnrollment = computed(() => {
  const map = new Map<string, ProgressRow[]>()
  for (const p of progress.value) {
    const list = map.get(p.enrollment_id) ?? []
    list.push(p)
    map.set(p.enrollment_id, list)
  }
  return map
})

useGuardianNotebookRefresh(async () => {
  try {
    await refreshLinks()
    if (!link.value || link.value.status === 'pending') {
      book.value = null
      history.value = []
      return
    }
    const [notebook, items, en, prog, subs, irl, rooms, courseRows] = await Promise.all([
      getNotebook(linkId), listActivityItems(linkId),
      childActivity<EnrollmentRow>(linkId, 'enrollments'),
      childActivity<ProgressRow>(linkId, 'element_progress'),
      childActivity<SubmissionRow>(linkId, 'element_submissions'),
      childActivity<SubmissionRow>(linkId, 'plugin_irl_submissions'),
      childActivity<ClassroomRow>(linkId, 'classroom_members'),
      childActivity<CourseRow>(linkId, 'courses'),
    ])
    book.value = notebook
    history.value = items
    enrollments.value = en
    progress.value = prog
    submissions.value = subs
    irlSubmissions.value = irl
    classrooms.value = rooms
    courses.value = courseRows
    readError.value = false
  } catch { readError.value = true }
  finally { loading.value = false }
})

const scores = computed(() => history.value.flatMap(item => {
  const score = item.data.score
  return typeof score === 'number' && score >= 0 && score <= 1
    ? [{ id: item.id, title: item.title, score }]
    : []
}).slice(0, 6))
const confirmingUnlink = ref(false)
async function unlink() {
  confirmingUnlink.value = false
  revoking.value = true
  try {
    await revokeLink(linkId)
  } finally {
    revoking.value = false
  }
}

function formatDay(iso: string): string {
  return new Date(iso).toLocaleDateString(locale.value, { dateStyle: 'medium' })
}

function pct(v: number | null): string {
  return v === null ? '—' : `${Math.round(v * 100)}%`
}
</script>

<template>
  <div class="space-y-6">
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div class="flex min-w-0 items-center gap-3">
        <NotebookCover :cover="book?.cover" />
        <div class="min-w-0">
          <h1 class="break-words text-2xl font-bold text-foreground">
            {{ book?.display_name || link?.peer_display_name || $t('guardian.detail.unnamedChild') }}
            <span v-if="link && childAge(link) !== null" class="text-base font-normal text-muted-foreground">
              · {{ $t('guardian.detail.yearsOld', { age: childAge(link) }) }}
            </span>
          </h1>
          <p v-if="book?.cover.cover_story" class="whitespace-pre-wrap break-words">{{ book.cover.cover_story }}</p>
          <p v-if="childDot" class="flex items-center gap-1.5 text-sm text-foreground" data-testid="child-presence-line"><PresenceDot :state="childDot" size="sm" inline />{{ childDot.label }}</p>
          <button v-if="link && link.status !== 'pending' && statusSummary" type="button" class="mt-0.5 block text-start text-xs text-muted-foreground hover:text-foreground" data-testid="child-status-summary" @click="activeTab = 'privacy'">
            {{ statusSummary }} <span class="whitespace-nowrap font-medium text-primary">{{ $t('settings.presence.header.change') }} ›</span>
          </button>
          <NotebookTime :date="book?.last_received_at" />
        </div>
      </div>
    </div>

    <p v-if="readError" role="status">{{ $t('guardian.notebook.unavailable') }}</p>
    <div
      v-if="link && link.status !== 'pending'"
      data-testid="child-view-preference"
      class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border bg-card px-4 py-2.5 text-xs"
    >
      <div class="flex flex-wrap items-center gap-2">
        <label for="child-default-tab-select" class="font-medium text-foreground">
          {{ $t('guardian.preferences.childDefaultTabLabel') }}
        </label>
        <PreferenceSourceBadge
          v-if="hasDefaultTabOverride"
          provenance="custom_override"
          :label="$t('guardian.preferences.provenance.custom_override')"
          show-reset
          :reset-label="$t('guardian.preferences.removeOverride')"
          :resetting="savingTabPref"
          :reset-disabled="!childOverridesPref.available.value"
          @reset="resetChildDefaultTab"
        />
      </div>
      <select
        id="child-default-tab-select"
        :value="effectiveDefaultTab"
        :disabled="!childOverridesPref.available.value || childOverridesPref.saving.value"
        data-testid="child-default-tab-select"
        class="min-h-9 rounded-lg border border-border bg-muted px-2.5 py-1 text-xs text-foreground focus:border-primary focus:outline-none disabled:opacity-60"
        @change="setChildDefaultTab(($event.target as HTMLSelectElement).value as GuardianChildTab)"
      >
        <option v-for="tabKey in GUARDIAN_CHILD_TAB_VALUES" :key="tabKey" :value="tabKey">
          {{ tabs.find(item => item.key === tabKey)?.label ?? tabKey }}
        </option>
      </select>
      <p v-if="tabPrefError" role="alert" class="w-full text-xs text-destructive" data-testid="child-tab-pref-error">
        {{ tabPrefError }}
      </p>
    </div>
    <!-- Five tabs outgrow a phone: they scroll on their own, never the page. -->
    <div v-if="link && link.status !== 'pending'" >
      <AppTabs v-model="activeTab" :tabs="tabs" />
    </div>

    <div v-if="link && link.status !== 'pending'" ref="panel" data-guardian-panel class="space-y-6">
    <div v-if="loading" class="space-y-2">
      <div v-for="i in 4" :key="i" class="h-14 animate-pulse rounded-lg bg-muted-foreground/8" />
    </div>

    <!-- Overview -->
    <template v-else-if="activeTab === 'overview'">
      <SafetyInbox :link="linkId" :name="book?.display_name || link?.peer_display_name || undefined" />
      <section v-if="book?.recommendation" class="notebook-card space-y-3 rounded-xl border border-border bg-card p-5">
        <h2 class="font-semibold">{{ $t('guardian.notebook.summary') }}</h2>
        <p><strong>{{ book.recommendation.evidence.title }}</strong></p>
        <p class="whitespace-pre-wrap">{{ book.recommendation.evidence.summary }}</p>
        <p v-if="book.recommendation.evidence.evidence_level !== 'score_only' && book.recommendation.evidence.data.feedback !== book.recommendation.evidence.summary">{{ book.recommendation.evidence.data.feedback }}</p>
        <div class="grid gap-3 sm:grid-cols-2">
          <div><h3 class="font-medium">{{ $t('guardian.notebook.activity') }}</h3>
            <p>{{ book.recommendation.activity === 'paper_strips' ? $t('guardian.notebook.strips') : $t('guardian.notebook.review') }}</p></div>
          <div><h3 class="font-medium">{{ $t('guardian.notebook.guide') }}</h3>
            <p>{{ book.recommendation.activity === 'paper_strips' ? $t('guardian.notebook.askStrips') : $t('guardian.notebook.askReview') }}</p></div>
        </div>
        <AppButton variant="outline" size="sm" @click="openId = book.recommendation.evidence.id">{{ $t('guardian.notebook.evidence') }}</AppButton>
      </section>
      <section v-if="scores.length" class="space-y-3 rounded-xl border border-border bg-card p-5" :data-accent="book?.cover.accent_color" :data-pattern="book?.cover.chart_pattern">
        <h2 class="font-semibold">{{ $t('guardian.notebook.scores') }}</h2>
        <div v-for="point in scores" :key="point.id">
          <p class="flex justify-between gap-2 text-sm"><span>{{ point.title }}</span><span>{{ pct(point.score) }}</span></p>
          <div aria-hidden="true" class="mt-1 h-3 rounded-sm border border-border"><div class="notebook-pattern h-full" :style="{ width: pct(point.score) }" /></div>
        </div>
      </section>
      <GuardianRequests :link-id="linkId" :focus-request="requestId" :ward-name="book?.display_name || link?.peer_display_name || $t('guardian.detail.unnamedChild')" />
      <section class="space-y-2 rounded-xl border border-border bg-card p-5">
        <h2 class="font-semibold">{{ $t('guardian.detail.recentActivity') }}</h2>
        <p v-if="!history.length">{{ $t('guardian.notebook.nothing') }}</p>
        <button v-for="item in history" :key="item.id" class="pressable block w-full rounded-md border border-border p-3 text-start" @click="openId = item.id">
          <strong>{{ item.title || item.summary }}</strong><NotebookTime :date="item.received_at" />
        </button>
      </section>
    </template>

    <!-- Courses -->
    <template v-else-if="activeTab === 'courses'">
      <EmptyState illustration="books"
        v-if="!enrollments.length"
        :title="$t('guardian.detail.noEnrollmentsTitle')"
        :description="$t('guardian.detail.noEnrollmentsDescription')"
      />
      <div v-else class="space-y-3">
        <div
          v-for="en in enrollments"
          :key="en.id"
          class="rounded-xl border border-border bg-card p-5"
        >
          <div class="flex items-center gap-2">
            <h3 class="font-semibold text-foreground">{{ courseTitle(en.course_id) }}</h3>
            <AppBadge :variant="en.status === 'completed' ? 'success' : 'primary'" class="capitalize">
              {{ en.status }}
            </AppBadge>
            <span class="ml-auto text-xs text-muted-foreground">{{ $t('guardian.detail.enrolledOn', { date: formatDay(en.enrolled_at) }) }}</span>
          </div>
          <p class="mt-2 text-sm text-muted-foreground">
            {{ $t('guardian.detail.elementsCompletedMinutes', {
              completed: (progressByEnrollment.get(en.id) ?? []).filter(p => p.status === 'completed').length,
              minutes: (((progressByEnrollment.get(en.id) ?? []).reduce((n, p) => n + (p.time_spent ?? 0), 0)) / 60).toFixed(0),
            }) }}
          </p>
        </div>
      </div>
    </template>

    <!-- Submissions -->
    <template v-else-if="activeTab === 'submissions'">
      <EmptyState illustration="inbox"
        v-if="!submissions.length && !irlSubmissions.length"
        :title="$t('guardian.detail.noSubmissionsTitle')"
        :description="$t('guardian.detail.noSubmissionsDescription')"
      />
      <div v-else class="space-y-3">
        <div
          v-for="s in [...submissions, ...irlSubmissions].sort((a, b) => b.created_at.localeCompare(a.created_at))"
          :key="s.id"
          class="rounded-xl border border-border bg-card p-4"
        >
          <div class="flex items-center gap-2 text-sm">
            <span class="font-medium text-foreground">{{ $t('guardian.detail.submission') }}</span>
            <AppBadge v-if="s.status" class="capitalize">{{ s.status }}</AppBadge>
            <span class="text-muted-foreground">{{ $t('guardian.detail.score', { score: pct(s.score) }) }}</span>
            <span class="ml-auto text-xs text-muted-foreground">{{ formatDateTime(s.created_at, $i18n.locale) }}</span>
          </div>
          <p v-if="s.feedback" class="mt-1 text-sm text-muted-foreground">“{{ s.feedback }}”</p>
        </div>
      </div>
    </template>

    <!-- Privacy: the child's online status -->
    <template v-else-if="activeTab === 'privacy'">
      <PresenceSettings variant="guardian" :child-name="childName" :link-ids="[linkId]" @change="childRules = $event" />
    </template>

    <!-- Classrooms -->
    <template v-else>
      <EmptyState illustration="chat"
        v-if="!classrooms.length"
        :title="$t('guardian.detail.noClassroomsTitle')"
        :description="$t('guardian.detail.noClassroomsDescription')"
      />
      <div v-else class="space-y-3">
        <div
          v-for="c in classrooms"
          :key="c.classroom_id"
          class="flex items-center gap-3 rounded-xl border border-border bg-card p-4"
        >
          <span class="flex h-9 w-9 items-center justify-center rounded-lg bg-primary/10 text-sm font-bold text-primary-text">
            {{ (c.classroom_name || $t('guardian.detail.unnamedClassroom')).charAt(0).toUpperCase() }}
          </span>
          <div class="min-w-0">
            <p class="truncate text-sm font-medium text-foreground">{{ c.classroom_name || $t('guardian.detail.unnamedClassroom') }}</p>
            <p class="text-xs text-muted-foreground capitalize">{{ $t('guardian.detail.roleJoined', { role: c.role, date: formatDay(c.joined_at) }) }}</p>
          </div>
        </div>
      </div>
    </template>
    </div>
    <section v-if="link" class="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 border-t border-border pt-5" data-testid="manage-link">
      <div class="min-w-0 max-w-prose">
        <h2 class="font-semibold text-foreground">{{ $t('guardian.detail.manageLink') }}</h2>
        <p class="mt-1 text-sm text-muted-foreground">{{ $t('guardian.detail.manageLinkBody') }}</p>
      </div>
      <AppButton variant="danger-quiet" class="unlink min-h-11 phone:w-full" :loading="revoking" @click="confirmingUnlink = true">{{ $t('guardian.actions.unlink') }}</AppButton>
    </section>
    <ConfirmDialog
      :open="confirmingUnlink"
      :title="$t('guardian.actions.unlink')"
      :message="$t('guardian.detail.unlinkConfirm')"
      :confirm-label="$t('guardian.actions.unlink')"
      confirm-variant="danger"
      @confirm="unlink"
      @cancel="confirmingUnlink = false"
    />
    <AppModal :open="!!evidence && !!link" :title="$t('guardian.notebook.evidence')" @close="openId = null">
      <div v-if="evidence && link" class="space-y-4">
        <div class="flex items-center gap-3">
          <NotebookCover :cover="book?.cover" />
          <strong class="break-words">{{ book?.display_name || link.peer_display_name || $t('guardian.detail.unnamedChild') }}</strong>
        </div>
        <NotebookEvidence :item="evidence" />
      </div>
    </AppModal>
  </div>
</template>

<style scoped>
.unlink { border: 1px solid var(--app-border); }
</style>
