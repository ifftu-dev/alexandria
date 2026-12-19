<script setup lang="ts">
// "Peers arriving": the sky behind the sign-in screens. Each star is one peer
// the node is connected to right now, placed by its peer ID so it keeps its
// spot between polls. A star fades in when its peer connects and out when it
// leaves; until any peer is known a few dim placeholder stars hold the sky.
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'

/** Most stars drawn at once; phones get half. */
const MAX_STARS = 30
const MAX_STARS_PHONE = 15
const POLL_MS = 5000
/** Stars that arrive together in one poll appear one after another. */
const ARRIVALS_AT_ONCE = 3

interface Star {
  key: string
  x: number
  y: number
  size: number
  big: boolean
  /** Position in the arrival queue: 0 appears at once, n after n stagger steps. */
  queue: number
  twinkle: number
  phase: number
}

const { invoke } = useLocalApi()
const peerIds = ref<string[]>([])
const phone = ref(false)
const arrivalQueue = new Map<string, number>()

/**
 * A stable hash in [0, 1] so a peer keeps its place in the sky: FNV-1a, then
 * a final avalanche so IDs that differ in one character land far apart.
 */
function hash(text: string, salt: number): number {
  let h = 0x811c9dc5 ^ Math.imul(salt, 0x9e3779b1)
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i)
    h = Math.imul(h, 0x01000193)
  }
  h ^= h >>> 16
  h = Math.imul(h, 0x85ebca6b)
  h ^= h >>> 13
  h = Math.imul(h, 0xc2b2ae35)
  h ^= h >>> 16
  return (h >>> 0) / 0xffffffff
}

function starFor(key: string, queue: number): Star {
  const big = hash(key, 5) < 0.18
  return {
    key,
    x: 3 + hash(key, 1) * 94,
    y: 3 + hash(key, 2) * 88,
    size: big ? 3.6 + hash(key, 3) * 0.8 : 2.2 + hash(key, 3),
    big,
    queue,
    twinkle: 4 + hash(key, 4) * 5,
    phase: hash(key, 6) * 4,
  }
}

const stars = computed(() => {
  const cap = phone.value ? MAX_STARS_PHONE : MAX_STARS
  return peerIds.value.slice(0, cap).map((id) => starFor(id, arrivalQueue.get(id) ?? 0))
})

const placeholders = ['north', 'west', 'east', 'south', 'low'].map((key) => starFor(`placeholder:${key}`, 0))

function starStyle(star: Star) {
  return {
    left: `${star.x}%`,
    top: `${star.y}%`,
    width: `${star.size}px`,
    height: `${star.size}px`,
    '--queue': String(star.queue),
    '--twinkle': `${star.twinkle.toFixed(2)}s`,
    '--phase': `${star.phase.toFixed(2)}s`,
  }
}

async function refresh() {
  let connected: string[]
  try {
    const result = await invoke<unknown>('p2p_peers')
    connected = Array.isArray(result) ? result.filter((id): id is string => typeof id === 'string') : []
  } catch {
    return
  }
  const known = new Set(peerIds.value)
  let arriving = 0
  for (const id of connected) {
    if (known.has(id)) continue
    // The first few of a batch arrive together, the rest one per step.
    arrivalQueue.set(id, arriving < ARRIVALS_AT_ONCE ? 0 : arriving - ARRIVALS_AT_ONCE + 1)
    arriving++
  }
  for (const id of arrivalQueue.keys()) if (!connected.includes(id)) arrivalQueue.delete(id)
  // Keep the order peers arrived in, so the cap drops the newest first.
  peerIds.value = [...peerIds.value.filter((id) => connected.includes(id)), ...connected.filter((id) => !known.has(id))]
}

let timer: ReturnType<typeof setInterval> | null = null
let phoneQuery: MediaQueryList | null = null
const onPhoneChange = (event: MediaQueryListEvent) => { phone.value = event.matches }

onMounted(() => {
  phoneQuery = window.matchMedia?.('(max-width: 639px)') ?? null
  phone.value = phoneQuery?.matches ?? false
  phoneQuery?.addEventListener?.('change', onPhoneChange)
  void refresh()
  timer = setInterval(() => void refresh(), POLL_MS)
})

onBeforeUnmount(() => {
  if (timer) clearInterval(timer)
  phoneQuery?.removeEventListener?.('change', onPhoneChange)
})
</script>

<template>
  <div class="sf-sky" aria-hidden="true" :data-peers="stars.length">
    <div class="sf-dusk" />
    <TransitionGroup name="sf-peer">
      <span
        v-for="star in stars"
        :key="star.key"
        class="sf-peer"
        :class="{ 'sf-peer--big': star.big }"
        :style="starStyle(star)"
      />
    </TransitionGroup>
    <template v-if="!stars.length">
      <span
        v-for="star in placeholders"
        :key="star.key"
        class="sf-peer sf-peer--waiting"
        :style="starStyle(star)"
      />
    </template>
  </div>
</template>

<style scoped>
.sf-sky {
  position: absolute;
  inset: 0;
  overflow: hidden;
  pointer-events: none;
}
/* Dusk: one faint wash low in the sky, darker above. */
.sf-dusk {
  position: absolute;
  inset: 0;
  background:
    radial-gradient(120% 70% at 50% 115%, color-mix(in srgb, var(--app-primary) 16%, transparent), transparent 62%),
    radial-gradient(60% 40% at 85% 0%, color-mix(in srgb, var(--app-primary) 6%, transparent), transparent 70%);
}
.sf-peer {
  --o: 0.55;
  position: absolute;
  border-radius: 50%;
  background: var(--app-primary);
  box-shadow: 0 0 5px 1px color-mix(in srgb, var(--app-primary) 35%, transparent);
  opacity: var(--o);
}
.sf-peer--big { --o: 0.7; }
.sf-peer--waiting { --o: 0.22; box-shadow: none; }
:root.dark .sf-peer {
  --o: 0.85;
  background: #e0e7ff;
  box-shadow: 0 0 7px 1.5px rgb(165 180 252 / 0.5);
}
:root.dark .sf-peer--big { --o: 1; }
:root.dark .sf-peer--waiting { --o: 0.3; box-shadow: none; }
.sf-peer-leave-active { transition: opacity var(--duration-reveal) ease-in; }
.sf-peer-leave-to { opacity: 0; }
/* Arrive over about three seconds, a step apart, then twinkle slowly.
   Reduced motion and Motion off keep every star still. */
@media (prefers-reduced-motion: no-preference) {
  :root:not([data-motion="off"]):not([data-motion="reduced"]) .sf-peer:not(.sf-peer--waiting) {
    animation:
      sf-arrive calc(var(--duration-reveal) * 3) calc(var(--queue) * var(--duration-reveal)) ease-out both,
      sf-twinkle var(--twinkle) calc(var(--queue) * var(--duration-reveal) + var(--duration-reveal) * 3 + var(--phase)) ease-in-out infinite;
  }
}
@keyframes sf-arrive {
  from { opacity: 0; transform: scale(0.3); }
  to { opacity: var(--o); transform: scale(1); }
}
@keyframes sf-twinkle {
  0%, 100% { opacity: var(--o); }
  50% { opacity: calc(var(--o) * 0.35); }
}
</style>
