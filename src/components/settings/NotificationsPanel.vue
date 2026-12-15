<script setup lang="ts">
// Settings → System → Notifications. Two switches from the settings registry
// (`notifications.enabled`, `notifications.push_enabled`) and, on a phone,
// the state of this device's push registration with Alexandria Cloud.
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppSwitch } from '@/components/ui'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useSetting } from '@/composables/useSettings'
import { useNotifications } from '@/composables/useNotifications'
import { isMobilePlatform } from '@/composables/usePlatform'
import type { MessageKey } from '@/i18n/keys'
import type { NotificationPermissionOutcome, PushErrorCode } from '@/types'

const { t } = useI18n()
const enabled = useSetting<boolean>('notifications.enabled')
const pushEnabled = useSetting<boolean>('notifications.push_enabled')
const availability = useSetting<string>('notifications.availability')
const quietHoursEnabled = useSetting<boolean>('notifications.quiet_hours_enabled')
const quietHoursStart = useSetting<string>('notifications.quiet_hours_start')
const quietHoursEnd = useSetting<string>('notifications.quiet_hours_end')
const allowUrgentOverride = useSetting<boolean>('notifications.allow_urgent_override')
const commClassroom = useSetting<boolean>('notifications.comm_classroom')
const commCredentials = useSetting<boolean>('notifications.comm_credentials')
const commInterviews = useSetting<boolean>('notifications.comm_interviews')

type AvailabilityMode = 'available' | 'focus' | 'dnd'
const AVAILABILITY_OPTIONS: ReadonlyArray<{
  value: AvailabilityMode
  labelKey: string
  hintKey: string
}> = [
  {
    value: 'available',
    labelKey: 'notifications.settings.availability.available',
    hintKey: 'notifications.settings.availability.availableHint',
  },
  {
    value: 'focus',
    labelKey: 'notifications.settings.availability.focus',
    hintKey: 'notifications.settings.availability.focusHint',
  },
  {
    value: 'dnd',
    labelKey: 'notifications.settings.availability.dnd',
    hintKey: 'notifications.settings.availability.dndHint',
  },
]

const currentAvailability = computed<AvailabilityMode>(() => {
  const val = availability.ref.value
  if (val === 'focus' || val === 'dnd') return val
  return 'available'
})
const isQuietHoursEnabled = computed(() => quietHoursEnabled.ref.value === true)
const currentQuietStart = computed(() => quietHoursStart.ref.value ?? '22:00')
const currentQuietEnd = computed(() => quietHoursEnd.ref.value ?? '07:00')
const isOvernightQuietHours = computed(() => currentQuietStart.value > currentQuietEnd.value)
const isUrgentOverrideAllowed = computed(() => allowUrgentOverride.ref.value !== false)

async function savePref(action: () => Promise<void>) {
  const session = getProfileSessionToken()
  busy.value = true
  try {
    await action()
  } finally {
    if (session === getProfileSessionToken()) busy.value = false
  }
}

function onTimeChange(setter: (v: string) => Promise<void>, event: Event) {
  const target = event.target
  if (!(target instanceof HTMLInputElement)) return
  const val = target.value.trim()
  if (/^\d{2}:\d{2}$/.test(val)) {
    void savePref(() => setter(val))
  }
}
const {
  pushStatus,
  refreshPushStatus,
  registerPush,
  setPushEnabled,
  requestPermission,
} = useNotifications()

const busy = ref(false)
const permission = ref<NotificationPermissionOutcome | null>(null)

onMounted(() => {
  void refreshPushStatus()
})

const statusLine = computed(() => {
  const s = pushStatus.value
  if (!s) return ''
  if (s.pending_cleanup) return t('notifications.settings.pushCleanupPending')
  if (s.pending_registration) return t('notifications.settings.pushRegistrationPending')
  if (!s.supported) return t('notifications.settings.pushUnsupported')
  if (!s.cloud_origin) return t('notifications.settings.pushNoCloud')
  return s.registered
    ? t('notifications.settings.pushRegistered', { origin: s.cloud_origin })
    : t('notifications.settings.pushNotRegistered')
})

