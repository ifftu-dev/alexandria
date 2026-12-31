<script setup lang="ts">
/**
 * Talent-index consent and publish client.
 *
 * The index that receives a record is a service outside this repository, but
 * what leaves this device is the learner's decision, and the surface making
 * that decision has to be readable by the person it affects — see
 * `docs/enterprise-boundary.md`.
 *
 * Two design rules drive the layout:
 *
 * 1. **Nothing is pre-ticked.** Consent starts empty and stays empty until the
 *    learner acts. The peer-to-peer skill graph defaults earned skills to
 *    public, which is right for finding a tutor and wrong for an employer
 *    directory; the two are deliberately unrelated settings.
 * 2. **The preview is the record, not a description of it.** It renders the
 *    exact JSON the backend produced, so there is no gap between what the
 *    learner is shown and what would be sent. A summary written by hand could
 *    drift from the wire format; this cannot.
 *
 * Saving and publishing stay separate steps. The listing goes to the
 * network's Alexandria Cloud when the learner presses Publish now, or by
 * itself whenever it changes once they switch on keeping it up to date.
 */

import { computed, onMounted, ref, watch } from 'vue'
import { useLocalApi } from "@/composables/useLocalApi"
import { useSettings } from '@/composables/useSettings'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'

import { AppButton, AppSwitch } from '@/components/ui'
import { bloomName } from '@/utils/bloom'
import { failureWords } from '@/utils/outboundRefusal'

const { invoke } = useLocalApi()

interface PreviewCandidate {
  skillId: string
  name: string
  level: number
  issuerClusters: number
  /** Highest Bloom rank evidenced, 0 = remember … 5 = create. */
  bloomLevel: number
  consented: boolean
}

interface TalentIndexConsent {
  skills: string[]
  displayName: boolean
  bio: boolean
}

interface TalentIndexPreview {
  candidates: PreviewCandidate[]
  consent: TalentIndexConsent
  record: unknown | null
}

const { t } = useI18n()
const router = useRouter()

const candidates = ref<PreviewCandidate[]>([])
const record = ref<unknown | null>(null)
const selected = ref<Set<string>>(new Set())
const includeDisplayName = ref(false)
const includeBio = ref(false)

const SYNC_KEY = 'talent_index.sync'

const loading = ref(true)
const saving = ref(false)
const savedAt = ref(0)
const error = ref('')
const loadFailed = ref(false)
/** Skills in the stored consent: what Publish now would actually send. */
const stored = ref<TalentIndexConsent>({ skills: [], displayName: false, bio: false })
const dirty = computed(() =>
  stored.value.displayName !== includeDisplayName.value || stored.value.bio !== includeBio.value ||
  stored.value.skills.length !== selected.value.size || stored.value.skills.some(id => !selected.value.has(id)),
)
const publishing = ref(false)
const published = ref(false)
const publishError = ref('')
const switching = ref(false)

const { byKey, ready, initialize, setSetting } = useSettings()
const keepUpToDate = computed(() => {
  const value = byKey.value.get(SYNC_KEY)?.current_value
  return value === 'true' || value === '1'
})

// org_cloud resolves the local profile and override. It never contacts a directory.
const availability = ref<'checking' | 'off' | 'missing' | 'ready' | 'error'>('checking')
const retry = ref(0)
watch([
  ready,
  () => byKey.value.get('organisations.enabled')?.current_value,
  () => byKey.value.get('organisations.cloud_origin')?.current_value,
  retry,
], async ([initialized, enabled], _, onCleanup) => {
  let stale = false
  onCleanup(() => { stale = true })
  availability.value = 'checking'
  publishError.value = ''
  published.value = false
  try {
    if (!initialized) {
      await initialize()
      if (!stale && !ready.value) availability.value = 'error'
      return
    }
    if (enabled === 'false' || enabled === '0') {
      availability.value = 'off'
      return
    }
    const origin = await invoke<string | null>('org_cloud')
    if (!stale) availability.value = origin ? 'ready' : 'missing'
  } catch {
    if (!stale) availability.value = 'error'
  }
}, { immediate: true })

const busy = computed(() => saving.value || switching.value || publishing.value)
const canPublish = computed(() => availability.value === 'ready' && !!record.value && !dirty.value && !busy.value)
watch([selected, includeBio, includeDisplayName], () => {
  savedAt.value = 0
  published.value = false
  publishError.value = ''
  error.value = ''
}, { flush: 'sync' })

function apply(preview: TalentIndexPreview) {
  candidates.value = preview.candidates
  record.value = preview.record
  selected.value = new Set(preview.consent.skills)
  includeDisplayName.value = preview.consent.displayName
  includeBio.value = preview.consent.bio
  stored.value = preview.consent
}

