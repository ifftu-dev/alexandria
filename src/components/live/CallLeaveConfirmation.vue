<script setup lang="ts">
import { useId } from 'vue'
import { useAndroidBack } from '@/composables/useAndroidBack'

const props = defineProps<{ active: boolean; endInterview?: boolean }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ confirm: [] }>()
const titleId = useId()

useAndroidBack(() => props.active, () => { open.value = true })

function confirm() {
  open.value = false
  emit('confirm')
}
</script>

<template>
  <Teleport to="body">
    <Transition
      enter-active-class="transition-all duration-(--duration-base)"
      enter-from-class="opacity-0"
      enter-to-class="opacity-100"
      leave-active-class="transition-all duration-(--duration-fast)"
      leave-from-class="opacity-100"
      leave-to-class="opacity-0"
    >
      <div v-if="open" class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-sm" @click.self="open = false">
        <div role="dialog" aria-modal="true" :aria-labelledby="titleId" class="w-full max-w-sm rounded-xl border border-border bg-card p-6 shadow-xl mx-4">
          <h2 :id="titleId" class="text-lg font-semibold text-foreground">{{ endInterview ? $t('tutoring.leave.endInterviewTitle') : $t('tutoring.leave.title') }}</h2>
          <p class="mt-2 text-sm text-muted-foreground">{{ $t('tutoring.leave.desc') }}</p>
          <div class="mt-6 flex justify-end gap-2">
            <button
              class="rounded-lg border border-border px-4 py-2 text-sm font-medium text-foreground transition-colors hover:bg-muted"
              @click="open = false"
            >
              {{ $t('tutoring.leave.stay') }}
            </button>
            <button
              class="rounded-lg bg-destructive px-4 py-2 text-sm font-medium text-destructive-foreground transition-colors hover:bg-destructive/90"
              @click="confirm"
            >
              {{ endInterview ? $t('tutoring.leave.endInterview') : $t('tutoring.leave.confirm') }}
            </button>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
