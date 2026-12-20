import { useI18n } from 'vue-i18n'
import { useDisplayNames } from '@/composables/useDisplayNames'

/**
 * A learner's name for review and endorsement screens: display name, else
 * @username, else the neutral label. A DID is never a name.
 */
export function useLearnerName() {
  const { t } = useI18n()
  const names = useDisplayNames()

  function ensure(...dids: Array<string | null | undefined>): Promise<void> {
    return names.ensureNames(dids)
  }

  function of(did: string | null | undefined): string {
    if (did && names.hasName(did)) return names.displayName(did)
    const handle = names.username(did)
    return handle ? `@${handle}` : t('common.people.someLearner')
  }

  return { ensure, of }
}
