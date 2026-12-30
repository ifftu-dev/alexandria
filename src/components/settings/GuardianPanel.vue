<script setup lang="ts">
// Family & guardian settings:
// - Guardian-side viewing preferences (when this profile holds the parent role
//   or has linked children), scoped independently from learner/instructor prefs.
// - Ward-side transparency: who oversees this profile and exactly what they
//   can see. Adults can unlink; minors cannot (the backend refuses too — this
//   mirrors that honestly).
// - Individual approvals & revocation: no blanket grants exist.
import { formatDateTime } from '@/utils/formatDateTime'
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import ActivationTracker from '@/components/guardian/ActivationTracker.vue'
import NotebookCoverEditor from '@/components/guardian/NotebookCoverEditor.vue'
import NotebookTransparency from '@/components/guardian/NotebookTransparency.vue'
import PreferenceSourceBadge from '@/components/settings/PreferenceSourceBadge.vue'
import { useProfiles } from '@/composables/useProfiles'
import { useGuardian } from '@/composables/useGuardian'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useActivationTracking } from '@/composables/useGuardianActivation'
import { AppButton, AppSwitch } from '@/components/ui'
import {
  GUARDIAN_START_SCREEN_VALUES,
  ROLE_PREFERENCE_KEYS,
  useRolePreference,
  type GuardianStartScreen,
} from '@/utils/rolePreferences'

const { t } = useI18n()
const { activeProfile } = useProfiles()
const { guardians, children, revokeLink } = useGuardian()
const { isMinor, isParent, roles } = useAccountStatus()
// Links being made from this profile's side, with their trackers.
const { childEntries, createInvite } = useActivationTracking()
const making = computed(() => childEntries.value.filter(entry => entry.step !== 'linked'))

const startScreenPref = useRolePreference(ROLE_PREFERENCE_KEYS.GUARDIAN_START_SCREEN)
const highContrastPref = useRolePreference(ROLE_PREFERENCE_KEYS.GUARDIAN_HIGH_CONTRAST)

const showGuardianPreferences = computed(() => isParent.value || children.value.length > 0)
const hasMultipleRoles = computed(() => roles.value.length > 1)
const hasAnyGuardianPrefOverride = computed(
  () => startScreenPref.isOverride.value || highContrastPref.isOverride.value,
)

const prefBusy = ref<string | null>(null)
const revokingId = ref<string | null>(null)
const error = ref('')

// Adding another guardian later (e.g. second parent) — adults and
// active minors alike can make a fresh code; it shows in its tracker.
const generating = ref(false)

async function runPref(id: string, action: () => Promise<void>) {
  prefBusy.value = id
  error.value = ''
  try {
    await action()
  } catch (e) {
    error.value = String(e)
  } finally {
    prefBusy.value = null
  }
}

async function resetAllGuardianPrefs() {
  await runPref('all', async () => {
    await Promise.all([startScreenPref.reset(), highContrastPref.reset()])
  })
}

async function unlink(linkId: string) {
  revokingId.value = linkId
  error.value = ''
  try {
    await revokeLink(linkId)
  } catch (e) {
    error.value = String(e)
  } finally {
    revokingId.value = null
  }
}

async function generateInvite() {
  generating.value = true
  error.value = ''
  try {
    await createInvite()
  } catch (e) {
    error.value = String(e)
  } finally {
    generating.value = false
  }
}
</script>

