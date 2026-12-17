<script setup lang="ts">
import GuidedTour from '@/components/layout/GuidedTour.vue'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import type { SafetyEndpoint, SafetyHelpView } from '@/types'

const { t } = useI18n()
const { invoke } = useLocalApi()
const view = ref<SafetyHelpView>({ contacts: [], requests: [], untested: [], can_provision: false, endpoint: null })
const myEndpoint = ref<SafetyEndpoint | null>(null)
const code = ref('')
const importing = ref(false)
const imported = ref(false)
async function openOutside() {
  try { await invoke('safety_help_refresh', { action: { kind: 'open_help_directory' } }) }
  catch { failed.value = true }
}
async function showEndpoint() {
  try {
    const data = await invoke<SafetyHelpView>('safety_help_view', { includeEndpoint: true })
    myEndpoint.value = data.endpoint
  } catch { failed.value = true }
}
async function install() {
  if (importing.value || !code.value.trim()) return
  importing.value = true
  imported.value = false
  try {
    view.value = await invoke<SafetyHelpView>('safety_help_refresh', {
      action: { kind: 'install_learner_appointment', code: code.value.trim() },
    })
    code.value = ''
    failed.value = false
    imported.value = true
  } catch { failed.value = true }
  finally { importing.value = false }
}
const route = ref('')
const words = ref('')
const preview = ref(false)
const busy = ref(false)
const checking = ref(false)
const failed = ref(false)
const contact = computed(() => view.value.contacts.find(c => c.id === route.value))
watch(contact, (next, old) => {
  if (next?.id !== old?.id) {
    preview.value = false
    words.value = ''
  }
})
const statuses = {
  waiting_for_connection: 'guardian.safety.waiting',
  delivered: 'guardian.safety.delivered',
  seen: 'guardian.safety.seen',
  recipient_unavailable: 'guardian.safety.stopped',
} as const
let mounted = true
let timer: ReturnType<typeof setInterval> | undefined
async function refresh(selected = route.value) {
  if (checking.value) return
  checking.value = true
  try {
    const current = await invoke<SafetyHelpView>('safety_help_refresh', { route: selected || null })
    if (mounted) { view.value = current; failed.value = false }
  } catch { if (mounted) failed.value = true }
  finally { checking.value = false }
}
async function checkContact(id: string) {
  await refresh(id)
  if (view.value.contacts.some(c => c.id === id)) route.value = id
}
onMounted(async () => {
  try { view.value = await invoke<SafetyHelpView>('safety_help_view') }
  catch { failed.value = true }
  if (!mounted) return
  void refresh()
  timer = setInterval(() => refresh(), 30000)
})
onUnmounted(() => { mounted = false; clearInterval(timer) })
async function send() {
  if (!contact.value || !preview.value || busy.value) return
  busy.value = true
  try {
    await invoke('safety_help_send', { route: contact.value.id, words: words.value })
    words.value = ''
    preview.value = false
    view.value = await invoke<SafetyHelpView>('safety_help_view')
    void refresh()
  } catch { failed.value = true }
  finally { busy.value = false }
}
</script>

<template>
  <main class="mx-auto max-w-xl space-y-5 p-5 text-foreground">
    <h1 class="text-2xl font-bold">{{ t('guardian.safety.help') }}</h1>
    <p v-if="!view.contacts.length" role="status">{{ t(checking ? 'guardian.safety.checking' : 'guardian.safety.unavailable') }}</p>
    <ul v-if="view.untested?.length">
      <li v-for="c in view.untested" :key="c.id"><button type="button" :disabled="checking" class="underline" @click="checkContact(c.id)">{{ t('guardian.safety.checkContact', { name: c.name }) }}</button></li>
    </ul>
    <div v-if="view.contacts.length" class="space-y-4">
      <p v-if="!view.contacts.some(c => c.kind === 'verified_independent')">{{ t('guardian.safety.noIndependent') }}</p>
      <label class="block">{{ t('guardian.safety.choose') }}
        <select v-model="route" class="block w-full rounded border bg-background p-2">
          <option value="">{{ t('guardian.safety.choose') }}</option>
          <option v-for="c in view.contacts" :key="c.id" :value="c.id">{{ c.name }} — {{ t(c.kind === 'family' ? 'guardian.safety.family' : 'guardian.safety.independent') }}</option>
        </select>
      </label>
      <form v-if="contact" class="space-y-3" @submit.prevent="preview ? send() : preview = true">
        <p>{{ t('guardian.safety.disclosure', { name: contact.name }) }}</p>
        <p v-if="preview" class="whitespace-pre-wrap rounded border p-3">{{ words }}</p>
        <label v-else class="block">{{ t('guardian.safety.words') }}
          <textarea v-model="words" required maxlength="2000" class="block w-full rounded border p-2 text-foreground bg-background" />
        </label>
        <button v-if="preview" type="button" class="me-4 underline" @click="preview = false">{{ t('guardian.safety.edit') }}</button>
        <button type="submit" :disabled="!words.trim() || busy" class="rounded bg-primary px-4 py-2 text-primary-foreground">{{ t(preview ? 'guardian.safety.send' : 'guardian.safety.preview') }}</button>
      </form>
    </div>
    <p v-if="failed" role="alert">{{ t('guardian.safety.failed') }}</p>
    <section class="space-y-2">
      <p>{{ t('guardian.safety.outside') }}</p>
      <a class="text-primary underline" @click.prevent="openOutside" href="https://childhelplineinternational.org/child-network-landing-page/find-a-child-helpline/" target="_blank" rel="noopener noreferrer">{{ t('guardian.safety.helpline') }}</a>
    </section>
    <details v-if="view.can_provision" class="rounded border p-3">
      <summary>{{ t('guardian.safety.setupIndependent') }}</summary>
      <p class="my-2">{{ t('guardian.safety.setupInstructions') }}</p>
      <button type="button" class="underline" @click="showEndpoint">{{ t('guardian.safety.showDevice') }}</button>
      <label v-if="myEndpoint" class="block">{{ t('guardian.safety.device') }}
        <textarea class="block w-full bg-background" readonly :value="JSON.stringify(myEndpoint)" />
      </label>
      <form class="mt-3" @submit.prevent="install">
        <label>{{ t('guardian.safety.code') }}<textarea v-model="code" required maxlength="16000" class="block w-full rounded border bg-background p-2" /></label>
        <button class="underline" :disabled="importing || !code.trim()">{{ t('guardian.safety.install') }}</button>
      </form>
      <p v-if="imported" role="status">{{ t('guardian.safety.saved') }}</p>
    </details>
    <ul v-if="view.requests.length" aria-live="polite">
      <li v-for="r in view.requests" :key="r.id">{{ r.recipient }} — {{ t(statuses[r.status]) }} <button v-if="r.status === 'waiting_for_connection' || r.status === 'delivered'" type="button" class="underline" :disabled="checking" @click="refresh(r.route)">{{ t('guardian.safety.refresh') }}</button></li>
    </ul>
    <RouterLink class="inline-block underline" to="/home">{{ t('guardian.safety.back') }}</RouterLink>
    <GuidedTour manual-only />
  </main>
</template>
