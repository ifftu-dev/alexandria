<script setup lang="ts">
/**
 * Who can see the learner's skills, and the means to stop them.
 *
 * Each grant is something the learner signed. "Keep up to date" and "Stop
 * sharing" sign follow-ups to it, and the screen shows the grant as the
 * backend returns it afterwards rather than as the switch predicted: a
 * permission flipped on screen but not on the server would tell somebody they
 * had withdrawn consent when they had not.
 *
 * A grant that shares learning records (a record share) lists the courses,
 * whether individual responses go too and the identifier the records carry,
 * and can be narrowed: fewer courses, or responses no longer sent. Widening
 * needs a new request. "Stop sharing" ends record sends too.
 *
 * On a supervised profile each grant names the guardian who allowed it.
 * Turning "Keep up to date" on asks a guardian first; the switch stays off
 * until one allows it. A grant a guardian withdrew leaves the list at once
 * (sending has stopped, even before the revoke reaches the organisation),
 * with a notice until dismissed.
 *
 * Below the grants sit the two older views of the same question — which
 * institutions see the learner by name, and who has looked — because "who
 * can see me" is one question to the person asking it. Beside who has looked
 * (hosted) sits what this device sent of the learner's records (local).
 */
import { computed, onMounted, onUnmounted, ref, watch, watchEffect } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useGuardianApprovals, useSupervision } from '@/composables/useGuardianApprovals'
import { AppButton, AppSwitch, ConfirmDialog } from '@/components/ui'
import PreferenceSourceBadge from '@/components/settings/PreferenceSourceBadge.vue'
import OrgBadge from './OrgBadge.vue'
import RecordSendLog from '@/components/records/RecordSendLog.vue'
import { useRecordSendLog } from '@/composables/useRecordSendLog'
import { ROLE_PREFERENCE_KEYS, useRolePreference } from '@/utils/rolePreferences'
import { bloomName } from '@/utils/bloom'
import { orgOpeningsPath } from '@/utils/opportunity'
import type { CloudPull, GrantView, GrantsView, KnownOrganisation, OrgCheck, SyncReport } from '@/types'

const props = defineProps<{
  /** The Alexandria Cloud visibility changes are sent to. */
  cloudUrl: string
}>()

interface AccessEntry {
  directory: string
  institution: string
  /** `console_view`, `record_store_read` or `forwarded`. */
  kind: string
  /** Who looked, for a console view only. */
  role: string | null
  moduleId: string | null
  granularity: string
  at: string
}

interface Visibility {
  directory: string
  organisationId: string
  institution: string
  visibleToAdministrators: boolean
}

const { invoke } = useLocalApi()
const { t, locale } = useI18n()
const approvals = useGuardianApprovals()
const { severalGuardians, guardianName } = useSupervision()
const guardianWords = computed(() => guardianName.value ?? t('guardian.requests.yourGuardian'))

const grants = ref<GrantView[]>([])
const visibility = ref<Visibility[]>([])
const views = ref<AccessEntry[]>([])
const problems = ref<string[]>([])
const loading = ref(false)
const changing = ref('')
const grantError = ref<Record<string, string>>({})
const error = ref('')
const syncing = ref(false)
const syncReport = ref<SyncReport | null>(null)
const stopping = ref<GrantView | null>(null)
const sendLog = useRecordSendLog()
const showRevokedPref = useRolePreference(ROLE_PREFERENCE_KEYS.ORGANISATIONS_SHOW_REVOKED_GRANTS)
const togglingRevokedPref = ref(false)

async function setShowRevokedDefault(next: boolean) {
  togglingRevokedPref.value = true
  error.value = ''
  try {
    await showRevokedPref.set(next)
  } catch (e) {
    error.value = String(e)
  } finally {
    togglingRevokedPref.value = false
  }
}

