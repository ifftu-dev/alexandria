<script setup lang="ts">
import type { CallControl } from '@/utils/callKinds'

interface Props {
  compact?: boolean
  actions?: CallControl[]
  captionsOn?: boolean
  canCaption?: boolean
  unreadChat?: number
  audioEnabled: boolean
  videoEnabled: boolean
  screenSharing?: boolean
  micLevel?: number
  incomingLevel?: number
  canShareScreen?: boolean
  endLabel?: string
  /** A change is still being applied; the toggles wait for it. */
  busy?: boolean
}

withDefaults(defineProps<Props>(), {
  actions: () => ['microphone', 'camera', 'share', 'leave'],
  screenSharing: false,
  micLevel: 0,
  incomingLevel: 0,
  canShareScreen: true,
  endLabel: '',
  busy: false,
})

const emit = defineEmits<{
  toggleAudio: []
  toggleVideo: []
  toggleScreenShare: []
  captions: []
  panel: [panel: 'chat' | 'guide' | 'agenda']
  end: []
}>()
</script>

<template>
  <div :class="{ compact }" class="flex flex-wrap items-center justify-center gap-1 border-t border-border bg-card/95 px-1 py-2 backdrop-blur-sm" data-testid="call-controls">
    <button
      class="relative grid h-11 w-11 place-items-center rounded-full border pressable disabled:cursor-wait disabled:opacity-60"
      :class="audioEnabled ? 'border-border bg-muted text-foreground hover:bg-border/70' : 'border-destructive/40 bg-destructive/10 text-destructive hover:bg-destructive/20'"
      :title="$t(audioEnabled ? 'tutoring.controls.muteMic' : 'tutoring.controls.unmuteMic')"
      :disabled="busy"
      @click="emit('toggleAudio')"
    >
      <span class="sr-only">{{ $t(audioEnabled ? 'tutoring.controls.muteMic' : 'tutoring.controls.unmuteMic') }}</span>
      <svg aria-hidden="true" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
        <path stroke-linecap="round" stroke-linejoin="round" d="M12 18.75a6 6 0 006-6v-1.5m-12 1.5a6 6 0 006 6m6 0v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z" />
        <path v-if="!audioEnabled" stroke-linecap="round" d="M4 4l16 16" />
      </svg>
      <span
        v-if="audioEnabled && micLevel > 0.02"
        class="pointer-events-none absolute inset-0 rounded-full border-2 border-success transition-transform"
        :style="{ transform: `scale(${1 + Math.min(micLevel, 1) * 0.12})`, opacity: `${0.35 + micLevel * 0.65}` }"
      />
    </button>

    <button
      class="relative grid h-11 w-11 place-items-center rounded-full border pressable disabled:cursor-wait disabled:opacity-60"
      :class="videoEnabled ? 'border-border bg-muted text-foreground hover:bg-border/70' : 'border-destructive/40 bg-destructive/10 text-destructive hover:bg-destructive/20'"
      :title="$t(videoEnabled ? 'interviews.shell.cameraOff' : 'interviews.shell.cameraOn')"
      :disabled="busy"
      @click="emit('toggleVideo')"
    >
      <span class="sr-only">{{ $t(videoEnabled ? 'interviews.shell.cameraOff' : 'interviews.shell.cameraOn') }}</span>
      <svg aria-hidden="true" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
        <path stroke-linecap="round" stroke-linejoin="round" d="M15 10l4.55-2.28A1 1 0 0121 8.62v6.76a1 1 0 01-1.45.9L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z" />
        <path v-if="!videoEnabled" stroke-linecap="round" d="M3 3l18 18" />
      </svg>
    </button>

    <button
      v-if="actions.includes('share') && canShareScreen"
      class="relative grid h-11 w-11 place-items-center rounded-full border pressable disabled:cursor-wait disabled:opacity-60"
      :class="screenSharing ? 'border-primary bg-primary/10 text-primary-text' : 'border-border bg-muted text-foreground hover:bg-border/70'"
      :title="$t(screenSharing ? 'interviews.shell.stopShare' : 'tutoring.controls.share')"
      :disabled="busy"
      @click="emit('toggleScreenShare')"
    >
      <span class="sr-only">{{ $t(screenSharing ? 'interviews.shell.stopShare' : 'tutoring.controls.share') }}</span>
      <svg aria-hidden="true" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
        <path stroke-linecap="round" stroke-linejoin="round" d="M9 17.25v1a3 3 0 01-.88 2.13L7.5 21h9l-.62-.62A3 3 0 0115 18.25v-1m6-12V15a2.25 2.25 0 01-2.25 2.25H5.25A2.25 2.25 0 013 15V5.25A2.25 2.25 0 015.25 3h13.5A2.25 2.25 0 0121 5.25z" />
      </svg>
    </button>

    <div v-if="!compact && incomingLevel > 0.02" class="flex h-10 items-center gap-1.5 rounded-full border border-border bg-muted px-3" :title="$t('interviews.live.incomingLevel')">
      <svg aria-hidden="true" class="h-4 w-4 text-primary" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
        <path stroke-linecap="round" stroke-linejoin="round" d="M19.1 5.64a9 9 0 010 12.72M16.46 8.3a5.25 5.25 0 010 7.4M6.75 8.25l4.72-4.72a.75.75 0 011.28.53v15.88a.75.75 0 01-1.28.53l-4.72-4.72H4.5a2 2 0 01-1.93-1.35A9 9 0 012.25 12c0-.83.11-1.63.32-2.4A2 2 0 014.5 8.25h2.25z" />
      </svg>
      <div class="h-1.5 w-12 overflow-hidden rounded-full bg-border">
        <div class="h-full rounded-full bg-primary transition-[width]" :style="{ width: `${Math.min(incomingLevel, 1) * 100}%` }" />
      </div>
    </div>

    <template v-for="action in actions" :key="action">
      <button v-if="action === 'captions'" class="call-action" :aria-pressed="captionsOn" :disabled="!canCaption"
        @click="emit('captions')">{{ $t('tutoring.captions.button') }}</button>
      <button v-else-if="action === 'guide' || action === 'chat' || action === 'agenda'" class="call-action" @click="emit('panel', action)">
        {{ $t('interviews.shell.panel.' + action) }}<span v-if="action === 'chat' && unreadChat"> ({{ unreadChat }})</span>
      </button>
      <button v-else-if="action === 'end' || action === 'leave'" class="btn btn-danger min-h-11 rounded-full px-3 text-xs"
        @click="emit('end')">{{ endLabel || $t('tutoring.controls.leave') }}</button>
    </template>
  </div>
</template>

<style scoped>
.call-action { min-width: 44px; min-height: 44px; padding-inline: .5rem; font-size: .75rem; border-radius: var(--radius-lg); }
.compact { flex-wrap: nowrap; }
.compact button { min-inline-size: 48px; min-block-size: 48px; }
.call-action:hover, .call-action[aria-pressed=true] { background: var(--app-muted); }
.call-action:disabled { opacity: .6; }
</style>
