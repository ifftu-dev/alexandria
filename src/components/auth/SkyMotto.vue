<script setup lang="ts">
// The motto at the foot of the sign-in sky. It sits with the background, under
// the content, never inside a card.
</script>

<template>
  <p class="sky-motto">{{ $t('onboarding.motif.ubuntu') }}</p>
</template>

<style scoped>
.sky-motto {
  position: absolute;
  inset: auto 0 0;
  margin: 0;
  padding: 0 1rem calc(0.875rem + env(safe-area-inset-bottom, 0px));
  text-align: center;
  font-size: 0.75rem;
  font-style: italic;
  letter-spacing: 0.02em;
  color: color-mix(in srgb, var(--app-muted-foreground) 80%, transparent);
  pointer-events: none;
}
</style>