async function resetShowRevokedDefault() {
  togglingRevokedPref.value = true
  error.value = ''
  try {
    await showRevokedPref.reset()
  } catch (e) {
    error.value = String(e)
  } finally {
    togglingRevokedPref.value = false
  }
}
/** Per grant: the courses and responses a narrowing would keep. */
const keptCourses = ref<Record<string, string[]>>({})
const keptInteractions = ref<Record<string, boolean>>({})
let generation = 0

const now = ref(Date.now())
watchEffect((cleanup) => {
  const next = grants.value.reduce((at, g) => {
    const end = g.expiresAt == null ? Infinity : g.expiresAt * 1000
    return g.revokedAt === null && g.withdrawnBy === null && end > now.value ? Math.min(at, end) : at
  }, Infinity)
  if (!Number.isFinite(next)) return
  const timer = setTimeout(() => { now.value = Date.now() }, Math.min(2_147_483_647, Math.max(0, next - Date.now())))
  cleanup(() => clearTimeout(timer))
})
const hasExpired = (g: GrantView) => g.expiresAt != null && g.expiresAt * 1000 <= now.value
const active = computed(() => grants.value.filter((g) => g.revokedAt === null && g.withdrawnBy === null && !hasExpired(g)))
const expired = computed(() => grants.value.filter((g) => g.revokedAt === null && g.withdrawnBy === null && hasExpired(g)))
const revoked = computed(() => grants.value.filter((g) => g.revokedAt !== null || g.withdrawnBy !== null))
/** Grants a guardian withdrew whose notice is not dismissed yet. */
const withdrawals = computed(() =>
  approvals.grantRequests.value.filter((r) => r.change === 'grant' && r.status === 'withdrawn' && r.grant_id !== null),
)
/** A request to keep `grantId` up to date that no guardian has answered. */
const syncAsk = (grantId: string) =>
  approvals.grantRequests.value.find((r) => r.change === 'keep_in_sync' && r.grant_id === grantId && r.status === 'pending') ?? null

// Openings are listed per Cloud organisation; a grant names its organisation
// by checked domain and Cloud address, so the link appears once this device
// has read an opening from the same organisation on the same Cloud.
const known = ref<KnownOrganisation[]>([])
void invoke<KnownOrganisation[]>('opportunity_known_organisations').then((orgs) => { known.value = orgs }).catch(() => undefined)
const origin = (url: string) => { try { return new URL(url).origin } catch { return url } }
function openingsOf(g: GrantView): KnownOrganisation | undefined {
  const domain = g.orgDomain.trim().toLowerCase()
  if (!domain || !g.cloudUrl) return undefined
  return known.value.find((o) => o.domain?.trim().toLowerCase() === domain && origin(o.cloud_origin) === origin(g.cloudUrl)
    && (o.verification_level === 'domain_verified' || o.verification_level === 'entity_verified'))
}

const orgOf = (g: GrantView): OrgCheck => ({ name: g.orgName, domain: g.orgDomain, verified: true, problem: null })

function when(unix: number): string {
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium' }).format(new Date(unix * 1000))
}

/**
 * One access log entry as a sentence. Roles and kinds are words from the
 * hosted service, so each maps to its own translated sentence; none of them
 * reaches the screen as it arrived.
 */
function accessSentence(a: AccessEntry): string {
  const where = a.institution
  if (a.kind === 'forwarded') return t('organisations.access.views.forwarded', { organisation: where })
  if (a.kind === 'record_store_read') return t('organisations.access.views.recordStore', { organisation: where })
  if (a.granularity !== 'named') return t('organisations.access.views.aggregate', { where })
  const who = a.role === 'instructor' || a.role === 'administrator'
    ? t(`organisations.access.views.roles.${a.role}`)
    : t('organisations.access.views.roles.someone')
  return t('organisations.access.views.named', { who, where })
}

function whenDay(iso: string): string {
  const parsed = new Date(iso)
  if (Number.isNaN(parsed.getTime())) return iso
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium' }).format(parsed)
}

function whenIso(iso: string): string {
  const parsed = new Date(iso)
  if (Number.isNaN(parsed.getTime())) return iso
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }).format(parsed)
}

