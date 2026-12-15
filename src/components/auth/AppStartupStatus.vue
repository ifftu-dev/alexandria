<script setup lang="ts">
import { computed } from 'vue'
import {
  toSafeStartupErrorCode,
  toSafeStartupStage,
  type StartupErrorCode,
  type StartupStage,
} from '@/composables/appStartup'
import { useSlowNotice } from '@/composables/useSlowNotice'
import WindowDragStrip from '@/components/layout/WindowDragStrip.vue'
import { AppButton } from '@/components/ui'

const STARTUP_ERROR_MESSAGE_KEYS: Readonly<Record<StartupErrorCode, string>> = {
  timeout: 'common.app.startupErrors.timeout',
  profile_bootstrap_failed: 'common.app.startupErrors.profileBootstrapFailed',
  navigation_failed: 'common.app.startupErrors.navigationFailed',
  hydration_failed: 'common.app.startupErrors.hydrationFailed',
  startup_failed: 'common.app.startupErrors.startupFailed',
}

const props = defineProps<{
  stage?: StartupStage
  errorCode?: StartupErrorCode | null
}>()

defineEmits<{
  retry: []
}>()

const slow = useSlowNotice(() => true)
const safeStage = computed(() => (props.stage ? toSafeStartupStage(props.stage) : undefined))
const safeErrorCode = computed<StartupErrorCode | null>(() => {
  if (props.errorCode == null) return null
  return toSafeStartupErrorCode(props.errorCode) ?? 'startup_failed'
})
const errorMessageKey = computed(() =>
  safeErrorCode.value ? STARTUP_ERROR_MESSAGE_KEYS[safeErrorCode.value] : null,
)
</script>

<template>
  <div
    class="flex items-center justify-center h-full bg-background safe-area-top px-6"
    :role="safeErrorCode ? 'alert' : 'status'"
  >
    <WindowDragStrip />
    <div class="text-center max-w-sm">
      <div class="w-24 h-24 mx-auto mb-4" aria-hidden="true" />
      <template v-if="safeErrorCode && errorMessageKey">
        <p class="text-sm font-medium text-foreground">{{ $t('common.app.startupFailed') }}</p>
        <p v-if="safeStage" class="mt-1 text-xs font-mono text-muted-foreground" data-testid="startup-stage">
          {{ safeStage }}
        </p>
        <p
          class="mt-1 text-xs text-muted-foreground break-words"
          data-testid="startup-error"
          :data-error-code="safeErrorCode"
        >
          {{ $t(errorMessageKey) }}
        </p>
        <div class="mt-4">
          <AppButton size="sm" data-testid="startup-retry" @click="$emit('retry')">
            {{ $t('common.actions.retry') }}
          </AppButton>
        </div>
      </template>
      <template v-else>
        <p class="text-sm text-muted-foreground">{{ $t('common.app.initializing') }}</p>
        <p v-if="slow" class="mt-1 text-xs text-muted-foreground">{{ $t('common.app.takingLonger') }}</p>
        <p v-if="slow && safeStage" class="mt-1 text-[11px] font-mono text-muted-foreground/80" data-testid="startup-stage">
          {{ safeStage }}
        </p>
      </template>
    </div>
  </div>
</template>
