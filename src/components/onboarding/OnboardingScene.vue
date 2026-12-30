<script setup lang="ts">
// The lighthouse of Alexandria, drawn in the language of the seeded course
// covers: one flat field, faint concentric halos, star dots, one bold motif and
// a wave along the foot. It fills the first screen; the arrival card on Home
// shows a small `banner` crop of it.
// Full screen, light mode is a pale sunrise and dark mode is dusk in the chosen
// highlight; the banner keeps its own day and night. The stars are the connected
// peers (`Starfield`). Decorative.
import Starfield from '@/components/auth/Starfield.vue'

withDefaults(defineProps<{
  /** The beam is on. */
  beam?: boolean
  /** The arrival card's small crop: only the head of the tower. */
  banner?: boolean
}>(), { beam: false, banner: false })

/** Window centres, lowest first. */
const WINDOWS = [612, 520, 388, 318, 226]
</script>

<template>
  <div class="scene" :class="{ 'scene--beam': beam, 'scene--banner': banner }" aria-hidden="true">
    <Starfield class="scene__stars" />
    <div class="scene__tower">
      <svg viewBox="0 0 400 760" class="scene__svg">
        <defs>
          <linearGradient id="scene-beam-r" x1="0" x2="1" y1="0" y2="0">
            <stop class="scene__ray" offset="0" />
            <stop class="scene__ray scene__ray--mid" offset="0.35" />
            <stop class="scene__ray scene__ray--end" offset="1" />
          </linearGradient>
          <linearGradient id="scene-beam-l" x1="1" x2="0" y1="0" y2="0">
            <stop class="scene__ray" offset="0" />
            <stop class="scene__ray scene__ray--mid" offset="0.35" />
            <stop class="scene__ray scene__ray--end" offset="1" />
          </linearGradient>
          <radialGradient id="scene-glow">
            <stop offset="0" stop-color="var(--scene-beam)" stop-opacity="0.75" />
            <stop offset="1" stop-color="var(--scene-beam)" stop-opacity="0" />
          </radialGradient>
        </defs>
        <g class="scene__halos">
          <circle v-for="r in [170, 300, 440, 590, 760]" :key="r" cx="200" cy="142" :r="r" />
        </g>
        <g class="scene__beam">
          <path d="M200 138 1500 -190V270L200 148Z" fill="url(#scene-beam-r)" />
          <path d="M200 138-1100 10V470L200 148Z" fill="url(#scene-beam-l)" />
        </g>
        <circle class="scene__glow" cx="200" cy="142" r="120" fill="url(#scene-glow)" />
        <!-- Rock -->
        <path class="scene__rock" d="M-60 770C-20 716 40 722 74 696 104 672 150 690 200 682S300 672 336 704C366 730 420 724 470 770Z" />
        <!-- Three tiers: square, eight-sided, round -->
        <path class="scene__stone" d="M128 440H272L284 700H116Z" />
        <path class="scene__shade" d="M218 440H272L284 700H222Z" />
        <rect class="scene__stone" x="112" y="424" width="176" height="18" rx="3" />
        <path class="scene__stone" d="M154 280H246L254 424H146Z" />
        <path class="scene__shade" d="M222 280H246L254 424H226Z" />
        <rect class="scene__stone" x="140" y="264" width="120" height="16" rx="3" />
        <path class="scene__stone" d="M172 186H228L232 264H168Z" />
        <path class="scene__shade" d="M214 186H228L232 264H216Z" />
        <rect class="scene__stone" x="156" y="174" width="88" height="13" rx="3" />
        <!-- Lamp room -->
        <circle class="scene__lamp" cx="200" cy="142" r="21" />
        <path class="scene__post" d="M172 174V118M228 174V118M186 174V118M214 174V118" />
        <path class="scene__stone scene__cap" d="M160 118H240C236 92 220 78 200 74 180 78 164 92 160 118Z" />
        <path class="scene__shade" d="M214 118H240C236 92 220 78 200 74 210 84 214 100 214 118Z" />
        <circle class="scene__stone scene__cap" cx="200" cy="66" r="7" />
        <!-- Door and the five windows -->
        <path class="scene__door" d="M182 700V674A18 18 0 0 1 218 674V700Z" />
        <path
          v-for="y in WINDOWS"
          :key="y"
          class="scene__window"
          :d="`M188 ${y + 20}V${y}A12 12 0 0 1 212 ${y}V${y + 20}Z`"
        />
      </svg>
    </div>
    <svg class="scene__sea" viewBox="0 0 640 100" preserveAspectRatio="none">
      <path class="scene__wave scene__wave--back" d="M0 40Q156-6 331 48T640 12V100H0Z" />
      <path class="scene__wave" d="M0 74Q180 40 350 72T640 52V100H0Z" />
    </svg>
  </div>
