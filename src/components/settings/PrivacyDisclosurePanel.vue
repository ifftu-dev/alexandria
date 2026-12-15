<script setup lang="ts">
// Profile privacy, credential disclosure controls, disclosure history, and
// stop-future-sharing controls. Every preference uses `useSetting` (profile-
// isolated via the backend settings store) and preserves existing credentials
// and prior disclosure records whenever future sharing is paused or stopped.
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppAlert, AppBadge, AppButton, AppSwitch, ConfirmDialog } from '@/components/ui'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useSetting } from '@/composables/useSettings'
import type { DisclosureHistoryEntry, DisclosureKind } from '@/types'

export type { DisclosureHistoryEntry, DisclosureKind }

const { t, locale } = useI18n()

const profileDiscoverable = useSetting<boolean>('privacy.profile_discoverable')
const profileShowBio = useSetting<boolean>('privacy.profile_show_bio')
const profileShowAvatar = useSetting<boolean>('privacy.profile_show_avatar')
const sharingEnabled = useSetting<boolean>('privacy.credential_sharing_enabled')
const shareLinksEnabled = useSetting<boolean>('privacy.credential_share_links_enabled')
const selectiveOnly = useSetting<boolean>('privacy.credential_selective_only')
const stoppedIdsSetting = useSetting<string[]>('privacy.credential_stopped_ids')
const historySetting = useSetting<DisclosureHistoryEntry[]>('privacy.credential_disclosure_history')

const busy = ref(false)
const error = ref('')
const confirmingStopId = ref<string | null>(null)

const isProfileDiscoverable = computed(() => profileDiscoverable.ref.value === true)
const isProfileShowBio = computed(() => profileShowBio.ref.value === true)
const isProfileShowAvatar = computed(() => profileShowAvatar.ref.value === true)
const isSharingEnabled = computed(() => sharingEnabled.ref.value !== false)
const isShareLinksEnabled = computed(() => shareLinksEnabled.ref.value === true)
const isSelectiveOnly = computed(() => selectiveOnly.ref.value === true)

const stoppedIdsCorrupt = computed(() => {
  const raw = stoppedIdsSetting.ref.value
  return raw !== null && (!Array.isArray(raw) || raw.some((x) => typeof x !== 'string'))
})

const stoppedIds = computed<string[]>(() => {
  const raw = stoppedIdsSetting.ref.value
  return Array.isArray(raw) ? raw.filter((x): x is string => typeof x === 'string') : []
})

const stoppedSet = computed(() => new Set(stoppedIds.value))

const historyCorrupt = computed(() => {
  const raw = historySetting.ref.value
  return raw !== null && !Array.isArray(raw)
})

const history = computed<DisclosureHistoryEntry[]>(() => {
  const raw = historySetting.ref.value
  return Array.isArray(raw) ? raw : []
})

async function runUpdate(action: () => Promise<void>, errorKey: 'profile.privacy.saveFailed' | 'credentials.disclosure.saveFailed') {
  const session = getProfileSessionToken()
  busy.value = true
  error.value = ''
  try {
    await action()
  } catch (e) {
    if (session === getProfileSessionToken()) {
      error.value = t(errorKey, { error: String(e) })
    }
  } finally {
    if (session === getProfileSessionToken()) {
      busy.value = false
      confirmingStopId.value = null
    }
  }
}

async function stopCredential(credentialId: string) {
  if (stoppedIdsCorrupt.value) {
    error.value = t('credentials.disclosure.saveFailed', { error: 'stopped sharing list unreadable' })
    confirmingStopId.value = null
    return
  }
  if (stoppedSet.value.has(credentialId)) return
  const next = [...stoppedIds.value, credentialId]
  await runUpdate(() => stoppedIdsSetting.set(next), 'credentials.disclosure.saveFailed')
}

async function resumeCredential(credentialId: string) {
  if (stoppedIdsCorrupt.value) {
    error.value = t('credentials.disclosure.saveFailed', { error: 'stopped sharing list unreadable' })
    return
  }
  const next = stoppedIds.value.filter((id) => id !== credentialId)
  await runUpdate(() => stoppedIdsSetting.set(next), 'credentials.disclosure.saveFailed')
}

