<script setup lang="ts">
import PresenceDot from '@/components/ui/PresenceDot.vue'
import { usePresence } from '@/composables/usePresence'
import ActivationTracker from '@/components/guardian/ActivationTracker.vue'
import { computed, nextTick, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useGuardian, childAge } from '@/composables/useGuardian'
import { useGuardianApprovals } from '@/composables/useGuardianApprovals'
import { useActivationTracking } from '@/composables/useGuardianActivation'
import { AppTabs, AppButton, AppBadge, EmptyState, MotionList } from '@/components/ui'
import FamilyWeekPlanner from '@/components/guardian/FamilyWeekPlanner.vue'
import NotebookCover from '@/components/guardian/NotebookCover.vue'
import NotebookWelcome from '@/components/guardian/NotebookWelcome.vue'
import NotebookTime from '@/components/guardian/NotebookTime.vue'
import { useGuardianNotebookRefresh } from '@/composables/useGuardianNotebookRefresh'
import type { GuardianNotebook, LocalNotebook } from '@/types'
import { useSetting } from '@/composables/useSettings'
import PreferenceSourceBadge from '@/components/settings/PreferenceSourceBadge.vue'

const route = useRoute()
const router = useRouter()
const { t } = useI18n()
// Several phone tabs open this page; the bar names the page, its tabs the part.
usePhoneTopBar(() => ({ title: t('nav.primary.children') }))
const { presenceFor } = usePresence()
const { children, loaded, refreshLinks, getNotebook, localNotebooks } = useGuardian()
const { fromChildren, waitingCount: approvalWaitingCount, refreshFromChildren } = useGuardianApprovals()
// Links still being made sit at the top of the page, each with its tracker.
const { guardianEntries } = useActivationTracking()

/** The paste-a-code step is open (Link child, or a deep link). */
const adding = ref(false)
const prefill = ref('')
const addPanel = ref<HTMLElement | null>(null)
async function startAdding(code = '') {
  prefill.value = code
  adding.value = true
  await nextTick()
  addPanel.value?.scrollIntoView({ block: 'nearest' })
  addPanel.value?.querySelector('input')?.focus()
}
const start = useSetting<string>('guardian.start_screen')
const selected = ref<string | null>(null)
const VALID_TABS = new Set(['notebooks', 'planner', 'progress', 'alerts'])
watch(
  () => route.query.tab,
  (tab) => {
    if (typeof tab === 'string' && VALID_TABS.has(tab)) selected.value = tab
    else if (tab === undefined) selected.value = null
  },
  { immediate: true },
)
const activeTab = computed({
  get: () => selected.value ?? (start.ref.value === 'planner' ? 'planner' : 'notebooks'),
  set: (value) => {
    selected.value = value
    if (route.path === '/guardian' && route.query.tab !== value) {
      void router.replace({ path: '/guardian', query: { ...route.query, tab: value } })
    }
  },
})
const tabs = computed(() => [
  { key: 'notebooks', label: t('guardian.notebook.notebooks') },
  { key: 'planner', label: t('guardian.notebook.planner') },
  { key: 'progress', label: t('nav.primary.progress') },
  { key: 'alerts', label: t('nav.primary.alerts') },
])

const contrast = useSetting<boolean>('guardian.high_contrast')
const startIsOverride = computed(() => start.ref.value === 'planner')
const contrastIsOverride = computed(() => contrast.ref.value === true)
const hasPreferenceOverride = computed(() => startIsOverride.value || contrastIsOverride.value)

