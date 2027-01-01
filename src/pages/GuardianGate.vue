<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useProfiles } from '@/composables/useProfiles'
import { useP2P } from '@/composables/useP2P'
import { useActivationTracking } from '@/composables/useGuardianActivation'
import ActivationTracker from '@/components/guardian/ActivationTracker.vue'
import OnboardingShell from '@/components/onboarding/OnboardingShell.vue'

const router = useRouter()
const { refreshAccountStatus } = useAccountStatus()
const { activeProfile, lockProfile, profileActivated } = useProfiles()
// The app shell keeps a child awaiting a guardian offline. Guardian invite
// generation + the link handshake both need the node running, so the gate
// starts it once the child chooses to link.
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
    await profileActivated()
    await router.replace('/home')
  }
}

async function backToProfiles() {
  await lockProfile()
  router.replace('/profiles')
}
</script>

<template>
  <OnboardingShell motto>
    <div class="gate">
      <RouterLink class="gate-help" to="/safety/help">{{ $t('guardian.safety.help') }}</RouterLink>
      <template v-if="!linked">
        <h1 class="gate-title">{{ $t('onboarding.guardianGate.heading') }}</h1>
        <p class="gate-sub">{{ $t('onboarding.guardianGate.subtitle') }}</p>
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

      <footer class="gate-foot">
        <button type="button" class="gate-link" @click="backToProfiles">{{ $t('onboarding.guardianGate.backToProfiles') }}</button>
      </footer>
    </div>
  </OnboardingShell>
</template>

<style scoped>
.gate { width: 100%; max-width: 34rem; margin: auto; padding-bottom: 2rem; }
.gate-help { display: flex; align-items: center; justify-content: center; width: fit-content; min-height: 2.75rem; margin: 0 0 1.25rem auto; padding-inline: 1.125rem; border: 1px solid color-mix(in srgb, var(--app-foreground) 28%, transparent); border-radius: 999px; font-size: 0.875rem; font-weight: 600; color: var(--app-foreground); }
[dir='rtl'] .gate-help { margin: 0 auto 1.25rem 0; }
.gate-title { margin: 0; font-size: 1.875rem; font-weight: 600; letter-spacing: -0.02em; line-height: 1.2; color: var(--app-foreground); text-wrap: balance; }
.gate-sub { margin: 0.625rem 0 2rem; font-size: 0.9375rem; line-height: 1.5; color: var(--app-muted-foreground); }
.gate-foot { display: flex; justify-content: center; margin-top: 1rem; }
.gate-link { min-height: 2.75rem; font-size: 0.875rem; font-weight: 500; color: var(--app-muted-foreground); }
.gate-link:hover { color: var(--app-foreground); text-decoration: underline; }
@media (max-width: 899px) { .gate { margin: 0 auto; } .gate-title { font-size: 1.5rem; } .gate-sub { margin-bottom: 1.5rem; } }
</style>
