<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppAlert, AppBadge, AppButton, AppInput, AppModal, AppSpinner } from '@/components/ui'
import { useDisplayNames } from '@/composables/useDisplayNames'
import { useSetting } from '@/composables/useSettings'
import { useCredentialShare, type Sentence, type ShareCandidate, type ShareVerdict, type WhoLine } from '@/composables/useCredentialShare'
import { issuerDid, type CredentialAnchorState, type VerifiableCredential } from '@/types'
import { anchorBadge } from './anchorStatus'
import { credentialSummary } from './credentialSummary'
import { kindOfType } from './credentialKind'
import { INVALID_REASON_KEY } from './trustSentences'

/**
 * Share one credential: choose it, see what the person checking it will see,
 * then copy the link or save the file (the share sheet on a phone).
 * docs/credential-share-spec.md, Flow.
 */
const props = defineProps<{
  open: boolean
  /** The credentials offered in the list. */
  credentials: VerifiableCredential[]
  /** Set from a credential's detail view: the flow opens on its preview. */
  preselectedId?: string | null
  /** Skill id to name, where the caller knows it. */
  skillName?: (id: string) => string
  /** Anchor state by credential id, for credentials this device issued. */
  anchors?: ReadonlyMap<string, CredentialAnchorState>
}>()

const emit = defineEmits<{
  close: []
  /** Open the selective form for the chosen credential, if any. */
  advanced: [credentialId: string | null]
}>()

const { t, locale } = useI18n()
const { displayName, ensureNames } = useDisplayNames()
const flow = useCredentialShare()
const copied = ref(false)
const downloadInitiated = ref(false)
const sharingEnabled = useSetting<boolean>('privacy.credential_sharing_enabled')
const shareLinksEnabled = useSetting<boolean>('privacy.credential_share_links_enabled')
const selectiveOnly = useSetting<boolean>('privacy.credential_selective_only')
const stoppedIdsSetting = useSetting<string[]>('privacy.credential_stopped_ids')

const isSharingPaused = computed(() => sharingEnabled.ref.value === false)
const isShareLinksEnabled = computed(() => shareLinksEnabled.ref.value === true)
const isSelectiveOnly = computed(() => selectiveOnly.ref.value === true)
const isStoppedListCorrupt = computed(() => {
  const raw = stoppedIdsSetting.ref.value
  return raw !== null && (!Array.isArray(raw) || raw.some((x) => typeof x !== 'string'))
})
const stoppedIds = computed(() => {
  const raw = stoppedIdsSetting.ref.value
  return new Set(Array.isArray(raw) ? raw.filter((x): x is string => typeof x === 'string') : [])
})
const chosenStopped = computed(() => {
  if (isStoppedListCorrupt.value) return true
  const id = flow.chosen.value?.id
  return id ? stoppedIds.value.has(id) : false
})
const deliveryBlockedByPolicy = computed(
  () => isSharingPaused.value || isSelectiveOnly.value || chosenStopped.value,
)

function rowOf(c: VerifiableCredential & { id: string }): ShareCandidate {
  return {
    id: c.id,
    name: credentialSummary(c, t('credentials.sources.customClaim'), props.skillName),
    issuer: `${displayName(issuerDid(c.issuer))} · ${(c.validFrom ?? '').slice(0, 10)}`,
    credential: c,
  }
}

watch(
  () => props.open,
  async (open) => {
    if (!open) {
      copied.value = false
      downloadInitiated.value = false
      flow.back()
      return
    }
    copied.value = false
    downloadInitiated.value = false
    const shareable = props.credentials
      .filter((c): c is VerifiableCredential & { id: string } => !!c.id)
      .sort((a, b) => (b.validFrom ?? '').localeCompare(a.validFrom ?? ''))
    await ensureNames(shareable.map((c) => issuerDid(c.issuer)))
    if (!props.open) return
    await flow.open(shareable.map(rowOf), props.preselectedId ?? undefined)
  },
  { immediate: true },
)

