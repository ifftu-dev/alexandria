<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useProfiles } from '@/composables/useProfiles'
import { useSetting } from '@/composables/useSettings'
import AppModal from '@/components/ui/AppModal.vue'

const props = defineProps<{ landing?: boolean; manualOnly?: boolean }>()
const router = useRouter()
const { status } = useAccountStatus()
const { activeProfile, isLockBlocked } = useProfiles()
const seen = useSetting<boolean>('ui.tour_seen')
const profile = computed(() => {
  const p = activeProfile.value
  const account = status.value
  return p && !p.local_child && !isLockBlocked.value && account?.activation_state === 'active'
    && !account.reopen_after_activation ? p.id : null
})
const steps = computed(() => {
  const roles = status.value?.roles ?? []
  return [
    ...(roles.includes('parent') ? [{ id: 'family', to: '/guardian?tab=planner', link: 'nav.primary.family' }] : []),
    ...(roles.includes('instructor') ? [{ id: 'teach', to: '/classrooms', link: 'nav.primary.classes' }] : []),
    { id: 'learn', to: '/goals', link: 'nav.primary.goals' },
    { id: 'network', to: '/network', link: 'settings.network.title' },
    { id: 'privacy', to: '/settings/security?group=privacy', link: 'settings.security.privacyTitle' },
    { id: 'skills', to: '/skills', link: 'nav.primary.skills' },
    { id: 'proof', to: '/credentials', link: 'credentials.page.title' },
    { id: 'sentinel', to: '/dashboard/sentinel', link: 'sentinel.title' },
  ]
})
const index = ref(0)
const current = computed(() => steps.value[index.value]!)
const open = ref(false)
const offered = ref(false)
function start() {
  if (!profile.value) return
  offered.value = true
  index.value = 0
  open.value = true
}
defineExpose({ start })
watch(profile, () => {
  open.value = false
  offered.value = false
}, { flush: 'sync' })
watch(() => steps.value.map(s => s.id).join(), () => { index.value = 0 })
watch([profile, seen.ref, () => props.landing], ([id, dismissed, landing]) => {
  if (!props.manualOnly && id && dismissed === false && !offered.value && landing) start()
}, { immediate: true })
function close() {
  open.value = false
  if (profile.value && seen.ref.value === false) {
    // A failed save leaves first-run guidance available on the next unlock.
    void seen.set(true).catch(() => {})
  }
}
function visit() {
  if (!profile.value) return
  close()
  void router.push(current.value.to)
}
</script>

<template>
  <button v-if="manualOnly && profile" class="block text-primary underline min-h-11" @click="start">{{ $t('common.tour.title') }}</button>
  <AppModal :open="open && !!profile" max-width="28rem" phone-sheet @close="close">
    <template #header>
      <span class="font-semibold text-primary text-sm">{{ $t('common.tour.title') }}</span>
    </template>
    <div class="flex gap-1 mb-4" aria-hidden="true">
      <span v-for="(item, i) in steps" :key="item.id" class="h-1 flex-1 rounded-full" :class="i <= index ? 'bg-primary' : 'bg-muted'" />
    </div>
    <div aria-live="polite" aria-atomic="true">
      <div :key="current.id">
        <p class="text-xs text-muted-foreground tabular-nums">{{ index + 1 }} / {{ steps.length }}</p>
        <h2 class="font-serif font-semibold text-2xl mt-2 mb-3 text-foreground">{{ $t('common.tour.' + current.id + '.title') }}</h2>
        <p class="text-sm text-muted-foreground leading-relaxed">{{ $t('common.tour.' + current.id + '.body') }}</p>
        <button class="pressable text-primary text-sm font-medium min-h-11 mt-2 underline underline-offset-4" @click="visit">{{ $t(current.link) }} <span aria-hidden="true">↗</span></button>
      </div>
    </div>
    <template #footer>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <button class="text-muted-foreground min-h-11 text-sm" @click="index ? index-- : close()">{{ $t(index ? 'common.actions.back' : 'common.tour.skip') }}</button>
        <button class="pressable rounded-xl bg-primary text-primary-foreground min-h-11 px-5 font-semibold text-sm" @click="index + 1 === steps.length ? close() : index++">{{ $t(index + 1 === steps.length ? 'common.actions.done' : 'common.actions.next') }}</button>
      </div>
    </template>
  </AppModal>
</template>
