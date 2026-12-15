<script setup lang="ts">
import { computed } from 'vue'

import { AppBadge, AppButton } from '@/components/ui'
import type { PreferenceProvenance } from '@/utils/rolePreferences'

const props = withDefaults(
  defineProps<{
    provenance: PreferenceProvenance
    label: string
    resetLabel?: string
    showReset?: boolean
    resetting?: boolean
    resetDisabled?: boolean
  }>(),
  {
    resetLabel: '',
    showReset: false,
    resetting: false,
    resetDisabled: false,
  },
)

const emit = defineEmits<{ reset: [] }>()

const variant = computed<'primary' | 'secondary' | 'success' | 'warning' | 'error' | 'accent' | 'governance'>(() => {
  switch (props.provenance) {
    case 'required_org_rule':
      return 'warning'
    case 'custom_override':
      return 'primary'
    case 'access_grant':
      return 'success'
    case 'personal_preference':
      return 'accent'
    case 'inherited_default':
    default:
      return 'secondary'
  }
})
</script>

<template>
  <span class="inline-flex flex-wrap items-center gap-1.5" :data-provenance="provenance">
    <AppBadge :variant="variant">
      {{ label }}
    </AppBadge>
    <AppButton
      v-if="showReset && resetLabel"
      type="button"
      variant="ghost"
      size="xs"
      :loading="resetting"
      :disabled="resetDisabled"
      @click="emit('reset')"
    >
      {{ resetLabel }}
    </AppButton>
  </span>
</template>
