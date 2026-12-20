<script setup lang="ts">
/**
 * Settings → Organisations.
 *
 * One switch decides whether the app contacts Alexandria Cloud for requests at
 * all. Off, the section says so and shows nothing else: a list of requests
 * under a switch that stops them arriving would look stale rather than off.
 *
 * With no Cloud set for the network the inbox would be empty for a reason
 * that has nothing to do with whether anyone asked, so that is said plainly
 * instead of showing an empty inbox.
 *
 * Interview invitations and offers are answered on the Interviews page; this
 * section links there and keeps access, sharing and the panel-link field.
 *
 * Record destinations sit below, outside the switch: sending records to a
 * store the learner names needs no organisation and no Cloud.
 */
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { usePanel } from '@/composables/usePanel'
import { useSettings } from '@/composables/useSettings'
import { AppButton, AppInput, AppSwitch } from '@/components/ui'
import PreferenceSourceBadge from '@/components/settings/PreferenceSourceBadge.vue'
import ApplicationTracker from './ApplicationTracker.vue'
import OrgRequests from './OrgRequests.vue'
import OrgAccess from './OrgAccess.vue'
import RecordDestinations from '@/components/records/RecordDestinations.vue'
import { CANDIDATE_INTERVIEWS_PATH } from '@/utils/candidateInterviews'

const ENABLED_KEY = 'organisations.enabled'

const props = defineProps<{
  /** Where the Cloud address can be changed: the Developer section when it is shown, else All settings. */
  cloudSettingsSection: 'developer' | 'advanced'
}>()

const { invoke } = useLocalApi()
const { t } = useI18n()
const router = useRouter()
const { byKey, ready, initialize, setSetting, resetSetting } = useSettings()

const cloud = ref<string | null | undefined>(undefined)
const error = ref('')
const switching = ref(false)
const accessPanel = ref<InstanceType<typeof OrgAccess> | null>(null)

// A panelist's join link normally arrives as a deep link. Where the system
// does not hand it to the app (a link pasted into chat, a build that is not
// the registered handler), pasting it here does the same thing.
const panel = usePanel()
const panelLink = ref('')
const panelError = ref('')
const openingPanel = ref(false)

async function openPanelLink() {
  openingPanel.value = true
  panelError.value = ''
  try {
    const seat = await panel.openLink(panelLink.value.trim())
    await router.push(`/panel/${seat.sessionId}`)
  } catch (e) {
    panelError.value = String(e)
  } finally {
    openingPanel.value = false
  }
}

const enabled = computed(() => {
  const entry = byKey.value.get(ENABLED_KEY)
  return entry ? entry.current_value === 'true' || entry.current_value === '1' : true
})

const enabledIsOverride = computed(() => {
  const entry = byKey.value.get(ENABLED_KEY)
  if (!entry) return false
  if (typeof entry.is_default === 'boolean') return !entry.is_default
  return !enabled.value
})

async function resetEnabled() {
  switching.value = true
  error.value = ''
  try {
    if (typeof resetSetting === 'function') {
      await resetSetting(ENABLED_KEY)
    } else {
      await setSetting(ENABLED_KEY, 'true')
    }
    await loadCloud()
  } catch (e) {
    error.value = String(e)
  } finally {
    switching.value = false
  }
}

async function loadCloud() {
  error.value = ''
  try {
    cloud.value = await invoke<string | null>('org_cloud')
  } catch (e) {
    cloud.value = null
    error.value = String(e)
  }
}

async function setEnabled(value: boolean) {
  switching.value = true
  error.value = ''
  try {
    await setSetting(ENABLED_KEY, value ? 'true' : 'false')
    await loadCloud()
  } catch (e) {
    error.value = String(e)
  } finally {
    switching.value = false
  }
}

onMounted(async () => {
  try {
    await initialize()
  } catch {
    /* the switch falls back to its default (on) */
  }
  await loadCloud()
})
</script>

