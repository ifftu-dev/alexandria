#!/usr/bin/env node
// Assert every non-English locale has EXACTLY the English key set, and that
// interpolation placeholders + pluralization branches match the source. Fails
// loudly (non-zero exit) so CI blocks broken translations.
//
//   node scripts/i18n/check-parity.mjs
//
// A missing key is NOT a runtime error: `src/i18n/index.ts` sets
// `fallbackLocale` to English and eager-loads the English catalog, so an
// untranslated string renders in English rather than as a raw key. This check
// exists to stop that fallback becoming invisible and permanent, not to
// pretend the app breaks without it.
//
// PENDING_TRANSLATION below acknowledges key prefixes that are shipped
// English-only on purpose. They are reported as pending and do not fail the
// run; everything else still does, so a NEW accidental gap is caught. Shrink
// this list as translations land — an entry that no longer has gaps is
// reported as stale so it cannot linger after the work is done.

import { readFileSync, readdirSync } from 'node:fs'
import { resolve, dirname, basename } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const localesDir = resolve(here, '../../src/locales')

function leaves(obj, prefix, acc) {
  for (const [k, v] of Object.entries(obj)) {
    const path = prefix ? `${prefix}.${k}` : k
    if (v && typeof v === 'object' && !Array.isArray(v)) leaves(v, path, acc)
    else acc.set(path, String(v))
  }
}

function catalog(loc) {
  const dir = resolve(localesDir, loc)
  const map = new Map()
  for (const file of readdirSync(dir)) {
    if (!file.endsWith('.json')) continue
    const ns = basename(file, '.json')
    leaves(JSON.parse(readFileSync(resolve(dir, file), 'utf8')), ns, map)
  }
  return map
}

// Key prefixes shipped English-only for now. Each needs a reason and an owner
// in the comment, so "temporary" stays visible.
const PENDING_TRANSLATION = [
  // Hosted attempts (assessment hardening ticket 10): English-only until the
  // next learner translation pass; renders via the i18n fallback.
  'learn.hosted',
  'organisations.requests.assessment.assessHosted',
  // Sentinel probes after an attempt (trust profiles ticket 07): English-only
  // until the next learner translation pass; renders via the i18n fallback.
  'learn.assessment.probe',
  // Session-bound attestation note on the assessment result (credential
  // trust ticket 06): English-only until the next learner translation pass.
  'learn.assessment.sessionBoundEvidence',
  // Jev goal entry: English fallback pending the next learner translation pass.
  'goals.picker.learningGoal',
  'goals.picker.goalPlaceholder',
  // Learning-shadow storage disclosure: English-only pilot; translations need review.
  'instructor.studio.decisionRetainShadow',
  'instructor.studio.decisionShadowRetention',
  'instructor.studio.decisionExportShadow',
  'instructor.studio.decisionClearShadow',
  'instructor.studio.decisionShadowCleared',
  // Startup screen for profile data this build refuses. English-only pending
  // a translate pass; renders in English via the i18n fallback.
  'onboarding.incompatibleData.',
  // Explicit diagnostics entry/exit surface. English fallback is temporary
  // pending the next catalog translation and native-speaker review pass.
  'common.diagnostics.',
  // Resume upload with no readable text: English-only until the next
  // learner translation pass; renders via the i18n fallback.
  'skills.bootstrap.noTextFromFile',
  // Talent-index consent surface (EE Phase 2). Shipped English-only pending a
  // `npm run i18n:translate` pass; renders in English via the i18n fallback.
  'profile.talentIndex.',
  // Keyboard-shortcut help sheet. English-only pending a translate pass;
  // renders in English via the i18n fallback.
  'settings.personalization.shortcutsModal',
  'settings.personalization.shortcutNames.',
  // Sentinel appeal-evidence consent + integrity history. English-only pending
  // a translate pass; renders in English via the i18n fallback. This one is
  // worth prioritising — it is a consent surface, and consent a learner cannot
  // read in their own language is not consent.
  'sentinel.evidence.',
  // Settings -> Integrity nav entry, same pass as sentinel.evidence.*
  'settings.nav.sections.integrity.',
  // Credential import surface. English-only pending a translate pass.
  'credentials.import.',
  'credentials.page.import',
  // Credential provenance classification. English-only pending a translate pass.
  'credentials.detail.trust',
  // Local status-evidence limitation note. English-only pending a translate pass.
  'credentials.detail.statusEvidence',
  // The organisation's issuance policy shown with an assessment request and
  // the picker's refusals (credential trust ticket 18). English-only pending
  // the next learner translation pass; renders via the i18n fallback.
  'organisations.requests.assessment.policy.',
  'organisations.requests.assessment.meetsPolicy',
  'organisations.requests.assessment.refusedOption',
  'organisations.requests.assessment.refusedNote',
  'organisations.requests.assessment.refusal.',
  'learn.assessment.requestIntro',
  'learn.assessment.requestCameraNote',
  'learn.assessment.requestAttestationNote',
  // Suspension check in the proof panel (credential trust ticket 15).
  // English-only pending a translate pass.
  'credentials.detail.suspended',
  // Camera coverage on the integrity section (credential trust ticket 17).
  // English-only pending a translate pass.
  'credentials.detail.cameraCoverage',
  // Exact course-completion policy and manual endorsement exchange. English
  // fallback is temporary pending the next instructor/learner translation pass.
  'instructor.compose.policy',
  'instructor.compose.blockerPolicyUnsaved',
  'instructor.inbox.endorsement',
  'courses.completion.endorsement',
  // The package player (learning standards ticket 06): label, table of
  // contents, self-reported result, blocked-capability notices. English-only
  // until the next learner translation pass; the label's safety wording is
  // worth prioritising there.
  'learn.package.',
  'learn.player.elementType.package',
  // Adding a standards package in the course editor and opening a package
  // file (learning standards ticket 07): summary, refusal reasons,
  // redistribution confirmation, preview. English-only until the next
  // instructor translation pass; the redistribution confirmation is a
  // licensing statement and worth prioritising there.
  'instructor.package.',
  'instructor.elementTypes.package',
  'instructor.compose.blockerUnattachedPackages',
  'learn.packageFile.',
  // Companion-attested wording (assessment hardening ticket 03): pairing no
  // longer claims to make an attempt device-attested, and a role or request
  // that requires a verified device says to take it on a phone. English-only
  // pending the next learner translation pass; the stale translations of the
  // reworded pairing strings were removed so they cannot keep the old claim.
  'sentinel.companion.pairToggle',
  'sentinel.companion.cardDescription',
  'sentinel.companion.offerNote',
  'sentinel.companion.paired',
  'credentials.detail.integrityCompanionAttested',
  'learn.assessment.verifiedDevice',
  // Answer custody (assessment hardening ticket 05): where a credential's
  // answers were held, the role form's custody line and a request that needs
  // issuer custody. English-only pending the next translation pass.
  'credentials.detail.custody',
  // Who computed the score and the level the issuer verified (assessment
  // hardening review fixes, story 2). English-only pending the next
  // translation pass.
  'credentials.detail.gradedBy',
  'credentials.detail.issuerLevelLabel',
  'credentials.detail.assuranceLevel.',
  'dashboard.sponsor.roleModal.custodyDevice',
  'organisations.requests.assessment.policy.custodyIssuer',
  // Not-found page for stale deep links, added when retired route redirects
  // were deleted. English-only pending a translate pass; renders in English
  // via the i18n fallback.
  'common.notFound.',
  // Record destinations and their consent screen (learning standards ticket
  // 16). English-only pending a translate pass; consent copy should be
  // prioritised in that pass.
  'organisations.records.',
  // Activity log view, signed export and deletion (learning standards ticket
  // 15). English-only pending the next learner translation pass; the delete
  // confirmation says what happens to unsent records, so prioritise it.
  'dashboard.activityLog.',
  'nav.userMenu.activityLog',
  // IRL Review authoring, plugin capability summary, and isolated dual preview
  // (instructor submissions & review ticket 02). English-only pending the next
  // instructor translation pass; renders in English via the i18n fallback.
  'instructor.compose.blockerIrlPreviewRequired',
  'instructor.editors.plugin.capabilities.',
  'instructor.editors.irlReview.',
  // Personalization 01–06 (settings hub, mobile/desktop navigation, More hub,
  // appearance preview, Home widgets, private workspaces). English-only pending
  // the next translation pass; renders in English via the i18n fallback.
  'nav.primary.more',
  'nav.primary.children',
  'nav.primary.family',
  'nav.primary.progress',
  'nav.primary.alerts',
  'nav.primary.classes',
  'nav.primary.tutoring',
  'nav.more.',
  'nav.goalsBar.',
  'settings.hub.',
  'settings.navigation.',
  'settings.appearance.',
  'settings.dashboard.',
  'settings.workspaces.',
]