<template>
  <div class="space-y-6">
    <!-- Guardian viewing preferences (parent role / guardian side only) -->
    <section
      v-if="showGuardianPreferences"
      data-testid="guardian-viewing-preferences"
      class="space-y-4 rounded-xl border border-border bg-card p-4 sm:p-5"
    >
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="space-y-1">
          <div class="flex flex-wrap items-center gap-2">
            <h3 class="text-sm font-semibold text-foreground">{{ $t('guardian.preferences.title') }}</h3>
            <PreferenceSourceBadge
              provenance="personal_preference"
              :label="$t('guardian.preferences.scopeBadge')"
            />
          </div>
          <p class="text-xs text-muted-foreground">
            {{
              hasMultipleRoles
                ? $t('guardian.preferences.multiRoleNote')
                : $t('guardian.preferences.scopeNote')
            }}
          </p>
        </div>
        <AppButton
          v-if="hasAnyGuardianPrefOverride"
          variant="ghost"
          size="xs"
          :loading="prefBusy === 'all'"
          :disabled="!startScreenPref.available.value || !highContrastPref.available.value"
          data-testid="guardian-prefs-reset-all"
          @click="resetAllGuardianPrefs"
        >
          {{ $t('guardian.preferences.resetAll') }}
        </AppButton>
      </div>

      <p
        v-if="startScreenPref.loading.value || highContrastPref.loading.value"
        role="status"
        class="text-xs text-muted-foreground"
        data-testid="guardian-prefs-loading"
      >
        {{ $t('common.actions.loading') }}
      </p>

      <div class="space-y-3">
        <!-- Start screen -->
        <div class="space-y-2 rounded-lg border border-border p-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <label for="guardian-panel-start-screen" class="text-sm font-medium text-foreground">
              {{ $t('guardian.preferences.startScreenLabel') }}
            </label>
            <PreferenceSourceBadge
              :provenance="startScreenPref.provenance.value"
              :label="t(`guardian.preferences.provenance.${startScreenPref.provenance.value}`)"
              :show-reset="startScreenPref.isOverride.value"
              :reset-label="$t('guardian.preferences.reset')"
              :resetting="prefBusy === 'start'"
              :reset-disabled="!startScreenPref.available.value"
              @reset="runPref('start', () => startScreenPref.reset())"
            />
          </div>
          <p class="text-xs text-muted-foreground">{{ $t('guardian.preferences.startScreenHint') }}</p>
          <select
            id="guardian-panel-start-screen"
            :value="startScreenPref.value.value"
            :disabled="!startScreenPref.available.value || startScreenPref.saving.value"
            data-testid="guardian-start-screen-select"
            class="w-full sm:w-64 min-h-10 rounded-lg border border-border bg-muted px-3 py-2 text-sm text-foreground focus:border-primary focus:outline-none disabled:opacity-60"
            @change="runPref('start', () => startScreenPref.set(($event.target as HTMLSelectElement).value as GuardianStartScreen))"
          >
            <option v-for="option in GUARDIAN_START_SCREEN_VALUES" :key="option" :value="option">
              {{ option === 'planner' ? $t('guardian.notebook.planner') : $t('guardian.notebook.notebooks') }}
            </option>
          </select>
        </div>

        <!-- High contrast notebooks (device-scoped) -->
        <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border p-3">
          <div class="min-w-0 flex-1 space-y-1">
            <div class="flex flex-wrap items-center gap-2">
              <span class="text-sm font-medium text-foreground">{{ $t('guardian.notebook.contrast') }}</span>
              <PreferenceSourceBadge
                :provenance="highContrastPref.provenance.value"
                :label="t(`guardian.preferences.provenance.${highContrastPref.provenance.value}`)"
                :show-reset="highContrastPref.isOverride.value"
                :reset-label="$t('guardian.preferences.reset')"
                :resetting="prefBusy === 'contrast'"
                :reset-disabled="!highContrastPref.available.value"
                @reset="runPref('contrast', () => highContrastPref.reset())"
              />
            </div>
            <p class="text-xs text-muted-foreground">{{ $t('guardian.preferences.highContrastHint') }}</p>
          </div>
          <AppSwitch
            :model-value="highContrastPref.value.value"
            :disabled="!highContrastPref.available.value || highContrastPref.saving.value"
            :label="$t('guardian.notebook.contrast')"
            data-testid="guardian-high-contrast-switch"
            @update:model-value="(next: boolean) => runPref('contrast', () => highContrastPref.set(next))"
          />
        </div>
      </div>

      <p class="text-xs text-muted-foreground" data-testid="guardian-autonomy-boundary">
        {{ $t('guardian.preferences.autonomyBoundary') }}
      </p>
    </section>

    <!-- Individual approvals & child autonomy summary -->
    <div
      data-testid="guardian-individual-approvals-note"
      class="rounded-xl border border-border bg-muted/30 p-4 text-xs text-muted-foreground space-y-1"
    >
      <p class="font-medium text-foreground">{{ $t('guardian.preferences.individualApprovalsTitle') }}</p>
      <p>{{ $t('guardian.preferences.individualApprovalsBody') }}</p>
    </div>

    <ActivationTracker v-for="entry in making" :key="entry.id" side="child" :entry="entry" />
    <NotebookCoverEditor />
    <RouterLink v-if="activeProfile?.management_mode === 'adult_managed'" class="block text-primary underline" to="/profile/handover">{{ $t('profile.family.handover') }}</RouterLink>
    <NotebookTransparency>
      <template #actions="{ adult }">
        <p class="text-xs text-muted-foreground">
          {{ $t('settings.guardian.linked', { date: adult.created_at.slice(0, 10) }) }}
          <template v-if="adult.last_sync_at"> {{ $t('settings.guardian.lastSynced', { date: formatDateTime(adult.last_sync_at, $i18n.locale) }) }}</template>
        </p>
        <AppButton v-if="!isMinor" variant="danger" size="xs" :loading="revokingId === adult.id" @click="unlink(adult.id)">
          {{ $t('settings.guardian.unlink') }}
        </AppButton>
      </template>
    </NotebookTransparency>
    <p v-if="isMinor && guardians.length" class="text-xs text-muted-foreground">{{ $t('settings.guardian.minorNote') }}</p>

    <div class="rounded-xl border border-border bg-card p-4">
      <div class="flex items-center justify-between mb-1">
        <h4 class="text-sm font-semibold text-foreground">{{ $t('settings.guardian.addTitle') }}</h4>
        <AppButton variant="outline" size="xs" :loading="generating" @click="generateInvite">
          {{ $t('settings.guardian.generateInvite') }}
        </AppButton>
      </div>
      <p class="text-xs text-muted-foreground mb-2">
        {{ $t('guardian.consent.terms') }}
      </p>
    </div>

    <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
  </div>
</template>
