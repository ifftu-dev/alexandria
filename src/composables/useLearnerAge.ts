// The active learner's age, from the birthdate on their account. Goal and
// skill setup use it for the young (under-13) variant outside onboarding.
import { computed } from 'vue'
import { ageFromBirthdate, isYoungAge } from '@/components/goals/goalOptions'
import { useAccountStatus } from './useAccountStatus'

export function useLearnerAge() {
  const { status, loaded } = useAccountStatus()
  const age = computed(() => ageFromBirthdate(status.value?.birthdate))
  return {
    age,
    young: computed(() => isYoungAge(age.value)),
    /** False until the account has loaded, so a child never sees the adult variant first. */
    ready: loaded,
  }
}
