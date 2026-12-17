<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { AppBadge, AppButton, AppModal, AppInput, EmptyState } from '@/components/ui'
import { useCredentials } from '@/composables/useCredentials'
import { useLocalApi } from '@/composables/useLocalApi'
import SourceCredentialsModal from '@/components/credential/SourceCredentialsModal.vue'
import ImportCredentialsModal from '@/components/credential/ImportCredentialsModal.vue'
import ShareCredentialModal from '@/components/credential/ShareCredentialModal.vue'
import SelectiveShareModal from '@/components/credential/SelectiveShareModal.vue'
import { downloadTextFile } from '@/utils/downloadFile'
import {
  classNameOf,
  CREDENTIAL_KINDS,
  type CredentialClass,
} from '@/components/credential/credentialKind'
import {
  type CredentialAnchorState,
  type CredentialType,
  type DerivedSkillState,
  type IssueClaimRequest,
  type IssueCredentialRequest,
  type SkillInfo,
  type VerifiableCredential,
} from '@/types'
import { provenBloomBySkill } from '@/composables/useSkillGraphState'
import { bloomBadge, bloomName } from '@/utils/bloom'

defineProps<{ embedded?: boolean }>()

const route = useRoute()
const router = useRouter()
const api = useCredentials()
const { invoke } = useLocalApi()

// Core data ---------------------------------------------------------------
const derived = ref<DerivedSkillState[]>([])
const localDid = ref<string | null>(null)
const skillNames = ref<Map<string, string>>(new Map())
// id → input credential, for resolving each derived state's `sources`.
const credById = ref<Map<string, VerifiableCredential>>(new Map())
// id → anchor state, for the credentials this device issued.
const anchorById = ref<Map<string, CredentialAnchorState>>(new Map())
const initialLoading = ref(true)
const recomputing = ref(false)

// Optional skill pre-filter, set via `?skill=` (e.g. the "View credential"
// link from My Learning lands here filtered to a course's skill).
const skillFilter = ref<string | null>(
  typeof route.query.skill === 'string' ? route.query.skill : null,
)

// Search + sort -----------------------------------------------------------
const search = ref('')
type SortKey = 'level' | 'confidence' | 'trust' | 'evidence' | 'name' | 'recent'
const sortKey = ref<SortKey>('level')

// Drill-down --------------------------------------------------------------
const sourceOpen = ref(false)
const activeState = ref<DerivedSkillState | null>(null)

// Lifecycle ---------------------------------------------------------------
const loadFailed = ref(false)
onMounted(load)

async function load() {
  initialLoading.value = true
  await refresh()
  initialLoading.value = false
}

async function refresh(force = false) {
  loadFailed.value = false
  try {
    localDid.value = await invoke<string | null>('get_local_did')
    const skills = await invoke<SkillInfo[]>('list_skills', {})
    skillNames.value = new Map(skills.map((s) => [s.id, s.name]))

    const credentials = await api.list()
    if (!credentials) {
      loadFailed.value = true
      return
    }
    const map = new Map<string, VerifiableCredential>()
    for (const c of credentials) if (c.id) map.set(c.id, c)
    credById.value = map
    const anchors = (await api.listAnchors()) ?? []
    anchorById.value = new Map(anchors.map((a) => [a.credential_id, a]))

    // Only a successful empty read means the cache needs building.
    let states = localDid.value ? await api.listDerivedStates(localDid.value) : []
    if (localDid.value && states && (force || states.length === 0)) {
      const count = await api.recomputeAll()
      states = count === null ? null : await api.listDerivedStates(localDid.value)
    }
    if (states === null) loadFailed.value = true
    else derived.value = states
  } catch {
    loadFailed.value = true
  }
}

async function recompute() {
  recomputing.value = true
  await refresh(true)
  recomputing.value = false
}

// Helpers -----------------------------------------------------------------
function skillLabel(id: string): string {
  return skillNames.value.get(id) ?? id
}

/**
 * The kind of thinking a skill's credentials evidence (Bloom), or null when no
 * source is loaded. This leads the card; the 1–5 `level` is the score band
 * from aggregation (how well the evidence scored, not how much of it there is;
 * that is confidence) and is shown as such, never as a mastery name.
 */
