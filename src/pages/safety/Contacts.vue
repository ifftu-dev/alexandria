<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput, AppTextarea } from '@/components/ui'
import { useLocalApi } from '@/composables/useLocalApi'
import type { SafetyEndpoint } from '@/types'
import SafetyInbox from '@/components/guardian/SafetyInbox.vue'
const { invoke } = useLocalApi()
const { t } = useI18n()
const settings = ref<{ endpoint: SafetyEndpoint; domains: string[] }>()
const loaded = ref(false)
const domain = ref('')
const learner = ref('')
const recipient = ref('')
const name = ref('')
const code = ref('')
const result = ref('')
const status = ref('')
const copied = ref(false)
const deviceCode = computed(() => settings.value ? JSON.stringify(settings.value.endpoint) : '')
onMounted(async () => {
  try {
    settings.value = await invoke('safety_settings')
    domain.value = settings.value?.domains[0] ?? ''
  } catch { status.value = t('guardian.safety.failed') }
  finally { loaded.value = true }
})
async function copyDeviceCode() {
  try {
    await navigator.clipboard.writeText(deviceCode.value)
    copied.value = true
    setTimeout(() => { copied.value = false }, 2000)
  } catch { status.value = t('guardian.safety.failed') }
}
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
  <div class="mx-auto w-full max-w-2xl space-y-5 sm:space-y-6" data-testid="safety-contacts">
    <header class="space-y-1">
      <h1 class="text-2xl font-bold text-foreground sm:text-3xl">{{ t('guardian.safety.contacts') }}</h1>
      <p class="text-sm text-muted-foreground">{{ t('guardian.safety.contactsIntro') }}</p>
    </header>

    <SafetyInbox />

    <section v-if="loaded && !settings?.domains.length" class="notebook-card rounded-xl border border-border bg-card p-5">
      <div class="flex items-center gap-3 rounded-lg border border-dashed border-border p-4">
        <span class="flex h-10 w-10 flex-none items-center justify-center rounded-full bg-primary/10 text-primary" aria-hidden="true">
          <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75"><path stroke-linecap="round" stroke-linejoin="round" d="M12 3 4 6v6c0 4.5 3.4 8.3 8 9 4.6-.7 8-4.5 8-9V6z" /></svg>
        </span>
        <span class="min-w-0">
          <strong class="block text-sm">{{ t('guardian.safety.independent') }}</strong>
          <span class="block text-xs text-muted-foreground">{{ t('guardian.safety.noOrg') }}</span>
        </span>
      </div>
    </section>

    <template v-if="settings?.domains.length">
      <section class="notebook-card space-y-4 rounded-xl border border-border bg-card p-5">
        <header class="space-y-1">
          <h2 class="font-semibold">{{ t('guardian.safety.independent') }}</h2>
          <p class="text-sm text-muted-foreground">{{ t('guardian.safety.setupInstructions') }}</p>
        </header>
        <div>
          <div class="mb-1.5 flex items-center justify-between gap-3">
            <h3 id="safety-device-code" class="text-sm font-medium text-foreground">{{ t('guardian.safety.device') }}</h3>
            <AppButton variant="ghost" size="xs" @click="copyDeviceCode">{{ copied ? t('common.actions.copied') : t('common.actions.copy') }}</AppButton>
          </div>
          <code class="block break-all rounded-lg border border-border bg-muted/50 px-3 py-2 font-mono text-xs text-foreground" aria-labelledby="safety-device-code" data-testid="safety-device-code">{{ deviceCode }}</code>
        </div>
        <form class="space-y-3 border-t border-border pt-4" @submit.prevent="install">
          <AppTextarea v-model="code" :label="t('guardian.safety.code')" required :rows="3" />
          <AppButton type="submit" size="sm" :disabled="!code.trim()">{{ t('guardian.safety.install') }}</AppButton>
        </form>
      </section>

      <details class="notebook-card group rounded-xl border border-border bg-card p-5">
        <summary class="flex cursor-pointer list-none items-center gap-2 font-semibold">
          <span class="min-w-0 flex-1">{{ t('guardian.safety.manage') }}</span>
          <svg class="h-4 w-4 flex-none text-muted-foreground transition-transform group-open:rotate-90" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="m9 5 7 7-7 7" /></svg>
        </summary>
        <form class="mt-4 space-y-3" @submit.prevent="issue(true)">
          <div>
            <label for="safety-org" class="label text-xs text-muted-foreground">{{ t('guardian.safety.org') }}</label>
            <select id="safety-org" v-model="domain" class="input">
              <option v-for="d in settings.domains" :key="d" :value="d">{{ d }}</option>
            </select>
          </div>
          <AppTextarea v-model="learner" :label="t('guardian.safety.childDevice')" required :rows="3" />
          <AppTextarea v-model="recipient" :label="t('guardian.safety.contactDevice')" required :rows="3" />
          <AppInput v-model="name" :label="t('guardian.safety.name')" required :maxlength="100" />
          <div class="flex flex-wrap gap-2">
            <AppButton type="submit" size="sm">{{ t('guardian.safety.issue') }}</AppButton>
            <AppButton type="button" size="sm" variant="outline" @click="issue(false)">{{ t('guardian.safety.disable') }}</AppButton>
          </div>
        </form>
        <div v-if="result" class="mt-4 space-y-2 border-t border-border pt-4">
          <p class="text-sm text-muted-foreground">{{ t('guardian.safety.distribute') }}</p>
          <code class="block break-all rounded-lg border border-border bg-muted/50 px-3 py-2 font-mono text-xs text-foreground" data-testid="safety-appointment-code">{{ result }}</code>
        </div>
      </details>
    </template>

    <p v-if="status" role="status" class="text-sm text-muted-foreground">{{ status }}</p>
  </div>
</template>
