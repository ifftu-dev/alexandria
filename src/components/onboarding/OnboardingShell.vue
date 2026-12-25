<script setup lang="ts">
// The frame every sign-in and setup screen shares. `open` is the first screen:
// the lighthouse fills the window. Every other screen is quiet, so the form or
// the wallet leads. The connected peers' stars stay with the motto; a form has
// none, because a dot beside a recovery word reads as part of it.
import { isMac } from '@/composables/usePlatform'
import SkyMotto from '@/components/auth/SkyMotto.vue'
import Starfield from '@/components/auth/Starfield.vue'
import OnboardingScene from './OnboardingScene.vue'

withDefaults(defineProps<{ open?: boolean; motto?: boolean }>(), { open: false, motto: false })
</script>

<template>
  <div class="ob" :class="{ 'ob--open': open, 'ob--mac': isMac, 'ob--form': !open && !motto }">
    <div class="ob-back" aria-hidden="true">
      <OnboardingScene v-if="open" beam />
      <Starfield v-else />
    </div>
    <SkyMotto v-if="open || motto" class="ob-motto" />
    <div class="ob-main">
      <slot />
    </div>
  </div>
</template>

<style scoped>
.ob { position: relative; display: flex; min-height: 100%; background: var(--app-background); overflow: clip; }
.ob-back { position: fixed; inset: 0; overflow: hidden; pointer-events: none; }
.ob--open .ob-back { --scene-x: 73%; }
.ob--form :deep(.sf-peer) { display: none; }
.ob-main { position: relative; display: flex; flex-direction: column; width: 100%; min-height: 100dvh; padding: 2rem clamp(1.5rem, 5vw, 5rem) 2.5rem; }
.ob--mac .ob-main { padding-top: 3.25rem; }
/* Over the full-window scene the words take the colour that reads on it. */
:root:not(.dark) .ob--open .ob-main {
  --app-foreground: var(--ob-on);
  --app-muted-foreground: color-mix(in srgb, var(--ob-on) 82%, transparent);
  --ob-on: var(--app-primary-foreground);
}
.ob--open :deep(.sky-motto) { color: rgb(255 250 236 / 0.72); }

@media (max-width: 899px) {
  .ob-main { padding: 0.875rem 1.25rem 1.25rem; }
  /* The words stand on the dark water, so they are cream in both themes. */
  .ob--open .ob-back { --scene-x: 62%; --water: min(14.6rem + 33vw, 24rem); }
  .ob--open .ob-back :deep(.scene__tower) { inset-block: 5.25rem calc(var(--water) - 0.4rem); height: auto; }
  .ob--open .ob-back :deep(.scene__sea) { bottom: calc(var(--water) - 0.1rem); height: 2.9rem; }
  .ob--open .ob-back :deep(.scene__wave) { opacity: 1; }
  .ob--open .ob-back :deep(.scene__wave--back) { opacity: 0.5; }
  .ob--open .ob-back :deep(.scene)::after { content: ''; position: absolute; inset: auto 0 0; height: var(--water); background: var(--scene-sea); }
  :root:not(.dark) .ob--open .ob-main { --ob-on: #fffaec; }
  .ob--open .ob-motto { display: none; }
}
</style>
