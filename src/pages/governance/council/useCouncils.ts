// Test councils for the Community screens. See the Rust `council` module.
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import type { Composer } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked } from '@/composables/useProfiles'
import { useSkillAtlas } from '@/composables/useSkillAtlas'
import type { CouncilAssessment, CouncilBallot, CouncilChange, CouncilPerson, CouncilProposal, CouncilProposalDraft, CouncilReport, CouncilReportAction, CouncilReportOptions, CouncilReportPair, CouncilView, CouncilsView } from '@/types'

type Translate = Composer['t']

const view = ref<CouncilsView | null>(null)
const failure = ref('')
const busy = ref(false)
let ticket = 0
/** The decisions the skill map was last loaded with. */
let applied = ''

// The next profile on this device is another person.
onProfileLocked(() => { ticket++; view.value = null; failure.value = ''; applied = '' })

const ERROR_KEYS: Record<string, string> = {
  'council.inactive': 'governance.errors.inactive',
  'council.not_member': 'governance.errors.notMember',
  'council.not_found': 'governance.errors.notFound',
  'council.not_voting': 'governance.errors.notVoting',
  'council.already_voted': 'governance.errors.alreadyVoted',
  'council.closed': 'governance.errors.closed',
  'council.invalid': 'governance.errors.invalid',
  'council.name_taken': 'governance.errors.nameTaken',
  'council.full': 'governance.errors.full',
  'council.too_large': 'governance.errors.tooLarge',
  'council.paused': 'governance.errors.paused',
  'council.already_reported': 'governance.errors.alreadyReported',
}

/** The translation key for a backend error code; unknown errors read as generic. */
export function errorKey(error: unknown): string {
  return ERROR_KEYS[String(error).replace(/^Error:\s*/, '')] ?? 'governance.errors.generic'
}

/** Votes and comments from other devices arrive while a screen is open. */
const RELOAD_MS = 15_000

export function useCouncils() {
  const { invoke } = useLocalApi()
  const route = useRoute()

  async function load() {
    const mine = ++ticket
    try {
      const next = await invoke<CouncilsView>('council_list')
      if (mine !== ticket) return
      view.value = next
      failure.value = ''
      // Listing councils can apply a decision, which adds to the skill map.
      const decisions = next.councils.filter(c => c.following)
        .flatMap(c => c.proposals.filter(p => p.status === 'passed').map(p => p.id)).sort().join()
      if (decisions !== applied) {
        applied = decisions
        void useSkillAtlas().refresh('council')
      }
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

  let timer: ReturnType<typeof setInterval> | undefined
  onMounted(() => {
    void load()
    timer = setInterval(() => { if (!busy.value) void load() }, RELOAD_MS)
  })
  onUnmounted(() => clearInterval(timer))

  const councils = computed(() => view.value?.councils ?? [])
  /** The council named in the address, or the first one. */
  const council = computed(() => councils.value.find(c => c.id === route.query.council) ?? councils.value[0])

  return {
    view: computed(() => view.value),
    now: computed(() => view.value?.now ?? 0),
    councils,
    council,
    failure: computed(() => failure.value),
    busy: computed(() => busy.value),
    setUp: (password: string, short: boolean) => run(() => invoke<void>('council_set_up', { password, short })),
    follow: (councilId: string, following: boolean) => run(() => invoke<void>('council_follow', { councilId, following })),
    forget: (councilId: string) => run(() => invoke<void>('council_forget', { councilId })),
    vote: (councilId: string, proposalId: string, ballot: CouncilBallot) => run(() => invoke<string>('council_vote', { councilId, proposalId, ballot })),
    comment: (councilId: string, proposalId: string, body: string, parentId?: string) => run(() => invoke<string>('council_comment', { councilId, proposalId, parentId: parentId ?? null, body })),
    propose: (councilId: string, draft: CouncilProposalDraft, summary: string) => run(() => invoke<string>('council_propose', { councilId, draft, summary })),
    openVoting: (councilId: string, proposalId: string) => run(() => invoke<string>('council_open_voting', { councilId, proposalId })),
    reportOptions: (courseId: string) => invoke<CouncilReportOptions>('council_report_options', { courseId }),
    report: (councilId: string, courseCid: string, sourceCid: string, matches: CouncilReportPair[], statement: string) => run(() => invoke<string>('council_report', { councilId, courseCid, sourceCid, matches, statement })),
    act: (councilId: string, reportId: string, action: CouncilReportAction) => run(() => invoke<void>('council_report_act', { councilId, reportId, action })),
    assessments: (councilId: string) => invoke<CouncilAssessment[]>('council_assessments', { councilId }),
  }
}

/** Display name → @username → a neutral label. Never an id. */
export function personName(t: Translate, person: CouncilPerson | undefined): string {
  return person?.display_name ?? (person?.username ? `@${person.username}` : t(person?.is_you ? 'governance.you' : 'governance.someone'))
}

export function personById(council: CouncilView, id: string): CouncilPerson | undefined {
  return council.people.find(p => p.id === id)
}

export function members(council: CouncilView): CouncilPerson[] {
  return council.people.filter(p => p.seat !== null)
}

export type ProposalKind = 'taxonomy' | 'pass_mark'
export const kindOf = (change: CouncilChange): ProposalKind => (change.adds === 'pass_mark' ? 'pass_mark' : 'taxonomy')

/** A proposal's title, written from what it changes. */
export function changeTitle(t: Translate, change: CouncilChange, council: CouncilView): string {
  switch (change.adds) {
    case 'pass_mark': return t(change.to_percent > change.from_percent ? 'governance.title.raise' : 'governance.title.lower', { assessment: change.assessment, percent: change.to_percent })
    case 'subject': return t('governance.title.addSubject', { name: change.name, field: council.name })
    case 'skill': return t('governance.title.addSkill', { name: change.name, subject: change.subject })
  }
}

/** This profile's vote on a proposal, if it holds a seat. */
export function myVote(council: CouncilView, proposal: CouncilProposal) {
  const you = council.people.find(person => person.is_you)
  return proposal.votes.find(vote => vote.person_id === you?.id)
}

export interface Tally { yes: number; no: number; abstain: number; pending: number }

/** Votes that count: the ones in the signed result, or cast in time so far.
 *  Once voting is over, a missing vote is an abstention. */
export function tally(proposal: CouncilProposal): Tally {
  const count = (ballot: CouncilBallot) => proposal.votes.filter(v => v.counted && v.ballot === ballot).length
  const [yes, no, abstain] = [count('for'), count('against'), count('abstain')]
  const missing = proposal.votes.length - yes - no - abstain
  return proposal.status === 'voting' ? { yes, no, abstain, pending: missing } : { yes, no, abstain: abstain + missing, pending: 0 }
}

const CLOSED_STAGES = ['ruled', 'no_ruling', 'withdrawn']
export const reportClosed = (report: CouncilReport) => CLOSED_STAGES.includes(report.stage) && !report.can.includes('check')
/** Whether the council's "copied" or "needs credit" ruling still counts. */
export const reportUpheld = (report: CouncilReport) => report.stage === 'ruled' && report.ruling?.finding !== 'not_copied' && !report.appeal?.overturned
/** The one thing a report asks of the reader, if any. */
export const reportNeeds = (report: CouncilReport) => (['review', 'decide', 'check', 'ask', 'reply'] as const).find(what => report.can.includes(what))

export const decided = (proposal: CouncilProposal) => proposal.status === 'passed' || proposal.status === 'rejected'
