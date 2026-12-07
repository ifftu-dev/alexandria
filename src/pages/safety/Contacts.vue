<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import type { SafetyEndpoint } from '@/types'
import SafetyInbox from '@/components/guardian/SafetyInbox.vue'
const { invoke } = useLocalApi()
const { t } = useI18n()
const settings = ref<{ endpoint: SafetyEndpoint; domains: string[] }>()
const domain = ref('')
const learner = ref('')
const recipient = ref('')
const name = ref('')
const code = ref('')
const result = ref('')
const status = ref('')
onMounted(async () => {
  try {
    settings.value = await invoke('safety_settings')
    domain.value = settings.value?.domains[0] ?? ''
  } catch { status.value = t('guardian.safety.failed') }
})
async function install() {
  try {
    await invoke('safety_install_appointment', { code: code.value })
    code.value = ''
    status.value = t('guardian.safety.saved')
  } catch { status.value = t('guardian.safety.failed') }
}
async function issue(enabled: boolean) {
  result.value = ''
  try {
    result.value = await invoke<string>('safety_issue_appointment', {
      domain: domain.value, learner: JSON.parse(learner.value), recipient: JSON.parse(recipient.value), recipientName: name.value, enabled,
    })
    status.value = t('guardian.safety.saved')
  } catch { status.value = t('guardian.safety.failed') }
}
</script>

<template>
  <main class="mx-auto max-w-xl space-y-5">
    <h1 class="text-2xl font-bold">{{ t('guardian.safety.contacts') }}</h1>
    <SafetyInbox />
    <p v-if="settings && !settings.domains.length">{{ t('guardian.safety.noOrg') }}</p>
    <template v-if="settings?.domains.length">
      <label class="block">{{ t('guardian.safety.device') }}<textarea readonly :value="JSON.stringify(settings.endpoint)" /></label>
      <form @submit.prevent="install">
        <label>{{ t('guardian.safety.code') }}<textarea v-model="code" required /></label>
        <button>{{ t('guardian.safety.install') }}</button>
      </form>
      <details>
        <summary>{{ t('guardian.safety.manage') }}</summary>
        <form @submit.prevent="issue(true)">
          <label>{{ t('guardian.safety.org') }}<select v-model="domain"><option v-for="d in settings.domains" :key="d">{{ d }}</option></select></label>
          <label>{{ t('guardian.safety.childDevice') }}<textarea v-model="learner" required /></label>
          <label>{{ t('guardian.safety.contactDevice') }}<textarea v-model="recipient" required /></label>
          <label>{{ t('guardian.safety.name') }}<input v-model="name" required maxlength="100"></label>
          <button>{{ t('guardian.safety.issue') }}</button>
          <button type="button" @click="issue(false)">{{ t('guardian.safety.disable') }}</button>
        </form>
        <label v-if="result">{{ t('guardian.safety.distribute') }}<textarea readonly :value="result" /></label>
      </details>
    </template>
    <p role="status">{{ status }}</p>
  </main>
</template>
<style scoped>
label, textarea, input, select { display: block; width: 100%; margin-block: .5rem; }
textarea, input, select { border: 1px solid var(--color-border); padding: .5rem; }
button { margin-inline-end: 1rem; text-decoration: underline; }
</style>