</template>

<style scoped>
/* Night: near black overhead, warming to the highlight at the horizon, so the
   tower and the beam stand clear of it. */
.scene {
  --scene-sky: color-mix(in srgb, var(--app-primary) 5%, var(--app-card));
  --scene-line: color-mix(in srgb, var(--app-primary) 5%, transparent);
  /* The beam is bright at the lamp and faint by the time it reaches the words. */
  --scene-ray: 1;
  --scene-ray-mid: 0.34;
  --scene-stone: #fffaec;
  --scene-shade: rgb(18 18 28 / 0.2);
  --scene-dark: #14141c;
  --scene-lit: var(--app-primary);
  --scene-lamp: var(--app-primary);
  --scene-beam: var(--app-primary);
  --scene-sea: #000;
  --scene-rock: color-mix(in srgb, var(--app-primary) 13%, #08080b);
  position: absolute;
  inset: 0;
  overflow: hidden;
  background: var(--scene-sky);
  transition: background-color var(--duration-slow);
}
/* Gradients can't cross-fade, so night's lies over the sky and fades with it. */
.scene::before {
  content: '';
  position: absolute;
  inset: 0;
  background: linear-gradient(180deg, color-mix(in srgb, var(--app-primary) 5%, #06060a), color-mix(in srgb, var(--app-primary) 14%, #08080d) 55%, color-mix(in srgb, var(--app-primary) 34%, #0b0b12));
  transition: opacity var(--duration-slow);
}
:root:not(.dark) .scene::before { opacity: 0; }
/* Day: the highlight is the sky, the tower is drawn in the colour that reads on it. */
:root:not(.dark) .scene {
  --scene-sky: var(--app-primary);
  --scene-ray: 0.85;
  --scene-ray-mid: 0.5525;
  --scene-line: color-mix(in srgb, var(--app-primary-foreground) 9%, transparent);
  --scene-stone: var(--app-primary-foreground);
  --scene-shade: color-mix(in srgb, var(--app-primary) 26%, transparent);
  --scene-dark: color-mix(in srgb, var(--app-primary) 45%, var(--app-primary-foreground));
  --scene-lit: #ffc93c;
  --scene-lamp: #ffc93c;
  --scene-beam: #fffaec;
  --scene-sea: #121933;
  --scene-rock: #121933;
}
/* Full screen, sunrise: lavender overhead, gold at the horizon, and a tower
   with drawn edges and a coloured lamp room, so it stands clear of a pale sky. */
:root:not(.dark) .scene:not(.scene--banner) {
  --scene-sky: #eef3ff;
  --scene-line: rgb(255 255 255 / 0.3);
  --scene-ray: 1;
  --scene-ray-mid: 0.4;
  --scene-stone: #fffdf8;
  --scene-edge: color-mix(in srgb, var(--app-primary-ink) 26%, #8d97b8);
  --scene-cap: color-mix(in srgb, var(--app-primary-ink) 62%, #232b52);
  --scene-shade: color-mix(in srgb, var(--app-primary-ink) 24%, rgb(120 132 172 / 0.42));
  --scene-dark: #2a3260;
  --scene-lit: #ffc247;
  --scene-lamp: #ffb21f;
  --scene-beam: #ffdc8c;
  --scene-sea: color-mix(in srgb, var(--app-primary) 4%, #edf4fd);
  --scene-swell: color-mix(in srgb, var(--app-primary) 24%, #a9c6ea);
  --scene-rock: color-mix(in srgb, var(--app-primary-ink) 22%, #7f8db4);
}
.scene:not(.scene--banner)::before {
  background:
    radial-gradient(75% 42% at var(--scene-x, 56%) 100%, rgb(255 196 92 / 0.55), rgb(255 214 140 / 0.22) 55%, transparent),
    linear-gradient(180deg, color-mix(in srgb, var(--app-primary) 17%, #d6e4ff), color-mix(in srgb, var(--app-primary) 7%, #ebf2ff) 48%, #fff4df 84%, #ffe9c2);
}
/* Dusk: the sky is a deep shade of the highlight, over navy water. */
:root.dark .scene:not(.scene--banner) {
  --scene-sky: var(--scene-dusk, #4f46e5);
  --scene-line: rgb(255 255 255 / 0.036);
  --scene-ray: 0.85;
  --scene-ray-mid: 0.36;
  --scene-stone: #fffaec;
  --scene-edge: none;
  --scene-cap: var(--scene-stone);
  --scene-shade: color-mix(in srgb, var(--scene-sky) 26%, transparent);
  --scene-dark: color-mix(in srgb, var(--scene-sky) 45%, #fffaec);
  --scene-lit: #ffc93c;
  --scene-lamp: #ffc93c;
  --scene-beam: #fffaec;
  --scene-sea: #121933;
  --scene-swell: var(--scene-sea);
  --scene-rock: #121933;
}
:root:not(.dark) .scene:not(.scene--banner)::before { opacity: 1; }
:root.dark .scene:not(.scene--banner)::before { opacity: 0; }
.scene__stars { opacity: 0.9; }
.scene__stars :deep(.sf-dusk) { display: none; }
:root:not(.dark) .scene--banner .scene__stars :deep(.sf-peer) { background: var(--app-primary-foreground); box-shadow: none; }
.scene__tower {
  position: absolute;
  inset-block-end: 0;
  inset-inline-start: var(--scene-x, 56%);
  height: min(94%, 58rem);
  aspect-ratio: 400 / 760;
  translate: -50%;
  transition: inset-inline-start var(--duration-emphasis) var(--ease-settle);
}
[dir='rtl'] .scene__tower { translate: 50%; }
.scene__svg { width: 100%; height: 100%; overflow: visible; }
.scene__halos circle { fill: var(--scene-line); }
.scene__beam, .scene__glow { opacity: 0; transition: opacity var(--duration-reveal) var(--ease-settle); }
.scene__ray { stop-color: var(--scene-beam); stop-opacity: var(--scene-ray); }
.scene__ray--mid { stop-opacity: var(--scene-ray-mid); }
.scene__ray--end { stop-opacity: 0; }
.scene__beam, .scene__glow, .scene__halos circle { transform-origin: 200px 142px; }
.scene__glow { opacity: 0.45; }
.scene--beam .scene__beam { opacity: 0.8; }
.scene--beam .scene__glow { opacity: 1; }
:root:not(.dark) .scene--beam .scene__beam { opacity: 0.34; }
:root:not(.dark) .scene--beam:not(.scene--banner) .scene__beam { opacity: 0.85; }
:root.dark .scene--beam:not(.scene--banner) .scene__beam { opacity: 0.34; }
.scene__stone { fill: var(--scene-stone); stroke: var(--scene-edge, none); stroke-width: 1.5; }
.scene__cap { fill: var(--scene-cap, var(--scene-stone)); }
.scene__shade { fill: var(--scene-shade); }
.scene__post { stroke: var(--scene-cap, var(--scene-stone)); stroke-width: 4; fill: none; }
.scene__rock { fill: var(--scene-rock); }
.scene__door { fill: var(--scene-dark); }
.scene__lamp { fill: var(--scene-lamp); }
.scene__window { fill: var(--scene-lit); stroke: var(--scene-dark); stroke-width: 2; }
.scene__sea { position: absolute; inset: auto 0 0; width: 100%; height: 11%; }
.scene__wave { fill: var(--scene-sea); opacity: 0.85; }
.scene__wave--back { fill: var(--scene-swell, var(--scene-sea)); opacity: 0.4; }
:root:not(.dark) .scene:not(.scene--banner) .scene__wave { opacity: 1; }
:root:not(.dark) .scene:not(.scene--banner) .scene__wave--back { opacity: 0.6; }
.scene--banner .scene__tower { height: 16rem; inset-block-end: auto; top: 0.25rem; }
.scene--banner .scene__sea { height: 22%; }
.scene--banner .scene__wave { opacity: 1; }
.scene--banner .scene__wave--back { opacity: 0.45; }
/* The beam swings into place once when it comes on, then rests. The opening
   (`launchOpening.ts`) plays its own swing and marks the scene `data-launched`. */
.scene[data-launched] .scene__beam, .scene[data-launched] .scene__glow { transition: none; }
@media (prefers-reduced-motion: no-preference) {
  :root:not([data-motion="off"]):not([data-motion="reduced"]) .scene--beam:not([data-launched]) .scene__beam {
    animation: scene-sweep calc(var(--duration-reveal) * 1.5) var(--ease-settle) both;
  }
}
@keyframes scene-sweep {
  from { opacity: 0; transform: rotate(-24deg) scaleX(0.4); }
}
</style>
