<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import type { SafetyInboxItem } from '@/types'
const props = defineProps<{ link?: string }>()
const { t } = useI18n()
const { invoke } = useLocalApi()
const list = ref<SafetyInboxItem[]>([])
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
    if (link) {
      const enabled = await invoke<boolean>('safety_family_available', { link })
      if (generation === current) available.value = enabled
    }
  } catch { status.value = t('guardian.safety.failed') }
}
onMounted(load)
watch(() => props.link, load)
async function open(item: SafetyInboxItem) {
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
  <section class="space-y-3 rounded-lg border p-4">
    <h2 class="font-semibold">{{ t('guardian.safety.inbox') }}</h2>
    <ul v-if="list.length">
      <li v-for="item in list" :key="itemKey(item)">
        <button class="underline" @click="open(item)">{{ t('guardian.safety.open') }} · {{ item.sender }} · {{ item.received_at }}</button>
        <p v-if="opened?.key === itemKey(item)" class="whitespace-pre-wrap">{{ opened.words }}</p>
      </li>
    </ul>
    <button type="button" class="underline" @click="load">{{ t('guardian.safety.refresh') }}</button>
    <template v-if="link">
      <label class="block"><input type="checkbox" :checked="available" @change="toggle"> {{ t('guardian.safety.accept') }}</label>
      <details>
        <summary>{{ t('guardian.safety.approve') }}</summary>
        <form class="mt-2 space-y-2" @submit.prevent="approve">
          <label>{{ t('guardian.safety.ticket') }}<input v-model="ticket" required class="block w-full border bg-background p-2"></label>
          <button class="underline">{{ t('guardian.safety.approve') }}</button>
        </form>
      </details>
    </template>
    <p role="status">{{ status }}</p>
  </section>
</template>
