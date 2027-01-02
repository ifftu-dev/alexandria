import type { Clip } from './encode'
import type { SceneTiming } from './timing'

/**
 * Plays narration from `from` seconds on. Returns the moment, on the
 * context's clock, that stands for `from`, and a way to stop.
 */
export function playNarration(context: AudioContext, clips: readonly (readonly Clip[])[], timings: readonly Pick<SceneTiming, 'start' | 'cues'>[], from: number): { began: number, stop: () => void } {
  const began = context.currentTime + 0.08
  const sources: AudioBufferSourceNode[] = []
  clips.forEach((scene, i) => scene.forEach((clip, j) => {
    const cue = timings[i]?.cues[j]
    if (cue === undefined || !clip.samples.length) return
    const at = timings[i]!.start + cue - from
    const length = clip.samples.length / clip.sampleRate
    if (at + length <= 0) return
    const buffer = context.createBuffer(1, clip.samples.length, clip.sampleRate)
    buffer.copyToChannel(clip.samples, 0)
    const source = context.createBufferSource()
    source.buffer = buffer
    source.connect(context.destination)
    source.start(began + Math.max(0, at), Math.max(0, -at))
    sources.push(source)
  }))
  return { began, stop: () => sources.forEach(source => source.stop()) }
}

const RECORD_RATE = 24_000

/** Turns what the device's recorder wrote into mono speech. */
export async function decodeRecording(bytes: ArrayBuffer): Promise<Clip> {
  const decoded = await new OfflineAudioContext(1, 1, RECORD_RATE).decodeAudioData(bytes)
  const mixer = new OfflineAudioContext(1, Math.max(1, Math.ceil(decoded.duration * RECORD_RATE)), RECORD_RATE)
  const source = mixer.createBufferSource()
  source.buffer = decoded
  source.connect(mixer.destination)
  source.start()
  const mono = await mixer.startRendering()
  return { samples: mono.getChannelData(0).slice(), sampleRate: RECORD_RATE }
}
