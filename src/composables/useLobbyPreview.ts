// The preview belongs to one open lobby. A superseded permission prompt may
// resolve after Join or navigation; dispose that stream before attaching it.
import { onUnmounted, ref, shallowRef } from 'vue'
import type { DeviceList } from '@/types'
import type { CallDeviceChoice } from './useCallDevices'

export interface LobbyMedia { camera: boolean; microphone: boolean }
type PreviewError = 'refused' | 'missing' | 'busy' | 'failed'

export function useLobbyPreview() {
  const stream = shallowRef<MediaStream | null>(null)
  const level = ref(0)
  const error = ref<PreviewError | null>(null)
  const pending = ref(false)
  let generation = 0
  let context: AudioContext | null = null
  let frame = 0

  function stop() {
    generation++
    pending.value = false
    cancelAnimationFrame(frame)
    if (context) void context.close().catch(() => undefined)
    context = null
    level.value = 0
    stream.value?.getTracks().forEach(track => track.stop())
    stream.value = null
  }

  function meter(source: MediaStream) {
    context = new AudioContext()
    const analyser = context.createAnalyser()
    analyser.fftSize = 512
    context.createMediaStreamSource(source).connect(analyser)
    void context.resume().catch(() => undefined)
    const samples = new Uint8Array(analyser.fftSize)
    function measure() {
      analyser.getByteTimeDomainData(samples)
      let peak = 0
      for (const sample of samples) peak = Math.max(peak, Math.abs(sample - 128) / 128)
      level.value = peak
      frame = requestAnimationFrame(measure)
    }
    measure()
  }

  async function start(media: LobbyMedia, choice: CallDeviceChoice, devices: DeviceList | null) {
    stop()
    error.value = null
    if (!media.camera && !media.microphone) return
    const token = generation
    pending.value = true
    let opened: MediaStream | undefined
    try {
      if (!navigator.mediaDevices?.getUserMedia) throw new DOMException('', 'NotFoundError')
      const cameraName = devices?.cameras.find(c => c.index === choice.camera)?.name
      const micName = devices?.audio_inputs.find(d => d.id === choice.mic)?.name
      const constraints: MediaStreamConstraints = {
        video: media.camera && { facingMode: { ideal: 'user' } },
        audio: media.microphone,
      }
      const selected = [
        { kind: 'video', enabled: media.camera, name: choice.camera === 'front' ? null : cameraName },
        { kind: 'audio', enabled: media.microphone, name: micName },
      ] as const
      const inputs = selected.filter(input => input.enabled && input.name)
      const available = inputs.length ? await navigator.mediaDevices.enumerateDevices() : []
      if (token !== generation) return
      for (const { kind, name } of inputs) {
        const device = available.find(d => d.kind === kind + 'input' && d.label === name)
        if (device) constraints[kind] = { deviceId: { exact: device.deviceId } }
      }
      opened = await navigator.mediaDevices.getUserMedia(constraints)
      if (token !== generation) return
      // A first-time permission grant reveals labels that the webview
      // withheld. Reconcile those inputs before displaying the preview.
      const mismatches = inputs.filter(({ kind, name }) =>
        opened?.getTracks().find(track => track.kind === kind)?.label !== name,
      )
      if (mismatches.length) {
        const labeled = await navigator.mediaDevices.enumerateDevices()
        for (const { kind, name } of mismatches) {
          const device = labeled.find(d => d.kind === kind + 'input' && d.label === name)
          if (!device) throw new DOMException('', 'NotFoundError')
          constraints[kind] = { deviceId: { exact: device.deviceId } }
        }
        opened.getTracks().forEach(track => track.stop())
        if (token !== generation) return
        opened = await navigator.mediaDevices.getUserMedia(constraints)
      }
      if (token !== generation) return
      if (opened.getAudioTracks().length) meter(opened)
      stream.value = opened
      opened = undefined
    } catch (cause) {
      if (token !== generation) return
      stop()
      const name = cause instanceof Error ? cause.name : ''
      error.value = name === 'NotAllowedError' || name === 'SecurityError' ? 'refused'
        : name === 'NotFoundError' || name === 'OverconstrainedError' ? 'missing'
        : name === 'NotReadableError' || name === 'AbortError' ? 'busy' : 'failed'
    } finally {
      opened?.getTracks().forEach(track => track.stop())
      if (token === generation) pending.value = false
    }
  }

  onUnmounted(stop)
  return { stream, level, error, pending, start, stop }
}