// Every code has its own message; a new backend code is a type error here
// until it is worded. The raw detail is diagnostics only and is not shown.
const PUSH_ERROR_MESSAGES: Record<PushErrorCode, MessageKey> = {
  permission_denied: 'notifications.settings.pushErrors.permission_denied',
  token_unavailable: 'notifications.settings.pushErrors.token_unavailable',
  insecure_origin: 'notifications.settings.pushErrors.insecure_origin',
  cloud_unreachable: 'notifications.settings.pushErrors.cloud_unreachable',
  cloud_rejected: 'notifications.settings.pushErrors.cloud_rejected',
  cloud_unacknowledged: 'notifications.settings.pushErrors.cloud_unacknowledged',
  invalid_response: 'notifications.settings.pushErrors.invalid_response',
}

// One message per outcome the backend returns.
const PERMISSION_MESSAGES: Record<NotificationPermissionOutcome, MessageKey> = {
  granted: 'notifications.settings.permissionGranted',
  denied: 'notifications.settings.permissionDenied',
  prompt_unavailable: 'notifications.settings.permissionPromptUnavailable',
}

const pushError = computed(() => {
  const code = pushStatus.value?.last_error_code
  return code ? t(PUSH_ERROR_MESSAGES[code]) : ''
})

async function doRegister() {
  const session = getProfileSessionToken()
  busy.value = true
  try {
    await registerPush()
  } catch {
    if (session === getProfileSessionToken()) await refreshPushStatus()
  } finally {
    if (session === getProfileSessionToken()) busy.value = false
  }
}

async function changePush(enabled: boolean) {
  const session = getProfileSessionToken()
  busy.value = true
  try {
    await setPushEnabled(enabled)
  } catch {
    if (session === getProfileSessionToken()) await refreshPushStatus()
  } finally {
    if (session === getProfileSessionToken()) busy.value = false
  }
}

async function askPermission() {
  const session = getProfileSessionToken()
  const result = await requestPermission()
  if (session === getProfileSessionToken()) permission.value = result
}
</script>

