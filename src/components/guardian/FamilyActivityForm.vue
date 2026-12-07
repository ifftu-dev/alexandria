<script setup lang="ts">
import { computed, ref } from 'vue'
import { AppButton, AppModal, AppTextarea } from '@/components/ui'
import { useFamilyPlanner } from '@/composables/useFamilyPlanner'
import type { PlannerChild } from '@/types'

const props = defineProps<{
  children: readonly PlannerChild[]
  start: string
  end: string
  defaultDay: string
}>()
const { save, saving, failed } = useFamilyPlanner()
const open = ref(false)
const title = ref('')
const day = ref(props.defaultDay)
const duration = ref(15)
const materials = ref('')
const roles = ref(
  props.children.map((child) => ({
    child_key: child.child_key,
    selected: false,
    role_title: '',
    role_prompt: '',
  })),
)
const selected = computed(() => roles.value.filter((r) => r.selected))
function show() {
  roles.value = props.children.map(
    (c) =>
      roles.value.find((r) => r.child_key === c.child_key) ?? {
        child_key: c.child_key,
        selected: false,
        role_title: '',
        role_prompt: '',
      },
  )
  open.value = true
}
async function submit() {
  const saved = await save({
    kind: 'plan',
    title: title.value.trim(),
    scheduled_day: day.value,
    duration_minutes: duration.value,
    materials: materials.value
      .split('\n')
      .map((s) => s.trim())
      .filter(Boolean),
    roles: selected.value.map(({ child_key, role_title, role_prompt }) => ({
      child_key,
      role_title,
      role_prompt,
    })),
  })
  if (saved) {
    open.value = false
    title.value = ''
    materials.value = ''
    duration.value = 15
    roles.value = []
  }
}
</script>

<template>
  <AppButton @click="show">{{ $t('guardian.planner.plan') }}</AppButton>
  <AppModal :open="open" :title="$t('guardian.planner.plan')" @close="open = false">
    <form class="space-y-4" @submit.prevent="submit">
      <label class="block"
        >{{ $t('guardian.planner.activityTitle') }}<input v-model="title" name="title" class="input" required
      /></label>
      <div class="grid gap-3 sm:grid-cols-2">
        <label
          >{{ $t('guardian.planner.day')
          }}<input v-model="day" type="date" :min="start" :max="end" class="input" required
        /></label>
        <label
          >{{ $t('guardian.planner.duration')
          }}<input v-model.number="duration" type="number" min="0" step="1" class="input" required
        /></label>
      </div>
      <AppTextarea v-model="materials" :label="$t('guardian.planner.materials')" />
      <fieldset v-for="r in roles" :key="r.child_key" class="space-y-2 border-t border-border pt-2">
        <label class="flex items-center gap-2"
          ><input v-model="r.selected" type="checkbox" />{{
            children.find((c) => c.child_key === r.child_key)?.display_name
          }}</label
        >
        <template v-if="r.selected">
          <label class="block"
            >{{ $t('guardian.planner.roleTitle')
            }}<input v-model="r.role_title" name="role" class="input" required
          /></label>
          <label class="block"
            >{{ $t('guardian.planner.rolePrompt') }}<input v-model="r.role_prompt" class="input"
          /></label>
        </template>
      </fieldset>
      <p v-if="failed" role="alert">{{ $t('guardian.planner.error') }}</p>
      <AppButton type="submit" :disabled="saving || !selected.length">{{
        $t('common.actions.save')
      }}</AppButton>
    </form>
  </AppModal>
</template>
