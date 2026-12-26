import { onBeforeUnmount, onScopeDispose, ref } from 'vue'
import { usePlatform } from './usePlatform'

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

/**
 * The app shell's phone layout: the top bar names the page and holds Back.
 * It covers a phone rotated onto its long edge. A short desktop window keeps
 * its own bar, so only width counts there.
 */
export function usePhoneShell() {
  if (typeof window.matchMedia !== 'function') return ref(false)
  const { isMobilePlatform, platform } = usePlatform()
  const rotated = isMobilePlatform || platform === 'unknown'
    ? ', (width < 1024px) and (height < 768px) and (orientation: landscape)' : ''
  const query = window.matchMedia(`(width < 768px)${rotated}`)
  const phone = ref(query.matches)
  const update = () => { phone.value = query.matches }
  query.addEventListener('change', update)
  onScopeDispose(() => query.removeEventListener('change', update))
  return phone
}