watch(
  [isSharingPaused, isSelectiveOnly, isShareLinksEnabled, chosenStopped],
  () => {
    if (!props.open || !flow.chosen.value) return
    copied.value = false
    downloadInitiated.value = false
    if (deliveryBlockedByPolicy.value) {
      flow.invalidate()
      return
    }
    if (flow.preview.value.kind !== 'loading') {
      void flow.choose(flow.chosen.value)
    }
  },
)

/** From the detail view with one credential there is nothing else to choose. */
const canChooseAnother = computed(() => flow.candidates.value.length > 1)

const VERDICT: Record<ShareVerdict, { key: string; symbol: string; tone: string }> = {
  valid: { key: 'credentials.share.verdict.valid', symbol: '✓', tone: 'verdict-valid' },
  not_valid: { key: 'credentials.share.verdict.notValid', symbol: '✕', tone: 'verdict-not-valid' },
  cant_confirm: { key: 'credentials.share.verdict.cantConfirm', symbol: '?', tone: 'verdict-pending' },
}

const WHO_TONE: Record<WhoLine['tone'], string> = {
  success: 'text-success',
  primary: 'text-primary',
  caution: 'text-warning-text',
  neutral: 'text-foreground',
}

function formatDate(iso: string): string {
  const parsed = new Date(iso)
  if (Number.isNaN(parsed.getTime())) return iso
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium' }).format(parsed)
}

const ready = computed(() => (flow.preview.value.kind === 'ready' ? flow.preview.value : null))
const statusDate = computed(() => (ready.value?.statusDate ? formatDate(ready.value.statusDate) : null))

const reasonLine = computed(() => {
  const reason = ready.value?.reason
  return reason ? t('credentials.detail.trustDetail.invalid', { reasons: t(INVALID_REASON_KEY[reason]) }) : ''
})

/** A sentence with its parameters, translating those that are message keys. */
function say(sentence: Sentence): string {
  const params: Record<string, string> = { ...sentence.params }
  for (const [name, key] of Object.entries(sentence.keyParams ?? {})) params[name] = t(key)
  return t(sentence.key, params)
}

async function copyLink() {
  const chosenId = flow.chosen.value?.id
  const ok = await flow.copyLink()
  if (props.open && flow.chosen.value?.id === chosenId) {
    copied.value = ok
  }
}

async function saveFile() {
  const chosenId = flow.chosen.value?.id
  const ok = await flow.saveFile()
  if (props.open && flow.chosen.value?.id === chosenId) {
    downloadInitiated.value = ok
  }
}

async function shareSheet() {
  await flow.shareSheet()
}

function close() {
  emit('close')
}
</script>