/** "3 minutes ago", in the reader's language. */
function relative(unix: number): string {
  const seconds = Math.round(unix - Date.now() / 1000)
  const format = new Intl.RelativeTimeFormat(locale.value, { numeric: 'auto' })
  const steps: [Intl.RelativeTimeFormatUnit, number][] = [
    ['day', 86_400], ['hour', 3_600], ['minute', 60],
  ]
  for (const [unit, size] of steps) {
    if (Math.abs(seconds) >= size) return format.format(Math.round(seconds / size), unit)
  }
  return format.format(0, 'minute')
}

const bloomLabel = (rank: number | null) => (rank === null ? '' : t(`common.bloom.${bloomName(rank)}`))

/**
 * Keep what Cloud last said about views when a command answers without it:
 * the follow-up commands return the grant from the local record only.
 */
function replace(next: GrantView) {
  grants.value = grants.value.map((g) =>
    g.grantId === next.grantId
      ? { ...next, lastViewedAt: next.lastViewedAt ?? g.lastViewedAt, viewCount: next.viewCount ?? g.viewCount }
      : g,
  )
}

async function refresh() {
  const run = ++generation
  loading.value = true
  void sendLog.refresh()
  const [g, v, l] = await Promise.allSettled([
    invoke<GrantsView>('org_grants'),
    invoke<CloudPull<Visibility>>('fetch_visibility'),
    invoke<CloudPull<AccessEntry>>('fetch_access_log'),
  ])
  if (run !== generation) return
  const found: string[] = []
  if (g.status === 'fulfilled') {
    grants.value = g.value.grants
    found.push(...g.value.problems.map((p) => p.detail))
  } else found.push(String(g.reason))
  if (v.status === 'fulfilled') {
    visibility.value = v.value.items
    found.push(...v.value.problems.map((p) => p.detail))
  } else found.push(String(v.reason))
  if (l.status === 'fulfilled') {
    views.value = l.value.items
    found.push(...l.value.problems.map((p) => p.detail))
  } else found.push(String(l.reason))
  problems.value = [...new Set(found)]
  loading.value = false
}

async function setSync(g: GrantView, sync: boolean) {
  if (changing.value) return
  changing.value = g.grantId
  grantError.value = { ...grantError.value, [g.grantId]: '' }
  try {
    replace(await invoke<GrantView>('org_grant_set_sync', { grantId: g.grantId, sync }))
    // On a supervised profile turning it on asked a guardian instead.
    await approvals.refreshGrants()
  } catch (e) {
    grantError.value = { ...grantError.value, [g.grantId]: String(e) }
  } finally {
    changing.value = ''
  }
}

const kept = (g: GrantView): string[] => keptCourses.value[g.grantId] ?? g.records?.courses.map((c) => c.id) ?? []
const keepsInteractions = (g: GrantView): boolean =>
  keptInteractions.value[g.grantId] ?? g.records?.include_interactions ?? false

function toggleKept(g: GrantView, courseId: string, on: boolean) {
  const current = kept(g)
  keptCourses.value = {
    ...keptCourses.value,
    [g.grantId]: on ? [...new Set([...current, courseId])] : current.filter((c) => c !== courseId),
  }
}

function setKeptInteractions(g: GrantView, on: boolean) {
  keptInteractions.value = { ...keptInteractions.value, [g.grantId]: on }
}

const narrows = (g: GrantView): boolean =>
  !!g.records &&
  kept(g).length > 0 &&
  (kept(g).length < g.records.courses.length || (g.records.include_interactions && !keepsInteractions(g)))

