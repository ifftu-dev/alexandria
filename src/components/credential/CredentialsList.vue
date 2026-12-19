<script setup lang="ts">
// The "Credentials" tab: one row per credential the learner holds, newest
// first, each naming its kind, its issuer and, for a skill, the Bloom level.
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { AppButton, AppInput, AppModal, EmptyState } from '@/components/ui'
import { useCredentials } from '@/composables/useCredentials'
import { useDisplayNames } from '@/composables/useDisplayNames'
import { useSkillPortfolio } from '@/composables/useSkillPortfolio'
import ImportCredentialsModal from '@/components/credential/ImportCredentialsModal.vue'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import { downloadTextFile } from '@/utils/downloadFile'
import { kindOfType } from './credentialKind'
import { credentialSummary } from './credentialSummary'
import {
  extractSkillClaim,
  issuerDid,
  type CredentialType,
  type IssueClaimRequest,
  type IssueCredentialRequest,
  type VerifiableCredential,
} from '@/types'

const { t, locale } = useI18n()
const router = useRouter()
const api = useCredentials()
const portfolio = useSkillPortfolio()
const { held, localDid } = portfolio
const { displayName, hasName, username, ensureNames } = useDisplayNames()

watch(held, (list) => { void ensureNames(list.map(vc => issuerDid(vc.issuer))) }, { immediate: true })

/** The issuer by name: you, a resolved name, an @username, else a neutral label, never a DID. */
function issuerName(vc: VerifiableCredential): string {
  const did = issuerDid(vc.issuer)
  if (did && did === localDid.value) return t('credentials.list.issuerYou')
  if (hasName(did)) return displayName(did)
  const handle = username(did)
  return handle ? `@${handle}` : t('credentials.list.issuerUnnamed')
}

function dateOf(vc: VerifiableCredential): string {
  const when = new Date(vc.validFrom)
  return Number.isNaN(when.getTime()) ? '' : when.toLocaleDateString(locale.value, { day: 'numeric', month: 'short', year: 'numeric' })
}

const rows = computed(() => [...held.value]
  .sort((a, b) => (b.validFrom ?? '').localeCompare(a.validFrom ?? ''))
  .map((vc) => {
    const claim = extractSkillClaim(vc.credentialSubject)
    return {
      id: vc.id ?? '',
      kind: kindOfType(vc.type),
      title: claim ? portfolio.skillName(claim.skillId) : credentialSummary(vc, t('credentials.sources.customClaim')),
      level: claim ? Math.min(5, Math.max(0, Math.round(claim.level))) : null,
      detail: [t(kindOfType(vc.type).short), issuerName(vc), dateOf(vc)].filter(Boolean).join(' · '),
    }
  }))

// Import / export ----------------------------------------------------------
const importOpen = ref(false)
const exporting = ref(false)
async function exportBundle() {
  exporting.value = true
  const json = await api.exportBundle()
  if (json) downloadTextFile(`alexandria-credentials-${new Date().toISOString().slice(0, 10)}.json`, json)
  exporting.value = false
}

// Issue modal ----------------------------------------------------------------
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
  issueOpen.value = true
}

async function submitIssue() {
  issueBusy.value = true
  issueError.value = null
  const evidenceRefs = issueForm.value.evidence_refs.split(',').map((s) => s.trim()).filter(Boolean)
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
    await portfolio.recompute()
  } else {
    issueError.value = api.error.value
  }
}
</script>

