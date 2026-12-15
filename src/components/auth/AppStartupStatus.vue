<script setup lang="ts">
import { useSlowNotice } from '@/composables/useSlowNotice'
import WindowDragStrip from '@/components/layout/WindowDragStrip.vue'
import { AppButton } from '@/components/ui'

defineProps<{
  stage?: string
  error?: string | null
}>()

defineEmits<{
  retry: []
}>()

const slow = useSlowNotice(() => true)
</script>

<template>
  <div
    class="flex items-center justify-center h-full bg-background safe-area-top px-6"
    :role="error ? 'alert' : 'status'"
  >
    <WindowDragStrip />
    <div class="text-center max-w-sm">
      <div class="w-24 h-24 mx-auto mb-4" aria-hidden="true" />
      <template v-if="error">
        <p class="text-sm font-medium text-foreground">{{ $t('common.app.startupFailed') }}</p>
        <p v-if="stage" class="mt-1 text-xs font-mono text-muted-foreground" data-testid="startup-stage">
          {{ stage }}
        </p>
        <p class="mt-1 text-xs text-muted-foreground break-words" data-testid="startup-error">
          {{ error }}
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
        <p v-if="slow && stage" class="mt-1 text-[11px] font-mono text-muted-foreground/80" data-testid="startup-stage">
          {{ stage }}
        </p>
      </template>
    </div>
  </div>
</template>
