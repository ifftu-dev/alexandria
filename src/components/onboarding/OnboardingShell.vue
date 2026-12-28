<script setup lang="ts">
// The frame every sign-in and setup screen shares. `open` is the first screen:
// the lighthouse fills the window. Every other screen is quiet, so the form or
// the wallet leads. The connected peers' stars stay with the motto; a form has
// none, because a dot beside a recovery word reads as part of it.
import { ref, watch } from 'vue'
import { isMac } from '@/composables/usePlatform'
import SkyMotto from '@/components/auth/SkyMotto.vue'
import Starfield from '@/components/auth/Starfield.vue'
import OnboardingScene from './OnboardingScene.vue'

const props = withDefaults(defineProps<{ open?: boolean; motto?: boolean; quiet?: boolean }>(), { open: false, motto: false })

// On a phone the words stand on the scene's water, so its line follows the
// title wherever the buttons, the language and the text size put it.
const root = ref<HTMLElement | null>(null)
/** From the title's top edge to the foot of the screen's content, in px. */
const words = ref<number | null>(null)
watch([root, () => props.open], ([el, open], _, onCleanup) => {
  const title = open ? el?.querySelector('h1') : null
  if (!el || !title) return
  const measure = () => {
    // Laid-out offsets, not client rects: the title may still be moving into place.
    let top = 0
    for (let node: HTMLElement | null = title; node && node !== el; node = node.offsetParent as HTMLElement | null) top += node.offsetTop
    words.value = el.offsetHeight - top
  }
  measure()
  if (typeof ResizeObserver === 'undefined') return
  const observer = new ResizeObserver(measure)
  // The block the title heads grows with any button or line added to it.
  for (const target of [el, title, title.parentElement!]) observer.observe(target)
  onCleanup(() => observer.disconnect())
}, { flush: 'post', immediate: true })
</script>

<template>
  <div
    ref="root"
    class="ob"
    :class="{ 'ob--open': open, 'ob--mac': isMac, 'ob--form': !open && !motto }"
    :style="words === null ? undefined : { '--words': `${words}px` }"
  >
    <div class="ob-back" data-launch="sky" aria-hidden="true">
      <OnboardingScene v-if="open" beam />
      <Starfield v-else-if="!quiet" />
    </div>
    <SkyMotto v-if="open || motto" class="ob-motto" data-launch="tools" />
    <div class="ob-main">
      <slot />
    </div>
  </div>
</template>

<style scoped>
.ob { position: relative; display: flex; min-height: 100%; background: var(--app-background); overflow: clip; }
.ob-back { position: fixed; inset: 0; overflow: hidden; pointer-events: none; }
.ob--open .ob-back { --scene-x: 73%; --water: calc(2.5rem + var(--sab, 0px)); }
/* Water to the foot of the screen, below the waves. */
.ob--open .ob-back :deep(.scene)::after { content: ''; position: absolute; inset: auto 0 0; height: var(--water); background: var(--scene-sea); }
.ob--open .ob-back :deep(.scene__sea) { bottom: calc(var(--water) - 0.1rem); }
.ob--open .ob-back :deep(.scene__wave:not(.scene__wave--back)) { opacity: 1; }
.ob--open .ob-back :deep(.scene__tower) { inset-block-end: calc(var(--water) - 1rem); height: min(94% - var(--water), 58rem); }
.ob--form :deep(.sf-peer) { display: none; }
/* `.ob` is as tall as the layout inside its safe areas and stretches this to match. */
.ob-main { position: relative; display: flex; flex-direction: column; width: 100%; padding: 2rem clamp(1.5rem, 5vw, 5rem) 2.5rem; }
.ob--mac .ob-main { padding-top: 3.25rem; }
/* Over the full-window scene the words take the colour that reads on it: navy
   ink on the sunrise, cream on the dusk. */
.ob--open { --app-foreground: #141b3a; --app-muted-foreground: #414b6e; }
:root.dark .ob--open { --app-foreground: #fffaec; --app-muted-foreground: #f6f1ea; }
.ob--open :deep(.sky-motto) { color: var(--app-muted-foreground); }
/* The dusk sky: each highlight in a shade cream words read on. */
:root.dark .ob--open { --scene-dusk: #4f46e5; }
:root.dark[data-accent="emerald"] .ob--open { --scene-dusk: #03684b; }
:root.dark[data-accent="amber"] .ob--open { --scene-dusk: #92400e; }
:root.dark[data-accent="rose"] .ob--open { --scene-dusk: #be123c; }
:root.dark[data-accent="sky"] .ob--open { --scene-dusk: #075f92; }
:root.dark[data-accent="violet"] .ob--open { --scene-dusk: #6d28d9; }
:root.dark[data-accent="lime"] .ob--open { --scene-dusk: #486100; }
:root.dark[data-accent="magenta"] .ob--open { --scene-dusk: #af025d; }
:root.dark[data-accent="electric"] .ob--open { --scene-dusk: #3f01fb; }
:root.dark[data-accent="orange"] .ob--open { --scene-dusk: #ae3700; }
:root.dark[data-accent="black"] .ob--open { --scene-dusk: #454a5e; }

@media (max-width: 899px) {
  .ob-main { padding: 0.875rem 1.25rem 1.25rem; }
  /* The scene scrolls with the words, and reaches over the safe areas the
     layout keeps them out of (the `safe-area-*` classes in main.css). */
  .ob--open { --edge-t: var(--sat, 0px); --edge-r: var(--sar, 0px); --edge-b: var(--sab, 0px); --edge-l: var(--sal, 0px); overflow: visible; }
  /* The words stand on the water. */
  .ob--open .ob-back {
    --scene-x: 62%;
    --water: calc(var(--words, 50%) + 0.5rem + var(--edge-b));
    position: absolute;
    inset: calc(-1 * var(--edge-t)) calc(-1 * var(--edge-r)) calc(-1 * var(--edge-b)) calc(-1 * var(--edge-l));
  }
  .ob--open .ob-back :deep(.scene__tower) { inset-block: calc(5.25rem + var(--edge-t)) var(--water); height: auto; }
  .ob--open .ob-back :deep(.scene__sea) { height: 2.9rem; }
  /* The horizon is the water line. */
  .ob--open .ob-back :deep(.scene)::before { bottom: var(--water); }
  .ob--open .ob-motto { display: none; }
}
@media (max-width: 767px) {
  .ob--open {
    --edge-t: var(--sat, env(safe-area-inset-top));
    --edge-r: var(--sar, env(safe-area-inset-right));
    --edge-b: var(--sab, env(safe-area-inset-bottom));
    --edge-l: var(--sal, env(safe-area-inset-left));
  }
}
</style>
