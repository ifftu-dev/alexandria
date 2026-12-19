import { onBeforeUnmount, ref } from 'vue'

/** Matches the layout that shows the bottom tab bar, including resized windows. */
export function usePhoneLayout() {
  // Environments without media queries (unit tests) get the desktop layout.
  if (typeof window.matchMedia !== 'function') return ref(false)
  const desktop = window.matchMedia('(min-width: 768px)')
  const phone = ref(!desktop.matches)
  const update = (event: MediaQueryListEvent) => { phone.value = !event.matches }
  desktop.addEventListener('change', update)
  onBeforeUnmount(() => desktop.removeEventListener('change', update))
  return phone
}
