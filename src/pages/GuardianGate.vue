<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useProfiles } from '@/composables/useProfiles'
import { useP2P } from '@/composables/useP2P'
import { useActivationTracking } from '@/composables/useGuardianActivation'
import ActivationTracker from '@/components/guardian/ActivationTracker.vue'
import Starfield from '@/components/auth/Starfield.vue'
import SkyMotto from '@/components/auth/SkyMotto.vue'

const router = useRouter()
const { refreshAccountStatus } = useAccountStatus()
const { activeProfile, lockProfile } = useProfiles()
// The gate uses the blank layout, so the app shell (which normally
// brings the P2P node online) never mounts here. Guardian invite
// generation + the link handshake both need the node running, so start
// it explicitly.
const { start: startP2P, startPolling } = useP2P()
const { childEntries, loaded, createInvite } = useActivationTracking()

const making = ref(false)
const makeFailed = ref(false)
const activated = ref(false)
/** How long the linked state shows before the learner is taken in. */
const LINKED_PAUSE_MS = 3000

const linked = computed(() => childEntries.value.find(e => e.step === 'linked') ?? null)
const shown = computed(() => (linked.value ? [linked.value] : childEntries.value))

let pollTimer: ReturnType<typeof setInterval> | null = null
let continueTimer: ReturnType<typeof setTimeout> | null = null

onMounted(() => {
  void ensureStillGated()
  pollTimer = setInterval(() => void ensureStillGated(), 5000)
})

onUnmounted(() => {
  if (pollTimer) clearInterval(pollTimer)
  if (continueTimer) clearTimeout(continueTimer)
})

// The device stays offline until the learner chooses to link: a live code or
// offer means they already did, so bring the network up for the handshake.
let pairing = false
async function startPairing() {
  if (pairing) return
  pairing = true
  startPolling(2000)
  try {
    await startP2P()
  } catch (error) {
    pairing = false
    throw error
  }
}
watch([loaded, () => childEntries.value.length], ([ready, count]) => {
  if (ready && count > 0) void startPairing().catch(() => {})
}, { immediate: true })

async function makeCode() {
  making.value = true
  makeFailed.value = false
  try {
    await startPairing()
    await createInvite()
  } catch {
    makeFailed.value = true
  } finally {
    making.value = false
  }
}

async function ensureStillGated() {
  try {
    // A status that cannot be read comes back as null.
    const status = await refreshAccountStatus()
    if (status?.activation_state !== 'active' || activated.value) return
    activated.value = true
    // Show the linked state for a moment when the link just finished here.
    if (linked.value) continueTimer = setTimeout(() => void continueIn(), LINKED_PAUSE_MS)
    else await continueIn()
  } catch {
    // The next poll tries again.
  }
}

watch(linked, (entry) => {
  if (entry && activated.value && !continueTimer) continueTimer = setTimeout(() => void continueIn(), LINKED_PAUSE_MS)
})

let continuing = false
async function continueIn() {
  if (continuing) return
  continuing = true
  if (activeProfile.value?.local_child) {
    // Reopening brings the newly activated notebook's network services online.
    await backToProfiles()
  } else {
    await router.replace('/home')
  }
}

async function backToProfiles() {
  await lockProfile()
  router.replace('/profiles')
}
</script>

<template>
  <div class="min-h-full bg-background relative overflow-y-auto flex items-center justify-center px-4 pt-6 pb-14 sm:px-6 lg:px-8">
    <Starfield />
    <SkyMotto />

    <div class="w-full max-w-xl sm:max-w-2xl relative">
      <!-- Its backdrop blur is a stacking context its buttons cannot leave, so
           the card itself sits above the window drag strip. -->
      <div class="relative z-2 rounded-2xl border border-border/70 bg-card/80 backdrop-blur px-6 py-8 text-center">
        <RouterLink class="block text-primary underline" to="/safety/help">{{ $t('guardian.safety.help') }}</RouterLink>
        <template v-if="!linked">
          <h1 class="text-xl sm:text-2xl font-bold mb-1 mt-2 text-foreground">{{ $t('onboarding.guardianGate.heading') }}</h1>
          <p class="text-sm text-muted-foreground mb-5">{{ $t('onboarding.guardianGate.subtitle') }}</p>
        </template>

        <div class="space-y-8">
          <ActivationTracker
            v-for="entry in shown"
            :key="entry.id"
            flat
            side="child"
            :entry="entry"
            can-leave
            @continue="continueIn"
            @later="backToProfiles"
          />
          <ActivationTracker
            v-if="!shown.length"
            flat
            side="child"
            :entry="null"
            :making="making || !loaded"
            :make-failed="makeFailed"
            @make-code="makeCode"
          />
        </div>

        <button
          class="w-full mt-3 py-2 text-sm text-muted-foreground hover:text-foreground transition-colors"
          @click="backToProfiles"
        >
          {{ $t('onboarding.guardianGate.backToProfiles') }}
        </button>
      </div>
    </div>
  </div>
</template>