<template>
  <div>
    <h4 class="settings-group-title">{{ $t('notifications.settings.title') }}</h4>
    <div class="rounded-lg border border-border p-4 space-y-4">
      <p class="text-sm text-muted-foreground">{{ $t('notifications.settings.description') }}</p>

      <div class="flex items-start justify-between gap-4">
        <div class="min-w-0">
          <p class="text-sm font-medium text-foreground">{{ $t('notifications.settings.inApp') }}</p>
          <p class="text-xs text-muted-foreground mt-0.5">{{ $t('notifications.settings.inAppHint') }}</p>
        </div>
        <AppSwitch
          :model-value="enabled.ref.value ?? true"
          :label="$t('notifications.settings.inApp')"
          @update:model-value="(v: boolean) => enabled.set(v)"
        />
      </div>

      <div class="flex items-start justify-between gap-4">
        <div class="min-w-0">
          <p class="text-sm font-medium text-foreground">{{ $t('notifications.settings.push') }}</p>
          <p class="text-xs text-muted-foreground mt-0.5">{{ $t('notifications.settings.pushHint') }}</p>
        </div>
        <AppSwitch
          :model-value="pushStatus?.enabled ?? pushEnabled.ref.value ?? true"
          :label="$t('notifications.settings.push')"
          :disabled="!isMobilePlatform || busy"
          @update:model-value="changePush"
        />
      </div>

      <div v-if="pushStatus" class="space-y-2">
        <p class="text-xs text-muted-foreground">{{ statusLine }}</p>
        <p v-if="pushStatus.paused_by_organisations" class="text-xs text-muted-foreground" data-testid="push-paused-by-organisations">
          {{ $t('notifications.settings.pushPausedByOrganisations') }}
          <RouterLink to="/settings/organisations" class="text-primary underline">
            {{ $t('notifications.settings.pushPausedOpenOrganisations') }}
          </RouterLink>
        </p>
        <p v-if="pushError" class="text-xs text-destructive" data-testid="push-error">{{ pushError }}</p>
        <div v-if="pushStatus.supported && pushStatus.cloud_origin && !pushStatus.paused_by_organisations" class="flex flex-wrap items-center gap-2">
          <AppButton
            v-if="!pushStatus.registered"
            variant="outline"
            size="sm"
            :disabled="busy || !(pushEnabled.ref.value ?? true)"
            @click="doRegister"
          >
            {{ busy ? $t('notifications.settings.working') : $t('notifications.settings.register') }}
          </AppButton>
          <AppButton
            v-else
            variant="ghost"
            size="sm"
            :disabled="busy"
            @click="changePush(false)"
          >
            {{ busy ? $t('notifications.settings.working') : $t('notifications.settings.unregister') }}
          </AppButton>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-3">
        <AppButton variant="outline" size="sm" @click="askPermission">
          {{ $t('notifications.settings.permission') }}
        </AppButton>
        <span
          v-if="permission"
          class="text-xs"
          :class="permission === 'granted' ? 'text-muted-foreground' : 'text-destructive'"
          data-testid="permission-outcome"
        >
          {{ $t(PERMISSION_MESSAGES[permission]) }}
        </span>
      </div>
    </div>

    <div class="mt-4 rounded-lg border border-border bg-card p-4 space-y-4" data-testid="notifications-availability">
      <div>
        <h5 class="text-sm font-semibold text-foreground">{{ $t('notifications.settings.availability.title') }}</h5>
        <p class="text-xs text-muted-foreground mt-0.5">{{ $t('notifications.settings.availability.description') }}</p>
      </div>
      <div
        role="radiogroup"
        :aria-label="$t('notifications.settings.availability.title')"
        class="grid gap-2 sm:grid-cols-3"
      >
        <button
          v-for="option in AVAILABILITY_OPTIONS"
          :key="option.value"
          type="button"
          role="radio"
          class="pressable selection-indicator rounded-lg border p-3 text-start transition-colors"
          :class="currentAvailability === option.value ? 'border-primary bg-primary/10' : 'border-border hover:bg-muted/40'"
          :aria-checked="currentAvailability === option.value"
          :disabled="busy"
          :data-testid="`availability-${option.value}`"
          @click="savePref(() => availability.set(option.value))"
        >
          <span class="block text-sm font-medium text-foreground">{{ $t(option.labelKey) }}</span>
          <span class="mt-0.5 block text-xs text-muted-foreground">{{ $t(option.hintKey) }}</span>
        </button>
      </div>
    </div>

    <div class="mt-4 rounded-lg border border-border bg-card p-4 space-y-4" data-testid="notifications-quiet-hours">
      <div class="flex items-start justify-between gap-4">
        <div class="min-w-0">
          <h5 class="text-sm font-semibold text-foreground">{{ $t('notifications.settings.quietHours.title') }}</h5>
          <p class="text-xs text-muted-foreground mt-0.5">{{ $t('notifications.settings.quietHours.enabledHint') }}</p>
        </div>
        <AppSwitch
          :model-value="isQuietHoursEnabled"
          :disabled="busy"
          :label="$t('notifications.settings.quietHours.enabled')"
          data-testid="switch-quiet-hours"
          @update:model-value="(v: boolean) => savePref(() => quietHoursEnabled.set(v))"
        />
      </div>

      <div v-if="isQuietHoursEnabled" class="grid gap-3 sm:grid-cols-2" data-testid="quiet-hours-window">
        <label class="block space-y-1 text-xs font-medium text-foreground">
          <span>{{ $t('notifications.settings.quietHours.start') }}</span>
          <input
            type="time"
            class="input w-full text-sm"
            :value="currentQuietStart"
            :disabled="busy"
            data-testid="quiet-hours-start"
            @change="onTimeChange(quietHoursStart.set, $event)"
          >
        </label>
        <label class="block space-y-1 text-xs font-medium text-foreground">
          <span>{{ $t('notifications.settings.quietHours.end') }}</span>
          <input
            type="time"
            class="input w-full text-sm"
            :value="currentQuietEnd"
            :disabled="busy"
            data-testid="quiet-hours-end"
            @change="onTimeChange(quietHoursEnd.set, $event)"
          >
        </label>
        <p v-if="isOvernightQuietHours" class="text-xs text-muted-foreground sm:col-span-2" data-testid="quiet-hours-overnight">
          {{ $t('notifications.settings.quietHours.overnightHint') }}
        </p>
      </div>

      <div class="flex items-start justify-between gap-4 border-t border-border/50 pt-3">
        <div class="min-w-0">
          <p class="text-sm font-medium text-foreground">{{ $t('notifications.settings.quietHours.urgentOverride') }}</p>
          <p class="text-xs text-muted-foreground mt-0.5">{{ $t('notifications.settings.quietHours.urgentOverrideHint') }}</p>
        </div>
        <AppSwitch
          :model-value="isUrgentOverrideAllowed"
          :disabled="busy"
          :label="$t('notifications.settings.quietHours.urgentOverride')"
          data-testid="switch-urgent-override"
          @update:model-value="(v: boolean) => savePref(() => allowUrgentOverride.set(v))"
        />
      </div>
    </div>

    <div class="mt-4 rounded-lg border border-border bg-card p-4 space-y-4" data-testid="notifications-communication">
      <div>
        <h5 class="text-sm font-semibold text-foreground">{{ $t('notifications.settings.communication.title') }}</h5>
        <p class="text-xs text-muted-foreground mt-0.5">{{ $t('notifications.settings.communication.description') }}</p>
      </div>

      <div class="divide-y divide-border/50">
        <div class="flex items-start justify-between gap-4 py-3 first:pt-0">
          <div class="min-w-0">
            <p class="text-sm font-medium text-foreground">{{ $t('notifications.settings.communication.classroom') }}</p>
            <p class="text-xs text-muted-foreground mt-0.5">{{ $t('notifications.settings.communication.classroomHint') }}</p>
          </div>
          <AppSwitch
            :model-value="commClassroom.ref.value !== false"
            :disabled="busy"
            :label="$t('notifications.settings.communication.classroom')"
            data-testid="switch-comm-classroom"
            @update:model-value="(v: boolean) => savePref(() => commClassroom.set(v))"
          />
        </div>

        <div class="flex items-start justify-between gap-4 py-3">
          <div class="min-w-0">
            <p class="text-sm font-medium text-foreground">{{ $t('notifications.settings.communication.credentials') }}</p>
            <p class="text-xs text-muted-foreground mt-0.5">{{ $t('notifications.settings.communication.credentialsHint') }}</p>
          </div>
          <AppSwitch
            :model-value="commCredentials.ref.value !== false"
            :disabled="busy"
            :label="$t('notifications.settings.communication.credentials')"
            data-testid="switch-comm-credentials"
            @update:model-value="(v: boolean) => savePref(() => commCredentials.set(v))"
          />
        </div>

        <div class="flex items-start justify-between gap-4 py-3 last:pb-0">
          <div class="min-w-0">
            <p class="text-sm font-medium text-foreground">{{ $t('notifications.settings.communication.interviews') }}</p>
            <p class="text-xs text-muted-foreground mt-0.5">{{ $t('notifications.settings.communication.interviewsHint') }}</p>
          </div>
          <AppSwitch
            :model-value="commInterviews.ref.value !== false"
            :disabled="busy"
            :label="$t('notifications.settings.communication.interviews')"
            data-testid="switch-comm-interviews"
            @update:model-value="(v: boolean) => savePref(() => commInterviews.set(v))"
          />
        </div>
      </div>
    </div>
  </div>
</template>
