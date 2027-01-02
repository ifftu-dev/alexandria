// Studio's voice pack: who can speak, and getting or removing the download.
// The pack is the device's, so every place that shows it shares this state.
import { readonly, ref } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { useLocalApi } from './useLocalApi'

export interface StudioSpeaker { id: string, name: string, language: string, region: string }
export interface StudioVoiceStatus {
  offered: boolean
  state: 'absent' | 'downloading' | 'ready' | 'damaged' | 'wrong_revision'
  size_bytes: number
  model: string
  speakers: StudioSpeaker[]
}

const status = ref<StudioVoiceStatus | null>(null)
const received = ref(0)
/** The connection may cost money, so the instructor has to say yes. */
const askMetered = ref(false)
const error = ref('')

export function useStudioVoice() {
  const { invoke } = useLocalApi()
  async function refresh() {
    status.value = await invoke<StudioVoiceStatus>('studio_voice_status')
  }
  async function install(allowMetered = false) {
    if (!status.value || status.value.state === 'downloading') return
    error.value = ''; askMetered.value = false; received.value = 0
    status.value = { ...status.value, state: 'downloading' }
    let stop: (() => void) | undefined
    try {
      stop = await listen<number>('studio-voice-progress', event => { received.value = event.payload })
      const outcome = await invoke<string>('studio_voice_install', { allowMetered })
      askMetered.value = outcome === 'needs_consent' || outcome === 'unknown_cost'
    }
    catch (e) { error.value = String(e) }
    finally {
      stop?.()
      await refresh()
    }
  }
  const cancel = () => invoke<null>('studio_voice_cancel')
  async function remove() {
    await invoke<null>('studio_voice_remove')
    await refresh()
  }
  return { status: readonly(status), received: readonly(received), askMetered: readonly(askMetered), error: readonly(error), refresh, install, cancel, remove }
}
