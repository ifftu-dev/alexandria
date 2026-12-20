<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton } from '@/components/ui'

interface Timeline {
  organisation: string
  title: string
  currentStage: { key: string; label: string }
  plannedStages: { label: string; timing: string; accommodations: string }[]
  events: { at: string; label: string; detail: string | null }[]
}
interface Choice { id: string; issuer: string; issued: string }
const props = defineProps<{ cloudUrl: string }>()
const { t } = useI18n()
const { invoke } = useLocalApi()
const link = ref('')
const timeline = ref<Timeline>()
const choices = ref<Choice[]>([])
const empty = ref(false)
const selected = ref('')
const preview = ref('')
const confirmed = ref(false)
const days = ref(7)
const staged = ref<string>()
const busy = ref(false)
const failed = ref(false)
let epoch = 0
let key = ''
function reset() {
  epoch++
  link.value = selected.value = preview.value = key = ''
  timeline.value = staged.value = undefined
  empty.value = busy.value = failed.value = confirmed.value = false
  choices.value = []
  days.value = 7
}
watch(() => props.cloudUrl, reset, { flush: 'sync' })
onBeforeUnmount(reset)
watch(days, () => { key = ''; confirmed.value = false }, { flush: 'sync' })

async function run(action: 'track' | 'wallet' | 'preview' | 'stage' | 'remove') {
  if (busy.value) return
  const version = ++epoch
  const address = { directoryUrl: props.cloudUrl, link: link.value.trim() }
  busy.value = true
  failed.value = false
  try {
    if (action === 'track') {
      timeline.value = undefined
      choices.value = []
      preview.value = selected.value = ''
      empty.value = confirmed.value = false
      const data = await invoke<Timeline>('application_timeline', address)
      if (epoch === version) {
        timeline.value = data
        if (data.currentStage.key !== 'draft') staged.value = undefined
      }
    } else if (action === 'wallet') {
      const data = await invoke<Choice[]>('application_choices')
      if (epoch === version) {
        choices.value = data
        empty.value = !data.length
      }
    } else if (action === 'preview') {
      confirmed.value = false
      key = preview.value = ''
      if (!selected.value) return
      const data = await invoke<string>('application_preview', { id: selected.value })
      if (epoch === version) preview.value = data
    } else {
      if (action === 'stage' && (!confirmed.value || !preview.value || !Number.isInteger(days.value) || days.value < 1 || days.value > 30)) return
      const change = action === 'stage'
        ? { action, id: selected.value, credential: preview.value, confirmed: true, shareDays: days.value }
        : { action, id: staged.value }
      key ||= crypto.randomUUID()
      const id = await invoke<string>('application_disclosure', { ...address, change, requestKey: key })
      if (epoch !== version) return
      staged.value = action === 'stage' ? id : undefined
      key = preview.value = selected.value = ''
      confirmed.value = false
      choices.value = []
    }
  } catch {
    if (epoch === version) failed.value = true
  } finally {
    if (epoch === version) busy.value = false
  }
}
</script>

<template>
  <details class="space-y-3 rounded-xl border border-border p-4 [overflow-wrap:anywhere]" @toggle="!($event.target as HTMLDetailsElement).open && reset()">
    <summary class="cursor-pointer font-medium">{{ t('organisations.tracker.title') }}</summary>
    <form v-if="!timeline" class="space-y-2" @submit.prevent="run('track')">
      <label class="block">{{ t('organisations.tracker.link') }}
        <input v-model="link" type="password" autocomplete="off" spellcheck="false" required :disabled="busy"
          class="block w-full rounded border border-border bg-background p-2" />
      </label>
      <AppButton type="submit" :disabled="busy || !link.trim()">{{ t('organisations.tracker.open') }}</AppButton>
    </form>
    <template v-else>
      <h3 class="font-semibold"><bdi>{{ timeline.organisation }}</bdi> · <bdi>{{ timeline.title }}</bdi></h3>
      <p>{{ timeline.currentStage.label }}</p>
      <ol class="space-y-2">
        <li v-for="(event, i) in timeline.events" :key="i">
          <time :datetime="event.at" class="text-xs text-muted-foreground">{{ new Date(event.at).toLocaleString() }}</time>
          <p dir="auto">{{ event.label }}</p><p v-if="event.detail" dir="auto">{{ event.detail }}</p>
        </li>
      </ol>
      <ul class="space-y-1">
        <li v-for="(plan, i) in timeline.plannedStages" :key="i" dir="auto">
          <strong>{{ plan.label }}</strong> {{ plan.timing }} {{ plan.accommodations }}
        </li>
      </ul>
      <fieldset v-if="timeline.currentStage.key === 'draft'" :disabled="busy" class="min-w-0 space-y-2">
        <template v-if="staged">
          <p role="status">{{ t('organisations.tracker.staged') }}</p>
          <AppButton variant="outline" @click="run('remove')">{{ t('organisations.tracker.remove') }}</AppButton>
        </template>
        <template v-else>
          <AppButton v-if="!choices.length" variant="outline" @click="run('wallet')">{{ t('organisations.tracker.wallet') }}</AppButton>
          <label v-else class="block">{{ t('organisations.tracker.wallet') }}
            <select v-model="selected" class="block w-full bg-background p-2" @change="run('preview')">
              <option value="">—</option>
              <option v-for="item in choices" :key="item.id" :value="item.id">{{ item.issued }} · {{ item.issuer }} · {{ item.id }}</option>
            </select>
          </label>
          <p v-if="empty" role="status">{{ t('credentials.sources.empty') }}</p>
          <template v-if="preview">
            <pre dir="ltr" class="max-h-64 overflow-auto whitespace-pre-wrap break-all text-xs">{{ preview }}</pre>
            <label class="block">{{ t('organisations.tracker.days') }}
              <input v-model.number="days" type="number" min="1" max="30" class="w-20 bg-background p-2" />
            </label>
            <label class="block"><input v-model="confirmed" type="checkbox" /> {{ t('organisations.tracker.consent', { org: timeline.organisation }) }}</label>
            <AppButton :disabled="!confirmed || !Number.isInteger(days) || days < 1 || days > 30" @click="run('stage')">{{ t('organisations.tracker.stage') }}</AppButton>
          </template>
        </template>
      </fieldset>
      <AppButton v-if="!preview" variant="outline" :disabled="busy" @click="run('track')">{{ t('credentials.page.refresh') }}</AppButton>
    </template>
    <p v-if="failed" role="alert">{{ t('organisations.tracker.failure') }}</p>
    <AppButton v-if="link" variant="outline" @click="reset">{{ t('organisations.tracker.clear') }}</AppButton>
  </details>
</template>
