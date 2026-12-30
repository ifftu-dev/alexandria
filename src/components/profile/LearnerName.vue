<script setup lang="ts">
/**
 * A learner's name, or a short stable code when this device has none. The
 * code opens to say so and to show the full address, for matching a learner
 * someone else names.
 */
defineProps<{ name: string | null; did: string | null; code?: string }>()
</script>

<template>
  <span v-if="name" class="font-medium text-foreground">{{ name }}</span>
  <span v-else-if="!did" class="font-medium text-foreground">{{ $t('instructor.courseLearners.localLearner') }}</span>
  <details v-else class="learner-code">
    <summary class="inline-flex cursor-pointer items-center gap-1.5 rounded font-medium text-foreground max-md:-my-3 max-md:min-h-11">
      {{ $t('instructor.courseLearners.unnamedLearner', { code }) }}
      <svg class="learner-code-mark h-3.5 w-3.5 shrink-0 text-muted-foreground" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M6 9l6 6 6-6" /></svg>
    </summary>
    <p class="mt-1 max-w-xs text-xs font-normal text-muted-foreground">{{ $t('instructor.courseLearners.noName') }}</p>
    <p class="mt-1 max-w-xs break-all text-xs font-normal text-muted-foreground">{{ $t('instructor.courseLearners.learnerId') }}: <span class="select-all font-mono">{{ did }}</span></p>
  </details>
</template>

<style scoped>
summary::-webkit-details-marker { display: none; }
.learner-code[open] .learner-code-mark { rotate: 180deg; }
</style>