/** Share records from fewer courses, or stop sending responses, under the same grant. */
async function narrowRecords(g: GrantView) {
  if (changing.value || !narrows(g)) return
  changing.value = g.grantId
  grantError.value = { ...grantError.value, [g.grantId]: '' }
  try {
    replace(
      await invoke<GrantView>('org_grant_narrow_records', {
        grantId: g.grantId,
        courseIds: kept(g),
        includeInteractions: keepsInteractions(g),
      }),
    )
    const courses = { ...keptCourses.value }
    const responses = { ...keptInteractions.value }
    delete courses[g.grantId]
    delete responses[g.grantId]
    keptCourses.value = courses
    keptInteractions.value = responses
  } catch (e) {
    grantError.value = { ...grantError.value, [g.grantId]: String(e) }
  } finally {
    changing.value = ''
  }
}

async function cancelSyncAsk(g: GrantView, id: string) {
  if (changing.value) return
  changing.value = g.grantId
  try {
    await approvals.cancel(id)
    await approvals.dismiss(id)
  } catch (e) {
    grantError.value = { ...grantError.value, [g.grantId]: String(e) }
  } finally {
    await approvals.refreshGrants()
    changing.value = ''
  }
}

async function dismissWithdrawal(id: string) {
  try {
    await approvals.dismiss(id)
  } finally {
    await approvals.refreshGrants()
  }
}

async function confirmStop() {
  const g = stopping.value
  if (!g) return
  changing.value = g.grantId
  grantError.value = { ...grantError.value, [g.grantId]: '' }
  try {
    replace(await invoke<GrantView>('org_grant_revoke', { grantId: g.grantId }))
    stopping.value = null
  } catch (e) {
    grantError.value = { ...grantError.value, [g.grantId]: String(e) }
    stopping.value = null
  } finally {
    changing.value = ''
  }
}

async function syncNow() {
  syncing.value = true
  syncReport.value = null
  error.value = ''
  try {
    syncReport.value = await invoke<SyncReport>('org_sync_now')
    await refresh()
  } catch (e) {
    error.value = String(e)
  } finally {
    syncing.value = false
  }
}

/**
 * Re-read afterwards rather than flipped locally, for the same reason as the
 * grants: this is a permission held on a server.
 */
async function toggleVisibility(v: Visibility) {
  changing.value = v.organisationId
  error.value = ''
  try {
    await invoke('set_visibility', {
      directoryUrl: props.cloudUrl,
      organisationId: v.organisationId,
      visible: !v.visibleToAdministrators,
    })
    visibility.value = (await invoke<CloudPull<Visibility>>('fetch_visibility')).items
  } catch (e) {
    error.value = String(e)
  } finally {
    changing.value = ''
  }
}

defineExpose({ refresh })

onMounted(() => {
  void refresh()
  void approvals.refreshGrants()
})
// Something a guardian allowed or withdrew reached the organisation.
watch(() => approvals.grantsSent.value, () => void refresh())
onUnmounted(() => { generation++ })
</script>

