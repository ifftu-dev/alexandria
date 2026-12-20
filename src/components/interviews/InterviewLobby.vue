<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'
import { useLobbyPreview, type LobbyMedia } from '@/composables/useLobbyPreview'
import { isMobilePlatform } from '@/composables/usePlatform'
import { useLocalApi } from '@/composables/useLocalApi'
import CallDevicePicker from '@/components/live/CallDevicePicker.vue'
import type { CallDeviceChoice } from '@/composables/useCallDevices'
import type { DeviceList } from '@/types'
import { AppButton, AppModal } from '@/components/ui'

const props = defineProps<{ devices: DeviceList | null; choice: CallDeviceChoice; refreshDevices: () => Promise<void>; busy?: boolean }>()
const media = defineModel<LobbyMedia>('media', { required: true })
const emit = defineEmits<{ deviceChange: [CallDeviceChoice]; audioOnly: [] }>()
const sheet = ref(false)
const { stream, level, error, pending, start, stop } = useLobbyPreview()
const { invoke } = useLocalApi()
const actionError = ref<'soundError' | 'settingsError' | null>(null)
const testing = ref(false)
let previewRequested = false
let request = 0
let refreshing: Promise<void> | null = null

function loadDevices() {
  if (!refreshing) refreshing = props.refreshDevices().finally(() => { refreshing = null })
  return refreshing
}
onMounted(() => {
  // Listing iOS audio routes activates AVAudioSession. Leave the phone
  // untouched until its owner opens the sheet or asks for a preview.
  if (!isMobilePlatform) void loadDevices().catch(() => undefined)
})
function openDevices() {
  sheet.value = true
  void loadDevices().catch(() => undefined)
}

async function preview() {
  if (props.busy) return
  const current = ++request
  previewRequested = true
  if (!props.devices) await loadDevices().catch(() => undefined)
  if (current !== request || props.busy) return
  void start(media.value, props.choice, props.devices)
}
function toggle(input: keyof LobbyMedia) {
  media.value = { ...media.value, [input]: !media.value[input] }
  if (previewRequested || media.value[input]) preview()
}
watch(() => [props.choice.camera, props.choice.mic], () => {
  if (previewRequested && !props.busy) preview()
})
function release() {
  request++
  previewRequested = false
  stop()
}
function audioOnly() {
  release()
  error.value = null
  media.value = { ...media.value, camera: false }
  emit('audioOnly')
}
async function testSound() {
  if (testing.value || props.busy) return
  testing.value = true
  actionError.value = null
  try { await invoke('tutoring_test_speaker', { speakerId: props.choice.speaker }) }
  catch { actionError.value = 'soundError' }
  finally { testing.value = false }
}
async function settings() {
  actionError.value = null
  try { await invoke('tutoring_open_media_settings', { camera: media.value.camera }) }
  catch { actionError.value = 'settingsError' }
}
onUnmounted(() => { request++ })
defineExpose({ stop: release })
</script>

