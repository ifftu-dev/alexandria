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
import BrandMark from './BrandMark.vue'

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

// An ordinary start is over before words could be read: only the launch mark
// shows. The text is there from the first frame for a screen reader.
const SHOW_TEXT_AFTER_MS = 700
const late = useSlowNotice(() => true, SHOW_TEXT_AFTER_MS)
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
    class="relative flex items-center justify-center h-full bg-background safe-area-top px-6"
    :role="safeErrorCode ? 'alert' : 'status'"
  >
    <WindowDragStrip />
    <div class="text-center max-w-sm">
      <template v-if="safeErrorCode && errorMessageKey">
        <BrandMark class="w-24! h-24! mx-auto mb-4 text-(--app-primary-ink)" />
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
      <!-- Under the launch mark, which `AppOpening` holds in the centre. -->
      <div
        v-else
        class="absolute inset-x-0 top-1/2 px-6 pt-16 transition-opacity duration-(--duration-slow)"
        :class="late ? 'opacity-100' : 'opacity-0'"
      >
        <p class="text-sm text-muted-foreground">{{ $t('common.app.initializing') }}</p>
        <p v-if="slow" class="mt-1 text-xs text-muted-foreground">{{ $t('common.app.takingLonger') }}</p>
        <p v-if="slow && safeStage" class="mt-1 text-[11px] font-mono text-muted-foreground/80" data-testid="startup-stage">
          {{ safeStage }}
        </p>
      </div>
    </div>
  </div>
</template>