async function resetGuardianPreferences() {
  await changePreference(
    Promise.all([
      typeof start.reset === 'function' ? start.reset() : start.set('notebooks'),
      typeof contrast.reset === 'function' ? contrast.reset() : contrast.set(false),
    ]).then(() => undefined),
  )
}
const notebooks = ref<Record<string, GuardianNotebook>>({})
const local = ref<LocalNotebook[]>([])
const readError = ref(false)
const preferencesOpen = ref(false)
const checkingLocal = ref(true)
const hasNotebooks = computed(() => cards.value.length > 0 || local.value.length > 0)
const cards = computed(() => children.value.filter(child => child.status !== 'pending' && !local.value.some(book => book.child_key === child.peer_did)).map(child => ({
  child, book: notebooks.value[child.id],
})).sort((a, b) => Number(isHelp(b.book)) - Number(isHelp(a.book))))
function isHelp(book?: GuardianNotebook) {
  return book?.highlight?.item_kind === 'help_request' && book.highlight.evidence_level === 'help_request' && !book.highlight.seen_at
}
useGuardianNotebookRefresh(async () => {
  try {
    await refreshLinks()
    local.value = await localNotebooks()
  } catch {
    readError.value = true
    return
  } finally {
    checkingLocal.value = false
  }
  const readings = await Promise.allSettled(children.value.map(async child =>
    [child.id, await getNotebook(child.id)] as const,
  ))
  readError.value = readings.some(result => result.status === 'rejected')
  for (const result of readings) {
    if (result.status === 'fulfilled') notebooks.value[result.value[0]] = result.value[1]
  }
  void refreshFromChildren()
})
/** Children with requests waiting for an answer. The card opens the first one. */
const approvalCards = computed(() => children.value
  .map(child => ({ child, waiting: fromChildren.value.filter(r => r.link_id === child.id && r.status === 'pending') }))
  .filter(card => card.waiting.length > 0))
const helpAlertCards = computed(() => cards.value.filter((card) => isHelp(card.book)))
async function changePreference(change: Promise<void>) {
  try { await change } catch { readError.value = true }
}

// Arrived from a deep link (alexandria://guardian/accept?code=…): prefill the
// paste step so the parent can confirm, then drop the query so a refresh
// doesn't re-trigger it. A watcher (not just onMounted) also covers the case
// where the parent is already on this page when the link fires.
watch(
  () => route.query.accept,
  (code) => {
    if (typeof code === 'string' && code.trim()) {
      void startAdding(code.trim())
      void router.replace({ path: '/guardian', query: {} })
    }
  },
  { immediate: true },
)

function linked() {
  adding.value = false
  prefill.value = ''
  void refreshLinks()
}

function statusLabel(status: string): string {
  if (status === 'active') return t('guardian.children.statusActive')
  if (status === 'pending') return t('guardian.consent.waiting')
  if (status === 'paused') return t('guardian.notebook.paused')
  return t('guardian.children.statusInactive')
}
</script>

