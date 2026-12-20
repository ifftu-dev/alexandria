import { computed } from 'vue'
import { useSetting, useSettings } from './useSettings'

/** Whether organisations are on; openings are read from Cloud only then. Unknown counts as on. */
export function useOrganisationsOn() {
  void useSettings().initialize().catch(() => undefined)
  const setting = useSetting<boolean>('organisations.enabled')
  return computed(() => setting.ref.value !== false)
}

/** A refusal because organisations are off on this device. */
export const organisationsOff = (cause: unknown) => String(cause).includes('organisations_off')
