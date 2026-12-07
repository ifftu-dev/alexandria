<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { AppButton, AppInput, AppModal, AppTextarea } from '@/components/ui'
import { useFamilyPlanner } from '@/composables/useFamilyPlanner'
import type { FamilyGoal, GoalActor, GoalIntent, PlannerEdit } from '@/types'

const props = defineProps<{ start: string; end: string; defaultDay: string }>()
const { week, save, failed, saving } = useFamilyPlanner()
const key = ref('')
const child = computed(() => week.value?.children.find((c) => c.child_key === key.value))
const body = ref('')
const date = ref(props.defaultDay)
const title = ref('')
const intent = ref<GoalIntent>('adult_assigned')
const intents = ['adult_assigned', 'guardian_proposal'] as const
const goals = computed(() => week.value?.goals.filter((g) => g.child_key === key.value))
const notes = computed(() => week.value?.observations.filter((o) => o.child_key === key.value))
const preview = ref<{ title: string; actor: GoalActor; edit: PlannerEdit } | null>(null)
watch(
  () => week.value?.children,
  (members) => {
    if (!members?.some((c) => c.child_key === key.value)) key.value = members?.[0]?.child_key ?? ''
  },
  { immediate: true },
)
watch(key, () => {
  body.value = ''
  title.value = ''
  preview.value = null
})

async function observe() {
  if (await save({ kind: 'observe', child_key: key.value, observed_on: date.value, body: body.value }))
    body.value = ''
}
function prepareGoal() {
  preview.value = {
    title: title.value,
    actor: 'guardian',
    edit: { kind: 'goal', child_key: key.value, title: title.value, intent: intent.value },
  }
}
function prepareAcceptance(goal: FamilyGoal) {
  const actor = 'guardian'
  preview.value = {
    title: goal.title,
    actor,
    edit: { kind: 'accept_goal', goal_id: goal.id, child_key: goal.child_key, actor },
  }
}
async function confirm() {
  const choice = preview.value
  if (choice && (await save(choice.edit))) {
    if (choice.edit.kind === 'goal') title.value = ''
    preview.value = null
  }
}
</script>

<template>
  <section v-if="child" class="card space-y-5 p-4">
    <label class="block font-medium"
      >{{ $t('guardian.planner.child') }}
      <select v-model="key" class="input">
        <option v-for="member in week?.children" :key="member.child_key" :value="member.child_key">
          {{ member.display_name }}
        </option>
      </select>
    </label>
    <section class="space-y-3">
      <h3 class="text-lg font-semibold">{{ $t('guardian.planner.observations') }}</h3>
      <ul v-if="notes?.length" class="space-y-2">
        <li v-for="note in notes" :key="note.id" class="border-s-2 border-border ps-3">
          <time class="text-sm" :datetime="note.observed_on">{{ note.observed_on }}</time>
          <p class="whitespace-pre-wrap break-words">{{ note.body }}</p>
        </li>
      </ul>
      <form class="space-y-2" @submit.prevent="observe">
        <label
          >{{ $t('guardian.planner.day')
          }}<input v-model="date" type="date" :min="start" :max="end" required class="input"
        /></label>
        <AppTextarea v-model="body" required :label="$t('guardian.planner.observation')" />
        <AppButton type="submit" size="sm" variant="outline" :disabled="saving || !body.trim()">{{
          $t('common.actions.save')
        }}</AppButton>
      </form>
    </section>
    <section class="space-y-3 border-t border-border pt-4">
      <h3 class="text-lg font-semibold">{{ $t('guardian.planner.goals') }}</h3>
      <ul class="space-y-2">
        <li v-for="goal in goals" :key="goal.id" class="space-y-1 border-s-2 border-border ps-3">
          <p class="break-words font-medium">{{ goal.title }}</p>
          <p class="text-sm">
            <template v-if="goal.status !== 'proposed'">{{
              $t(`guardian.planner.${goal.authorship}`)
            }}</template>
            <span v-if="goal.authorship === 'shared'"> · </span>
            <template v-if="goal.status === 'proposed' || goal.authorship === 'shared'">{{
              $t(`guardian.planner.${goal.proposed_by}_proposal`)
            }}</template>
          </p>
          <AppButton
            v-if="goal.status === 'proposed' && goal.proposed_by === 'learner'"
            size="sm"
            variant="outline"
            :disabled="saving"
            @click="prepareAcceptance(goal)"
            >{{ $t('guardian.planner.acceptGoal') }}</AppButton
          >
        </li>
      </ul>
      <form class="space-y-2" @submit.prevent="prepareGoal">
        <AppInput v-model="title" required :label="$t('guardian.planner.goalTitle')" />
        <select v-model="intent" :aria-label="$t('guardian.planner.goals')" class="input">
          <option v-for="value in intents" :key="value" :value="value">
            {{ $t(`guardian.planner.${value}`) }}
          </option>
        </select>
        <AppButton type="submit" size="sm" variant="outline" :disabled="!title.trim() || saving">{{
          $t('common.actions.continue')
        }}</AppButton>
      </form>
    </section>
    <AppModal :open="!!preview" :title="$t('guardian.planner.goalTitle')" @close="preview = null">
      <div v-if="preview" class="space-y-4">
        <p>
          {{
            preview.actor === 'learner'
              ? $t('guardian.planner.learnerConfirm', { name: child.display_name })
              : $t('guardian.planner.guardianConfirm', { name: child.display_name })
          }}
        </p>
        <p class="font-semibold">{{ preview.title }}</p>
        <p>
          {{
            preview.edit.kind === 'goal'
              ? $t(`guardian.planner.${preview.edit.intent}`)
              : $t('guardian.planner.acceptGoal')
          }}
        </p>
        <p v-if="failed" role="alert">{{ $t('guardian.planner.error') }}</p>
        <AppButton :disabled="saving" @click="confirm">{{ $t('common.actions.confirm') }}</AppButton>
      </div>
    </AppModal>
  </section>
</template>