async function load() {
  loading.value = true
  loadFailed.value = false
  try {
    let preview = await invoke<TalentIndexPreview>('get_talent_index_preview')
    // Candidates come from the cached skill summaries. A profile whose cache
    // was never built (no visit to Skills & Credentials yet) has none, even
    // with credentials, so build it once before reporting an empty list.
    if (preview.candidates.length === 0 && (await invoke<number>('recompute_all')) > 0) {
      preview = await invoke<TalentIndexPreview>('get_talent_index_preview')
    }
    apply(preview)
  } catch {
    // An unread list is not an empty one: saying "no skills" here would
    // contradict the skills shown above it.
    loadFailed.value = true
  } finally {
    loading.value = false
  }
}

function toggle(skillId: string) {
  const next = new Set(selected.value)
  if (next.has(skillId)) next.delete(skillId)
  else next.add(skillId)
  selected.value = next
}

/**
 * Sends the whole consent record, not a delta.
 *
 * The preview that comes back is authoritative — it is rebuilt from what was
 * actually stored, so what the learner sees afterwards is the record their
 * choices produced rather than the one the UI predicted.
 */
async function save() {
  if (busy.value) return
  saving.value = true
  error.value = ''
  try {
    const consent: TalentIndexConsent = {
      skills: [...selected.value],
      displayName: includeDisplayName.value,
      bio: includeBio.value,
    }
    apply(await invoke<TalentIndexPreview>('set_talent_index_consent', { consent }))
    savedAt.value = Date.now()
  } catch (e) {
    error.value = failureWords(e, t)
  } finally {
    saving.value = false
  }
}

/** Sends the stored listing — the one previewed above once saved. */
async function publish() {
  if (!canPublish.value) return
  publishing.value = true
  published.value = false
  publishError.value = ''
  try {
    await invoke('publish_listing')
    published.value = true
  } catch (e) {
    publishError.value = failureWords(e, t)
  } finally {
    publishing.value = false
  }
}

async function setKeepUpToDate(value: boolean) {
  if (busy.value || (value && !canPublish.value)) return
  switching.value = true
  publishError.value = ''
  try {
    await setSetting(SYNC_KEY, value ? 'true' : 'false')
  } catch (e) {
    publishError.value = failureWords(e, t)
  } finally {
    switching.value = false
  }
}

const recordJson = computed(() =>
  record.value === null ? '' : JSON.stringify(record.value, null, 2),
)

onMounted(load)
</script>

