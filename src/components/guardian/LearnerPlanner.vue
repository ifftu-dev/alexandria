<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput, AppTextarea } from '@/components/ui'
import { useLocalApi } from '@/composables/useLocalApi'
import type { PlannerResponse } from '@/types'

interface Contact { route: string; name: string }
interface Role { id: string; title: string; role: string; prompt: string; can_respond: boolean }
interface Goal { id: string; title: string; authorship: string; can_accept: boolean }
interface Reply { plan: { guardian_name: string; roles: Role[]; goals: Goal[] }; waiting: number; declined: number }
type Choice = { kind: 'propose'; title: string } | { kind: 'accept'; goal_id: string } |
  { kind: 'respond'; activity_id: string; response: PlannerResponse; note: string | null }

const { invoke } = useLocalApi()
const { t } = useI18n()
const contacts = ref<Contact[]>([])
const route = ref('')
const selected = computed(() => contacts.value.find(c => c.route === route.value))
const view = ref<Reply | null>(null)
const goals = ref<string[]>([])
const personal = ref('')
const proposed = ref('')
const answers = ref<Record<string, PlannerResponse | undefined>>({})
const notes = ref<Record<string, string>>({})
const preview = ref<{ id: string; choice: Choice; summary: string } | null>(null)
const busy = ref(false)
const failed = ref(false)
const responses = ['come_back_later','ask_for_help','done_for_today'] as const

async function load() {
  try {
    contacts.value = await invoke<Contact[]>('family_learner_contacts')
    goals.value = await invoke<string[]>('family_personal_goals')
  } catch { failed.value = true }
}
onMounted(load)
async function openPlan() {
  const recipient = route.value
  failed.value = false
  if (!recipient) return
  try {
    const result = await invoke<Reply>('family_learner_plan', { route: recipient })
    if (recipient === route.value) view.value = result
  } catch { if (route.value === recipient) failed.value = true }
}
watch(route, () => {
  view.value = preview.value = null
  answers.value = {}
  notes.value = {}
  proposed.value = ''
  void openPlan()
})
function review(choice: Choice, summary: string) {
  preview.value = { id: crypto.randomUUID(), choice, summary }
}
function reviewResponse(role: Role) {
  const response = answers.value[role.id]
  if (!response) return
  const note = notes.value[role.id]?.trim() || null
  review({ kind: 'respond', activity_id: role.id, response, note }, [role.title, t('guardian.planner.' + response), note].filter(Boolean).join(' · '))
}
async function send() {
  const request = preview.value
  if (!request || busy.value) return
  busy.value = true
  failed.value = false
  try {
    view.value = await invoke<Reply>('family_learner_plan', { route: route.value, request: { id: request.id, choice: request.choice } })
    preview.value = null
    proposed.value = ''
    notes.value = {}
    answers.value = {}
  } catch { failed.value = true }
  finally { busy.value = false }
}
async function savePersonal() {
  busy.value = true
  failed.value = false
  try {
    goals.value = await invoke<string[]>('family_personal_goals', { title: personal.value.trim() })
    personal.value = ''
  } catch { failed.value = true }
  finally { busy.value = false }
}
</script>
<template>
  <section class="card space-y-4 p-4">
    <h2 class="text-lg font-semibold">{{ t('guardian.planner.goals') }}</h2>
    <form class="space-y-2" @submit.prevent="savePersonal">
      <AppInput v-model="personal" :label="t('guardian.planner.learner_personal')" :maxlength="500" />
      <AppButton type="submit" :disabled="busy || !personal.trim()">{{ t('common.actions.save') }}</AppButton>
    </form>
    <ul><li v-for="(goal,i) in goals" :key="i">{{ goal }}</li></ul>
    <label v-if="contacts?.length" class="block">{{ t('guardian.planner.title') }}
      <select v-model="route" class="input" :disabled="busy">
        <option value="">—</option>
        <option v-for="c in contacts" :key="c.route" :value="c.route">{{ c.name }}</option>
      </select>
    </label>
    <template v-if="view && selected">
      <fieldset :disabled="busy || !!preview" class="space-y-4">
        <article v-for="role in view.plan.roles" :key="role.id" class="space-y-2">
          <h3 class="font-semibold">{{ role.title }} · {{ role.role }}</h3>
          <p>{{ role.prompt }}</p>
          <template v-if="role.can_respond">
            <label>{{ t('guardian.planner.myResponse') }}
              <select v-model="answers[role.id]" class="input"><option v-for="r in responses" :key="r" :value="r">{{ t('guardian.planner.' + r) }}</option></select>
            </label>
            <AppTextarea :model-value="notes[role.id] ?? ''" :label="t('guardian.planner.optionalWords')" @update:model-value="notes[role.id] = $event" />
            <AppButton :disabled="!answers[role.id]" @click="reviewResponse(role)">{{ t('learn.notebook.preview') }}</AppButton>
          </template>
        </article>
        <article v-for="goal in view.plan.goals" :key="goal.id">
          <p>{{ goal.title }} · {{ t('guardian.planner.' + goal.authorship) }}</p>
          <AppButton v-if="goal.can_accept" @click="review({ kind: 'accept', goal_id: goal.id }, goal.title)">{{ t('guardian.planner.acceptGoal') }}</AppButton>
        </article>
        <AppInput v-model="proposed" :maxlength="500" :label="t('guardian.planner.learner_proposal')" />
        <AppButton :disabled="!proposed.trim()" @click="review({ kind: 'propose', title: proposed.trim() }, proposed.trim())">{{ t('learn.notebook.preview') }}</AppButton>
      </fieldset>
      <section v-if="preview" class="space-y-2 rounded-lg border p-3">
        <h3>{{ selected.name }}</h3><p class="whitespace-pre-wrap">{{ preview.summary }}</p>
        <AppButton :disabled="busy" @click="send">{{ t('common.actions.confirm') }}</AppButton>
        <AppButton variant="outline" :disabled="busy" @click="preview = null">{{ t('common.actions.cancel') }}</AppButton>
      </section>
      <p v-if="view.waiting" role="status">{{ t('guardian.planner.waitingForPlanner') }}</p>
      <p v-if="view.declined" role="status">{{ t('guardian.planner.planChanged') }}</p>
    </template>
    <p v-if="failed" role="alert">{{ t('guardian.planner.error') }}</p>
    <AppButton v-if="failed && !preview" @click="route ? openPlan() : load()">{{ t('common.actions.retry') }}</AppButton>
  </section>
</template>
