/**
 * On-device video frame thumbnail sampler for scrubber hover previews.
 *
 * Uses a hidden offscreen `<video>` element + `<canvas>` against the already-
 * local `blob:` URL so previews work 100% offline with zero server round-trips.
 * Frames are quantized to ~24-40 slots across the video duration and cached per
 * `contentCid` so repeated hovers are instant.
 */

const MAX_CACHED_VIDEOS = 12
const THUMB_WIDTH = 168
const THUMB_HEIGHT = 94

interface VideoThumbEntry {
  url: string
  slots: Map<number, string>
  video: HTMLVideoElement | null
  canvas: HTMLCanvasElement | null
  ctx: CanvasRenderingContext2D | null
  busy: boolean
  queuedSlot: number | null
  listeners: Map<number, Set<(dataUrl: string | null) => void>>
}

const cache = new Map<string, VideoThumbEntry>()

function evictOldest() {
  while (cache.size > MAX_CACHED_VIDEOS) {
    const oldestKey = cache.keys().next().value
    if (!oldestKey) break
    const entry = cache.get(oldestKey)
    if (entry?.video) {
      entry.video.src = ''
      entry.video.load()
    }
    cache.delete(oldestKey)
  }
}

export function slotCountForDuration(duration: number): number {
  if (!Number.isFinite(duration) || duration <= 0) return 1
  if (duration <= 60) return Math.max(6, Math.min(30, Math.round(duration / 2)))
  if (duration <= 600) return 40
  return 60
}

export function slotForTime(time: number, duration: number): number {
  if (!Number.isFinite(duration) || duration <= 0) return 0
  const count = slotCountForDuration(duration)
  const ratio = Math.max(0, Math.min(0.9999, time / duration))
  return Math.floor(ratio * count)
}

export function timeForSlot(slot: number, duration: number): number {
  if (!Number.isFinite(duration) || duration <= 0) return 0
  const count = slotCountForDuration(duration)
  return Math.min(duration - 0.1, Math.max(0, ((slot + 0.5) / count) * duration))
}

function getOrCreateEntry(key: string, videoUrl: string): VideoThumbEntry {
  const existing = cache.get(key)
  if (existing && existing.url === videoUrl) return existing
  if (existing?.video) {
    existing.video.src = ''
    existing.video.load()
  }
  const entry: VideoThumbEntry = {
    url: videoUrl,
    slots: new Map(),
    video: null,
    canvas: null,
    ctx: null,
    busy: false,
    queuedSlot: null,
    listeners: new Map(),
  }
  cache.set(key, entry)
  evictOldest()
  return entry
}

function ensureOffscreenVideo(entry: VideoThumbEntry): Promise<HTMLVideoElement | null> {
  if (typeof document === 'undefined') return Promise.resolve(null)
  if (entry.video && entry.video.readyState >= 1) return Promise.resolve(entry.video)

  return new Promise((resolve) => {
    const v = entry.video ?? document.createElement('video')
    v.muted = true
    v.playsInline = true
    v.preload = 'auto'
    v.crossOrigin = 'anonymous'
    entry.video = v

    const finish = (ok: boolean) => {
      v.removeEventListener('loadedmetadata', onMeta)
      v.removeEventListener('error', onErr)
      resolve(ok ? v : null)
    }
    const onMeta = () => finish(true)
    const onErr = () => finish(false)

    v.addEventListener('loadedmetadata', onMeta, { once: true })
    v.addEventListener('error', onErr, { once: true })
    if (v.src !== entry.url) {
      v.src = entry.url
      v.load()
    } else if (v.readyState >= 1) {
      finish(true)
    }
  })
}