<template>
  <AppModal :open="open" :title="$t('credentials.share.title')" max-width="36rem" @close="close">
    <!-- Step 1: choose -->
    <div v-if="flow.step.value === 'choose'" class="space-y-3">
      <AppAlert v-if="isSharingPaused" variant="warning" data-testid="share-modal-paused">
        {{ $t('credentials.disclosure.pausedNotice') }}
      </AppAlert>
      <AppAlert v-else-if="isSelectiveOnly" variant="warning" data-testid="share-modal-selective-only">
        {{ $t('credentials.disclosure.selectiveOnlyNotice') }}
      </AppAlert>
      <p class="text-sm text-muted-foreground">{{ $t('credentials.share.chooseIntro') }}</p>
      <AppInput v-model="flow.query.value" :placeholder="$t('credentials.share.searchPlaceholder')" />
      <ul v-if="flow.filtered.value.length" class="divide-y divide-border rounded-lg border border-border" data-share-list>
        <li v-for="row in flow.filtered.value" :key="row.id">
          <button
            type="button"
            class="share-row pressable flex w-full items-center gap-3 p-3 text-start transition-colors hover:bg-muted/40 disabled:opacity-50"
            :disabled="isSharingPaused || isSelectiveOnly || isStoppedListCorrupt || stoppedIds.has(row.id)"
            @click="flow.choose(row)"
          >
            <span
              class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-white pointer-events-none"
              :class="kindOfType(row.credential.type).dot"
            >
              <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path :d="kindOfType(row.credential.type).icon" />
              </svg>
            </span>
            <span class="min-w-0 flex-1 pointer-events-none">
              <span class="block truncate text-sm font-medium text-foreground">{{ row.name }}</span>
              <span class="block truncate text-xs text-muted-foreground">{{ row.issuer }}</span>
            </span>
            <span class="flex shrink-0 flex-wrap items-center justify-end gap-1 pointer-events-none">
              <AppBadge v-if="anchors?.get(row.id)" :variant="anchorBadge(anchors.get(row.id)!.status).variant">
                {{ $t(anchorBadge(anchors.get(row.id)!.status).label) }}
              </AppBadge>
              <span class="rounded-full px-2 py-0.5 text-[10px] font-semibold" :class="kindOfType(row.credential.type).badge">
                {{ $t(kindOfType(row.credential.type).short) }}
              </span>
            </span>
          </button>
        </li>
      </ul>
      <p v-else class="rounded-lg border border-dashed border-border p-6 text-center text-sm text-muted-foreground">
        {{ flow.candidates.value.length ? $t('credentials.share.noMatch') : $t('credentials.share.none') }}
      </p>
    </div>

    <!-- Step 2 and 3: preview, then send -->
    <div v-else class="space-y-4" data-share-preview>
      <div class="flex items-start justify-between gap-3">
        <div class="min-w-0">
          <p class="truncate text-sm font-semibold text-foreground" :title="flow.chosen.value?.name">{{ flow.chosen.value?.name }}</p>
          <p class="truncate text-xs text-muted-foreground">{{ flow.chosen.value?.issuer }}</p>
        </div>
        <button
          v-if="canChooseAnother"
          type="button"
          class="shrink-0 text-sm text-primary hover:underline"
          @click="flow.back()"
        >
          {{ $t('credentials.share.chooseAnother') }}
        </button>
      </div>

      <AppAlert v-if="isSharingPaused" variant="warning" data-testid="share-preview-paused">
        {{ $t('credentials.disclosure.pausedNotice') }}
      </AppAlert>
      <AppAlert v-else-if="isSelectiveOnly" variant="warning" data-testid="share-preview-selective-only">
        {{ $t('credentials.disclosure.selectiveOnlyNotice') }}
      </AppAlert>
      <AppAlert v-else-if="chosenStopped" variant="warning" data-testid="share-preview-stopped">
        {{ $t('credentials.disclosure.credentialStoppedNotice') }}
      </AppAlert>

      <AppSpinner v-if="flow.preview.value.kind === 'loading'" :label="$t('credentials.share.preparing')" />

      <AppAlert v-else-if="flow.preview.value.kind === 'error'" variant="error">{{ flow.preview.value.message }}</AppAlert>

      <template v-else-if="ready">
        <p class="text-xs text-muted-foreground">{{ $t('credentials.share.previewIntro') }}</p>

        <!-- What the checker will see -->
        <section class="verdict rounded-lg border p-4" :class="VERDICT[ready.verdict].tone" data-share-verdict>
          <p class="flex items-center gap-2 text-base font-semibold">
            <span class="verdict-symbol" aria-hidden="true">{{ VERDICT[ready.verdict].symbol }}</span>
            <span>{{ $t(VERDICT[ready.verdict].key) }}</span>
          </p>
          <div class="mt-2 space-y-1 text-sm">
            <p v-if="reasonLine" class="text-foreground">{{ reasonLine }}</p>
            <template v-if="ready.who">
              <p
                v-for="(line, i) in ready.who.lines"
                :key="line.key"
                class="break-words"
                :class="i === 0 ? ['font-medium', WHO_TONE[ready.who.tone]] : 'text-muted-foreground'"
                data-share-who
              >
                {{ say(line) }}
              </p>
            </template>
            <p v-if="statusDate" class="text-muted-foreground" data-share-status-date>
              {{ $t('credentials.share.statusAsOf', { date: statusDate }) }}
            </p>
            <p v-else-if="ready.namesNoStatusList" class="text-muted-foreground">{{ $t('credentials.share.noStatusList') }}</p>
            <p v-if="ready.nextStep" class="text-foreground" data-share-next-step>{{ say(ready.nextStep) }}</p>
          </div>
        </section>

        <AppAlert variant="info">
          <span data-share-warning>{{ statusDate
            ? $t('credentials.share.warning', { date: statusDate })
            : $t('credentials.share.warningNoDate') }}</span>
        </AppAlert>

        <!-- Send -->
        <div class="space-y-2">
          <p v-if="flow.delivery.value.withheld" class="text-sm text-muted-foreground" data-share-withheld>
            {{ flow.delivery.value.withheld === 'too_long'
              ? $t('credentials.share.withheld.tooLong')
              : $t('credentials.share.withheld.noVerifyPage') }}
          </p>
          <div class="flex flex-wrap gap-2">
            <AppButton
              v-if="flow.delivery.value.sheet"
              class="share-action"
              :disabled="deliveryBlockedByPolicy"
              data-testid="share-sheet-button"
              @click="shareSheet"
            >
              {{ $t('credentials.share.shareSheet') }}
            </AppButton>
            <template v-else>
              <AppButton
                v-if="flow.delivery.value.link && isShareLinksEnabled"
                class="share-action"
                :disabled="deliveryBlockedByPolicy"
                data-testid="share-copy-link-button"
                @click="copyLink"
              >
                {{ copied ? $t('credentials.share.copied') : $t('credentials.share.copyLink') }}
              </AppButton>
              <AppButton
                class="share-action"
                :variant="flow.delivery.value.link && isShareLinksEnabled ? 'outline' : 'primary'"
                :disabled="deliveryBlockedByPolicy"
                data-testid="share-save-file-button"
                @click="saveFile"
              >
                {{ downloadInitiated ? $t('credentials.share.downloadInitiated') : $t('credentials.share.saveFile') }}
              </AppButton>
            </template>
          </div>
          <p v-if="flow.actionError.value" class="text-xs text-error" data-testid="share-action-error">{{ say(flow.actionError.value) }}</p>
          <AppAlert v-if="flow.auditError.value" variant="warning" data-testid="share-audit-error">
            {{ say(flow.auditError.value) }}
          </AppAlert>
        </div>
      </template>
    </div>

    <template #footer>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <AppButton variant="ghost" size="sm" @click="emit('advanced', flow.chosen.value?.id ?? null)">
          {{ $t('credentials.share.advanced') }}
        </AppButton>
        <AppButton variant="outline" @click="close">{{ $t('common.actions.close') }}</AppButton>
      </div>
    </template>
  </AppModal>
