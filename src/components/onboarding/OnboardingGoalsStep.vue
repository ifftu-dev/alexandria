<script setup lang="ts">
// Onboarding's one step for "where are you headed" and "what do you already
// know". Goals are saved the moment they are added; known skills are claimed
// on Continue. The two sections are shared with the Goals page, Home's
// add-goal entry and the skills import page. Under-13s get the young
// variant: school subjects instead of job roles, skills as chips to tap, a
// report card instead of a resume.
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useGoals } from '@/composables/useGoals'
import GoalsSection from '@/components/goals/GoalsSection.vue'
import KnownSkillsSection from '@/components/goals/KnownSkillsSection.vue'

defineProps<{ young: boolean; age: number | null }>()
const emit = defineEmits<{ done: [] }>()

const { t } = useI18n()
const { goals } = useGoals()
const known = ref<InstanceType<typeof KnownSkillsSection> | null>(null)
const skillCount = computed(() => known.value?.skillCount ?? 0)
const claiming = computed(() => known.value?.claiming ?? false)
const busy = computed(() => claiming.value || (known.value?.reading ?? false))

const continueLabel = computed(() => {
  const goalCount = goals.value.length
  const goalPart = t('onboarding.goals.goalCount', { count: goalCount }, goalCount)
  const skillPart = t('onboarding.goals.skillCount', { count: skillCount.value }, skillCount.value)
  if (goalCount && skillCount.value) return t('onboarding.goals.continueBoth', { goals: goalPart, skills: skillPart })
  if (goalCount) return t('onboarding.goals.continueWith', { what: goalPart })
  if (skillCount.value) return t('onboarding.goals.continueWith', { what: skillPart })
  return t('common.actions.continue')
})

async function finish() {
  if (busy.value || !known.value) return
  if (await known.value.claim() !== null) emit('done')
}
</script>

<template>
  <div class="ogs">
    <h1 class="ogs-h">{{ young ? $t('onboarding.goals.headingYoung') : $t('onboarding.goals.heading') }}</h1>
    <p class="ogs-sub">{{ $t('onboarding.goals.subtitle') }}</p>

    <div class="ogs-grid">
      <GoalsSection :young="young" :age="age" :number="1" />
      <KnownSkillsSection ref="known" :young="young" :number="2" />
    </div>

    <footer class="ogs-foot">
      <button type="button" class="ogs-skip" :disabled="claiming" @click="emit('done')">{{ $t('onboarding.goals.skip') }}</button>
      <button type="button" class="ogs-cta" :disabled="busy" :aria-busy="claiming || undefined" @click="finish">{{ continueLabel }}</button>
    </footer>
  </div>
</template>

<style scoped src="@/components/goals/goalSetup.css"></style>
