<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppBadge } from '@/components/ui'
import type { PluginCapabilitySummary } from '@/types'

const props = defineProps<{
  summary: PluginCapabilitySummary | null
}>()

const { t } = useI18n()

const evaluatorLabel = computed(() => {
  if (!props.summary) return ''
  return t(`instructor.editors.plugin.capabilities.evaluators.${props.summary.evaluator_kind}`)
})

const platformsText = computed(() => {
  if (!props.summary) return ''
  if (!props.summary.platforms.length) {
    return t('instructor.editors.plugin.capabilities.allPlatforms')
  }
  return props.summary.platforms.join(', ')
})
</script>

<template>
  <div
    v-if="summary"
    data-testid="plugin-capability-card"
    class="rounded-lg border border-border bg-muted/30 p-3 space-y-2 text-xs"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <span class="font-semibold text-foreground">
        {{ $t('instructor.editors.plugin.capabilities.heading') }}
      </span>
      <div class="flex flex-wrap items-center gap-1.5">
        <AppBadge size="xs">{{ evaluatorLabel }}</AppBadge>
        <AppBadge size="xs" :variant="summary.mobile_supported ? 'success' : 'warning'">
          {{
            summary.mobile_supported
              ? $t('instructor.editors.plugin.capabilities.mobileSupported')
              : $t('instructor.editors.plugin.capabilities.desktopOnly')
          }}
        </AppBadge>
        <AppBadge size="xs" :variant="summary.credential_eligible ? 'primary' : 'secondary'">
          {{
            summary.credential_eligible
              ? $t('instructor.editors.plugin.capabilities.credentialEligible')
              : $t('instructor.editors.plugin.capabilities.notCredentialEligible')
          }}
        </AppBadge>
      </div>
    </div>

    <dl class="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
      <div>
        <dt class="text-muted-foreground">
          {{ $t('instructor.editors.plugin.capabilities.expectedEvidence') }}
        </dt>
        <dd class="font-medium text-foreground">{{ summary.expected_evidence }}</dd>
      </div>
      <div>
        <dt class="text-muted-foreground">
          {{ $t('instructor.editors.plugin.capabilities.devices') }}
        </dt>
        <dd class="font-medium text-foreground">{{ platformsText }}</dd>
      </div>
    </dl>
  </div>
</template>