<template>
  <div class="space-y-5">
    <div class="space-y-2 rounded-xl border border-border bg-card p-4" data-testid="organisations-preference-card">
      <div class="flex flex-wrap items-center gap-2">
        <PreferenceSourceBadge
          provenance="personal_preference"
          :label="t('organisations.settings.preferenceBoundaryBadge')"
        />
        <PreferenceSourceBadge
          :provenance="enabledIsOverride ? 'custom_override' : 'inherited_default'"
          :label="t(`organisations.settings.provenance.${enabledIsOverride ? 'custom_override' : 'inherited_default'}`)"
          :show-reset="enabledIsOverride"
          :reset-label="t('organisations.settings.resetDefault')"
          :resetting="switching"
          @reset="resetEnabled"
        />
      </div>
      <div class="flex items-start gap-3">
        <AppSwitch
          :model-value="enabled"
          :disabled="switching || !ready"
          :label="t('organisations.settings.enabled')"
          @update:model-value="setEnabled"
        />
        <span class="min-w-0 flex-1">
          <span class="block text-sm font-medium text-foreground">{{ t('organisations.settings.enabled') }}</span>
          <span class="block text-xs text-muted-foreground">{{ t('organisations.settings.enabledDesc') }}</span>
          <span class="mt-1 block text-xs text-muted-foreground">{{ t('organisations.settings.preferenceBoundaryNote') }}</span>
        </span>
      </div>
    </div>

    <p v-if="error" role="alert" class="text-sm text-destructive">{{ error }}</p>

    <p v-if="!enabled" class="text-sm text-muted-foreground" data-testid="organisations-off">
      {{ t('organisations.settings.off') }}
    </p>

    <div v-else-if="cloud === null" class="space-y-2 rounded-xl border border-border p-4" data-testid="organisations-no-cloud">
      <p class="text-sm text-foreground">{{ t('organisations.settings.noCloud') }}</p>
      <p class="text-xs text-muted-foreground">{{ t('organisations.settings.noCloudDev') }}</p>
      <AppButton size="sm" variant="outline" @click="router.push(`/settings/${props.cloudSettingsSection}`)">
        {{ t('organisations.settings.openDeveloper') }}
      </AppButton>
    </div>

    <template v-else-if="cloud">
      <!-- Invitations, interviews and offers have their own page. -->
      <div class="flex flex-wrap items-center gap-3 rounded-xl border border-border bg-card p-4" data-testid="interviews-link">
        <span class="min-w-0 flex-1">
          <span class="block text-sm font-medium text-foreground">{{ t('organisations.settings.interviewsTitle') }}</span>
          <span class="block text-xs text-muted-foreground">{{ t('organisations.settings.interviewsDesc') }}</span>
        </span>
        <AppButton variant="outline" class="min-h-11 shrink-0" @click="router.push(CANDIDATE_INTERVIEWS_PATH)">
          {{ t('organisations.settings.interviewsOpen') }}
        </AppButton>
      </div>
      <ApplicationTracker :cloud-url="cloud" />
      <OrgRequests @shared="accessPanel?.refresh()" />
      <OrgAccess ref="accessPanel" :cloud-url="cloud" />
    </template>

    <!-- Core, not an organisation feature: shown whatever the switch says.
         The access panel lists sends beside the hosted entries; without it
         on screen, the destinations panel lists them itself. -->
    <RecordDestinations :show-log="!enabled || !cloud" />

    <form class="space-y-2 rounded-xl border border-border p-4" data-testid="panel-link" @submit.prevent="openPanelLink">
      <p class="text-sm font-medium text-foreground">{{ t('organisations.settings.panelTitle') }}</p>
      <p class="text-xs text-muted-foreground">{{ t('organisations.settings.panelDesc') }}</p>
      <div class="flex gap-2">
        <AppInput v-model="panelLink" class="flex-1" :placeholder="t('organisations.settings.panelPlaceholder')" :aria-label="t('organisations.settings.panelTitle')" />
        <AppButton type="submit" size="sm" :loading="openingPanel" :disabled="!panelLink.trim()">
          {{ t('organisations.settings.panelOpen') }}
        </AppButton>
      </div>
      <p v-if="panelError" role="alert" class="text-xs text-destructive">{{ panelError }}</p>
    </form>
  </div>
</template>