const isPending = (key) => PENDING_TRANSLATION.some((p) => key.startsWith(p))

const placeholders = (s) => (s.match(/\{[^}]+\}/g) ?? []).sort().join(',')
const pluralBranches = (s) => s.split('|').length

const en = catalog('en')
const locales = readdirSync(localesDir).filter(
  (d) => d !== 'en' && !d.endsWith('.ts') && !d.includes('.'),
)

let failures = 0
const pendingHits = new Set()
for (const loc of locales) {
  const cat = catalog(loc)
  for (const key of en.keys()) {
    if (!cat.has(key)) {
      if (isPending(key)) {
        pendingHits.add(key)
        continue
      }
      console.error(`✘ [${loc}] missing key: ${key}`)
      failures++
      continue
    }
    const a = en.get(key)
    const b = cat.get(key)
    if (placeholders(a) !== placeholders(b)) {
      console.error(`✘ [${loc}] placeholder mismatch @ ${key}: "${a}" vs "${b}"`)
      failures++
    }
    if (pluralBranches(a) !== pluralBranches(b)) {
      console.error(`✘ [${loc}] plural-branch mismatch @ ${key}`)
      failures++
    }
  }
  for (const key of cat.keys()) {
    if (!en.has(key)) console.warn(`⚠ [${loc}] extra key not in en: ${key}`)
  }
}

// A prefix with nothing left to translate is stale. Flagging it keeps the
// acknowledgement list from outliving the gap it was meant to cover.
const stale = PENDING_TRANSLATION.filter(
  (p) => ![...pendingHits].some((k) => k.startsWith(p)),
)
for (const p of stale) {
  console.error(`✘ stale PENDING_TRANSLATION prefix (nothing missing): ${p}`)
  failures++
}

if (failures) {
  console.error(`\ncatalog parity FAILED: ${failures} problem(s)`)
  process.exit(1)
}

if (pendingHits.size) {
  console.log(
    `⏳ ${pendingHits.size} key(s) pending translation — shown in English via fallback:`,
  )
  for (const p of PENDING_TRANSLATION) console.log(`   ${p}*`)
}
console.log(`catalog parity OK — ${locales.length} locales match en (${en.size} keys)`)
