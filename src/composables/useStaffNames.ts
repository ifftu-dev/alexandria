import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useDisplayNames } from '@/composables/useDisplayNames'
import { onProfileLocked } from '@/composables/useProfiles'

// The active profile's DID, read once per unlock.
const ownDid = ref<string | null>(null)
let loading: Promise<void> | null = null
onProfileLocked(() => { ownDid.value = null; loading = null })

/**
 * Names for the people on a teaching team or review queue: "You" for the
 * active profile, else a display name, else @username, else the neutral
 * label. A DID is never a name.
 */
export function useStaffNames() {
  const { t } = useI18n()
  const { invoke } = useLocalApi()
  const names = useDisplayNames()

  function ensure(dids: ReadonlyArray<string | null | undefined>): Promise<void> {
    loading ??= invoke<string | null>('get_local_did').then(did => { ownDid.value = did }, () => {})
    return Promise.all([loading, names.ensureNames([...dids])]).then(() => {})
  }

  function nameOf(did: string | null | undefined): string {
    if (!did) return t('instructor.workspace.unassigned')
    if (did === ownDid.value) return t('instructor.workspace.you')
    if (names.hasName(did)) return names.displayName(did)
    const handle = names.username(did)
    return handle ? `@${handle}` : t('instructor.workspace.staffMember')
  }

  return { ensure, nameOf, username: names.username, isSelf: (did: string) => did === ownDid.value }
}
