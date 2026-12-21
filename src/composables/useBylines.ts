import { useI18n } from 'vue-i18n'
import { useDisplayNames } from '@/composables/useDisplayNames'
import { bylineFor, type Byline, type BylinePerson, type FreshName } from '@/utils/byline'

/** What the people on a card do: names the neutral label and the accessible label. */
export type BylineRole = 'instructor' | 'host' | 'author' | 'owner' | 'member'

// DIDs every byline on screen asked for in this tick, resolved in one call.
const queued = new Set<string>()
let flushing: Promise<void> | null = null

/**
 * Bylines for content cards: the snapshot names that came with the content,
 * a fresher locally known name for the same DID when there is one, and the
 * translated neutral label otherwise.
 */
export function useBylines() {
  const { t } = useI18n()
  const names = useDisplayNames()

  function fresh(did: string): FreshName | null {
    const displayName = names.hasName(did) ? names.displayName(did) : null
    const username = names.username(did)
    return displayName || username ? { displayName, username } : null
  }

  function byline(people: ReadonlyArray<BylinePerson | null | undefined>, role: BylineRole, resolveNames = true): Byline {
    const pair = (first: string, second: string) => t('common.byline.pair', { first, second })
    return bylineFor(people, {
      fallback: t(`common.byline.fallback.${role}`),
      pair,
      more: (first, count) => t('common.byline.more', { first, count }),
      list: all => (all.length < 2 ? all.join('') : pair(all.slice(0, -1).join(t('common.byline.separator')), all[all.length - 1]!)),
    }, resolveNames ? fresh : undefined)
  }

  function ariaLabel(full: string, role: BylineRole): string {
    return t(`common.byline.label.${role}`, { names: full })
  }

  /** Look up fresher names for these people; bylines on screen batch into one call. */
  function ensure(people: ReadonlyArray<BylinePerson | null | undefined>): Promise<void> {
    for (const person of people) if (person?.did) queued.add(person.did)
    if (!flushing) {
      flushing = Promise.resolve().then(async () => {
        const dids = [...queued]
        queued.clear()
        flushing = null
        if (dids.length) await names.ensureNames(dids)
      })
    }
    return flushing
  }

  return { byline, ariaLabel, ensure }
}
