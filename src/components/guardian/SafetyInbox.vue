<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppBadge, AppButton, AppInput, AppSwitch } from '@/components/ui'
import { useLearnerName } from '@/composables/useLearnerName'
import { useLocalApi } from '@/composables/useLocalApi'
import type { SafetyInboxItem } from '@/types'
// `name` is the linked learner's name on a guardian's child page.
const props = defineProps<{ link?: string; name?: string }>()
const { t, locale } = useI18n()
const { invoke } = useLocalApi()
const learnerName = useLearnerName()
const list = ref<SafetyInboxItem[]>([])
const unseen = computed(() => list.value.filter(item => !item.seen).length)
// A family request names the child; an organisation request carries the
// learner's DID, which is never shown.
function senderName(item: SafetyInboxItem): string {
  return item.sender.startsWith('did:') ? learnerName.of(item.sender) : item.sender
}
function receivedAt(item: SafetyInboxItem): string {
  if (!item.received_at) return ''
  const date = new Date(item.received_at.includes('T') ? item.received_at : item.received_at.replace(' ', 'T') + 'Z')
  return Number.isNaN(date.getTime()) ? '' : date.toLocaleString(locale.value, { dateStyle: 'medium', timeStyle: 'short' })
}
const opened = ref<{ key: string; words: string } | null>(null)
const itemKey = (item: SafetyInboxItem) => JSON.stringify([item.route, item.id])
let selection = 0
let generation = 0
onUnmounted(() => { generation++; selection++ })
const available = ref(false)
const ticket = ref('')
const status = ref('')
async function load() {
  const current = ++generation
  selection++
  available.value = false
  status.value = ''
  opened.value = null
  list.value = []
  const link = props.link
  try {
    const items = await invoke<SafetyInboxItem[]>('safety_inbox', { link })
    if (generation !== current) return
    list.value = items
    void learnerName.ensure(...items.map(item => item.sender).filter(sender => sender.startsWith('did:')))
    if (link) {
      const enabled = await invoke<boolean>('safety_family_available', { link })
      if (generation === current) available.value = enabled
    }
  } catch { status.value = t('guardian.safety.failed') }
}
onMounted(load)
watch(() => props.link, load)
async function open(item: SafetyInboxItem) {
  if (opened.value?.key === itemKey(item)) { opened.value = null; return }
  const current = ++selection
  opened.value = null
  try {
    const words = await invoke<string>('safety_read', { route: item.route, id: item.id })
    if (selection === current) opened.value = { key: itemKey(item), words }
  } catch { status.value = t('guardian.safety.failed') }
}
async function toggle() {
  try {
    await invoke('safety_set_family_available', { link: props.link, available: !available.value })
    available.value = !available.value
  } catch { status.value = t('guardian.safety.failed') }
}
async function approve() {
  try {
    await invoke('safety_approve_room', { link: props.link, ticket: ticket.value.trim() })
    ticket.value = ''
    status.value = t('guardian.safety.approved')
  } catch { status.value = t('guardian.safety.failed') }
}
</script>

<template>
  <section class="notebook-card space-y-4 rounded-xl border border-border bg-card p-5" data-testid="safety-inbox">
    <header class="flex items-center gap-2">
      <h2 class="min-w-0 truncate font-semibold">{{ t('guardian.safety.inbox') }}</h2>
      <AppBadge v-if="unseen" variant="warning" class="flex-none whitespace-nowrap">{{ t('guardian.safety.newCount', { count: unseen }) }}</AppBadge>
      <AppButton variant="ghost" size="sm" icon class="ms-auto flex-none" :aria-label="t('guardian.safety.refresh')" :title="t('guardian.safety.refresh')" @click="load">
        <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M4 4v5h5M20 20v-5h-5M5.1 15a7.5 7.5 0 0 0 13.4 1.5M18.9 9A7.5 7.5 0 0 0 5.5 7.5" /></svg>
      </AppButton>
    </header>

    <ul v-if="list.length" class="space-y-2">
      <li v-for="item in list" :key="itemKey(item)">
        <button
          type="button"
          class="pressable flex w-full items-center gap-3 rounded-lg border border-border p-3 text-start hover:border-primary/50"
          :class="{ 'border-primary/50 bg-primary/5': opened?.key === itemKey(item) }"
          :aria-expanded="opened?.key === itemKey(item)"
          :aria-label="t('guardian.safety.openFrom', { name: senderName(item) })"
          @click="open(item)"
        >
          <span class="flex h-9 w-9 flex-none items-center justify-center rounded-full bg-primary/10 text-primary" aria-hidden="true">
            <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M7 17 2 21V7a4 4 0 0 1 4-4h12a4 4 0 0 1 4 4v6a4 4 0 0 1-4 4H7z" /></svg>
          </span>
          <span class="min-w-0 flex-1">
            <strong class="block truncate text-sm">{{ senderName(item) }}</strong>
            <time class="block text-xs text-muted-foreground" :datetime="item.received_at">{{ receivedAt(item) }}</time>
          </span>
          <span v-if="!item.seen" class="h-2 w-2 flex-none rounded-full bg-warning" :title="t('guardian.safety.new')" />
          <svg class="h-4 w-4 flex-none text-muted-foreground transition-transform" :class="{ 'rotate-90': opened?.key === itemKey(item) }" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="m9 5 7 7-7 7" /></svg>
        </button>
        <p v-if="opened?.key === itemKey(item)" class="mt-2 whitespace-pre-wrap rounded-lg border border-border bg-background px-4 py-3 text-sm text-foreground">{{ opened.words }}</p>
      </li>
    </ul>

    <div v-else class="flex items-center gap-3 rounded-lg border border-dashed border-border p-4">
      <span class="flex h-10 w-10 flex-none items-center justify-center rounded-full bg-primary/10 text-primary" aria-hidden="true">
        <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75"><path stroke-linecap="round" stroke-linejoin="round" d="M2 12 6 4h12l4 8v6a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2zm0 0h6a4 4 0 0 0 8 0h6" /></svg>
      </span>
      <span class="min-w-0">
        <strong class="block text-sm">{{ t('guardian.safety.emptyTitle') }}</strong>
        <span class="block text-xs text-muted-foreground">{{ name ? t('guardian.safety.emptyBody', { name }) : t('guardian.safety.emptyBodyAny') }}</span>
      </span>
    </div>

    <div v-if="link" class="space-y-3 border-t border-border pt-4">
      <div class="flex items-center justify-between gap-3">
        <span class="text-sm text-foreground">{{ t('guardian.safety.accept') }}</span>
        <AppSwitch :model-value="available" :label="t('guardian.safety.accept')" @update:model-value="toggle" />
      </div>
      <details class="group">
        <summary class="cursor-pointer text-sm font-medium text-primary">{{ t('guardian.safety.approve') }}</summary>
        <form class="mt-3 space-y-3" @submit.prevent="approve">
          <AppInput v-model="ticket" :label="t('guardian.safety.ticket')" required />
          <AppButton type="submit" size="sm" :disabled="!ticket.trim()">{{ t('guardian.safety.approve') }}</AppButton>
        </form>
      </details>
    </div>
    <p v-if="status" role="status" class="text-xs text-muted-foreground">{{ status }}</p>
  </section>
</template>