function isLegacyKind(kind: DisclosureKind | string): boolean {
  return kind === 'share_file' || kind === 'share_link' || kind === 'selective_presentation'
}

function kindLabel(kind: DisclosureKind | string): string {
  switch (kind) {
    case 'share_link_copied':
      return t('credentials.disclosure.kindShareLinkCopied')
    case 'share_file_exported':
      return t('credentials.disclosure.kindShareFileExported')
    case 'share_sheet_handoff':
      return t('credentials.disclosure.kindShareSheetHandoff')
    case 'selective_presentation_copied':
      return t('credentials.disclosure.kindSelectiveCopied')
    case 'share_link':
      return t('credentials.disclosure.kindShareLink')
    case 'selective_presentation':
      return t('credentials.disclosure.kindSelective')
    case 'share_file':
      return t('credentials.disclosure.kindShareFile')
    default:
      return t('credentials.disclosure.kindUnknown')
  }
}

function formatDate(iso: string): string {
  const parsed = new Date(iso)
  if (Number.isNaN(parsed.getTime())) return iso
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }).format(parsed)
}
</script>

<template>
  <section class="space-y-6" data-testid="privacy-disclosure-panel">
    <p v-if="error" role="alert" class="text-sm text-destructive" data-testid="privacy-disclosure-error">
      {{ error }}
    </p>

    <!-- Profile privacy -->
    <div class="rounded-xl border border-border bg-card p-5 space-y-4" data-testid="profile-privacy-section">
      <div>
        <h3 class="text-base font-semibold text-foreground">{{ $t('profile.privacy.title') }}</h3>
        <p class="mt-1 text-sm text-muted-foreground">{{ $t('profile.privacy.description') }}</p>
      </div>

      <div class="divide-y divide-border/50">
        <div class="privacy-row flex items-start justify-between gap-4 py-3 first:pt-0">
          <div class="min-w-0">
            <p class="text-sm font-medium text-foreground">{{ $t('profile.privacy.discoverable') }}</p>
            <p class="mt-0.5 text-xs text-muted-foreground">{{ $t('profile.privacy.discoverableHint') }}</p>
          </div>
          <AppSwitch
            :model-value="isProfileDiscoverable"
            :disabled="busy"
            :label="$t('profile.privacy.discoverable')"
            data-testid="switch-profile-discoverable"
            @update:model-value="(v: boolean) => runUpdate(() => profileDiscoverable.set(v), 'profile.privacy.saveFailed')"
          />
        </div>

        <div class="privacy-row flex items-start justify-between gap-4 py-3">
          <div class="min-w-0">
            <p class="text-sm font-medium text-foreground" :class="{ 'opacity-60': !isProfileDiscoverable }">
              {{ $t('profile.privacy.showBio') }}
            </p>
            <p class="mt-0.5 text-xs text-muted-foreground">{{ $t('profile.privacy.showBioHint') }}</p>
          </div>
          <AppSwitch
            :model-value="isProfileDiscoverable && isProfileShowBio"
            :disabled="busy || !isProfileDiscoverable"
            :label="$t('profile.privacy.showBio')"
            data-testid="switch-profile-show-bio"
            @update:model-value="(v: boolean) => runUpdate(() => profileShowBio.set(v), 'profile.privacy.saveFailed')"
          />
        </div>

        <div class="privacy-row flex items-start justify-between gap-4 py-3 last:pb-0">
          <div class="min-w-0">
            <p class="text-sm font-medium text-foreground" :class="{ 'opacity-60': !isProfileDiscoverable }">
              {{ $t('profile.privacy.showAvatar') }}
            </p>
            <p class="mt-0.5 text-xs text-muted-foreground">{{ $t('profile.privacy.showAvatarHint') }}</p>
          </div>
          <AppSwitch
            :model-value="isProfileDiscoverable && isProfileShowAvatar"
            :disabled="busy || !isProfileDiscoverable"
            :label="$t('profile.privacy.showAvatar')"
            data-testid="switch-profile-show-avatar"
            @update:model-value="(v: boolean) => runUpdate(() => profileShowAvatar.set(v), 'profile.privacy.saveFailed')"
          />
        </div>
      </div>
    </div>

    <!-- Credential disclosure controls -->
    <div class="rounded-xl border border-border bg-card p-5 space-y-4" data-testid="credential-disclosure-controls">
      <div>
        <h3 class="text-base font-semibold text-foreground">{{ $t('credentials.disclosure.title') }}</h3>
        <p class="mt-1 text-sm text-muted-foreground">{{ $t('credentials.disclosure.description') }}</p>
      </div>

      <AppAlert v-if="!isSharingEnabled" variant="warning" data-testid="sharing-paused-notice">
        {{ $t('credentials.disclosure.pausedNotice') }}
      </AppAlert>

      <div class="divide-y divide-border/50">
        <div class="privacy-row flex items-start justify-between gap-4 py-3 first:pt-0">
          <div class="min-w-0">
            <p class="text-sm font-medium text-foreground">{{ $t('credentials.disclosure.sharingEnabled') }}</p>
            <p class="mt-0.5 text-xs text-muted-foreground">{{ $t('credentials.disclosure.sharingEnabledHint') }}</p>
          </div>
          <AppSwitch
            :model-value="isSharingEnabled"
            :disabled="busy"
            :label="$t('credentials.disclosure.sharingEnabled')"
            data-testid="switch-credential-sharing"
            @update:model-value="(v: boolean) => runUpdate(() => sharingEnabled.set(v), 'credentials.disclosure.saveFailed')"
          />
        </div>

        <div class="privacy-row flex items-start justify-between gap-4 py-3">
          <div class="min-w-0">
            <p class="text-sm font-medium text-foreground" :class="{ 'opacity-60': !isSharingEnabled || isSelectiveOnly }">
              {{ $t('credentials.disclosure.shareLinksEnabled') }}
            </p>
            <p class="mt-0.5 text-xs text-muted-foreground">{{ $t('credentials.disclosure.shareLinksEnabledHint') }}</p>
          </div>
          <AppSwitch
            :model-value="isSharingEnabled && !isSelectiveOnly && isShareLinksEnabled"
            :disabled="busy || !isSharingEnabled || isSelectiveOnly"
            :label="$t('credentials.disclosure.shareLinksEnabled')"
            data-testid="switch-credential-share-links"
            @update:model-value="(v: boolean) => runUpdate(() => shareLinksEnabled.set(v), 'credentials.disclosure.saveFailed')"
          />
        </div>

        <div class="privacy-row flex items-start justify-between gap-4 py-3 last:pb-0">
          <div class="min-w-0">
            <p class="text-sm font-medium text-foreground" :class="{ 'opacity-60': !isSharingEnabled }">
              {{ $t('credentials.disclosure.selectiveOnly') }}
            </p>
            <p class="mt-0.5 text-xs text-muted-foreground">{{ $t('credentials.disclosure.selectiveOnlyHint') }}</p>
          </div>
          <AppSwitch
            :model-value="isSharingEnabled && isSelectiveOnly"
            :disabled="busy || !isSharingEnabled"
            :label="$t('credentials.disclosure.selectiveOnly')"
            data-testid="switch-credential-selective-only"
            @update:model-value="(v: boolean) => runUpdate(() => selectiveOnly.set(v), 'credentials.disclosure.saveFailed')"
          />
        </div>
      </div>
    </div>

    <!-- Stopped credentials -->
    <div class="rounded-xl border border-border bg-card p-5 space-y-3" data-testid="stopped-credentials-section">
      <h3 class="text-base font-semibold text-foreground">{{ $t('credentials.disclosure.stoppedSectionTitle') }}</h3>
      <p v-if="!stoppedIds.length" class="text-sm text-muted-foreground">
        {{ $t('credentials.disclosure.stoppedEmpty') }}
      </p>
      <ul v-else class="divide-y divide-border/50">
        <li
          v-for="cid in stoppedIds"
          :key="cid"
          class="flex flex-wrap items-center justify-between gap-3 py-2.5 first:pt-0 last:pb-0"
          :data-testid="`stopped-credential-${cid}`"
        >
          <code class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">{{ cid }}</code>
          <AppButton
            variant="outline"
            size="sm"
            :disabled="busy"
            @click="resumeCredential(cid)"
          >
            {{ $t('credentials.disclosure.resumeAction') }}
          </AppButton>
        </li>
      </ul>
    </div>

    <!-- Disclosure history -->
    <div class="rounded-xl border border-border bg-card p-5 space-y-3" data-testid="disclosure-history-section">
      <div>
        <h3 class="text-base font-semibold text-foreground">{{ $t('credentials.disclosure.historyTitle') }}</h3>
        <p class="mt-1 text-xs text-muted-foreground">{{ $t('credentials.disclosure.historyPreservedNote') }}</p>
      </div>

      <AppAlert v-if="historyCorrupt" variant="error" data-testid="disclosure-history-corrupt">
        {{ $t('credentials.disclosure.saveFailed', { error: 'disclosure history unreadable' }) }}
      </AppAlert>

      <p v-else-if="!history.length" class="text-sm text-muted-foreground" data-testid="disclosure-history-empty">
        {{ $t('credentials.disclosure.historyEmpty') }}
      </p>

      <ul v-else class="divide-y divide-border/50" data-testid="disclosure-history-list">
        <li
          v-for="entry in history"
          :key="entry.id"
          class="flex flex-wrap items-start justify-between gap-3 py-3 first:pt-0 last:pb-0"
          :data-testid="`disclosure-entry-${entry.id}`"
        >
          <div class="min-w-0 flex-1 space-y-1">
            <div class="flex flex-wrap items-center gap-2">
              <AppBadge variant="secondary">{{ kindLabel(entry.kind) }}</AppBadge>
              <AppBadge v-if="stoppedSet.has(entry.credential_id)" variant="warning">
                {{ $t('credentials.disclosure.statusStopped') }}
              </AppBadge>
              <span class="text-xs text-muted-foreground">
                {{
                  isLegacyKind(entry.kind)
                    ? $t('credentials.disclosure.preparedAtLabel', { time: formatDate(entry.shared_at) })
                    : $t('credentials.disclosure.sharedAtLabel', { time: formatDate(entry.shared_at) })
                }}
              </span>
            </div>
            <p class="truncate font-mono text-xs text-foreground">{{ entry.credential_id }}</p>
            <p v-if="entry.audience" class="text-xs text-muted-foreground">
              {{ $t('credentials.disclosure.audienceLabel', { audience: entry.audience }) }}
            </p>
            <p v-if="entry.revealed_fields.length" class="text-xs text-muted-foreground">
              {{ $t('credentials.disclosure.revealedLabel', { fields: entry.revealed_fields.join(', ') }) }}
            </p>
          </div>
          <div class="shrink-0">
            <AppButton
              v-if="!stoppedSet.has(entry.credential_id)"
              variant="outline"
              size="sm"
              :disabled="busy"
              :data-testid="`stop-sharing-${entry.credential_id}`"
              @click="confirmingStopId = entry.credential_id"
            >
              {{ $t('credentials.disclosure.stopAction') }}
            </AppButton>
            <AppButton
              v-else
              variant="ghost"
              size="sm"
              :disabled="busy"
              :data-testid="`resume-sharing-${entry.credential_id}`"
              @click="resumeCredential(entry.credential_id)"
            >
              {{ $t('credentials.disclosure.resumeAction') }}
            </AppButton>
          </div>
        </li>
      </ul>
    </div>

    <ConfirmDialog
      :open="confirmingStopId !== null"
      :title="$t('credentials.disclosure.stopConfirmTitle')"
      :message="$t('credentials.disclosure.stopConfirmMessage')"
      :confirm-label="$t('credentials.disclosure.stopAction')"
      confirm-variant="danger"
      :loading="busy"
      @confirm="confirmingStopId && stopCredential(confirmingStopId)"
      @cancel="confirmingStopId = null"
    />
  </section>
</template>

<style scoped>
@media (max-width: 767px) {
  .privacy-row { flex-wrap: wrap; }
  .privacy-row > div { flex: 1 1 12rem; }
}
</style>
