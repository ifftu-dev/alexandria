/**
 * The candidate's interviews: invitations and offers waiting for an answer,
 * the answers this device sent (history, with the accepted interviews still
 * ahead), and the organisation panel seats held on this device.
 *
 * One module-level state, shared by the Interviews page and the Home card,
 * so both show the same thing and an answer given on the page shows on Home.
 *
 * Each source is settled on its own: one that fails becomes a problem line
 * instead of hiding the others. Problems are deduplicated, since one
 * unreachable Cloud fails both Cloud calls.
 */
import { computed, readonly, ref, type DeepReadonly } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { upcomingInterviews, type InvitationAnswer } from '@/utils/candidateInterviews'
import type { CloudPull, HeldPanelSeat, HiringRecord, OrgInterview, OrgOffer } from '@/types'

const invitations = ref<OrgInterview[]>([])
const offers = ref<OrgOffer[]>([])
const history = ref<HiringRecord[]>([])
const seats = ref<HeldPanelSeat[]>([])
const problems = ref<string[]>([])
const loading = ref(false)
/** At least one refresh has finished, so "nothing here" can be said. */
const loaded = ref(false)
const now = ref(Date.now())
let revision = 0

const upcoming = computed(() => upcomingInterviews(history.value, now.value))
const next = computed(() => upcoming.value[0] ?? null)
/** Something the candidate should see on Home: an invitation to answer or an interview ahead. */
const hasSomething = computed(() => invitations.value.length > 0 || upcoming.value.length > 0)

export function useCandidateInterviews() {
  const { invoke } = useLocalApi()

  async function refresh(): Promise<void> {
    const generation = ++revision
    loading.value = true
    now.value = Date.now()
    const [i, o, h, s] = await Promise.allSettled([
      invoke<CloudPull<OrgInterview>>('hiring_interviews'),
      invoke<CloudPull<OrgOffer>>('hiring_offers'),
      invoke<HiringRecord[]>('hiring_history'),
      invoke<HeldPanelSeat[]>('interview_panel_seats'),
    ])
    if (generation !== revision) return
    const found: string[] = []
    const take = <T,>(result: PromiseSettledResult<CloudPull<T>>): T[] => {
      if (result.status === 'rejected') {
        found.push(String(result.reason))
        return []
      }
      found.push(...result.value.problems.map((p) => p.detail))
      return result.value.items
    }
    invitations.value = take(i)
    offers.value = take(o)
    if (h.status === 'fulfilled') history.value = h.value
    else found.push(String(h.reason))
    if (s.status === 'fulfilled') seats.value = s.value
    else found.push(String(s.reason))
    problems.value = [...new Set(found)]
    loading.value = false
    loaded.value = true
  }

  /** Sign and send the answer to an invitation, then re-read everything. */
  async function answerInvitation(item: DeepReadonly<OrgInterview>, answer: InvitationAnswer): Promise<void> {
    await invoke('hiring_interview_respond', {
      directoryUrl: item.directory_url,
      invite: item.invite,
      orgProof: item.orgProof,
      decision: answer.decision,
      chosenSlot: answer.decision === 'accept' ? answer.chosenSlot : null,
      note: answer.note,
      declineReason: answer.declineReason,
    })
    await refresh()
  }

  async function answerOffer(item: DeepReadonly<OrgOffer>, decision: 'accept' | 'decline', note: string | null): Promise<void> {
    await invoke('hiring_offer_respond', {
      directoryUrl: item.directory_url,
      offer: item.offer,
      orgProof: item.orgProof,
      decision,
      note,
    })
    await refresh()
  }

  /** Move the clock the countdowns read. */
  function tick(): void {
    now.value = Date.now()
  }

  return {
    invitations: readonly(invitations),
    offers: readonly(offers),
    history: readonly(history),
    seats: readonly(seats),
    problems: readonly(problems),
    loading: readonly(loading),
    loaded: readonly(loaded),
    now: readonly(now),
    upcoming,
    next,
    hasSomething,
    refresh,
    answerInvitation,
    answerOffer,
    tick,
  }
}
