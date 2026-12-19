// Demo governance state for the Community screens. Test networks only; the
// whole demo (this folder, `governance` locale files, the Rust
// `demo_governance` module and its tables) is removable in one change.
import { computed, ref } from 'vue'
import type { Composer } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import type { DemoBallot, DemoGovernanceView, DemoPerson, DemoProposal, DemoProposalDraft } from '@/types'

type Translate = Composer['t']

const view = ref<DemoGovernanceView | null>(null)
const failure = ref('')
const busy = ref(false)
let ticket = 0

const ERROR_KEYS: Record<string, string> = {
  'demo_governance.inactive': 'governance.errors.inactive',
  'demo_governance.not_member': 'governance.errors.notMember',
  'demo_governance.not_found': 'governance.errors.notFound',
  'demo_governance.not_voting': 'governance.errors.notVoting',
  'demo_governance.already_voted': 'governance.errors.alreadyVoted',
  'demo_governance.closed': 'governance.errors.closed',
  'demo_governance.invalid': 'governance.errors.invalid',
  'demo_governance.name_taken': 'governance.errors.nameTaken',
}

/** The translation key for a backend error code; unknown errors read as generic. */
export function errorKey(error: unknown): string {
  return ERROR_KEYS[String(error).replace(/^Error:\s*/, '')] ?? 'governance.errors.generic'
}

export function useDemoGovernance() {
  const { invoke } = useLocalApi()

  async function load() {
    const mine = ++ticket
    try {
      const next = await invoke<DemoGovernanceView>('demo_governance_view')
      if (mine === ticket) { view.value = next; failure.value = '' }
    } catch (e) {
      if (mine === ticket) failure.value = errorKey(e)
    }
  }

  async function run<T>(call: () => Promise<T>): Promise<T> {
    busy.value = true
    failure.value = ''
    try {
      const result = await call()
      await load()
      return result
    } catch (e) {
      failure.value = errorKey(e)
      throw e
    } finally {
      busy.value = false
    }
  }

  return {
    view: computed(() => view.value),
    failure: computed(() => failure.value),
    busy: computed(() => busy.value),
    load,
    vote: (proposalId: string, ballot: DemoBallot) => run(() => invoke<void>('demo_governance_vote', { proposalId, ballot })),
    comment: (proposalId: string, body: string, parentId?: string) => run(() => invoke<string>('demo_governance_comment', { proposalId, parentId: parentId ?? null, body })),
    propose: (draft: DemoProposalDraft) => run(() => invoke<string>('demo_governance_propose', { draft })),
    advance: (proposalId: string) => run(() => invoke<void>('demo_governance_advance', { proposalId })),
    setMember: (member: boolean) => run(() => invoke<void>('demo_governance_set_member', { member })),
    clear: () => run(() => invoke<void>('demo_governance_clear')),
    reset: () => run(() => invoke<void>('demo_governance_reset')),
  }
}

/** Display name → @username → a neutral label. Never an id. */
export function personName(t: Translate, person: DemoPerson | undefined): string {
  if (!person) return t('governance.someone')
  if (person.is_you) return t('governance.you')
  return person.display_name ?? (person.username ? `@${person.username}` : t('governance.someone'))
}

export function personById(v: DemoGovernanceView, id: string): DemoPerson | undefined {
  return v.people.find(p => p.id === id)
}

export function council(v: DemoGovernanceView): DemoPerson[] {
  return v.people.filter(p => p.seat !== null)
}

/** The proposal's title, written from what it changes. */
export function proposalTitle(t: Translate, p: DemoProposal): string {
  const c = p.change
  if (p.kind === 'pass_mark') {
    const key = (c.to_percent ?? 0) > (c.from_percent ?? 0) ? 'governance.title.raise' : 'governance.title.lower'
    return t(key, { assessment: c.assessment ?? '', percent: c.to_percent ?? 0 })
  }
  return c.adds === 'subject'
    ? t('governance.title.addSubject', { name: c.name ?? '', field: c.field ?? '' })
    : t('governance.title.addSkill', { name: c.name ?? '', subject: c.subject ?? '' })
}

/** This device's user's vote on a proposal, if they hold a seat. */
export function myVote(v: DemoGovernanceView, p: DemoProposal) {
  const you = v.people.find(person => person.is_you)
  return you && you.seat !== null ? p.votes.find(vote => vote.person_id === you.id) : undefined
}
