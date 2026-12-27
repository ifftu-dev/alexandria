import { ref, watch, type Ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { onProfileLocked } from './useProfiles'

// The section each phone hub was left on, so its tab returns there.
const lastSection = new Map<string, string>()
onProfileLocked(() => lastSection.clear())

/**
 * The open section of a phone hub, kept in `?tab=`. Arriving at the bare path
 * reopens the section left last; the bare path again while the hub is open
 * (its tab tapped twice) goes to the first section.
 */
export function useHubTab<K extends string>(path: string, keys: readonly [K, ...K[]]): { tab: Readonly<Ref<K>>, select: (key: string) => void } {
  const route = useRoute()
  const router = useRouter()
  const known = (value: unknown) => keys.find((key) => key === value)

  const asked = known(route.query.tab)
  const tab = ref(asked ?? known(lastSection.get(path)) ?? keys[0]) as Ref<K>

  function select(key: string) {
    void router.replace({ path, query: { tab: key } })
  }
  if (!asked && tab.value !== keys[0]) select(tab.value)

  watch(() => [route.path, route.query.tab] as const, ([at, value]) => {
    // Leaving for another page must not switch the section on the way out.
    if (at.replace(/\/$/, '') !== path) return
    tab.value = known(value) ?? keys[0]
  })
  watch(tab, (key) => lastSection.set(path, key), { immediate: true })

  return { tab, select }
}
