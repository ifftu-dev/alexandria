import { AudioBufferSource, BufferTarget, CanvasSource, Mp4OutputFormat, Output, canEncodeAudio, canEncodeVideo } from 'mediabunny'
import type { VideoPlan } from './model'
import { drawAt } from './draw'
import { END_CARD_SECONDS, drawEndCard, drawNotice, type CreditText } from './endcard'
import { HEIGHT, WIDTH } from './stage'
import type { SceneTiming } from './timing'

const FPS = 30
const SAMPLE_RATE = 48_000
const VIDEO = { codec: 'avc' as const, bitrate: 2_400_000 }
const SOUND = { codec: 'aac' as const, bitrate: 96_000 }

/** Mono speech, as the voice or the recorder gave it. */
export interface Clip { samples: Float32Array<ArrayBuffer>, sampleRate: number }

export interface ExportRequest {
  plan: VideoPlan
  timings: readonly SceneTiming[]
  /** One clip for each sentence of each scene. */
  clips: readonly (readonly Clip[])[]
  credit: CreditText
  progress?: (share: number) => void
  signal?: AbortSignal
}

export interface ExportedVideo { bytes: Uint8Array<ArrayBuffer>, duration: number }

export const clipSeconds = (clip: Clip) => clip.samples.length / clip.sampleRate

/** Whether this computer's own encoders can write the video. */
export async function canMakeVideo(): Promise<boolean> {
  const [picture, sound] = await Promise.all([
    canEncodeVideo(VIDEO.codec, { width: WIDTH, height: HEIGHT, bitrate: VIDEO.bitrate }),
    canEncodeAudio(SOUND.codec, { numberOfChannels: 1, sampleRate: SAMPLE_RATE, bitrate: SOUND.bitrate }),
  ])
  return picture && sound
}

export function videoSeconds(timings: readonly SceneTiming[]): number {
  const last = timings[timings.length - 1]
  return (last ? last.start + last.duration : 0) + END_CARD_SECONDS
}

/** Draws any moment of the finished video, credits included. */
export function drawVideo(c: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D, plan: VideoPlan, timings: readonly SceneTiming[], credit: CreditText, time: number): void {
  const end = videoSeconds(timings) - END_CARD_SECONDS
  if (time >= end) return drawEndCard(c, plan.palette, plan.language, credit, time - end)
  drawAt(c, plan, timings, time)
  drawNotice(c, plan.palette, plan.language, credit.notice, time)
}

/** Places every clip on one track. */
export async function mixNarration(clips: readonly (readonly Clip[])[], timings: readonly SceneTiming[]): Promise<AudioBuffer> {
  const context = new OfflineAudioContext(1, Math.ceil(videoSeconds(timings) * SAMPLE_RATE), SAMPLE_RATE)
  clips.forEach((scene, i) => scene.forEach((clip, j) => {
    const timing = timings[i]
    const cue = timing?.cues[j]
    if (!timing || cue === undefined || !clip.samples.length) return
    const buffer = context.createBuffer(1, clip.samples.length, clip.sampleRate)
    buffer.copyToChannel(clip.samples, 0)
    const source = context.createBufferSource()
    source.buffer = buffer
    source.connect(context.destination)
    source.start(timing.start + cue)
  }))
  return context.startRendering()
}

export async function exportVideo(request: ExportRequest): Promise<ExportedVideo> {
  const { plan, timings, credit, signal } = request
  const canvas = new OffscreenCanvas(WIDTH, HEIGHT)
  const c = canvas.getContext('2d', { alpha: false })
  if (!c) throw new Error('no drawing surface')
  const sound = await mixNarration(request.clips, timings)
  const target = new BufferTarget()
  const output = new Output({ format: new Mp4OutputFormat({ fastStart: 'in-memory' }), target })
  const picture = new CanvasSource(canvas, { ...VIDEO, keyFrameInterval: 2 })
  const voice = new AudioBufferSource(SOUND)
  output.addVideoTrack(picture, { frameRate: FPS })
  output.addAudioTrack(voice)
  output.setMetadataTags({ title: plan.title, comment: [credit.notice, ...credit.lines.map(l => `${l.label}: ${l.value}`)].filter(Boolean).join('\n') })
  try {
    await output.start()
    await voice.add(sound)
    const frames = Math.round(videoSeconds(timings) * FPS)
    for (let i = 0; i < frames; i++) {
      signal?.throwIfAborted()
      drawVideo(c, plan, timings, credit, i / FPS)
      await picture.add(i / FPS, 1 / FPS)
      if (i % FPS === 0) {
        request.progress?.(i / frames)
        // Let the window answer clicks while it works.
        await new Promise(resolve => setTimeout(resolve))
      }
    }
    await output.finalize()
  }
  catch (error) {
    await output.cancel()
    throw error
  }
  if (!target.buffer) throw new Error('the encoder returned nothing')
  request.progress?.(1)
  return { bytes: new Uint8Array(target.buffer), duration: videoSeconds(timings) }
}
