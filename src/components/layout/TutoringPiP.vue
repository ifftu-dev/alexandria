<script setup lang="ts">
import { computed, onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { usePlatform } from '@/composables/usePlatform'
import { useTutoringRoom } from '@/composables/useTutoringRoom'
import { useInterviewCheck } from '@/composables/useInterviewCheck'
import { useCandidateChoices } from '@/composables/useCandidateChoices'
import { useSentinel } from '@/composables/useSentinel'
import { callHome, callScreen, callWording, type CallRecord } from '@/utils/callKinds'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const { isMobilePlatform } = usePlatform()
const {
  sessionStatus,
  videoFrames,
  micLevel,
  outputLevel,
  refreshStatus,
  setupEventListeners,
  startPolling,
  stopPolling,
  toggleAudio,
  leaveRoom,
  sessions,
} = useTutoringRoom()
const interviewCheck = useInterviewCheck()
const candidateChoices = useCandidateChoices()
const sentinel = useSentinel()

// The call's own record says what it is for, and so where it lives.
const callRecord = computed(() => sessions.value.find(s => s.id === sessionId.value) ?? null)

onMounted(async () => {
  await setupEventListeners()
  await refreshStatus()
  startPolling(2000)
})

onUnmounted(() => {
  stopPolling()
})

const isVisible = computed(() => {
  return Boolean(sessionStatus.value)
    && route.name !== 'tutoring-session'
    && route.name !== 'interview-session'
    && route.name !== 'panel-session'
    && route.name !== 'interview-call'
})

// Its words come from what the call is for: an interview is never tutoring.
const wording = computed(() => callWording(callRecord.value?.kind))
const sessionTitle = computed(() => sessionStatus.value?.session_title || t(wording.value.title))
const sessionId = computed(() => sessionStatus.value?.session_id ?? '')
const audioEnabled = computed(() => sessionStatus.value?.audio_enabled ?? false)
const peerCount = computed(() => sessionStatus.value?.peers.length ?? 0)
const connectedPeerCount = computed(() => {
  return sessionStatus.value?.peers.filter(peer => peer.connected).length ?? 0
})

const previewSrc = computed(() => {
  const session = sessionStatus.value
  if (!session) return null
  for (const peer of session.peers) {
    const frame = videoFrames.value[peer.node_id]
    if (frame) return frame
  }
  return videoFrames.value.self ?? null
})

async function openSession() {
  if (!sessionId.value) return
  await router.push(callScreen(callRecord.value ?? { id: sessionId.value }))
}

async function handleToggleAudio() {
  try {
    await toggleAudio(!audioEnabled.value)
  } catch {
    // Error is surfaced through the shared tutoring state.
  }
}

/**
 * Leave this call, the way its kind leaves: never ends it for anyone else.
 * The candidate's integrity check is finished and its result sent; any
 * other local Sentinel run stops. A panelist or classroom member can come
 * back while the call goes on.
 */
async function handleLeave() {
  const call: CallRecord = callRecord.value ?? { id: sessionId.value }
  const onCallScreen = route.path === callScreen(call) || route.path.startsWith('/tutoring')
  try {
    await leaveRoom()
    const next = await interviewCheck.finish()
    if (sentinel.isActive.value) await sentinel.stop()
    if (call.kind === 'interview_candidate') {
      candidateChoices.clear()
      await router.push({ path: callScreen(call), query: { ...(next ? router.resolve(next).query : {}), left: '1' } })
    } else if (next) await router.push(next)
    else if (onCallScreen) await router.push(callHome(call))
  } catch {
    // Error is surfaced through the shared tutoring state.
  }
}
</script>

<template>
  <div
    v-if="isVisible"
    class="fixed z-50"
    data-testid="mini-call"
    :class="isMobilePlatform ? 'bottom-24 end-3 start-3' : 'bottom-6 end-6 w-[21rem]'"
  >
    <div class="overflow-hidden rounded-2xl border border-border/80 bg-card/96 shadow-2xl backdrop-blur-md">
      <button
        class="relative block w-full overflow-hidden text-start"
        :class="isMobilePlatform ? 'aspect-[16/7]' : 'aspect-[16/9]'"
        @click="openSession"
      >
        <img
          v-if="previewSrc"
          :src="previewSrc"
          class="absolute inset-0 h-full w-full object-cover"
          :alt="$t(wording.preview)"
        />
        <div v-else class="pip-backdrop absolute inset-0" />
        <div class="absolute inset-0 bg-gradient-to-t from-black/75 via-black/20 to-transparent" />
        <div class="absolute start-3 top-3 flex items-center gap-2 rounded-full bg-black/60 px-2.5 py-1 text-xs font-semibold uppercase tracking-[0.12em] text-white backdrop-blur-sm">
          <span class="relative flex h-2 w-2">
            <span class="absolute inline-flex h-full w-full animate-ping rounded-full bg-success opacity-80" />
            <span class="relative inline-flex h-2 w-2 rounded-full bg-success" />
          </span>
          <span>{{ $t('tutoring.pip.live') }}</span>
        </div>
        <div class="absolute inset-x-0 bottom-0 p-3">
          <div class="flex items-end justify-between gap-3">
            <div class="min-w-0">
              <p class="truncate text-sm font-semibold text-white">{{ sessionTitle }}</p>
              <p class="mt-0.5 text-xs text-white/75">
                {{ $t('tutoring.pip.connected', { connected: connectedPeerCount, total: peerCount }) }}
              </p>
            </div>
            <div class="flex items-center gap-2 rounded-full bg-black/55 px-2.5 py-1 text-xs font-medium text-white backdrop-blur-sm">
              <span>{{ audioEnabled ? $t('tutoring.pip.micOn') : $t('tutoring.pip.micOff') }}</span>
              <span class="h-1.5 w-1.5 rounded-full" :class="outputLevel > 0.04 ? 'bg-primary' : micLevel > 0.04 ? 'bg-success' : 'bg-white/30'" />
            </div>
          </div>
        </div>
      </button>

      <div class="flex items-center justify-between gap-2 border-t border-border/70 px-3 py-2.5">
        <button
          class="inline-flex items-center justify-center gap-2 rounded-lg px-2.5 py-1.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-muted hover:text-foreground max-md:min-h-11 max-md:min-w-11"
          @click="handleToggleAudio"
        >
          <svg aria-hidden="true" class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z" />
          </svg>
          <span>{{ audioEnabled ? $t('tutoring.controls.mute') : $t('tutoring.controls.unmute') }}</span>
        </button>

        <div class="flex items-center gap-2">
          <button
            class="inline-flex items-center justify-center gap-2 rounded-lg border border-border px-2.5 py-1.5 text-xs font-medium text-foreground transition-colors hover:bg-muted max-md:min-h-11 max-md:min-w-11"
            @click="openSession"
          >
            <span>{{ $t('tutoring.controls.open') }}</span>
          </button>
          <button
            class="inline-flex items-center justify-center gap-2 rounded-lg bg-destructive px-2.5 py-1.5 text-xs font-medium text-error-foreground transition-colors hover:bg-destructive/90 max-md:min-h-11 max-md:min-w-11"
            @click="handleLeave"
          >
            <span>{{ $t('tutoring.controls.leave') }}</span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.pip-backdrop {
  background:
    radial-gradient(circle at top, color-mix(in srgb, var(--app-success) 22%, transparent), transparent 48%),
    linear-gradient(135deg, var(--app-card), var(--app-muted));
}
</style>
