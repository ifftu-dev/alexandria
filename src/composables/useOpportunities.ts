// Opportunities: openings the learner opened, kept on this device.
//
// Reading an opening is an anonymous request to the Cloud it came from; the
// copy never syncs. Opening one waits in `staged` while the opportunity page
// reads it, so the page can show loading and failure, and an invitation
// token never travels in a route.

import { readonly, ref, shallowRef } from 'vue'
import { useLocalApi } from './useLocalApi'
import { useGoals } from './useGoals'
import type {
  DirectoryPage,
  Goal,
  GoalResolution,
  KnownOrganisation,
  Opportunity,
  OpportunityDetail,
  OpportunityGap,
  OpportunityLinkCheck,
  OpportunitySource,
} from '@/types'

/** A listing to read: the parts an `opportunity` link names. */
export interface OpeningRequest {
  cloud: string
  org: string
  listing: string
  invite?: string
  source: OpportunitySource
}

/** The in-app route that reads a staged opening. */
export const OPENING_PATH = '/opportunities/open'

const opportunities = ref<Opportunity[]>([])
const loaded = ref(false)
const staged = shallowRef<OpeningRequest | null>(null)

/** The goal identity of an opening: Cloud origin and listing id. */
export function openingKey(o: Pick<Opportunity, 'cloud_origin' | 'listing_id'>): string {
  return `${o.cloud_origin}/${o.listing_id}`
}

/** The `opportunity` link for an opening, without any invitation. */
export function openingLink(o: Pick<Opportunity, 'cloud_origin' | 'org_id' | 'listing_id'>): string {
  const query = new URLSearchParams({ cloud: o.cloud_origin, org: o.org_id, listing: o.listing_id })
  return `alexandria://opportunity?${query.toString()}`
}

export function useOpportunities() {
  const { invoke } = useLocalApi()
  const goals = useGoals()

  async function load(): Promise<Opportunity[]> {
    opportunities.value = await invoke<Opportunity[]>('opportunity_list')
    loaded.value = true
    return opportunities.value
  }

  function replace(item: Opportunity): void {
    const rest = opportunities.value.filter((o) => o.id !== item.id)
    opportunities.value = [item, ...rest].sort((a, b) => b.opened_at.localeCompare(a.opened_at))
  }

  /** Keep the goal of a closed opening labelled closed. */
  async function followClosure(item: Opportunity): Promise<void> {
    if (item.closed_at) await goals.markOpeningClosed(openingKey(item), item.closed_at)
  }

  function checkLink(request: Pick<OpeningRequest, 'cloud' | 'org' | 'listing'>): Promise<OpportunityLinkCheck> {
    return invoke<OpportunityLinkCheck>('opportunity_check_link', { ...request })
  }

  /** Hold a listing for the opportunity page to read. */
  function stage(request: OpeningRequest): void {
    staged.value = request
  }

  /** Read the staged listing (once) and keep it. */
  async function openStaged(): Promise<OpportunityDetail | null> {
    const request = staged.value
    if (!request) return null
    const detail = await invoke<OpportunityDetail>('opportunity_open', {
      cloud: request.cloud,
      org: request.org,
      listing: request.listing,
      invite: request.invite ?? null,
      source: request.source,
    })
    if (staged.value === request) staged.value = null
    replace(detail.opportunity)
    await followClosure(detail.opportunity)
    return detail
  }

  async function get(id: string): Promise<OpportunityDetail> {
    return invoke<OpportunityDetail>('opportunity_get', { id })
  }

  /** Read the listing again; a closed or withdrawn one comes back closed. */
  async function refresh(id: string): Promise<OpportunityDetail> {
    const detail = await invoke<OpportunityDetail>('opportunity_refresh', { id })
    replace(detail.opportunity)
    await followClosure(detail.opportunity)
    return detail
  }

  /** Deletes the local copy and nothing else. A goal made from it stays. */
  async function remove(id: string): Promise<void> {
    await invoke('opportunity_remove', { id })
    opportunities.value = opportunities.value.filter((o) => o.id !== id)
  }

  function directory(org: string, cloud?: string | null, offset = 0): Promise<DirectoryPage> {
    return invoke<DirectoryPage>('opportunity_directory', { cloud: cloud ?? null, org, offset })
  }

  function knownOrganisations(): Promise<KnownOrganisation[]> {
    return invoke<KnownOrganisation[]>('opportunity_known_organisations')
  }

  function gap(id: string): Promise<OpportunityGap> {
    return invoke<OpportunityGap>('opportunity_gap', { id })
  }

  function goalFor(item: Pick<Opportunity, 'cloud_origin' | 'listing_id'>): Goal | undefined {
    return goals.goalForOpening(openingKey(item))
  }

  /** Make the opening a goal: every asked skill, through the goals machinery. */
  async function makeGoal(item: Opportunity): Promise<Goal> {
    const existing = goalFor(item)
    if (existing) return existing
    const resolved = await invoke<GoalResolution>('resolve_goal', {
      input: { kind: 'opportunity', opportunity_id: item.id },
    })
    const goal = await goals.addGoal({
      label: resolved.label,
      goalSkillIds: resolved.goal_skill_ids,
      kind: 'opportunity',
      sourceKey: openingKey(item),
      sourceUrl: openingLink(item),
      resolutionProvenance: 'opportunity',
    })
    await followClosure(item)
    return goal
  }

  /** The local copy behind an opening's goal, when this device has one. */
  function forGoal(goal: Goal): Opportunity | undefined {
    if (goal.kind !== 'opportunity' || !goal.source_key) return undefined
    return opportunities.value.find((o) => openingKey(o) === goal.source_key)
  }

  return {
    opportunities: readonly(opportunities),
    loaded: readonly(loaded),
    staged: readonly(staged),
    load,
    checkLink,
    stage,
    openStaged,
    get,
    refresh,
    remove,
    directory,
    knownOrganisations,
    gap,
    goalFor,
    makeGoal,
    forGoal,
  }
}
