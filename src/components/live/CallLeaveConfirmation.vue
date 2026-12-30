<script setup lang="ts">
import { AppButton, AppModal } from '@/components/ui'
import { useAndroidBack } from '@/composables/useAndroidBack'

const props = defineProps<{ active: boolean; endInterview?: boolean }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ confirm: [] }>()

useAndroidBack(() => props.active, () => { open.value = true })

function confirm() {
  open.value = false
  emit('confirm')
}
</script>

<template>
  <AppModal :open="open" :title="endInterview ? $t('tutoring.leave.endInterviewTitle') : $t('tutoring.leave.title')" max-width="24rem" phone-sheet @close="open = false">
    <p class="text-sm text-muted-foreground">{{ $t('tutoring.leave.desc') }}</p>
    <template #footer>
      <div class="flex justify-end gap-2">
        <AppButton class="max-md:min-h-11" variant="ghost" @click="open = false">{{ $t('tutoring.leave.stay') }}</AppButton>
        <AppButton class="max-md:min-h-11" variant="danger" @click="confirm">{{ endInterview ? $t('tutoring.leave.endInterview') : $t('tutoring.leave.confirm') }}</AppButton>
      </div>
    </template>
  </AppModal>
</template>
