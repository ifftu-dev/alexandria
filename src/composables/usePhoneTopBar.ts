import { computed, onScopeDispose, readonly, shallowRef } from 'vue'

interface PhonePage {
  /** Leave out to keep the route's own title. */
  title?: string
  backTo?: string
  /** For a page whose Back is more than one address. */
  back?: () => void
}

const current = shallowRef<() => PhonePage>()
const page = computed(() => current.value?.())

/** A routed page owns its override until it leaves the shell. */
export function usePhoneTopBar(providePage?: () => PhonePage) {
  if (providePage) {
    current.value = providePage
    onScopeDispose(() => {
      if (current.value === providePage) current.value = undefined
    })
  }
  return readonly(page)
}