<template>
  <section class="space-y-5 rounded-xl border border-border bg-card p-5" data-testid="org-access">
    <header class="flex flex-wrap items-start justify-between gap-3">
      <div class="space-y-1">
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="text-base font-semibold text-foreground">{{ t('organisations.access.title') }}</h2>
          <PreferenceSourceBadge
            provenance="access_grant"
            :label="t('organisations.access.grantsBoundaryBadge')"
          />
        </div>
        <p class="text-sm text-muted-foreground">{{ t('organisations.access.note') }}</p>
        <p class="text-xs text-muted-foreground">{{ t('organisations.access.individualGrantsNote') }}</p>
      </div>
      <AppButton variant="outline" size="sm" class="shrink-0 whitespace-nowrap" :disabled="syncing" @click="syncNow">
        {{ syncing ? t('organisations.access.syncing') : t('organisations.access.syncNow') }}
      </AppButton>
    </header>

    <p v-if="syncReport" role="status" class="text-sm text-muted-foreground">
      {{ t('organisations.access.syncReport', { sent: syncReport.sent, unchanged: syncReport.unchanged }) }}
      <span v-for="f in syncReport.failed" :key="f" class="block text-destructive">
        {{ t('organisations.access.syncFailedItem', { detail: f }) }}
      </span>
    </p>
    <p v-if="error" role="alert" class="text-sm text-destructive">{{ error }}</p>

    <div
      v-for="w in withdrawals"
      :key="w.id"
      class="alert alert-warning"
      role="status"
      data-testid="grant-withdrawn"
    >
      <span class="flex-1">
        {{ t('organisations.access.withdrawnNotice', { guardian: w.decided_by_name ?? guardianWords, org: w.payload.organisation }) }}
      </span>
      <AppButton size="xs" variant="ghost" @click="dismissWithdrawal(w.id)">{{ t('organisations.access.dismiss') }}</AppButton>
    </div>

    <p v-if="!loading && !active.length" class="text-sm text-muted-foreground">{{ t('organisations.access.empty') }}</p>

    <article
      v-for="g in active"
      :key="g.grantId"
      class="space-y-3 rounded-lg border border-border p-4"
      data-testid="grant"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <OrgBadge :org="orgOf(g)" />
        <RouterLink v-if="openingsOf(g)" :to="orgOpeningsPath(openingsOf(g)!)" class="inline-flex min-h-11 items-center text-sm font-medium text-primary hover:underline md:min-h-0" data-testid="grant-openings">
          {{ t('opportunities.orgs.openings') }}
        </RouterLink>
      </div>
      <p class="text-sm text-foreground">{{ t('organisations.access.purpose', { purpose: g.purpose }) }}</p>
      <ul class="flex flex-wrap gap-1.5">
        <li
          v-for="s in g.skills"
          :key="s.skillId"
          class="rounded-full border border-border bg-muted px-2 py-0.5 text-xs text-foreground"
        >
          {{ s.name }}<span v-if="s.bloomLevel !== null" class="ms-1 opacity-70">{{ bloomLabel(s.bloomLevel) }}</span>
        </li>
      </ul>
      <div v-if="g.records" class="space-y-1" data-testid="grant-records">
        <p class="text-sm font-medium text-foreground">{{ t('organisations.records.share.heading') }}</p>
        <p class="text-xs text-muted-foreground">
          {{ g.records.courses.map((c) => c.title).join(', ') }}
          <template v-if="g.records.include_interactions"> · {{ t('organisations.records.withResponses') }}</template>
        </p>
        <p class="break-all text-xs text-muted-foreground">
          {{ t('organisations.records.carries', { identifier: g.records.actor_name }) }}
        </p>
        <p v-if="!g.records.status" class="text-xs text-muted-foreground">{{ t('organisations.records.share.stopped') }}</p>
        <p v-else-if="g.records.status.last_error" class="text-xs text-destructive">
          {{ t('organisations.records.status.error', { error: g.records.status.last_error }) }}
        </p>
        <details
          v-if="g.records.status && (g.records.courses.length > 1 || g.records.include_interactions)"
          data-testid="grant-records-narrow"
        >
          <summary class="cursor-pointer text-xs text-foreground">{{ t('organisations.records.share.narrow') }}</summary>
          <div class="mt-2 space-y-1">
            <label v-for="c in g.records.courses" :key="c.id" class="flex items-center gap-2 text-sm text-foreground">
              <input
                type="checkbox"
                :checked="kept(g).includes(c.id)"
                :data-testid="`narrow-course-${c.id}`"
                @change="toggleKept(g, c.id, ($event.target as HTMLInputElement).checked)"
              />
              <span>{{ c.title }}</span>
            </label>
            <label v-if="g.records.include_interactions" class="flex items-center gap-2 text-sm text-foreground">
              <input
                type="checkbox"
                :checked="keepsInteractions(g)"
                data-testid="narrow-interactions"
                @change="setKeptInteractions(g, ($event.target as HTMLInputElement).checked)"
              />
              <span>{{ t('organisations.records.consent.interactions') }}</span>
            </label>
            <p class="text-xs text-muted-foreground">{{ t('organisations.records.share.narrowNote', { org: g.orgName }) }}</p>
            <AppButton
              size="sm"
              variant="outline"
              data-testid="narrow-apply"
              :disabled="changing === g.grantId || !narrows(g)"
              @click="narrowRecords(g)"
            >
              {{ t('organisations.records.share.narrowApply') }}
            </AppButton>
          </div>
        </details>
      </div>
      <p v-if="g.allowedBy" class="text-xs text-success-text" data-testid="grant-allowed-by">
        {{ t('organisations.access.allowedBy', { guardian: g.allowedBy, date: when(g.grantedAt) }) }}
      </p>
      <p class="text-xs text-muted-foreground">
        {{ t('organisations.access.sharedOn', { date: when(g.grantedAt) }) }}
        <span v-if="g.expiresAt != null"> · {{ t('organisations.access.expiresOn', { date: when(g.expiresAt) }) }}</span>
        <template v-if="g.viewCount !== null">
          ·
          <template v-if="g.viewCount > 0 && g.lastViewedAt">
            {{ t('organisations.access.viewed', { count: g.viewCount, date: whenIso(g.lastViewedAt) }, g.viewCount) }}
          </template>
          <template v-else>{{ t('organisations.access.notViewed') }}</template>
        </template>
      </p>

      <div class="flex flex-wrap items-center gap-3 border-t border-border pt-3">
        <AppSwitch
          :model-value="g.sync"
          :disabled="changing === g.grantId || syncAsk(g.grantId) !== null || (!g.sync && g.expiresAt != null)"
          :label="t('organisations.access.keepUpToDate')"
          @update:model-value="(v: boolean) => setSync(g, v)"
        />
        <span class="min-w-0 flex-1">
          <span class="block text-sm text-foreground">{{ t('organisations.access.keepUpToDate') }}</span>
          <span v-if="syncAsk(g.grantId)" class="block text-xs text-warning-text" data-testid="grant-sync-waiting">
            {{ severalGuardians ? t('organisations.access.syncWaitingSeveral') : t('organisations.access.syncWaiting', { guardian: guardianWords }) }}
            <button
              type="button"
              class="ms-1 underline"
              :disabled="changing === g.grantId"
              @click="cancelSyncAsk(g, syncAsk(g.grantId)!.id)"
            >{{ t('organisations.requests.guardian.cancel') }}</button>
          </span>
          <span v-else-if="g.syncError" class="block text-xs text-destructive">
            {{ t('organisations.access.syncFailed', { error: g.syncError }) }}
          </span>
          <span v-else-if="g.syncedAt" class="block text-xs text-muted-foreground">
            {{ t('organisations.access.updated', { relative: relative(g.syncedAt) }) }}
          </span>
        </span>
        <AppButton size="sm" variant="danger" :disabled="changing === g.grantId" @click="stopping = g">
          {{ t('organisations.access.stop') }}
        </AppButton>
      </div>
      <p v-if="grantError[g.grantId]" role="alert" class="text-sm text-destructive">{{ grantError[g.grantId] }}</p>
    </article>

    <ul v-if="expired.length" data-testid="expired" class="space-y-1 text-sm text-muted-foreground">
      <li v-for="g in expired" :key="g.grantId">
        {{ g.orgName }} ({{ g.orgDomain }}) · {{ t('organisations.access.expiredOn', { date: when(g.expiresAt!) }) }}
      </li>
    </ul>
    <details v-if="revoked.length" :open="showRevokedPref.value.value" data-testid="revoked">
      <summary class="cursor-pointer text-sm font-medium text-foreground">
        {{ t('organisations.access.revokedHeading', { count: revoked.length }) }}
      </summary>
      <div class="mt-2 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-muted/20 px-3 py-2 text-xs">
        <div class="flex flex-wrap items-center gap-2">
          <span class="text-muted-foreground">{{ t('organisations.access.showRevokedDefaultLabel') }}</span>
          <PreferenceSourceBadge
            :provenance="showRevokedPref.provenance.value"
            :label="t(`organisations.settings.provenance.${showRevokedPref.provenance.value}`)"
            :show-reset="showRevokedPref.isOverride.value"
            :reset-label="t('organisations.settings.resetDefault')"
            :resetting="togglingRevokedPref"
            :reset-disabled="!showRevokedPref.available.value"
            @reset="resetShowRevokedDefault"
          />
        </div>
        <AppSwitch
          :model-value="showRevokedPref.value.value"
          :disabled="!showRevokedPref.available.value || showRevokedPref.saving.value"
          :label="t('organisations.access.showRevokedDefaultLabel')"
          data-testid="org-show-revoked-switch"
          @update:model-value="setShowRevokedDefault"
        />
      </div>
      <ul class="mt-2 space-y-1">
        <li v-for="g in revoked" :key="g.grantId" class="text-sm text-muted-foreground">
          {{ g.orgName }} ({{ g.orgDomain }}) ·
          <template v-if="g.withdrawnBy">
            {{ t('organisations.access.withdrawnOn', { guardian: g.withdrawnBy, date: g.withdrawnAt ? whenDay(g.withdrawnAt) : when(g.revokedAt ?? g.grantedAt) }) }}
          </template>
          <template v-else>{{ t('organisations.access.stoppedOn', { date: when(g.revokedAt!) }) }}</template>
        </li>
      </ul>
    </details>

    <div class="space-y-2">
      <h3 class="text-sm font-medium text-foreground">{{ t('organisations.access.visibility.heading') }}</h3>
      <p v-if="!visibility.length" class="text-sm text-muted-foreground">{{ t('organisations.access.visibility.empty') }}</p>
      <div
        v-for="v in visibility"
        :key="v.organisationId"
        class="flex items-center gap-3 rounded-lg border border-border p-3"
      >
        <span class="min-w-0 flex-1 text-sm text-foreground">
          {{
            v.visibleToAdministrators
              ? t('organisations.access.visibility.on', { institution: v.institution })
              : t('organisations.access.visibility.off', { institution: v.institution })
          }}
        </span>
        <AppButton variant="ghost" size="sm" :disabled="changing === v.organisationId" @click="toggleVisibility(v)">
          {{ v.visibleToAdministrators ? t('organisations.access.visibility.withdraw') : t('organisations.access.visibility.allow') }}
        </AppButton>
      </div>
      <p class="text-xs text-muted-foreground">{{ t('organisations.access.visibility.note') }}</p>
    </div>

    <div class="space-y-2">
      <h3 class="text-sm font-medium text-foreground">{{ t('organisations.access.views.heading') }}</h3>
      <p v-if="!views.length" class="text-sm text-muted-foreground">{{ t('organisations.access.views.empty') }}</p>
      <ul v-else class="space-y-1">
        <li v-for="(a, i) in views" :key="i" class="text-sm text-foreground">
          {{ accessSentence(a) }}
          <span v-if="a.moduleId" class="text-muted-foreground">
            {{ t('organisations.access.views.module', { module: a.moduleId }) }}
          </span>
          <span class="text-xs text-muted-foreground"> · {{ whenIso(a.at) }}</span>
        </li>
      </ul>
    </div>

    <!-- The local half of the access log: what this device sent, and to whom. -->
    <RecordSendLog />

    <div v-if="problems.length" class="space-y-1" data-testid="access-problems">
      <h3 class="text-sm font-medium text-foreground">{{ t('organisations.problems.heading') }}</h3>
      <p v-for="p in problems" :key="p" role="alert" class="text-sm text-muted-foreground">{{ p }}</p>
      <p class="text-xs text-muted-foreground">{{ t('organisations.problems.note') }}</p>
    </div>

    <ConfirmDialog
      :open="stopping !== null"
      :title="t('organisations.access.stopTitle', { org: stopping?.orgName ?? '' })"
      :message="t('organisations.access.stopMessage', { org: stopping?.orgName ?? '' })"
      :confirm-label="t('organisations.access.stop')"
      confirm-variant="danger"
      :loading="!!stopping && changing === stopping.grantId"
      @confirm="confirmStop"
      @cancel="stopping = null"
    />
  </section>
</template>
