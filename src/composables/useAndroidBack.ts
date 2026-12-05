import { watch, type WatchSource } from 'vue'
import { onBackButtonPress } from '@tauri-apps/api/app'
import { isAndroid } from './usePlatform'

// Tauri broadcasts Back to every registered listener. Only the topmost open
// surface should receive it, and an empty stack must restore native history.
const handlers: (() => void)[] = []
let registration: ReturnType<typeof onBackButtonPress> | undefined

export function useAndroidBack(active: WatchSource<boolean>, handleBack: () => void) {
  if (!isAndroid) return

  watch(active, (enabled, _, onCleanup) => {
    if (!enabled) return
    handlers.push(handleBack)
    if (!registration) {
      const pending = onBackButtonPress(() => {
        if (registration === pending) handlers[handlers.length - 1]?.()
      })
      registration = pending
      void pending.catch(error => {
        if (registration === pending) registration = undefined
        console.error('Failed to register Android Back:', error)
      })
    }

    onCleanup(() => {
      handlers.splice(handlers.indexOf(handleBack), 1)
      if (handlers.length || !registration) return
      // The sheet can disappear while the native registration is in flight.
      const pending = registration
      registration = undefined
      void pending.then(listener => listener.unregister()).catch(error => console.error('Failed to remove Android Back listener:', error))
    })
  }, { immediate: true })
}
