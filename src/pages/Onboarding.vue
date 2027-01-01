<script setup lang="ts">
import { ref, computed, nextTick, onMounted, onUnmounted, useId, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { listen } from '@tauri-apps/api/event'
import { useI18n } from 'vue-i18n'
import { useProfiles } from '@/composables/useProfiles'
import { useLocalApi } from '@/composables/useLocalApi'
import { biometricSupported, storeVaultPasswordForBiometric } from '@/composables/useBiometricVault'
import { useSettleIn } from '@/composables/useMotion'
import { useWorkspace } from '@/composables/useWorkspace'
import { WORKSPACE_IDS, WORKSPACES, type WorkspaceId } from '@/workspaces/registry'
import WorkspaceIcon from '@/components/workspaces/WorkspaceIcon.vue'
import { useOnboardingLook } from '@/composables/useOnboardingLook'
import { useArrival } from '@/composables/useArrival'
import AppPreview from '@/components/settings/AppPreview.vue'
import LookPicker from '@/components/settings/LookPicker.vue'
import AvatarMaker from '@/components/profile/AvatarMaker.vue'
import OnboardingShell from '@/components/onboarding/OnboardingShell.vue'
import GuardianInvitePreview from '@/components/guardian/GuardianInvitePreview.vue'
import { useLocale } from '@/composables/useLocale'
import { markRecoveryPhraseBackedUp } from '@/composables/useApplications'
import BrandLockup from '@/components/auth/BrandLockup.vue'
import LocaleDropdown from '@/components/settings/LocaleDropdown.vue'
import PersonhoodLabPanel from '@/components/settings/PersonhoodLabPanel.vue'
import { AppSwitch, BirthdateInput } from '@/components/ui'
import ProfileAvatar from '@/components/profile/ProfileAvatar.vue'
import OnboardingGoalsStep from '@/components/onboarding/OnboardingGoalsStep.vue'
import { ageFromBirthdate, isYoungAge } from '@/components/goals/goalOptions'
import type { UnlistenFn } from '@tauri-apps/api/event'
import type { AccountRole, Avatar } from '@/types'
import { errorMessage } from '@/utils/errorMessage'
import { starterSeeds } from '@/utils/characterAvatar'
import { generateAvatarSeed } from '@/utils/profileAvatar'
import { suggestUsername, usernameDigits } from '@/utils/usernameSuggestion'

const { t } = useI18n()
const router = useRouter()
const route = useRoute()
const { profiles, refreshProfiles, createProfile, restoreProfileWithMnemonic, activeProfileId } = useProfiles()
const { invoke } = useLocalApi()

// Language can be chosen before any profile exists (via the LocaleDropdown on
// the welcome step, which writes to the pre-unlock locale cache); the pick is
// seeded into the new profile on completion.
const { persistLocaleToProfile } = useLocale()

const vaultExists = computed(() => profiles.value.length > 0)
/** Pictures on offer in the look step; one made in the maker takes the first place. */
const avatarSeeds = ref<string[]>(starterSeeds(4))
const avatarSeed = ref(avatarSeeds.value[0]!)
const avatar = computed<Avatar>(() => ({ kind: 'folio', value: { seed: avatarSeed.value } }))
/** Draws new Folio artwork; the chosen picture stays. */
function moreAvatars() {
  avatarSeeds.value = [avatarSeed.value, ...Array.from({ length: 3 }, generateAvatarSeed)]
}
const makerOpen = ref(false)
function usePicture(seed: string) {
  if (!avatarSeeds.value.includes(seed)) avatarSeeds.value = [seed, ...avatarSeeds.value.slice(1)]
  avatarSeed.value = seed
  makerOpen.value = false
}
const username = ref('')
const displayName = ref('')
const USERNAME_RE = /^[a-z0-9_]{3,32}$/
const usernameValid = computed(() => USERNAME_RE.test(username.value.trim().toLowerCase()))

// Live availability against the DHT username registry (debounced).
// 'unknown' = network unreachable — warn but don't block signup; the
// claim publishes (and conflicts resolve deterministically) once online.
type Availability = 'idle' | 'checking' | 'available' | 'taken' | 'unknown'
const availability = ref<Availability>('idle')
let availabilityTimer: ReturnType<typeof setTimeout> | null = null
/** Only the reply for the username now in the field counts; a slow one is dropped. */
let availabilityTicket = 0
/** Set once somebody types in or clears the username field; from then on it is theirs. */
const usernameChosen = ref(false)
function chooseUsername(event: Event) {
  usernameChosen.value = true
  username.value = (event.target as HTMLInputElement).value
}
watch(username, () => {
  availabilityTicket++
  availability.value = 'idle'
  if (availabilityTimer) clearTimeout(availabilityTimer)
  // A suggestion changes with every letter of the name, so it is looked up
  // only once the name is finished: see `checkSuggestion`.
  if (usernameChosen.value && usernameValid.value) availabilityTimer = setTimeout(checkAvailability, 400)
})
async function checkAvailability() {
  const ticket = ++availabilityTicket
  availability.value = 'checking'
  try {
    const res = await invoke<{ available: boolean; authoritative: boolean }>(
      'check_username_availability',
      { username: username.value.trim().toLowerCase() },
    )
    if (ticket !== availabilityTicket) return
    availability.value = res.available
      ? res.authoritative ? 'available' : 'unknown'
      : 'taken'
  } catch {
    if (ticket === availabilityTicket) availability.value = 'unknown'
  }
}
function checkSuggestion() {
  if (!usernameChosen.value && usernameValid.value && availability.value === 'idle') void checkAvailability()
}

type Step =
  | 'welcome'
  | 'you'
  | 'extras'
  | 'look'
  | 'password'
  | 'generating'
  | 'backup'
  | 'goals'
  | 'link-child'
type Mode = 'create' | 'import'

const mode = ref<Mode>('create')
// A new account starts with a username made from the display name. Somebody
// restoring already has one, and a suggestion could replace it unnoticed.
const suggestionDigits = usernameDigits()
watch([displayName, mode], () => {
  if (usernameChosen.value) return
  username.value = mode.value === 'create' ? suggestUsername(displayName.value, suggestionDigits) : ''
})
const step = ref<Step>('welcome')
const look = useOnboardingLook()
const { theme: lookTheme, accent: lookAccent, fontScale: lookScale } = look
const lookDark = ref(document.documentElement.classList.contains('dark'))
function toggleDayNight() {
  lookTheme.value = lookDark.value ? 'light' : 'dark'
}
watch(lookTheme, () => { lookDark.value = document.documentElement.classList.contains('dark') }, { flush: 'post' })
const stepContent = ref<HTMLElement | null>(null)
const settleStep = useSettleIn()
watch(step, () => {
  settleStep(stepContent.value)
  if (!stepContent.value) return
  stepContent.value.focus({ preventScroll: true })
  const page = stepContent.value.closest('.ob') ?? stepContent.value
  page.scrollIntoView?.({ block: 'start', behavior: 'instant' })
}, { flush: 'post' })

// ── Workspaces & birthdate ──────────────────────────────────────
// Learning is always there. The others are optional, in any combination, and
// can be changed later in Settings.
const EXTRAS = WORKSPACE_IDS.filter((id) => id !== 'learn')
const chosenExtras = ref<WorkspaceId[]>([])
const roles = computed<AccountRole[]>(() => [
  'learner', ...EXTRAS.filter((id) => chosenExtras.value.includes(id)).flatMap((id) => WORKSPACES[id].role ?? []),
])
const isParent = computed(() => chosenExtras.value.includes('family'))
const birthdate = ref('')

const ageYears = computed<number | null>(() => ageFromBirthdate(birthdate.value))
const birthdateValid = computed(() => {
  const a = ageYears.value
  return a !== null && a >= 0 && a <= 120 && new Date(`${birthdate.value}T00:00:00Z`) <= new Date()
})
// Everybody gives a birthdate, so anybody under 18 is gated — an
// instructor or a parent no less than a learner with nothing added.
const isMinor = computed(() => ageYears.value !== null && ageYears.value < 18)
// Under-13s get the young goals step: school work, skills to tap, a report card.
const isYoungLearner = computed(() => isYoungAge(ageYears.value))
const mnemonic = ref('')
const importMnemonic = ref('')
const password = ref('')
const confirmPassword = ref('')
const error = ref('')
// A submit-time summary goes stale as soon as the learner edits the fields it
// describes (it kept saying the passwords differ after they matched).
watch([username, displayName, password, confirmPassword], () => {
  if (step.value === 'password') error.value = ''
})
const biometricHint = ref('')
const biometricAvailable = ref(false)
const enableBiometricOnSetup = ref(false)

const copied = ref(false)

// Progress tracking from Rust events
const progressLines = ref<string[]>([])
const currentStep = ref('')
let unlisten: UnlistenFn | null = null

onMounted(async () => {
  unlisten = await listen<{ step: string; detail: string }>('vault-progress', (event) => {
    currentStep.value = event.payload.step
    progressLines.value.push(event.payload.detail)
  })

  try {
    await refreshProfiles()
    biometricAvailable.value = await biometricSupported()
  } catch {
    biometricAvailable.value = false
  }

  const requestedMode = Array.isArray(route.query.mode) ? route.query.mode[0] : route.query.mode
  if (requestedMode === 'import') {
    startImport()
  } else if (requestedMode === 'create') {
    startCreate()
  }
})

onUnmounted(() => {
  if (unlisten) unlisten()
  if (!saved) look.discard()
  // Clear sensitive data from memory (JS strings are GC'd, not truly zeroed,
  // but dropping references allows collection sooner)
  mnemonic.value = ''
  importMnemonic.value = ''
  password.value = ''
  confirmPassword.value = ''
})

const passwordsMatch = computed(() => password.value === confirmPassword.value)
const passwordValid = computed(() => password.value.length >= 12)
const passwordLength = computed(() => password.value.length)
const mnemonicWords = computed(() => mnemonic.value.trim().split(/\s+/).filter(Boolean))
const importWordCount = computed(() => importMnemonic.value.trim().split(/\s+/).filter(Boolean).length)
const importWordCountValid = computed(() => {
  if (mode.value !== 'import' || importMnemonic.value.trim().length === 0) {
    return true
  }

  return [12, 15, 24].includes(importWordCount.value)
})

/** The numbered steps. Making the wallet is a pause in the lock step, not a step. */
const wizardSteps = computed<Step[]>(() => [
  'you', 'extras', 'look', 'password',
  ...(mode.value === 'create' ? ['backup'] as const : []),
  'goals',
  ...(isParent.value ? ['link-child'] as const : []),
])

// ── Parent: link-child step ─────────────────────────────────────
const childInviteCode = ref('')
const linkingChild = ref(false)
const linkChildError = ref('')
const linkedChildName = ref<string | null>(null)
const childLinkStatus = ref('pending')

async function linkChild() {
  if (!childInviteCode.value.trim() || linkingChild.value) return
  linkingChild.value = true
  linkChildError.value = ''
  try {
    const link = await invoke<{ peer_display_name: string | null; status: string }>(
      'guardian_accept_invite',
      { code: childInviteCode.value.trim() },
    )
    childLinkStatus.value = link.status
    linkedChildName.value = link.peer_display_name ?? t('onboarding.linkChild.childFallback')
  } catch (e) {
    linkChildError.value = errorMessage(e)
  } finally {
    linkingChild.value = false
  }
}
function afterGoals() {
  if (isParent.value) step.value = 'link-child'
  else enterApp()
}

const activeStepIndex = computed(() => {
  const current = step.value === 'generating' ? 'password' : step.value
  const idx = wizardSteps.value.indexOf(current)
  return idx >= 0 ? idx : 0
})
function formatOnboardingError(cause: unknown, action: 'create' | 'restore'): string {
  const raw = errorMessage(cause)

  if (raw.includes('Password must be at least')) {
    return t('onboarding.errors.passwordTooShortDetail')
  }

  if (raw.includes('Recovery phrase must be')) {
    return t('onboarding.errors.phraseLengthUnsupported')
  }

  if (raw.toLowerCase().includes('mnemonic') || raw.toLowerCase().includes('checksum')) {
    return t('onboarding.errors.phraseInvalid')
  }

  return action === 'create'
    ? t('onboarding.errors.createFailed', { error: raw })
    : t('onboarding.errors.restoreFailed', { error: raw })
}

function startCreate() {
  mode.value = 'create'
  step.value = 'you'
  error.value = ''
}

function startImport() {
  mode.value = 'import'
  step.value = 'you'
  error.value = ''
}

function toggleExtra(id: WorkspaceId) {
  chosenExtras.value = chosenExtras.value.includes(id)
    ? chosenExtras.value.filter((chosen) => chosen !== id)
    : [...chosenExtras.value, id]
}
function skipExtras() {
  chosenExtras.value = []
  step.value = 'look'
}

const nameId = useId()
const usernameId = useId()
const passwordId = useId()
const confirmId = useId()
const phraseId = useId()
const inviteId = useId()
/** Submitting shows what is missing beside each field and moves to the first one. */
const checkedYou = ref(false)
const checkedLock = ref(false)
const nameError = computed(() => checkedYou.value && !displayName.value.trim() ? t('onboarding.errors.displayNameRequired') : '')
const usernameError = computed(() => {
  if (availability.value === 'taken') return t('onboarding.errors.usernameTaken')
  return checkedYou.value && !usernameValid.value ? t('onboarding.errors.usernameInvalid') : ''
})
const passwordError = computed(() => checkedLock.value && !passwordValid.value ? t('onboarding.errors.passwordTooShort') : '')
const confirmError = computed(() => {
  if (passwordsMatch.value || (!checkedLock.value && confirmPassword.value.length < password.value.length)) return ''
  return confirmPassword.value || checkedLock.value ? t('onboarding.password.passwordsMismatch') : ''
})
const phraseError = computed(() => {
  if (mode.value !== 'import' || !checkedLock.value) return ''
  if (!importMnemonic.value.trim()) return t('onboarding.errors.phraseRequired')
  return importWordCountValid.value ? '' : t('onboarding.errors.phraseLengthUnsupported')
})
const showPassword = ref(false)
async function focusFirstInvalid() {
  await nextTick()
  stepContent.value?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus()
}

function proceedFromYou() {
  checkedYou.value = true
  if (nameError.value || usernameError.value || !birthdateValid.value) {
    void focusFirstInvalid()
    return
  }
  checkSuggestion()
  step.value = 'extras'
}

/** One tap past the look for somebody coming back. Nothing is written, so the
 *  look their other devices sync stays as it is. */
const lookSkipped = ref(false)
function skipLook() {
  look.reset()
  lookSkipped.value = true
  step.value = 'password'
}
function chooseLook() {
  lookSkipped.value = false
  step.value = 'password'
}

function goBack() {
  error.value = ''
  if (step.value === 'you') {
    step.value = 'welcome'
  } else if (step.value === 'extras') {
    step.value = 'you'
  } else if (step.value === 'look') {
    step.value = 'extras'
  } else if (step.value === 'password') {
    password.value = ''
    confirmPassword.value = ''
    importMnemonic.value = ''
    checkedLock.value = false
    step.value = 'look'
  }
}

async function proceedFromPassword() {
  error.value = ''

  checkedLock.value = true
  if (passwordError.value || confirmError.value || phraseError.value) {
    void focusFirstInvalid()
    return
  }
  // The availability reply can land after the username step was left.
  if (availability.value === 'taken') {
    step.value = 'you'
    void focusFirstInvalid()
    return
  }

  if (mode.value === 'create') {
    await createWallet()
  } else {
    await restoreWallet()
  }
}

/** The workspaces, language and look picked before the wallet existed go into its settings. */
let saved = false
async function saveChoices() {
  saved = true
  const { add } = useWorkspace()
  const addExtras = async () => { for (const id of chosenExtras.value) await add(id) }
  await Promise.allSettled([addExtras(), persistLocaleToProfile(), ...(lookSkipped.value ? [] : [look.persist()])])
}

async function createWallet() {
  step.value = 'generating'
  progressLines.value = []
  currentStep.value = ''

  try {
    const result = await createProfile(
      username.value.trim().toLowerCase(),
      displayName.value.trim(),
      password.value,
      avatar.value,
      {
        roles: roles.value,
        birthdate: birthdate.value,
      },
    )
    mnemonic.value = result.mnemonic
    void saveChoices()
    try {
      if (enableBiometricOnSetup.value && profiles.value.length === 1 && biometricAvailable.value) {
        const mode = await storeVaultPasswordForBiometric(result.summary.id, password.value)
        biometricHint.value = mode === 'secure'
          ? t('onboarding.biometric.enabledSecure')
          : t('onboarding.biometric.enabledSession')
      }
    } catch {
      biometricHint.value = t('onboarding.biometric.skipped')
    }
    step.value = 'backup'
  } catch (e) {
    error.value = formatOnboardingError(e, 'create')
    step.value = 'password'
  }
}

async function restoreWallet() {
  const phrase = importMnemonic.value.trim()
  if (!phrase) {
    error.value = t('onboarding.errors.phraseRequired')
    return
  }

  step.value = 'generating'
  progressLines.value = []
  currentStep.value = ''

  try {
    await restoreProfileWithMnemonic(
      username.value.trim().toLowerCase(),
      displayName.value.trim(),
      phrase,
      password.value,
      avatar.value,
      {
        roles: roles.value,
        birthdate: birthdate.value,
      },
    )
    try {
      if (enableBiometricOnSetup.value && profiles.value.length === 1 && biometricAvailable.value && activeProfileId.value) {
        const mode = await storeVaultPasswordForBiometric(activeProfileId.value, password.value)
        biometricHint.value = mode === 'secure'
          ? t('onboarding.biometric.enabledSecure')
          : t('onboarding.biometric.enabledSession')
      }
    } catch {
      biometricHint.value = t('onboarding.biometric.skipped')
    }
    void saveChoices()
    // Restoring proves the learner holds the phrase.
    void markRecoveryPhraseBackedUp()
    step.value = 'goals'
  } catch (e) {
    error.value = formatOnboardingError(e, 'restore')
    step.value = 'password'
  }
}

async function copyMnemonic() {
  await navigator.clipboard.writeText(mnemonic.value)
  copied.value = true
  setTimeout(() => { copied.value = false }, 2000)
}

function confirmBackup() {
  void markRecoveryPhraseBackedUp()
  step.value = 'goals'
}

function enterApp() {
  // Minors are gated until a parent/guardian accepts their invite;
  // the backend created the profile in `pending_guardian` state.
  // Parents land on their oversight dashboard.
  if (isMinor.value) {
    router.replace('/guardian-gate')
  } else if (isParent.value) {
    router.replace('/guardian')
  } else {
    useArrival().begin()
    router.replace('/home')
  }
}
</script>

<template>
  <OnboardingShell :open="step === 'welcome'">
    <!-- Top row: where you are, and the way back. -->
    <header class="onb-top">
      <BrandLockup v-if="step === 'welcome'" class="onb-brand" />
      <button v-if="step === 'you' || step === 'extras' || step === 'look' || step === 'password'" type="button" class="onb-back pressable" :aria-label="$t('common.actions.back')" @click="goBack">
        <svg class="rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M15 5l-7 7 7 7" /></svg>
      </button>
      <div v-if="step !== 'welcome'" class="onb-progress">
        <span class="sr-only">{{ $t('onboarding.stepOf', { current: activeStepIndex + 1, total: wizardSteps.length }) }}</span>
        <i v-for="(name, index) in wizardSteps" :key="name" aria-hidden="true" :class="{ 'is-done': index < activeStepIndex, 'is-now': index === activeStepIndex }" />
      </div>
      <div v-if="step === 'welcome'" class="onb-tools" data-launch="tools">
        <LocaleDropdown />
        <button type="button" class="onb-daynight pressable" :aria-label="$t(lookDark ? 'onboarding.welcome.day' : 'onboarding.welcome.night')" data-look-toggle @click="toggleDayNight">
          <svg class="onb-sun" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" aria-hidden="true"><circle cx="12" cy="12" r="4.200" /><path stroke-linecap="round" d="M12 2.500v2M12 19.500v2M2.500 12h2M19.500 12h2M5.300 5.300l1.400 1.400M17.300 17.300l1.400 1.400M5.300 18.700l1.400-1.400M17.300 6.700l1.400-1.400" /></svg>
          <svg class="onb-moon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" aria-hidden="true"><path stroke-linejoin="round" d="M20 14.500A8.500 8.500 0 119.500 4a7 7 0 0010.500 10.500z" /></svg>
        </button>
      </div>
    </header>

    <div ref="stepContent" class="onb-content" :class="`onb-content--${step}`" tabindex="-1">
      <!-- WELCOME -->
      <div v-if="step === 'welcome'" class="onb-welcome">
        <h1 class="onb-title" data-launch="part">{{ $t('onboarding.welcome.title') }}</h1>
        <p class="onb-lead" data-launch="part">{{ $t('onboarding.welcome.lead') }}</p>
        <div class="onb-welcome__go">
          <button type="button" class="onb-cta pressable" data-next data-launch="part" @click="startCreate">{{ $t('onboarding.welcome.start') }}</button>
          <button type="button" class="onb-quiet pressable" data-restore data-launch="part" @click="startImport">{{ $t('onboarding.welcome.restore') }}</button>
          <button v-if="vaultExists" type="button" class="onb-quiet pressable" data-picker data-launch="part" @click="router.replace('/profiles')">{{ $t('onboarding.welcome.signIn') }}</button>
        </div>
        <PersonhoodLabPanel class="mt-6 text-start" data-launch="part" />
      </div>

      <!-- YOU -->
      <form v-else-if="step === 'you'" novalidate class="onb-form" @submit.prevent="proceedFromYou">
        <div class="onb-head">
          <h1 class="onb-h2">{{ $t('onboarding.you.heading') }}</h1>
        </div>
        <div class="onb-fields">

        <div class="onb-field">
          <label :for="nameId">{{ $t('onboarding.you.name') }}</label>
          <input :id="nameId" v-model="displayName" class="onb-input onb-name" type="text" maxlength="64" autocomplete="name" enterkeyhint="next" @blur="checkSuggestion" :aria-invalid="nameError ? true : undefined" :aria-describedby="`${nameId}-note`">
          <p v-if="nameError" :id="`${nameId}-note`" class="onb-err" role="alert">{{ nameError }}</p>
          <p v-else :id="`${nameId}-note`" class="onb-note">{{ $t('onboarding.you.nameHint') }}</p>
        </div>

        <div class="onb-field">
          <p class="onb-label">{{ $t('onboarding.birthdate.label') }}</p>
          <BirthdateInput v-model="birthdate" :max-age="120" :checked="checkedYou" class="onb-born" @submit="proceedFromYou">
            <span v-if="ageYears !== null && birthdateValid" class="text-muted-foreground">{{ $t('onboarding.birthdate.ageStatement', { age: ageYears }) }}</span>
          </BirthdateInput>
          <p class="onb-note">{{ $t('onboarding.birthdate.subtitle') }}</p>
          <p v-if="isMinor" class="onb-callout" role="status">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M12 3l7 3v5.500c0 4.300-2.900 7.900-7 9.500-4.100-1.600-7-5.200-7-9.500V6zM9 12l2.200 2.200L15.200 10" /></svg>
            {{ $t('onboarding.birthdate.minorNotice') }}
          </p>
        </div>

        <div class="onb-field">
          <label :for="usernameId">{{ $t('onboarding.password.usernameLabel') }}</label>
          <div class="onb-at" dir="ltr">
            <span aria-hidden="true">@</span>
            <input :id="usernameId" :value="username" class="onb-input onb-username" type="text" maxlength="32" autocapitalize="none" autocorrect="off" spellcheck="false" autocomplete="off" :placeholder="$t('onboarding.password.usernamePlaceholder')" @input="chooseUsername" :aria-invalid="usernameError ? true : undefined" :aria-describedby="`${usernameId}-hint ${usernameId}-note`">
          </div>
          <p :id="`${usernameId}-hint`" class="onb-note">{{ $t('onboarding.you.usernamePublic') }}</p>
          <p v-if="usernameError || availability !== 'idle'" :id="`${usernameId}-note`" class="onb-state" :class="usernameError ? 'onb-err' : `onb-state--${availability}`" role="status">
            {{ usernameError
              || (availability === 'checking' ? $t('onboarding.password.checking')
                : availability === 'available' ? $t('onboarding.password.usernameAvailable', { handle: username.trim().toLowerCase() })
                : $t('onboarding.password.usernameUnknown')) }}
          </p>
        </div>

        <footer class="onb-foot"><button type="submit" class="onb-cta pressable" data-next>{{ $t('common.actions.continue') }}</button></footer>
        </div>
      </form>

      <!-- WORKSPACES -->
      <form v-else-if="step === 'extras'" class="onb-form" @submit.prevent="step = 'look'">
        <div class="onb-head">
          <h1 :id="`${nameId}-extras`" class="onb-h2">{{ $t('onboarding.extras.heading') }}</h1>
          <p class="onb-sub">{{ $t('onboarding.extras.lead') }}</p>
        </div>
        <div class="onb-fields">
          <div class="grid gap-3" role="group" :aria-labelledby="`${nameId}-extras`">
            <button v-for="id in EXTRAS" :key="id" type="button" class="onb-extra onb-extra--tall pressable" role="checkbox" :aria-checked="chosenExtras.includes(id)" :data-extra="id" @click="toggleExtra(id)">
              <WorkspaceIcon :id="id" />
              <span>{{ $t(WORKSPACES[id].nameKey) }}<small>{{ $t(WORKSPACES[id].descKey) }}</small></span>
              <svg class="onb-extra__tick" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3.2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="m5 12 5 5L20 6" /></svg>
            </button>
          </div>
          <footer class="onb-foot">
            <button type="button" class="onb-quiet pressable" data-skip-extras @click="skipExtras">{{ $t('onboarding.extras.skip') }}</button>
            <button type="submit" class="onb-cta pressable" data-next>{{ $t('common.actions.continue') }}</button>
          </footer>
        </div>
      </form>

      <!-- LOOK -->
      <form v-else-if="step === 'look'" class="onb-form onb-form--look" @submit.prevent="chooseLook">
        <div class="onb-head">
          <h1 class="onb-h2">{{ $t('onboarding.look.heading') }}</h1>
          <p class="onb-sub">{{ $t('onboarding.look.subtitle') }}</p>
        </div>
        <div class="onb-fields">
        <fieldset class="onb-pics">
          <legend class="onb-label">{{ $t('onboarding.look.picture') }}</legend>
          <div>
            <label v-for="(seed, index) in avatarSeeds" :key="seed" class="onb-pic pressable">
              <input v-model="avatarSeed" type="radio" name="onb-picture" :value="seed" :aria-label="$t('onboarding.look.pictureOption', { n: index + 1 })">
              <ProfileAvatar :avatar="{ kind: 'folio', value: { seed } }" :fallback-name="displayName" color="#4f46e5" :seed="seed" :size="60" />
            </label>
            <button type="button" class="onb-more pressable" :aria-label="$t('onboarding.look.more')" :title="$t('onboarding.look.more')" @click="moreAvatars">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M16 3h5v5M4 20 21 3M21 16v5h-5M15 15l6 6M4 4l5 5" /></svg>
            </button>
            <button type="button" class="onb-make pressable" aria-haspopup="dialog" data-personalise @click="makerOpen = true">{{ $t('onboarding.maker.open') }}</button>
          </div>
          <AvatarMaker :open="makerOpen" :seed="avatarSeed" :name="displayName.trim()" :username="username.trim().toLowerCase()" @close="makerOpen = false" @use="usePicture" />
        </fieldset>
        <LookPicker v-model:theme="lookTheme" v-model:accent="lookAccent" v-model:font-scale="lookScale" />
        <footer class="onb-foot">
          <button v-if="mode === 'import'" type="button" class="onb-quiet pressable" data-skip-look @click="skipLook">{{ $t('onboarding.goals.skip') }}</button>
          <button type="submit" class="onb-cta pressable" data-next>{{ $t('common.actions.continue') }}</button>
        </footer>
        </div>
        <AppPreview :name="displayName.trim().split(/\s+/)[0]" class="onb-preview" />
      </form>

      <!-- LOCK -->
      <form v-else-if="step === 'password'" novalidate class="onb-form" @submit.prevent="proceedFromPassword">
        <div class="onb-head">
          <h1 class="onb-h2">{{ $t(mode === 'create' ? 'onboarding.password.titleCreate' : 'onboarding.password.titleImport') }}</h1>
          <p class="onb-sub">{{ $t(mode === 'create' ? 'onboarding.password.subtitleCreate' : 'onboarding.password.subtitleImport') }}</p>
          <p class="onb-sub">{{ $t('onboarding.done.dataNote') }}</p>
        </div>
        <div class="onb-fields">

        <div v-if="mode === 'import'" class="onb-field">
          <label :for="phraseId">{{ $t('onboarding.password.recoveryLabel') }}</label>
          <textarea :id="phraseId" v-model="importMnemonic" dir="ltr" rows="6" class="onb-input onb-phrase" autocapitalize="none" autocorrect="off" spellcheck="false" autocomplete="off" :aria-invalid="phraseError ? true : undefined" :aria-describedby="`${phraseId}-note`" />
          <p :id="`${phraseId}-note`" :class="phraseError ? 'onb-err' : 'onb-note'">
            {{ phraseError || `${$t('onboarding.password.wordsEntered', { count: importWordCount }, importWordCount)} · ${$t('onboarding.password.wordsRule')}` }}
          </p>
        </div>

        <div class="onb-field">
          <label :for="passwordId">{{ $t('onboarding.password.passwordLabel') }}</label>
          <div class="onb-secret">
            <input :id="passwordId" v-model="password" class="onb-input" :type="showPassword ? 'text' : 'password'" autocomplete="new-password" autocapitalize="none" spellcheck="false" enterkeyhint="next" :aria-invalid="passwordError ? true : undefined" :aria-describedby="`${passwordId}-note`">
            <button type="button" class="onb-eye" :aria-pressed="showPassword" :aria-label="$t(showPassword ? 'onboarding.lock.hide' : 'onboarding.lock.show')" @click="showPassword = !showPassword">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M2.500 12S6 5.500 12 5.500 21.500 12 21.500 12 18 18.500 12 18.500 2.500 12 2.500 12z" /><circle cx="12" cy="12" r="2.800" /><path v-if="!showPassword" stroke-linecap="round" d="M4 20 20 4" /></svg>
            </button>
          </div>
          <span class="onb-meter" aria-hidden="true"><i v-for="n in 12" :key="n" :class="{ on: n <= passwordLength }" /></span>
          <p :id="`${passwordId}-note`" :class="passwordError ? 'onb-err' : 'onb-note'">{{ passwordError || $t('onboarding.password.passwordCounter', { count: passwordLength }) }}</p>
        </div>

        <div class="onb-field">
          <label :for="confirmId">{{ $t('onboarding.password.confirmLabel') }}</label>
          <div class="onb-secret">
            <input :id="confirmId" v-model="confirmPassword" class="onb-input" :type="showPassword ? 'text' : 'password'" autocomplete="new-password" autocapitalize="none" spellcheck="false" enterkeyhint="done" :aria-invalid="confirmError ? true : undefined" :aria-describedby="`${confirmId}-note`">
            <svg v-if="passwordValid && passwordsMatch" class="onb-eye onb-ok" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="m5 12 5 5L20 6" /></svg>
          </div>
          <p :id="`${confirmId}-note`" class="onb-err" aria-live="polite">{{ confirmError }}</p>
        </div>

        <label v-if="biometricAvailable && profiles.length === 0" class="onb-bio">
          <span>{{ $t('onboarding.password.biometricLabel') }}<small>{{ $t('onboarding.password.biometricHint') }}</small></span>
          <AppSwitch v-model="enableBiometricOnSetup" :label="$t('onboarding.password.biometricLabel')" />
        </label>

        <p class="onb-callout onb-callout--warn">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M7 11V8a5 5 0 0110 0v3M6 11h12v9H6zM12 15v2" /></svg>
          {{ $t('onboarding.password.noRecoveryWarning') }}
        </p>
        <p v-if="error" class="onb-err" role="alert">{{ error }}</p>

        <footer class="onb-foot"><button type="submit" class="onb-cta pressable" data-next>{{ $t(mode === 'create' ? 'onboarding.password.submitCreate' : 'onboarding.password.submitImport') }}</button></footer>
        </div>
      </form>

      <!-- MAKING THE WALLET -->
      <div v-else-if="step === 'generating'" class="onb-making" role="status">
        <span class="onb-spinner" data-progress aria-hidden="true" />
        <h1 class="onb-h2">{{ $t(mode === 'create' ? 'onboarding.generating.titleCreate' : 'onboarding.generating.titleImport') }}</h1>
        <p class="onb-sub">{{ progressLines[progressLines.length - 1] ?? $t('onboarding.generating.subtitle') }}</p>
      </div>

      <!-- RECOVERY WORDS -->
      <div v-else-if="step === 'backup'" class="onb-form">
        <div class="onb-head">
          <h1 class="onb-h2">{{ $t('onboarding.backup.heading') }}</h1>
          <p class="onb-sub">{{ $t('onboarding.backup.subtitle') }}</p>
        </div>
        <div class="onb-fields">
        <ol class="onb-words" dir="ltr">
          <li v-for="(word, i) in mnemonicWords" :key="i"><span>{{ i + 1 }}</span>{{ word }}</li>
        </ol>
        <button type="button" class="onb-copy pressable" data-copy @click="copyMnemonic">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" :d="copied ? 'm5 12 5 5L20 6' : 'M9 9h10v11H9zM5 15V4h10'" /></svg>
          {{ $t(copied ? 'onboarding.backup.copied' : 'onboarding.backup.copy') }}
        </button>
        <p class="onb-callout onb-callout--warn">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M12 9v4.500M12 17h.01M10.300 4.200 2.600 17.500A2 2 0 004.300 20.500h15.400a2 2 0 001.700-3L13.700 4.200a2 2 0 00-3.400 0z" /></svg>
          {{ $t('onboarding.backup.warning') }}
        </p>
        <p v-if="biometricHint" class="onb-note" role="status" data-biometric>{{ biometricHint }}</p>
        <footer class="onb-foot">
          <button type="button" class="onb-cta pressable" data-next @click="confirmBackup">{{ $t('onboarding.backup.confirm') }}</button>
        </footer>
        </div>
      </div>

      <!-- GOALS -->
      <div v-else-if="step === 'goals'" class="onb-goals">
        <p v-if="mode === 'import' && biometricHint" class="onb-note mb-3" role="status" data-biometric>{{ biometricHint }}</p>
        <OnboardingGoalsStep :young="isYoungLearner" :age="ageYears" @done="afterGoals" />
      </div>

      <!-- LINK CHILD (parents) -->
      <form v-else class="onb-form" @submit.prevent="linkedChildName ? enterApp() : linkChild()">
        <div class="onb-head">
          <h1 class="onb-h2">{{ $t('onboarding.linkChild.heading') }}</h1>
          <p class="onb-sub">{{ $t('onboarding.linkChild.subtitle') }}</p>
        </div>
        <div class="onb-fields">
          <p v-if="linkedChildName" class="onb-callout" role="status">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="m5 12 5 5L20 6" /></svg>
            {{ linkedChildName }} · {{ $t(childLinkStatus === 'active' ? 'guardian.children.statusActive' : childLinkStatus === 'pending' ? 'guardian.consent.waiting' : 'guardian.children.statusInactive') }}
          </p>
          <div v-else class="onb-field">
            <label :for="inviteId">{{ $t('onboarding.linkChild.label') }}</label>
            <textarea :id="inviteId" v-model="childInviteCode" dir="ltr" rows="4" class="onb-input onb-phrase" autocapitalize="none" autocorrect="off" spellcheck="false" autocomplete="off" :placeholder="$t('onboarding.linkChild.placeholder')" :aria-describedby="`${inviteId}-note`" />
            <p :id="`${inviteId}-note`" class="onb-note">{{ $t('onboarding.linkChild.hint') }}</p>
            <GuardianInvitePreview :code="childInviteCode" />
          </div>
          <p v-if="linkChildError" class="onb-err" role="alert">{{ linkChildError }}</p>
          <footer class="onb-foot">
            <button v-if="!linkedChildName" type="button" class="onb-quiet pressable" data-skip-link @click="enterApp">{{ $t('onboarding.goals.skip') }}</button>
            <button type="submit" class="onb-cta pressable" data-next :disabled="!linkedChildName && (!childInviteCode.trim() || linkingChild)" :aria-busy="linkingChild || undefined">
              {{ $t(linkedChildName ? 'onboarding.done.enterParent' : linkingChild ? 'onboarding.linkChild.linking' : 'onboarding.linkChild.submit') }}
            </button>
          </footer>
        </div>
      </form>
    </div>
  </OnboardingShell>
</template>

<style scoped src="@/components/onboarding/onboarding.css"></style>
