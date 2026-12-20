<script setup lang="ts">
// Where applying starts. The apply flow (choose what to disclose, see what
// the employer will see, submit) replaces this sheet; until then it says
// applying from the app is coming. Opened from the opportunity page's Apply
// action through the `?sheet=apply` query, and closed with `close`.
import { AppButton, AppModal } from '@/components/ui'
import type { Opportunity } from '@/types'

defineProps<{ open: boolean; opportunity: Opportunity }>()
const emit = defineEmits<{ close: [] }>()
</script>

<template>
  <AppModal :open="open" :title="$t('opportunities.apply.title')" phone-sheet max-width="28rem" @close="emit('close')">
    <p class="text-sm text-foreground" data-testid="apply-coming">{{ $t('opportunities.apply.coming', { title: opportunity.title }) }}</p>
    <div class="mt-5 flex justify-end">
      <AppButton class="max-md:min-h-11" variant="outline" @click="emit('close')">{{ $t('opportunities.apply.close') }}</AppButton>
    </div>
  </AppModal>
</template>