function provenBloom(s: DerivedSkillState): string | null {
  const rank = provenBloomBySkill(resolvedSources(s)).get(s.skill_id)
  return rank === undefined ? null : bloomName(rank)
}

/** Resolve a derived state's source ids to loaded input credentials. */
function resolvedSources(s: DerivedSkillState): VerifiableCredential[] {
  return s.sources.map((id) => credById.value.get(id)).filter((c): c is VerifiableCredential => !!c)
}

/** Distinct input classes feeding a derived state (for the card icon row). */
function sourceClasses(s: DerivedSkillState): CredentialClass[] {
  const set = new Set<string>()
  for (const c of resolvedSources(s)) set.add(classNameOf(c.type))
  return [...set].filter((k): k is CredentialClass => k in CREDENTIAL_KINDS)
}

// Filter + sort -----------------------------------------------------------
const filtered = computed(() => {
  const q = search.value.trim().toLowerCase()
  let list = derived.value.filter((s) => {
    if (skillFilter.value && s.skill_id !== skillFilter.value) return false
    if (!q) return true
    return skillLabel(s.skill_id).toLowerCase().includes(q) || s.skill_id.toLowerCase().includes(q)
  })

  list = [...list].sort((a, b) => {
    switch (sortKey.value) {
      case 'level':
        return b.level - a.level || b.confidence - a.confidence
      case 'confidence':
        return b.confidence - a.confidence
      case 'trust':
        return b.trust_score - a.trust_score
      case 'evidence':
        return b.active_evidence_count - a.active_evidence_count
      case 'recent':
        return (b.computed_at ?? '').localeCompare(a.computed_at ?? '')
      case 'name':
        return skillLabel(a.skill_id).localeCompare(skillLabel(b.skill_id))
      default:
        return 0
    }
  })
  return list
})

const stats = computed(() => {
  const list = derived.value
  const count = list.length
  const avgLevel = count ? list.reduce((s, d) => s + d.level, 0) / count : 0
  const avgConf = count ? list.reduce((s, d) => s + d.confidence, 0) / count : 0
  return { count, avgLevel, avgConf }
})

function clearSkillFilter() {
  skillFilter.value = null
  const query = { ...route.query }
  delete query.skill
  void router.replace({ query })
}

function clearFilters() {
  search.value = ''
  if (skillFilter.value) clearSkillFilter()
}

function openSources(s: DerivedSkillState) {
  activeState.value = s
  sourceOpen.value = true
}

function openCredential(id: string) {
  sourceOpen.value = false
  router.push({ name: 'credential-detail', params: { id } })
}

// Issue modal -------------------------------------------------------------
const issueOpen = ref(false)
const issueForm = ref({
  credential_type: 'FormalCredential' as CredentialType,
  subject: '',
  skill_id: '',
  level: '4',
  score: '0.85',
  evidence_refs: '',
  expiration_date: '',
})
const issueError = ref<string | null>(null)
const issueBusy = ref(false)

function openIssue() {
  resetIssueForm()
  issueOpen.value = true
}

function resetIssueForm() {
  issueForm.value = {
    credential_type: 'FormalCredential',
    // Default to self-issuance: a credential about your own DID feeds
    // your derived skill state and shows up on this page immediately.
    subject: localDid.value ?? '',
    skill_id: '',
    level: '4',
    score: '0.85',
    evidence_refs: '',
    expiration_date: '',
  }
  issueError.value = null
}

async function submitIssue() {
  issueBusy.value = true
  issueError.value = null
  const evidenceRefs = issueForm.value.evidence_refs
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean)
  const claim: IssueClaimRequest = {
    kind: 'skill',
    skillId: issueForm.value.skill_id,
    level: Number(issueForm.value.level),
    score: Number(issueForm.value.score),
    evidenceRefs,
  }
  const req: IssueCredentialRequest = {
    credential_type: issueForm.value.credential_type,
    subject: issueForm.value.subject.trim(),
    claim,
    evidence_refs: evidenceRefs,
    expiration_date: issueForm.value.expiration_date || null,
  }
  const issued = await api.issue(req)
  issueBusy.value = false
  if (issued) {
    issueOpen.value = false
    resetIssueForm()
    await recompute()
  } else {
    issueError.value = api.error.value
  }
}