async function pumpQueue(entry: VideoThumbEntry, duration: number) {
  if (entry.busy) return
  entry.busy = true
  try {
    const v = await ensureOffscreenVideo(entry)
    if (!v || !Number.isFinite(v.duration) || v.duration <= 0) {
      for (const [, cbs] of entry.listeners) {
        for (const cb of cbs) cb(null)
      }
      entry.listeners.clear()
      return
    }
    if (!entry.canvas) {
      entry.canvas = document.createElement('canvas')
      entry.canvas.width = THUMB_WIDTH
      entry.canvas.height = THUMB_HEIGHT
      entry.ctx = entry.canvas.getContext('2d')
    }
    const ctx = entry.ctx
    if (!ctx) return

    while (entry.queuedSlot !== null) {
      const slot = entry.queuedSlot
      entry.queuedSlot = null
      if (entry.slots.has(slot)) {
        const cached = entry.slots.get(slot) ?? null
        const cbs = entry.listeners.get(slot)
        if (cbs) {
          for (const cb of cbs) cb(cached)
          entry.listeners.delete(slot)
        }
        continue
      }

      const targetTime = timeForSlot(slot, duration || v.duration)
      const dataUrl = await captureAt(v, entry.canvas, ctx, targetTime)
      if (dataUrl) entry.slots.set(slot, dataUrl)
      const cbs = entry.listeners.get(slot)
      if (cbs) {
        for (const cb of cbs) cb(dataUrl)
        entry.listeners.delete(slot)
      }
    }
  } finally {
    entry.busy = false
  }
}

function captureAt(
  video: HTMLVideoElement,
  canvas: HTMLCanvasElement,
  ctx: CanvasRenderingContext2D,
  time: number,
): Promise<string | null> {
  return new Promise((resolve) => {
    let settled = false
    const timer = window.setTimeout(() => {
      if (settled) return
      settled = true
      video.removeEventListener('seeked', onSeeked)
      resolve(null)
    }, 1500)

    const onSeeked = () => {
      if (settled) return
      settled = true
      window.clearTimeout(timer)
      try {
        ctx.fillStyle = '#000'
        ctx.fillRect(0, 0, canvas.width, canvas.height)
        const vw = video.videoWidth || canvas.width
        const vh = video.videoHeight || canvas.height
        const scale = Math.min(canvas.width / vw, canvas.height / vh)
        const dw = vw * scale
        const dh = vh * scale
        const dx = (canvas.width - dw) / 2
        const dy = (canvas.height - dh) / 2
        ctx.drawImage(video, dx, dy, dw, dh)
        resolve(canvas.toDataURL('image/jpeg', 0.65))
      } catch {
        resolve(null)
      }
    }

    video.addEventListener('seeked', onSeeked, { once: true })
    try {
      video.currentTime = time
    } catch {
      window.clearTimeout(timer)
      video.removeEventListener('seeked', onSeeked)
      resolve(null)
    }
  })
}

/**
 * Request a hover preview thumbnail for `time` (seconds) in a local video.
 * Returns immediately from cache when available, or resolves asynchronously
 * once the offscreen `<video>` decodes the frame.
 */
export function requestVideoThumbnail(
  cacheKey: string,
  videoUrl: string,
  time: number,
  duration: number,
): Promise<string | null> {
  if (!cacheKey || !videoUrl || !Number.isFinite(duration) || duration <= 0) {
    return Promise.resolve(null)
  }
  const entry = getOrCreateEntry(cacheKey, videoUrl)
  const slot = slotForTime(time, duration)
  const cached = entry.slots.get(slot)
  if (cached) return Promise.resolve(cached)

  return new Promise((resolve) => {
    let set = entry.listeners.get(slot)
    if (!set) {
      set = new Set()
      entry.listeners.set(slot, set)
    }
    set.add(resolve)
    entry.queuedSlot = slot
    void pumpQueue(entry, duration)
  })
}

/** Synchronously return a cached thumbnail (or nearest already-decoded slot). */
export function getCachedVideoThumbnail(
  cacheKey: string,
  videoUrl: string,
  time: number,
  duration: number,
): string | null {
  const entry = cache.get(cacheKey)
  if (!entry || entry.url !== videoUrl || duration <= 0) return null
  const slot = slotForTime(time, duration)
  const exact = entry.slots.get(slot)
  if (exact) return exact
  // Check adjacent slots for instant smooth scrubbing while decoding
  for (let d = 1; d <= 2; d++) {
    if (entry.slots.has(slot - d)) return entry.slots.get(slot - d) ?? null
    if (entry.slots.has(slot + d)) return entry.slots.get(slot + d) ?? null
  }
  return null
}

export function disposeVideoThumbnails(cacheKey: string) {
  const entry = cache.get(cacheKey)
  if (!entry) return
  if (entry.video) {
    entry.video.src = ''
    entry.video.load()
  }
  cache.delete(cacheKey)
}