</template>

<style scoped>
.verdict-symbol {
  display: inline-grid;
  place-items: center;
  width: 1.5rem;
  height: 1.5rem;
  border-radius: 9999px;
  font-size: 0.875rem;
  line-height: 1;
  color: var(--verdict-on);
  background: var(--verdict);
}
.verdict {
  background: color-mix(in srgb, var(--verdict) 8%, transparent);
  border-color: color-mix(in srgb, var(--verdict) 30%, transparent);
  color: var(--verdict-text);
}
.verdict-valid {
  --verdict: var(--app-success);
  --verdict-on: var(--app-success-foreground);
  --verdict-text: var(--app-success);
}
.verdict-not-valid {
  --verdict: var(--app-error);
  --verdict-on: var(--app-error-foreground);
  --verdict-text: var(--app-error);
}
.verdict-pending {
  --verdict: var(--app-warning);
  --verdict-on: var(--app-warning-foreground);
  --verdict-text: var(--app-warning);
}
/* The amber and green tokens are tuned for light surfaces; the alerts lift
   their dark-mode text the same way (main.css). */
.dark .verdict-pending { --verdict-text: rgb(253 224 71); }
.dark .verdict-valid { --verdict-text: rgb(134 239 172); }
.dark .verdict-not-valid { --verdict-text: rgb(252 165 165); }

@media (max-width: 480px) {
  .share-action { flex: 1 1 100%; }
}
</style>
