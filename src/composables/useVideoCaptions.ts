// Captions of one video: which language shows, the cue on screen, and the
// transcript. The player draws cues itself, so they follow the app's text size.
// The browser draws them only where the app cannot, in the phone's own
// fullscreen player.

import { computed, ref, watch, type Ref } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { useSetting } from '@/composables/useSettings'
import type { CaptionCue, CaptionTrack } from '@/types'

/** The track for `wanted`, or the closest there is: same language, then the first. */
export function pickTrack(tracks: CaptionTrack[], wanted: string[]): CaptionTrack | null {
  const base = (lang: string) => lang.split('-')[0]
  for (const lang of wanted) {
    const found = tracks.find(track => track.lang === lang) ?? tracks.find(track => base(track.lang) === base(lang))
    if (found) return found
  }
  return tracks[0] ?? null
}

/** The cue showing at `ms`. Of cues that overlap, the one that began last. */
export function cueAt(cues: CaptionCue[], ms: number): number {
  let low = 0
  let high = cues.length
  while (low < high) {
    const middle = (low + high) >> 1
    if (cues[middle]!.start_ms <= ms) low = middle + 1
    else high = middle
  }
  for (let index = low - 1; index >= 0 && index >= low - 4; index--) {
    if (cues[index]!.end_ms > ms) return index
  }
  return -1
}

/** A language's name in the reader's own language. */
export function languageName(lang: string, locale: string): string {
  try {
    return new Intl.DisplayNames([locale], { type: 'language' }).of(lang) ?? lang
  } catch {
    return lang
  }
}

export function useVideoCaptions(
  video: Ref<HTMLVideoElement | null>,
  tracks: () => CaptionTrack[],
  appLocale: () => string,
) {
  const { invoke } = useLocalApi()
  const shown = useSetting<boolean>('video.captions')
  const language = useSetting<string>('video.caption_language')

  const on = ref(shown.ref.value ?? false)
  watch(shown.ref, (value) => { if (value !== null) on.value = value })
  const chosen = ref(language.ref.value ?? '')
  watch(language.ref, (value) => { if (value !== null) chosen.value = value })

  const track = computed(() => pickTrack(tracks(), [chosen.value, appLocale()].filter(Boolean)))
  const cues = ref<CaptionCue[]>([])
  const now = ref(0)
  const activeIndex = computed(() => cueAt(cues.value, now.value))
  const activeText = computed(() => on.value ? cues.value[activeIndex.value]?.text ?? '' : '')

  watch(() => track.value?.cid, async (cid) => {
    cues.value = []
    if (!cid) return
    try {
      const read = await invoke<CaptionCue[]>('read_video_captions', { cid })
      if (track.value?.cid === cid) cues.value = read
    } catch {
      // The video plays without them, and the button stays hidden.
    }
  }, { immediate: true })

  // `timeupdate` comes four times a second, too late for a short caption. The
  // browser's own track says exactly when a cue begins and ends.
  let native: TextTrack | null = null
  let nativeFullscreen = false
  const tick = () => { now.value = Math.round((video.value?.currentTime ?? 0) * 1000) }
  const showNative = () => { if (native) native.mode = nativeFullscreen && on.value ? 'showing' : 'hidden' }
  const enter = () => { nativeFullscreen = true; showNative() }
  const leave = () => { nativeFullscreen = false; showNative() }

  watch([video, cues], ([element, list], _previous, onCleanup) => {
    if (!element || !list.length || !track.value) return
    const mine = element.addTextTrack?.('subtitles', track.value.lang, track.value.lang)
    native = mine ?? null
    for (const cue of list) mine?.addCue(new VTTCue(cue.start_ms / 1000, cue.end_ms / 1000, cue.text))
    showNative()
    mine?.addEventListener('cuechange', tick)
    for (const event of ['timeupdate', 'seeked']) element.addEventListener(event, tick)
    element.addEventListener('webkitbeginfullscreen', enter)
    element.addEventListener('webkitendfullscreen', leave)
    tick()
    onCleanup(() => {
      // A track cannot be taken off a video, so the old one is emptied.
      mine?.removeEventListener('cuechange', tick)
      while (mine?.cues?.length) mine.removeCue(mine.cues[0]!)
      if (mine) mine.mode = 'disabled'
      for (const event of ['timeupdate', 'seeked']) element.removeEventListener(event, tick)
      element.removeEventListener('webkitbeginfullscreen', enter)
      element.removeEventListener('webkitendfullscreen', leave)
    })
  }, { flush: 'post' })
  watch(on, showNative)

  function toggle() {
    on.value = !on.value
    void shown.set(on.value)
  }

  function choose(lang: string) {
    chosen.value = lang
    void language.set(lang)
    if (!on.value) toggle()
  }

  return { on, track, cues, activeIndex, activeText, toggle, choose }
}
