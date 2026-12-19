import { computed, readonly, ref, shallowRef } from 'vue'
import { useCredentials } from '@/composables/useCredentials'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked } from '@/composables/useProfiles'
import { provenBloomBySkill } from '@/composables/useSkillGraphState'
import { classNameOf } from '@/components/credential/credentialKind'
import type { CredentialAnchorState, DerivedSkillState, SkillInfo, VerifiableCredential } from '@/types'
import { bloomRank } from '@/utils/bloom'

/**
 * The learner's skills and the credentials behind them, as the Skills &
 * Credentials page shows them: one shared snapshot so the header, summary,
 * tabs and panels count the same things.
 */

export type PortfolioPhase = 'idle' | 'loading' | 'ready' | 'error'

const phase = ref<PortfolioPhase>('idle')
const recomputing = ref(false)
const localDid = ref<string | null>(null)
const derived = shallowRef<DerivedSkillState[]>([])
const credentials = shallowRef<VerifiableCredential[]>([])
const anchors = shallowRef<ReadonlyMap<string, CredentialAnchorState>>(new Map())
const skills = shallowRef<ReadonlyMap<string, SkillInfo>>(new Map())
let generation = 0
let inFlight: Promise<void> | null = null

onProfileLocked(() => {
  generation++
  inFlight = null
  phase.value = 'idle'
  recomputing.value = false
  localDid.value = null
  derived.value = []
  credentials.value = []
  anchors.value = new Map()
  skills.value = new Map()
})

const credById = computed(() => new Map(credentials.value.flatMap(vc => (vc.id ? [[vc.id, vc] as const] : []))))
/** Credentials about this learner: what the Credentials tab lists and Share offers. */
const held = computed(() => credentials.value.filter(vc => !!vc.id && (!localDid.value || vc.credentialSubject?.id === localDid.value)))

function sourcesOf(state: DerivedSkillState): VerifiableCredential[] {
  return state.sources.map(id => credById.value.get(id)).filter((vc): vc is VerifiableCredential => !!vc)
}
/** Backed by at least one credential the learner did not write about themself. */
function isVerified(state: DerivedSkillState): boolean {
  return sourcesOf(state).some(vc => classNameOf(vc.type) !== 'SelfAssertion')
}
/** Highest Bloom rank a skill's own sources evidence, or null when none is loaded. */
function earnedRank(state: DerivedSkillState): number | null {
  return provenBloomBySkill(sourcesOf(state)).get(state.skill_id) ?? null
}
function skillName(id: string): string {
  return skills.value.get(id)?.name ?? id
}
function aimRank(id: string): number | null {
  const skill = skills.value.get(id)
  return skill ? bloomRank(skill.bloom_level) : null
}

const verified = computed(() => derived.value.filter(isVerified))
const selfReported = computed(() => derived.value.filter(state => !isVerified(state)))

async function fetchAll(force: boolean, ticket: number): Promise<void> {
  const { invoke } = useLocalApi()
  const api = useCredentials()
  const did = await invoke<string | null>('get_local_did')
  const skillList = await invoke<SkillInfo[]>('list_skills', {})
  const list = await api.list()
  if (!list) throw new Error(api.error.value ?? 'credentials')
  const anchorList = (await api.listAnchors()) ?? []
  // Only a successful empty read means the cache needs building.
  let states = did ? await api.listDerivedStates(did) : []
  if (did && states && (force || states.length === 0)) {
    const count = await api.recomputeAll()
    states = count === null ? null : await api.listDerivedStates(did)
  }
  if (states === null) throw new Error(api.error.value ?? 'derived')
  if (ticket !== generation) return
  localDid.value = did
  skills.value = new Map(skillList.map(skill => [skill.id, skill]))
  credentials.value = list
  anchors.value = new Map(anchorList.map(anchor => [anchor.credential_id, anchor]))
  derived.value = states
}

/** Reads everything again; `force` rebuilds the derived skill states first. */
function refresh(force = false): Promise<void> {
  if (inFlight && !force) return inFlight
  const ticket = generation
  if (phase.value !== 'ready') phase.value = 'loading'
  const run = fetchAll(force, ticket).then(
    () => { if (ticket === generation) phase.value = 'ready' },
    () => { if (ticket === generation) phase.value = 'error' },
  ).finally(() => { if (inFlight === run) inFlight = null })
  inFlight = run
  return run
}

async function recompute(): Promise<void> {
  recomputing.value = true
  try { await refresh(true) } finally { recomputing.value = false }
}

export function useSkillPortfolio() {
  return {
    phase: readonly(phase),
    recomputing: readonly(recomputing),
    localDid: readonly(localDid),
    derived: computed(() => derived.value),
    credentials: computed(() => credentials.value),
    anchors: computed(() => anchors.value),
    held, verified, selfReported,
    refresh, recompute,
    sourcesOf, isVerified, earnedRank, skillName, aimRank,
  }
}