<template>
  <section v-if="!loading" class="space-y-5 rounded-2xl border border-border bg-card p-4 sm:p-6">
    <header>
      <h2 class="text-base font-semibold text-foreground">{{ t('profile.talentIndex.title') }}</h2>
      <p class="mt-1 text-sm text-muted-foreground">
        {{ t('profile.talentIndex.description') }}
      </p>
      <div v-if="!loadFailed && candidates.length && availability !== 'ready'" role="status" data-testid="listing-availability"
        class="mt-3 flex flex-wrap items-center gap-3 rounded-xl bg-muted/60 p-3 text-sm">
        <svg class="size-5 text-primary" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M12 11v6m0-10v2"/></svg>
        <p class="min-w-0 basis-40 flex-1 leading-relaxed">
          <template v-if="availability === 'off'">{{ t('organisations.settings.off') }}</template>
          <template v-else-if="availability === 'missing'">{{ t('organisations.settings.noCloud') }}</template>
          <template v-else-if="availability === 'error'">{{ t('profile.talentIndex.checkFailed') }}</template>
          <template v-else>{{ t('common.actions.loading') }}</template>
        </p>
        <AppButton v-if="availability === 'error'" variant="outline" size="sm" @click="retry++">{{ t('common.actions.retry') }}</AppButton>
        <AppButton v-else-if="availability !== 'checking'" variant="outline" size="sm" :disabled="busy || dirty"
          @click="router.push('/settings/organisations')">{{ t('settings.nav.sections.organisations.label') }} ↗</AppButton>
      </div>
    </header>

    <div v-if="loadFailed" role="alert" class="flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
      <span>{{ t('profile.talentIndex.loadFailed') }}</span>
      <AppButton size="sm" variant="outline" @click="load">{{ t('common.actions.retry') }}</AppButton>
    </div>

    <p v-else-if="candidates.length === 0" class="text-sm text-muted-foreground">
      {{ t('profile.talentIndex.noSkills') }}
    </p>

    <template v-else>
      <fieldset :disabled="busy" class="grid min-w-0 gap-2 sm:grid-cols-2">
        <legend class="mb-2 text-sm font-semibold text-foreground">{{ t('profile.talentIndex.skillsHeading') }}</legend>
        <label
          v-for="c in candidates"
          :key="c.skillId"
          class="flex cursor-pointer items-center gap-3 rounded-xl border border-border p-3 has-checked:border-primary/50 has-checked:bg-primary/5"
        >
          <input
            type="checkbox"
            class="size-5 accent-primary shrink-0"
            :checked="selected.has(c.skillId)"
            @change="toggle(c.skillId)"
          />
          <span class="min-w-0 flex-1">
            <span class="block wrap-anywhere text-sm text-foreground">{{ c.name }}</span>
            <span class="block text-xs text-muted-foreground">
              {{ t('profile.talentIndex.level', { bloom: t(`common.bloom.${bloomName(c.bloomLevel)}`), level: c.level }) }} ·
              {{ t('profile.talentIndex.issuers', { count: c.issuerClusters }, c.issuerClusters) }}
            </span>
          </span>
        </label>
      </fieldset>

      <fieldset :disabled="busy" class="min-w-0">
        <legend class="text-sm font-semibold text-foreground">{{ t('profile.talentIndex.identityHeading') }}</legend>
        <label class="flex min-h-11 cursor-pointer items-center gap-3 text-sm text-foreground">
          <input v-model="includeDisplayName" type="checkbox" class="size-5 accent-primary" />
          {{ t('profile.talentIndex.includeDisplayName') }}
        </label>
        <label class="flex min-h-11 cursor-pointer items-center gap-3 text-sm text-foreground">
          <input v-model="includeBio" type="checkbox" class="size-5 accent-primary" />
          {{ t('profile.talentIndex.includeBio') }}
        </label>
        <p class="text-sm text-muted-foreground">{{ t('profile.talentIndex.identityNote') }}</p>
      </fieldset>

      <p data-testid="talent-index-framing" class="border-t border-border pt-4 text-sm text-foreground">
        {{ keepUpToDate ? t('profile.talentIndex.syncOn') : t('organisations.listing.framing') }}
      </p>
      <details v-if="recordJson && !dirty" class="rounded-xl border border-border bg-muted/30">
        <summary class="cursor-pointer p-3 text-sm font-medium">{{ t('profile.talentIndex.previewHeading') }}</summary>
        <pre dir="ltr" class="max-h-64 overflow-auto whitespace-pre-wrap wrap-anywhere border-t border-border p-3 text-start font-mono text-xs">{{ recordJson }}</pre>
      </details>
      <p v-else-if="dirty" role="status" class="text-sm text-muted-foreground">{{ t('profile.talentIndex.unsaved') }}</p>

      <p class="text-xs text-muted-foreground">
        {{ t('profile.talentIndex.withdrawNote') }}
      </p>

      <div class="flex flex-wrap items-center gap-3">
        <AppButton :disabled="busy" @click="save">
          {{ saving ? t('profile.talentIndex.saving') : t('profile.talentIndex.save') }}
        </AppButton>
        <span v-if="savedAt" role="status" class="text-sm font-medium text-success-text">
          {{ t('profile.talentIndex.saved') }}
        </span>
        <span v-if="error" class="text-sm text-destructive">
          {{ t('profile.talentIndex.saveFailed', { error }) }}
        </span>
      </div>

    </template>
    <div v-if="!loadFailed && ((availability === 'ready' && candidates.length) || keepUpToDate || publishError)" class="space-y-3 rounded-xl bg-muted/40 p-4" data-testid="talent-index-publish">
      <h3 class="text-sm font-medium text-foreground">{{ t('organisations.listing.heading') }}</h3>
      <div v-if="availability === 'ready' && candidates.length" class="flex flex-wrap items-center gap-3">
        <AppButton variant="outline" :disabled="!canPublish" @click="publish">
          {{ publishing ? t('organisations.listing.publishing') : t('organisations.listing.publishNow') }}
        </AppButton>
        <span v-if="published" role="status" class="text-sm text-muted-foreground">
          {{ t('organisations.listing.published') }}
        </span>
      </div>
      <p v-if="!record && !dirty && candidates.length" class="text-xs text-muted-foreground">
        {{ t('organisations.listing.nothingToPublish') }}
      </p>
      <div v-if="availability === 'ready' || keepUpToDate" class="flex items-start gap-3">
        <AppSwitch
          :model-value="keepUpToDate"
          :disabled="busy || (!keepUpToDate && !canPublish)"
          :label="t('organisations.listing.keepUpToDate')"
          @update:model-value="setKeepUpToDate"
        />
        <span class="min-w-0 flex-1">
          <span class="block text-sm text-foreground">{{ t('organisations.listing.keepUpToDate') }}</span>
          <span v-if="!keepUpToDate" class="block text-xs text-muted-foreground">{{ t('organisations.listing.keepNote') }}</span>
        </span>
      </div>
      <p v-if="publishError" role="alert" class="text-sm text-destructive">
        {{ t('organisations.listing.publishFailed', { error: publishError }) }}
      </p>
    </div>
  </section>
</template>