<template>
  <div class="grid min-w-0 items-start gap-5 md:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
    <section data-testid="lobby-preview" class="min-w-0 space-y-3">
      <div class="relative grid aspect-[4/3] place-items-center overflow-hidden rounded-2xl bg-muted md:aspect-video">
        <video v-if="stream && media.camera" :srcObject="stream" muted autoplay playsinline class="absolute inset-0 h-full w-full object-contain" />
        <div v-if="error" role="alert" class="z-1 max-w-sm space-y-2 px-4 pb-12 text-center text-sm">
          <p>{{ $t('tutoring.lobby.' + error) }}</p>
          <div v-if="error === 'refused'" class="flex flex-wrap justify-center gap-2">
            <AppButton class="min-h-11" variant="outline" @click="settings">{{ $t('tutoring.lobby.settings') }}</AppButton>
            <AppButton class="min-h-11" variant="outline" @click="audioOnly">{{ $t('tutoring.lobby.audioOnly') }}</AppButton>
          </div>
          <AppButton class="min-h-11" variant="ghost" @click="preview">{{ $t('tutoring.lobby.preview') }}</AppButton>
        </div>
        <AppButton v-else-if="!stream" class="min-h-11" variant="outline" :loading="pending" :disabled="busy || (!media.camera && !media.microphone)" @click="preview">
          {{ $t('tutoring.lobby.preview') }}
        </AppButton>
        <div class="absolute inset-x-2 bottom-2 flex justify-center gap-2">
          <AppButton class="min-h-11" :variant="media.microphone ? 'primary' : 'secondary'" :disabled="busy" data-testid="lobby-mic" :aria-pressed="media.microphone"
            @click="toggle('microphone')">{{ $t(media.microphone ? 'tutoring.controls.muteMic' : 'tutoring.controls.unmuteMic') }}</AppButton>
          <AppButton class="min-h-11" :variant="media.camera ? 'primary' : 'secondary'" :disabled="busy" data-testid="lobby-camera" :aria-pressed="media.camera"
            @click="toggle('camera')">{{ $t(media.camera ? 'tutoring.controls.cameraOff' : 'tutoring.controls.cameraOn') }}</AppButton>
        </div>
      </div>
      <meter class="block h-3 w-full" data-testid="lobby-meter" :aria-label="$t('tutoring.lobby.meter')" :value="level" min="0" max="1" />
      <div class="hidden md:block">
        <CallDevicePicker :devices="devices" :disabled="busy" :model-value="choice" @update:model-value="emit('deviceChange', $event)" />
        <AppButton class="min-h-11" variant="ghost" :loading="testing" @click="testSound">{{ $t('tutoring.lobby.testSound') }}</AppButton>
        <p v-if="actionError" role="alert" class="text-sm">{{ $t('tutoring.lobby.' + actionError) }}</p>
      </div>
      <AppButton class="min-h-11 w-full md:hidden" variant="outline" @click="openDevices">{{ $t('tutoring.device.devices') }}</AppButton>
      <p v-if="actionError && !sheet" role="alert" class="text-sm md:hidden">{{ $t('tutoring.lobby.' + actionError) }}</p>
      <AppModal :open="sheet" phone-sheet :title="$t('tutoring.device.devices')" @close="sheet = false">
        <CallDevicePicker :devices="devices" :disabled="busy" :model-value="choice" @update:model-value="emit('deviceChange', $event)" />
        <AppButton class="min-h-11" variant="ghost" :loading="testing" @click="testSound">{{ $t('tutoring.lobby.testSound') }}</AppButton>
        <p v-if="actionError" role="alert" class="text-sm">{{ $t('tutoring.lobby.' + actionError) }}</p>
      </AppModal>
    </section>
    <section data-testid="lobby-details" class="card min-w-0 space-y-3 p-4 sm:p-5">
      <slot name="details" />
      <div class="lobby-action"><slot name="action" /></div>
      <slot name="privacy" />
    </section>
  </div>
</template>

<style scoped>
:deep(select) { min-height: 44px; }
@media (min-width: 768px) {
  :deep([data-testid="call-device-picker"]) { display: grid; grid-template-columns: repeat(3,minmax(0,1fr)); gap: .5rem; }
  :deep([data-testid="call-device-picker"] label) { margin: 0; min-width: 0; }
  /* A long agenda never pushes the join button out of view: it rides the
     bottom edge of the card while the details scroll past. */
  .lobby-action { position: sticky; bottom: 0; z-index: 1; padding-block: .75rem; background: var(--app-card); }
}
@media (max-width: 767px) {
  /* Phone: the details are a plain section at the page gutter, not a card. */
  [data-testid="lobby-details"] { border-width: 1px 0 0; border-radius: 0; background: transparent; box-shadow: none; padding: 1rem 0 0; }
  .lobby-action { position: fixed; inset-inline: 0; bottom: 0; z-index: 25; margin: 0; padding: .5rem 1rem max(.5rem, var(--sab, env(safe-area-inset-bottom))); background: var(--app-card); border-top: 1px solid var(--app-border); }
}
</style>