<template>
  <div class="mx-auto w-full max-w-5xl space-y-5 sm:space-y-6">
    <header class="flex items-center justify-between gap-3 phone:justify-end">
      <h1 class="page-title">{{ $t('nav.primary.children') }}</h1>
      <button type="button" class="pressable flex min-h-11 min-w-11 shrink-0 items-center justify-center gap-2 rounded-xl border border-border px-3 text-sm font-medium text-muted-foreground hover:bg-muted hover:text-foreground aria-expanded:bg-muted aria-expanded:text-foreground"
        :aria-label="$t('guardian.preferences.title')" :aria-expanded="preferencesOpen" aria-controls="guardian-preferences" @click="preferencesOpen = !preferencesOpen">
        <svg aria-hidden="true" class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round">
          <path d="M3 7h4m6 0h8M3 17h8m6 0h4" />
          <circle cx="10" cy="7" r="3" /><circle cx="14" cy="17" r="3" />
        </svg>
        <span class="hidden sm:inline">{{ $t('guardian.preferences.title') }}</span>
      </button>
    </header>
    <div v-show="preferencesOpen" id="guardian-preferences" class="space-y-2 rounded-xl border border-border bg-card p-3 sm:p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <PreferenceSourceBadge
            provenance="personal_preference"
            :label="$t('guardian.preferences.scopeBadge')"
          />
          <PreferenceSourceBadge
            :provenance="hasPreferenceOverride ? 'custom_override' : 'inherited_default'"
            :label="$t(`guardian.preferences.provenance.${hasPreferenceOverride ? 'custom_override' : 'inherited_default'}`)"
            :show-reset="hasPreferenceOverride"
            :reset-label="$t('guardian.preferences.resetAll')"
            @reset="resetGuardianPreferences"
          />
        </div>
      </div>
      <div class="flex flex-wrap gap-x-6 gap-y-2 text-sm">
        <label class="flex items-center gap-2">
          <input type="checkbox" :checked="start.ref.value === 'planner'" @change="changePreference(start.set(($event.target as HTMLInputElement).checked ? 'planner' : 'notebooks'))">
          {{ $t('guardian.notebook.startPlanner') }}
        </label>
        <label class="flex items-center gap-2">
          <input type="checkbox" :checked="contrast.ref.value === true" @change="changePreference(contrast.set(($event.target as HTMLInputElement).checked))">
          {{ $t('guardian.notebook.contrast') }}
        </label>
      </div>
    </div>
    <div v-if="adding || guardianEntries.length" class="space-y-4" data-testid="guardian-activations">
      <div v-if="adding" ref="addPanel">
        <ActivationTracker side="guardian" :entry="null" :initial-code="prefill" cancellable @linked="linked" @cancel="adding = false" />
      </div>
      <ActivationTracker v-for="entry in guardianEntries" :key="entry.id" side="guardian" :entry="entry" />
    </div>
    <p v-if="readError" role="status">{{ $t('guardian.notebook.unavailable') }}</p>
    <div class="flex flex-wrap items-center justify-between gap-3">
      <AppTabs v-model="activeTab" :tabs="tabs" />
      <div v-if="hasNotebooks || guardianEntries.length || activeTab !== 'notebooks' || readError" class="flex w-full flex-wrap gap-2 sm:w-auto" data-testid="notebook-actions">
        <RouterLink to="/guardian/local-child" class="flex min-h-11 min-w-0 flex-auto items-center justify-center rounded-lg border border-border px-3 py-2 text-center text-sm hover:bg-muted sm:flex-none">{{ $t('guardian.notebook.createLocal') }}</RouterLink>
        <AppButton class="flex-auto sm:flex-none" @click="startAdding()">{{ $t('guardian.children.linkChild') }}</AppButton>
      </div>
    </div>
    <section v-if="activeTab === 'planner'" role="tabpanel">
      <RouterLink v-for="{ child, book } in cards.filter(card => isHelp(card.book))" :key="child.id"
        :to="{ path: '/guardian/child/' + child.id, query: { evidence: book?.highlight?.id } }" class="mb-3 block rounded-lg border border-border p-3">
        {{ $t('guardian.notebook.help') }} · {{ book?.display_name || child.peer_display_name }} · {{ book?.highlight?.title || book?.highlight?.summary }}
      </RouterLink>
      <FamilyWeekPlanner />
    </section>
    <section v-else-if="activeTab === 'progress'" role="tabpanel" class="space-y-3" data-testid="guardian-progress-panel">
      <p v-if="!loaded" role="status">{{ $t('common.actions.loading') }}</p>
      <EmptyState v-else-if="cards.length === 0" illustration="books" :title="$t('nav.more.guardianProgressEmpty')">
        <template #action>
          <AppButton variant="outline" @click="activeTab = 'notebooks'">{{ $t('guardian.notebook.notebooks') }}</AppButton>
        </template>
      </EmptyState>
      <div v-else class="grid gap-3 sm:grid-cols-2">
        <button
          v-for="{ child, book } in cards"
          :key="child.id"
          type="button"
          class="card pressable flex flex-col gap-1.5 p-4 text-start hover:border-primary/50"
          :data-testid="`guardian-progress-card-${child.id}`"
          @click="router.push(`/guardian/child/${child.id}`)"
        >
          <div class="flex items-center justify-between gap-2">
            <span class="font-semibold text-foreground">{{ book?.display_name || child.peer_display_name }}</span>
            <AppBadge variant="secondary">{{ statusLabel(child.status) }}</AppBadge>
          </div>
          <p v-if="book?.highlight?.title || book?.highlight?.summary" class="text-xs text-muted-foreground">
            {{ book?.highlight?.title || book?.highlight?.summary }}
          </p>
          <NotebookTime v-if="book" :notebook="book" class="text-xs text-muted-foreground" />
        </button>
      </div>
    </section>
    <section v-else-if="activeTab === 'alerts'" role="tabpanel" class="space-y-3" data-testid="guardian-alerts-panel">
      <div v-if="helpAlertCards.length > 0" class="space-y-2">
        <RouterLink
          v-for="{ child, book } in helpAlertCards"
          :key="child.id"
          :to="{ path: '/guardian/child/' + child.id, query: { evidence: book?.highlight?.id } }"
          class="block rounded-xl border border-warning/40 bg-warning/10 p-3.5 text-sm text-foreground hover:border-warning"
          :data-testid="`guardian-alert-card-${child.id}`"
        >
          {{ $t('guardian.notebook.help') }} · {{ book?.display_name || child.peer_display_name }} · {{ book?.highlight?.title || book?.highlight?.summary }}
        </RouterLink>
      </div>
      <RouterLink
        v-for="{ child, waiting } in approvalCards"
        :key="child.id"
        :to="{ path: `/guardian/child/${child.id}`, query: { request: waiting[0]?.id } }"
        class="pressable flex min-h-14 items-center gap-3 rounded-xl border border-border bg-card p-3.5 text-foreground hover:border-primary/50"
        :data-testid="`guardian-approval-card-${child.id}`"
      >
        <NotebookCover :cover="notebooks[child.id]?.cover" />
        <span class="min-w-0 flex-1">
          <strong class="block truncate">{{ notebooks[child.id]?.display_name || child.peer_display_name || $t('guardian.children.unnamedChild') }}</strong>
          <span class="block text-sm text-muted-foreground">{{ $t('guardian.requests.waiting', { count: waiting.length }) }}</span>
        </span>
        <svg class="h-5 w-5 shrink-0 text-muted-foreground rtl:-scale-x-100" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" /></svg>
      </RouterLink>
      <EmptyState v-if="loaded && !helpAlertCards.length && approvalWaitingCount === 0" illustration="bell" :title="$t('nav.more.guardianAlertsEmpty')" />
      <div class="flex" :class="helpAlertCards.length || approvalWaitingCount ? 'justify-end' : 'justify-center'">
        <AppButton variant="outline" size="xs" data-testid="guardian-alerts-open-notifications" @click="router.push('/notifications')">
          {{ $t('nav.more.openAllNotifications') }}
        </AppButton>
      </div>
    </section>
    <p v-else-if="(!loaded || checkingLocal) && !readError" role="status">{{ $t('common.actions.loading') }}</p>
    <template v-else-if="!hasNotebooks && !readError">
      <NotebookWelcome v-if="!adding && !guardianEntries.length" @link="startAdding()" />
    </template>
    <MotionList v-else appear class="grid gap-4 sm:grid-cols-2" data-tour="child-cards">
      <button
        v-for="{ child, book } in cards" :key="child.id"
        class="notebook-card pressable flex cursor-pointer items-start gap-4 rounded-xl border border-border bg-card p-4 text-start hover:border-primary/50"
        @click="router.push({ path: '/guardian/child/' + child.id, query: isHelp(book) ? { evidence: book?.highlight?.id } : {} })"
      >
        <NotebookCover :cover="book?.cover" />
        <span class="min-w-0 flex-1 space-y-1">
          <strong class="block break-words">{{ book?.display_name || child.peer_display_name || $t('guardian.children.unnamedChild') }}</strong>
          <span v-if="childAge(child) !== null" class="text-xs text-muted-foreground">{{ $t('guardian.children.ageShort', { age: childAge(child) }) }}</span>
          <AppBadge v-if="child.status !== 'active'" variant="secondary">{{ statusLabel(child.status) }}</AppBadge>
          <span v-if="presenceFor(child.peer_did, 'guardian')" class="flex items-center gap-1.5 text-xs text-muted-foreground" data-testid="child-presence-line"><PresenceDot :state="presenceFor(child.peer_did, 'guardian')!" size="sm" inline />{{ presenceFor(child.peer_did, 'guardian')!.label }}</span>
          <strong v-if="isHelp(book)" class="block text-sm">{{ $t('guardian.notebook.help') }}</strong>
          <span v-if="book?.highlight" class="block break-words text-sm">{{ book.highlight.title || book.highlight.summary }}</span>
          <NotebookTime :date="book?.last_received_at" />
        </span>
      </button>
      <button v-for="book in local" :key="book.child_key" class="notebook-card pressable flex cursor-pointer items-center gap-4 rounded-xl border border-border bg-card p-4 text-start" @click="activeTab = 'planner'">
        <NotebookCover :cover="book.cover" />
        <span><strong class="block">{{ book.display_name }}</strong><span class="text-sm">{{ $t('guardian.notebook.planner') }}</span></span>
      </button>
    </MotionList>
  </div>
</template>