// Share -----------------------------------------------------------------
const shareOpen = ref(false)
const selectiveOpen = ref(false)
const selectiveCredentialId = ref<string | null>(null)

/** What the learner can share: the credentials about them that have an id. */
const shareable = computed(() =>
  api.credentials.value.filter((c) => !!c.id && (!localDid.value || c.credentialSubject?.id === localDid.value)),
)

function openAdvanced(credentialId: string | null) {
  shareOpen.value = false
  selectiveCredentialId.value = credentialId
  selectiveOpen.value = true
}

// Export ------------------------------------------------------------------
const exporting = ref(false)
const importOpen = ref(false)

async function exportBundle() {
  exporting.value = true
  const json = await api.exportBundle()
  if (json) downloadTextFile(`alexandria-credentials-${new Date().toISOString().slice(0, 10)}.json`, json)
  exporting.value = false
}
</script>

<template>
  <div>
    <!-- Header -->
    <div class="mb-5 flex items-center justify-between gap-3 flex-wrap">
      <h1 v-if="!embedded" class="text-3xl text-foreground [font-family:Georgia,serif]">{{ $t('credentials.page.title') }}</h1>
      <div class="flex gap-2 flex-wrap items-center">
        <details class="relative">
          <summary class="cursor-pointer rounded-lg border border-border text-sm px-4 py-3">{{ $t('nav.primary.more') }}</summary>
          <div class="absolute start-0 top-full mt-1 z-10 card p-2 flex flex-col gap-2 min-w-40">
            <AppButton variant="outline" :loading="recomputing" @click="recompute">
              {{ $t('credentials.page.refresh') }}
            </AppButton>
            <AppButton variant="outline" :loading="exporting" @click="exportBundle">
              {{ $t('credentials.page.exportAll') }}
            </AppButton>
            <AppButton variant="outline" @click="importOpen = true">
              {{ $t('credentials.page.import') }}
            </AppButton>
          </div>
        </details>
        <AppButton v-if="shareable.length" variant="outline" @click="shareOpen = true">{{ $t('credentials.page.share') }}</AppButton>
        <AppButton @click="openIssue">{{ $t('credentials.page.add') }}</AppButton>
      </div>
    </div>

    <!-- Skeleton -->
    <div v-if="initialLoading" class="space-y-6">
      <div class="grid gap-4 sm:grid-cols-3">
        <div v-for="i in 3" :key="i" class="animate-pulse rounded-xl bg-card shadow-sm p-6">
          <div class="h-3 w-20 rounded bg-muted-foreground/15 mb-3" />
          <div class="h-8 w-12 rounded bg-muted-foreground/20" />
        </div>
      </div>
    </div>

    <div v-else-if="loadFailed" role="alert" class="py-10 text-center">
      <p class="mb-3 text-sm text-muted-foreground">{{ $t('common.pageLoadFailed') }}</p>
      <AppButton variant="outline" @click="load">{{ $t('common.actions.retry') }}</AppButton>
    </div>
    <template v-else>
      <div v-if="stats.count" class="flex flex-wrap gap-x-6 gap-y-2 mb-4 text-sm text-muted-foreground">
        <span>{{ $t('credentials.stats.skills') }} <strong class="text-foreground">{{ stats.count }}</strong></span>
        <span>{{ $t('credentials.stats.avgLevel') }} <strong class="text-foreground">{{ stats.avgLevel.toFixed(1) }}/5</strong></span>
        <span>{{ $t('credentials.stats.avgConfidence') }} <strong class="text-foreground">{{ (stats.avgConf * 100).toFixed(0) }}%</strong></span>
      </div>

      <!-- Search + sort -->
      <div v-if="derived.length" class="mb-4 flex flex-wrap items-center gap-2">
        <div class="min-w-[14rem] flex-1">
          <AppInput v-model="search" :placeholder="$t('credentials.search.placeholder')" />
        </div>
        <select v-model="sortKey" class="input sm:!w-auto text-sm">
          <option value="level">{{ $t('credentials.sort.level') }}</option>
          <option value="confidence">{{ $t('credentials.sort.confidence') }}</option>
          <option value="trust">{{ $t('credentials.sort.trust') }}</option>
          <option value="evidence">{{ $t('credentials.sort.evidence') }}</option>
          <option value="recent">{{ $t('credentials.sort.recent') }}</option>
          <option value="name">{{ $t('credentials.sort.name') }}</option>
        </select>
      </div>

      <!-- Active skill filter chip -->
      <div v-if="skillFilter" class="mb-4 flex items-center gap-2">
        <span class="inline-flex items-center gap-2 rounded-full bg-primary/10 px-3 py-1 text-xs font-medium text-primary">
          {{ $t('credentials.filter.skill', { name: skillLabel(skillFilter) }) }}
          <button
            type="button"
            class="text-primary/70 transition-colors hover:text-primary"
            :aria-label="$t('credentials.filter.clear')"
            @click="clearSkillFilter"
          >
            <svg class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5">
              <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
            </svg>
          </button>
        </span>
      </div>

      <EmptyState
        v-if="derived.length === 0"
        illustration="award"
        :title="$t('credentials.empty.title')"
        :description="$t('credentials.empty.noneYet')"
      >
        <template #action>
          <div class="flex justify-center flex-wrap gap-2">
            <AppButton @click="router.push('/courses')">{{ $t('courses.dashboard.browseCourses') }}</AppButton>
            <AppButton variant="outline" @click="importOpen = true">{{ $t('credentials.page.import') }}</AppButton>
          </div>
        </template>
      </EmptyState>
      <EmptyState v-else-if="filtered.length === 0" :title="$t('credentials.empty.noMatch')">
        <template #action>
          <AppButton variant="outline" @click="clearFilters">{{ $t('credentials.filter.clear') }}</AppButton>
        </template>
      </EmptyState>

      <!-- Derived credential grid -->
      <div v-else class="grid items-start gap-4 grid-cols-[repeat(auto-fit,minmax(min(100%,19rem),1fr))]">
        <article
          v-for="s in filtered"
          :key="s.skill_id"
          class="card relative p-5 hover:border-primary/50 focus-within:border-primary"
        >
          <div class="flex items-center gap-4">
            <svg class="size-12 shrink-0 text-primary" viewBox="0 0 48 48" aria-hidden="true">
              <circle cx="24" cy="24" r="22" fill="currentColor" opacity=".1"/>
              <circle cx="24" cy="24" r="21" fill="none" stroke="currentColor" stroke-width="3"
                pathLength="5" :stroke-dasharray="`${s.level} 5`" transform="rotate(-90 24 24)" />
              <path d="M15 18h18v12H15zM19 22h10m-10 4h6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>
            </svg>
            <div class="min-w-0">
              <h2 class="break-words text-base font-semibold text-foreground">{{ skillLabel(s.skill_id) }}</h2>
              <div class="mt-1 flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                {{ $t('credentials.card.score', { level: s.level }) }}
                <AppBadge v-if="provenBloom(s)" :variant="bloomBadge(provenBloom(s))">{{ $t(`common.bloom.${provenBloom(s)}`) }}</AppBadge>
              </div>
            </div>
          </div>
          <details class="mt-4 border-t border-border pt-3">
            <summary class="text-sm cursor-pointer text-muted-foreground relative z-10 w-fit">{{ $t('credentials.kind.derived.label') }}</summary>
            <!-- Confidence bar -->
            <div class="mt-3">
              <div class="mb-1 flex justify-between text-[11px] text-muted-foreground">
                <span>{{ $t('credentials.card.confidence') }}</span>
                <span>{{ (s.confidence * 100).toFixed(0) }}%</span>
              </div>
              <div class="h-1.5 w-full overflow-hidden rounded-full bg-muted">
                <div class="h-full rounded-full bg-primary" :style="{ width: `${Math.round(s.confidence * 100)}%` }" />
              </div>
            </div>

            <dl class="mt-3 grid grid-cols-2 gap-x-3 gap-y-1 text-[11px]">
              <div class="flex justify-between">
                <dt class="text-muted-foreground">{{ $t('credentials.card.trust') }}</dt>
                <dd class="font-medium">{{ (s.trust_score * 100).toFixed(0) }}%</dd>
              </div>
              <div class="flex justify-between">
                <dt class="text-muted-foreground">{{ $t('credentials.card.sources') }}</dt>
                <dd class="font-medium">{{ s.unique_issuer_clusters }}</dd>
              </div>
            </dl>
          </details>
          <!-- Evidence footer -->
          <div class="mt-2 flex items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-1">
              <span
                v-for="k in sourceClasses(s)"
                :key="k"
                class="flex h-5 w-5 items-center justify-center rounded text-white"
                :class="CREDENTIAL_KINDS[k].dot"
                :title="$t(CREDENTIAL_KINDS[k].label)"
              >
                <svg viewBox="0 0 24 24" class="h-3 w-3" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path :d="CREDENTIAL_KINDS[k].icon" />
                </svg>
              </span>
            </div>
            <button type="button" class="text-sm text-primary hover:underline before:absolute before:inset-0 before:rounded-xl" :aria-label="skillLabel(s.skill_id) + ' · ' + $t('credentials.card.evidence', { count: s.active_evidence_count }, s.active_evidence_count)" @click="openSources(s)">
              {{ $t('credentials.card.evidence', { count: s.active_evidence_count }, s.active_evidence_count) }}
            </button>
          </div>
        </article>
      </div>
    </template>

    <!-- Source / evidence drill-down -->
    <SourceCredentialsModal
      :open="sourceOpen"
      :skill-name="activeState ? skillLabel(activeState.skill_id) : ''"
      :source-count="activeState?.active_evidence_count ?? 0"
      :sources="activeState ? resolvedSources(activeState) : []"
      :anchors="anchorById"
      @close="sourceOpen = false"
      @open-credential="openCredential"
    />

    <!-- Issue modal -->
    <AppModal :open="issueOpen" :title="$t('credentials.issue.title')" max-width="32rem" @close="issueOpen = false">
      <form class="space-y-4" @submit.prevent="submitIssue">
        <div>
          <label class="label text-xs text-muted-foreground">{{ $t('credentials.issue.type') }}</label>
          <select v-model="issueForm.credential_type" class="input">
            <option value="FormalCredential">{{ $t('credentials.issue.typeFormal') }}</option>
            <option value="AssessmentCredential">{{ $t('credentials.issue.typeAssessment') }}</option>
            <option value="AttestationCredential">{{ $t('credentials.issue.typeAttestation') }}</option>
            <option value="RoleCredential">{{ $t('credentials.issue.typeRole') }}</option>
            <option value="SelfAssertion">{{ $t('credentials.issue.typeSelf') }}</option>
          </select>
        </div>
        <AppInput v-model="issueForm.subject" :label="$t('credentials.issue.subject')" placeholder="did:peer:4zQm…" />
        <AppInput v-model="issueForm.skill_id" :label="$t('credentials.issue.skill')" placeholder="skill_x" />
        <div class="grid grid-cols-2 gap-3">
          <AppInput v-model="issueForm.level" :label="$t('credentials.issue.level')" type="number" />
          <AppInput v-model="issueForm.score" :label="$t('credentials.issue.score')" type="number" />
        </div>
        <AppInput
          v-model="issueForm.evidence_refs"
          :label="$t('credentials.issue.evidence')"
          placeholder="urn:uuid:e1, urn:uuid:e2"
        />
        <AppInput
          v-model="issueForm.expiration_date"
          :label="$t('credentials.issue.expiration')"
          placeholder="2028-04-13T00:00:00Z"
        />
        <p v-if="issueError" class="text-xs text-error">{{ issueError }}</p>
      </form>
      <template #footer>
        <div class="flex justify-end gap-2">
          <AppButton variant="ghost" @click="issueOpen = false">{{ $t('common.actions.cancel') }}</AppButton>
          <AppButton :loading="issueBusy" @click="submitIssue">{{ $t('credentials.issue.submit') }}</AppButton>
        </div>
      </template>
    </AppModal>

    <ShareCredentialModal
      :open="shareOpen"
      :credentials="shareable"
      :skill-name="skillLabel"
      :anchors="anchorById"
      @close="shareOpen = false"
      @advanced="openAdvanced"
    />

    <SelectiveShareModal
      :open="selectiveOpen"
      :credential-id="selectiveCredentialId"
      @close="selectiveOpen = false"
    />

    <ImportCredentialsModal
      :open="importOpen"
      @close="importOpen = false"
      @imported="refresh"
    />
  </div>
</template>
