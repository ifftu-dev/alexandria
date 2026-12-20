// Online status for the shell fixture. Fixture people were last on screen a
// fixed number of minutes ago (0 = open now); the backend's rules apply as on
// a device: each person's last seen arrives already rounded to the format
// they chose, and hiding my own last seen hides everyone's. URL switches:
//   pFormat=roughly|recently|exact  the format every fixture person chose
//   pHide                            I hide my last seen
//   pAudience=everyone|shared|nobody who sees my dot
//   presence=all|off                 every place on, or none
//   pChild                           I am a supervised learner (guardian: Priya)
//   pChildAudience, pChildSeen       what the guardian chose for me (with pChild)
//   pKids=<audience>:<seen>,…        what this guardian chose per linked child
import type { SettingEntry } from '@/composables/useSettings'

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>

const MINUTE = 60
const DAY = 86_400
/** Minutes since each fixture person last had Alexandria on screen. */
const AGO: Record<string, number> = {
  'did:fixture:motion': 0,
  'did:fixture:instructor': 0,
  'did:fixture:moderator-tom': 15,
  'did:fixture:tom': 15,
  'did:fixture:member-asha': 0,
  'did:fixture:member-ravi': 187,
  'did:fixture:member-kim': 2 * 1440 + 332,
  'did:fixture:kim': 2 * 1440 + 332,
  // Eight days ago: only Exact time still shows, as a date.
  'did:fixture:member-meera': 8 * 1440 + 300,
  'did:fixture:child-learner-0001': 0,
  'did:fixture:child-learner-0002': 40,
}
const CHILDREN: Record<string, string> = { 'link-fixture': 'did:fixture:child-learner-0001', 'link-fixture-2': 'did:fixture:child-learner-0002' }
const STEP: Record<string, number> = { recently: 6 * 3600, roughly: 5 * MINUTE, exact: MINUTE }
const WINDOW: Record<string, number> = { recently: DAY, roughly: 7 * DAY, exact: 30 * DAY }
const PLACES = ['members', 'chat', 'tutoring', 'team', 'guardian']
const ALL_PLACES = [...PLACES, 'discussions', 'bylines', 'search']

interface Rules { audience: string, last_seen: string }

export function withPresence(base: Invoke, params: URLSearchParams): Invoke {
  const format = params.get('pFormat') ?? 'roughly'
  const mode = params.get('presence')
  const places = mode === 'all' ? ALL_PLACES : mode === 'off' ? [] : PLACES
  const entry = (key: string, kind: SettingEntry['kind'], value: string, current = value): SettingEntry => ({
    key, scope: 'sync', category: 'Privacy', label: key, description: '', kind, default_value: value, current_value: current, is_default: value === current,
  })
  const settings: SettingEntry[] = [
    entry('presence.audience', 'string', 'shared', params.get('pAudience') ?? 'shared'),
    entry('presence.last_seen', 'string', 'roughly'),
    entry('presence.hide_last_seen', 'bool', 'false', params.has('pHide') ? 'true' : 'false'),
    entry('presence.show_in', 'json', JSON.stringify(PLACES), JSON.stringify(places)),
    entry('presence.children_same', 'bool', 'true'),
  ]
  const setting = (key: string) => settings.find(item => item.key === key)
  const childRules: Record<string, Rules> = {}
  for (const [i, spec] of (params.get('pKids') ?? '').split(',').filter(Boolean).entries()) {
    const [audience = 'shared', last_seen = 'hidden'] = spec.split(':')
    childRules[Object.keys(CHILDREN)[i]!] = { audience, last_seen }
  }
  const rulesFor = (linkId: string): Rules => childRules[linkId] ?? { audience: 'shared', last_seen: 'hidden' }
  const myRules: Rules = { audience: params.get('pChildAudience') ?? 'shared', last_seen: params.get('pChildSeen') ?? 'hidden' }

  /** What this device holds about everyone, as `presence_list` returns it. */
  function list() {
    const now = Math.floor(Date.now() / 1000)
    const hides = setting('presence.hide_last_seen')?.current_value === 'true'
    const childByDid = Object.fromEntries(Object.entries(CHILDREN).map(([link, did]) => [did, rulesFor(link)]))
    return Object.entries(AGO).flatMap(([did, minutes]) => {
      const rules = childByDid[did]
      if (rules?.audience === 'nobody') return []
      if (minutes === 0) return [{ did, state: 'open', seen_kind: null, seen_at: null }]
      const kind = rules ? rules.last_seen : format
      if (hides || kind === 'hidden') return []
      const at = now - minutes * MINUTE
      const seenAt = at - (at % STEP[kind]!)
      if (now - seenAt >= WINDOW[kind]!) return []
      return [{ did, state: 'away', seen_kind: kind, seen_at: seenAt }]
    })
  }

  return async (command, args) => {
    switch (command) {
      case 'list_settings': {
        const rest = (await base(command, args)) as SettingEntry[]
        return [...rest.filter(item => !item.key.startsWith('presence.')), ...structuredClone(settings)]
      }
      case 'set_setting':
      case 'reset_setting': {
        const found = setting(String(args?.key))
        if (!found) return base(command, args)
        found.current_value = command === 'set_setting' ? String(args?.value) : found.default_value
        found.is_default = found.current_value === found.default_value
        return null
      }
      case 'presence_set_on_screen': return null
      case 'presence_list': return list()
      case 'presence_mine': {
        if (params.has('pChild')) {
          return { supervised: true, reach: myRules.audience === 'shared' ? 'shared' : myRules.audience === 'guardian' ? 'guardians' : 'nobody',
            last_seen: myRules.last_seen === 'hidden' ? null : myRules.last_seen, rules: myRules, guardian_name: 'Priya' }
        }
        const audience = setting('presence.audience')?.current_value ?? 'shared'
        const hides = setting('presence.hide_last_seen')?.current_value === 'true'
        return { supervised: false, reach: audience, last_seen: hides || audience === 'nobody' ? null : setting('presence.last_seen')?.current_value, rules: null, guardian_name: null }
      }
      case 'presence_child_rules': return structuredClone(rulesFor(String(args?.linkId)))
      case 'presence_set_child_rules': {
        for (const id of (args?.linkIds as string[] | undefined) ?? []) childRules[id] = { audience: String(args?.audience), last_seen: String(args?.lastSeen) }
        return null
      }
      default: return base(command, args)
    }
  }
}
