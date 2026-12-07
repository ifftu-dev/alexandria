<script setup lang="ts">
import { useId } from 'vue'
import AppSwitch from './AppSwitch.vue'
import { useHaptics } from '@/composables/useHaptics'
import { useMotion } from '@/composables/useMotion'
const { preference, setPreference } = useMotion()
// The haptics switch exists only where haptics do (iOS); desktop and Android never show it.
const haptics = useHaptics()
const id = useId()
</script>

<template>
  <fieldset :aria-describedby="`${id}-hint`">
    <legend class="text-sm font-semibold mb-3">{{ $t('settings.motion.title') }}</legend>
    <div class="flex flex-wrap gap-2">
      <button v-for="option in (['system', 'reduced', 'off'] as const)" :key="option" type="button"
        class="btn btn-sm" :class="preference === option ? 'btn-primary' : 'btn-secondary'"
        :aria-pressed="preference === option" @click="setPreference(option)">
        {{ $t(`settings.motion.${option}`) }}
      </button>
    </div>
    <p :id="`${id}-hint`" class="text-xs text-muted-foreground mt-2">{{ $t('settings.motion.hint') }}</p>
    <div v-if="haptics.available" class="flex items-start justify-between gap-4 mt-4" data-testid="haptics-setting">
      <div class="min-w-0">
        <p class="text-sm font-medium text-foreground">{{ $t('settings.motion.haptics') }}</p>
        <p class="text-xs text-muted-foreground mt-0.5">{{ $t('settings.motion.hapticsHint') }}</p>
      </div>
      <AppSwitch :model-value="haptics.enabled.value" :label="$t('settings.motion.haptics')"
        @update:model-value="(value: boolean) => void haptics.setEnabled(value)" />
    </div>
  </fieldset>
</template>