<template>
  <div>
    <div v-if="portfolio.phase.value === 'loading' || portfolio.phase.value === 'idle'" class="cred-list">
      <div v-for="i in 3" :key="i" class="flex animate-pulse items-center gap-3 p-4">
        <div class="h-8 w-8 rounded-lg bg-muted-foreground/15" />
        <div class="flex-1 space-y-2"><div class="h-3 w-40 rounded bg-muted-foreground/15" /><div class="h-3 w-56 rounded bg-muted-foreground/10" /></div>
      </div>
    </div>

    <div v-else-if="portfolio.phase.value === 'error'" role="alert" class="py-10 text-center">
      <p class="mb-3 text-sm text-muted-foreground">{{ $t('common.pageLoadFailed') }}</p>
      <AppButton variant="outline" @click="portfolio.refresh()">{{ $t('common.actions.retry') }}</AppButton>
    </div>

    <template v-else>
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <p class="text-xs text-muted-foreground">
          <template v-if="rows.length">{{ $t('credentials.list.count', { count: rows.length }, rows.length) }}</template>
        </p>
        <div class="flex flex-wrap items-center gap-2">
          <AppButton variant="outline" size="sm" @click="importOpen = true">{{ $t('credentials.page.import') }}</AppButton>
          <AppButton v-if="rows.length" variant="outline" size="sm" :loading="exporting" @click="exportBundle">{{ $t('credentials.page.exportAll') }}</AppButton>
          <details class="more-menu relative">
            <summary class="btn btn-outline btn-sm cursor-pointer list-none">{{ $t('nav.primary.more') }}</summary>
            <div class="absolute end-0 top-full z-10 mt-1 flex min-w-44 flex-col gap-2 card p-2">
              <AppButton variant="outline" size="sm" :loading="portfolio.recomputing.value" @click="portfolio.recompute()">
                {{ $t('credentials.page.refresh') }}
              </AppButton>
              <AppButton variant="outline" size="sm" @click="openIssue">{{ $t('credentials.page.add') }}</AppButton>
            </div>
          </details>
        </div>
      </div>

      <EmptyState
        v-if="rows.length === 0"
        illustration="award"
        :title="$t('credentials.empty.title')"
        :description="$t('credentials.list.emptyBody')"
      >
        <template #action>
          <div class="flex justify-center flex-wrap gap-2">
            <AppButton @click="router.push('/courses')">{{ $t('courses.dashboard.browseCourses') }}</AppButton>
            <AppButton variant="outline" @click="importOpen = true">{{ $t('credentials.page.import') }}</AppButton>
          </div>
        </template>
      </EmptyState>

      <ul v-else class="cred-list">
        <li v-for="row in rows" :key="row.id">
          <button type="button" class="cred-row" @click="router.push({ name: 'credential-detail', params: { id: row.id } })">
            <span class="cred-kind text-white" :class="row.kind.dot" aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path :d="row.kind.icon" /></svg>
            </span>
            <span class="cred-main">
              <span class="cred-name" dir="auto">{{ row.title }}</span>
              <span class="cred-sub">{{ row.detail }}</span>
            </span>
            <BloomSteps v-if="row.level !== null" class="cred-level" size="sm" :earned="row.level" />
            <svg class="cred-chevron rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M9 5l7 7-7 7" /></svg>
          </button>
        </li>
      </ul>
    </template>

    <ImportCredentialsModal :open="importOpen" @close="importOpen = false" @imported="portfolio.refresh()" />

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
        <AppInput v-model="issueForm.evidence_refs" :label="$t('credentials.issue.evidence')" placeholder="urn:uuid:e1, urn:uuid:e2" />
        <AppInput v-model="issueForm.expiration_date" :label="$t('credentials.issue.expiration')" placeholder="2028-04-13T00:00:00Z" />
        <p v-if="issueError" class="text-xs text-error">{{ issueError }}</p>
      </form>
      <template #footer>
        <div class="flex justify-end gap-2">
          <AppButton variant="ghost" @click="issueOpen = false">{{ $t('common.actions.cancel') }}</AppButton>
          <AppButton :loading="issueBusy" @click="submitIssue">{{ $t('credentials.issue.submit') }}</AppButton>
        </div>
      </template>
    </AppModal>
  </div>
</template>

<style scoped>
.cred-list { overflow: hidden; border: 1px solid var(--app-border); border-radius: 14px; background: var(--app-card); }
.cred-list > * + * { border-top: 1px solid var(--app-border); }
.cred-row { display: grid; grid-template-columns: auto minmax(0, 1fr) auto auto; align-items: center; gap: 12px; width: 100%; padding: 12px 14px; text-align: start; }
.cred-row:hover { background: var(--app-muted); }
.cred-row:focus-visible { outline: 2px solid var(--app-primary); outline-offset: -2px; }
.cred-kind { display: grid; place-items: center; width: 32px; height: 32px; border-radius: 9px; }
.cred-kind svg { width: 17px; height: 17px; }
.cred-main { display: flex; flex-direction: column; min-width: 0; }
.cred-name { overflow: hidden; font-size: 14px; font-weight: 600; color: var(--app-foreground); text-overflow: ellipsis; white-space: nowrap; }
.cred-sub { overflow: hidden; font-size: 12px; color: var(--app-muted-foreground); text-overflow: ellipsis; white-space: nowrap; }
.cred-chevron { width: 16px; height: 16px; color: var(--app-muted-foreground); }
.more-menu > summary::-webkit-details-marker { display: none; }
@media (max-width: 639px) {
  .cred-row { grid-template-columns: auto minmax(0, 1fr) auto; grid-template-areas: "kind main chevron" "kind level chevron"; row-gap: 6px; }
  .cred-kind { grid-area: kind; align-self: start; }
  .cred-main { grid-area: main; }
  .cred-level { grid-area: level; }
  .cred-chevron { grid-area: chevron; }
}
</style>
