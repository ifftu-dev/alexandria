<script setup lang="ts">
// The launch mark. It takes over from the native launch screen (Android, iOS)
// in the same place and colour, holds still while the app starts, however long
// that takes, and then plays the opening onto the screen that is ready.
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { playOpening, type Opening } from '@/composables/launchOpening'
import { useMotion } from '@/composables/useMotion'
import { isMobilePlatform } from '@/composables/usePlatform'
import BrandMark from './BrandMark.vue'

const props = withDefaults(defineProps<{
  /** The screen under the mark is up and usable. */
  ready: boolean
  /** Startup stopped with an error; its own screen shows the mark. */
  failed?: boolean
}>(), { failed: false })

/** A window still hidden this long after the app is ready opens without the opening. */
const HIDDEN_WAIT_MS = 1000

const { mode } = useMotion()
const done = ref(false)
const mark = ref<HTMLElement | null>(null)
const aura = ref<HTMLElement | null>(null)
let opening: Opening | undefined
let hiddenWait: ReturnType<typeof setTimeout> | undefined

function finish(): void {
  clearTimeout(hiddenWait)
  opening?.finish()
  opening = undefined
  done.value = true
}
function play(): void {
  if (!props.ready || done.value || opening) return
  // The desktop window is created hidden: play when it can be seen.
  if (document.hidden) {
    hiddenWait ??= setTimeout(finish, HIDDEN_WAIT_MS)
    return
  }
  clearTimeout(hiddenWait)
  if (mode.value === 'off' || !mark.value || !aura.value) { finish(); return }
  opening = playOpening({
    mark: mark.value,
    aura: aura.value,
    reduced: mode.value === 'reduced',
    onEnd: () => { done.value = true },
  })
}
function visibilityChanged(): void {
  if (!document.hidden) play()
  else if (opening) finish()
}
const aim = (): void => opening?.aim()

watch(() => props.ready, play, { flush: 'post' })
watch(mode, () => { if (opening) finish() })
onMounted(() => {
  play()
  // Any input skips to the end; the control it was meant for still gets it.
  document.addEventListener('pointerdown', finish, { capture: true, passive: true })
  document.addEventListener('wheel', finish, { capture: true, passive: true })
  document.addEventListener('keydown', finish, true)
  document.addEventListener('visibilitychange', visibilityChanged)
  window.addEventListener('resize', aim)
  window.addEventListener('scroll', aim, true)
  void document.fonts?.ready.then(aim)
})
onBeforeUnmount(() => {
  finish()
  document.removeEventListener('pointerdown', finish, true)
  document.removeEventListener('wheel', finish, true)
  document.removeEventListener('keydown', finish, true)
  document.removeEventListener('visibilitychange', visibilityChanged)
  window.removeEventListener('resize', aim)
  window.removeEventListener('scroll', aim, true)
})
</script>

<template>
  <div v-if="!failed && !(ready && done)" data-opening class="app-opening" :class="{ 'app-opening--native': isMobilePlatform }" aria-hidden="true" inert>
    <div ref="aura" class="app-opening__aura" />
    <div ref="mark" class="app-opening__mark"><BrandMark /></div>
  </div>
</template>

<style scoped>
.app-opening { position: fixed; inset: 0; z-index: 40; overflow: hidden; pointer-events: none; color: var(--app-primary-ink); }
/* The native launch screens' colours, whatever the highlight. */
.app-opening--native { color: #4f46e5; }
:root.dark .app-opening--native { color: #818cf8; }
.app-opening__mark { position: absolute; left: calc(50% - 48px); top: calc(50% - 48px); width: 96px; height: 96px; transform-origin: 0 0; will-change: transform; }
.app-opening__aura { position: absolute; left: calc(50% - 184px); top: calc(50% - 184px); width: 368px; height: 368px; opacity: 0; background: radial-gradient(circle closest-side, color-mix(in srgb, var(--app-primary) 24%, transparent), transparent); }
</style>

<style>
/* The logo waits, in place, for the mark that is flying to it. */
[data-launch-arriving] { visibility: hidden; }
</style>
