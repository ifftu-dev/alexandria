// One moment, held in memory only: the first Home after onboarding. Home shows
// the lit lighthouse and one next step until the learner takes it or closes it.
import { readonly, ref } from 'vue'

const arriving = ref(false)

export function useArrival() {
  return {
    arriving: readonly(arriving),
    begin: () => { arriving.value = true },
    end: () => { arriving.value = false },
  }
}
