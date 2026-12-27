<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'

import { profileLanding } from '@/composables/profileLanding'
import { useDeepLinks } from '@/deeplink/useDeepLinks'
import { useProfiles } from '@/composables/useProfiles'
import {
  biometricCredentialExists,
  biometricSupported,
  getVaultPasswordViaBiometric,
} from '@/composables/useBiometricVault'
import OnboardingShell from '@/components/onboarding/OnboardingShell.vue'
import BrandLockup from '@/components/auth/BrandLockup.vue'
import AddProfileTile from '@/components/profile/AddProfileTile.vue'
import ProfileAvatar from '@/components/profile/ProfileAvatar.vue'
import ProfileTile from '@/components/profile/ProfileTile.vue'
import {
  FIND_THRESHOLD,
  matchesQuery,
  nextTileIndex,
  sortForPicker,
  walletNumber,
} from '@/components/profile/profilePicker'
import { AppAlert, AppButton, AppInput, AppModal } from '@/components/ui'
import { useSlowNotice } from '@/composables/useSlowNotice'
import { errorMessage } from '@/utils/errorMessage'

const router = useRouter()
const { t, locale } = useI18n()
const { profiles, refreshProfiles, unlockProfile, deleteProfile } = useProfiles()

let selectionGeneration = 0
let disposed = false
const selectedId = ref<string | null>(null)
const password = ref('')
const unlocking = ref(false)
const error = ref<string | null>(null)
const passwordInput = ref<{ focus: () => void; select: () => void; blur: () => void } | null>(null)
const unlockStatus = ref<string>('')

// Biometric unlock. Credentials are keyed per profile, so availability is
// device-level but whether a credential exists is checked per selected
// profile.
const biometricAvailable = ref(false)
const selectedHasCredential = ref(false)
const biometricLoading = ref(false)
const biometricEnabled = computed(() => biometricAvailable.value && selectedHasCredential.value)

// Auth-gated vault deletion from the picker unlock view.
const showDeleteModal = ref(false)
const deletePassword = ref('')
const deleting = ref(false)
const deleteError = ref('')

function openDeleteModal() {
  deletePassword.value = ''
  deleteError.value = ''
  showDeleteModal.value = true
}

function closeDeleteModal() {
  if (deleting.value) return
  showDeleteModal.value = false
  deletePassword.value = ''
  deleteError.value = ''
}

async function confirmDeleteVault() {
  if (!selectedProfile.value || !deletePassword.value || deleting.value) return
  deleting.value = true
  deleteError.value = ''
  try {
    await deleteProfile(selectedProfile.value.id, deletePassword.value)
    showDeleteModal.value = false
    deletePassword.value = ''
    selectedId.value = null
    password.value = ''
    error.value = null
    if (profiles.value.length === 0) {
      await router.replace('/onboarding')
    } else {
      // The button that opened the dialog is gone, so focus the remaining wallets.
      query.value = ''
      await nextTick()
      tileButtons()[0]?.focus()
    }
  } catch (e) {
    const msg = errorMessage(e)
    deleteError.value = /decrypt|password|mac|cipher|wrong|invalid/i.test(msg)
      ? t('onboarding.profileSelect.deleteVaultWrongPassword')
      : msg
  } finally {
    deleting.value = false
  }
}

// The backend does not publish unlock progress. Never infer stages from elapsed time;
// a slow unlock only adds "still unlocking" beside the one honest stage.
const slowUnlock = useSlowNotice(() => unlocking.value)
function startUnlockStages() {
  unlockStatus.value = t('onboarding.profileSelect.stageDecrypting')
}
function clearUnlockStages() {
  unlockStatus.value = ''
}

const selectedProfile = computed(() =>
  profiles.value.find((p) => p.id === selectedId.value) ?? null,
)

const pickerRoot = ref<HTMLElement | null>(null)
const findInput = ref<HTMLInputElement | null>(null)
const query = ref('')
const showFind = computed(() => profiles.value.length > FIND_THRESHOLD)
const sortedProfiles = computed(() => sortForPicker(profiles.value, locale.value))
const visibleProfiles = computed(() =>
  showFind.value ? sortedProfiles.value.filter((p) => matchesQuery(p, query.value)) : sortedProfiles.value,
)

const selectedDetail = computed(() => {
  const profile = selectedProfile.value
  if (!profile) return ''
  return [
    profile.local_child && t('profile.tile.child'),
    // Isolated, so "#" stays before the number in right-to-left text.
    `\u2066#${walletNumber(profile)}\u2069`,
    profile.unlock_mode === 'adult_assisted' && t('profile.tile.assisted'),
  ]
    .filter(Boolean)
    .join(' · ')
})

// Safety net for the macOS Secure Event Input leak: if the app loses key
// focus while the password field is still focused, release it so global
// hotkey tools (CGEventTaps) keep working in other apps.
function releaseSecureInputOnBlur() {
  passwordInput.value?.blur()
}

onMounted(async () => {
  window.addEventListener('blur', releaseSecureInputOnBlur)
  window.addEventListener('keydown', onPickerKeydown)
  await refreshProfiles()
  try {
    biometricAvailable.value = await biometricSupported()
  } catch {
    biometricAvailable.value = false
  }
})

onUnmounted(() => {
  disposed = true
  selectionGeneration++
  clearUnlockStages()
  window.removeEventListener('blur', releaseSecureInputOnBlur)
  window.removeEventListener('keydown', onPickerKeydown)
})

function onSelect(id: string) {
  selectionGeneration++
  biometricLoading.value = false
  selectedId.value = id
  password.value = ''
  error.value = null
  selectedHasCredential.value = false
  // Focus is handled by the watcher below — the password panel is gated
  // mounted conditionally. Watch the ref so keyboard focus follows the
  // available form, independently of decorative transitions.

  // Check this profile's biometric credential, then auto-offer it.
  // Best-effort: a cancel or a vault rejection silently drops to password.
  if (biometricAvailable.value && profiles.value.length === 1 && !selectedProfile.value?.local_child) {
    void offerBiometric(id)
  }
}

async function offerBiometric(id: string) {
  const generation = selectionGeneration
  try {
    const exists = await biometricCredentialExists(id)
    if (disposed || generation !== selectionGeneration) return
    selectedHasCredential.value = exists
  } catch {
    if (disposed || generation !== selectionGeneration) return
    selectedHasCredential.value = false
  }
  if (selectedHasCredential.value && selectedId.value === id) {
    void unlockWithBiometric(true)
  }
}

// When the password panel mounts (Transition finishes), grab focus.
watch(passwordInput, (el) => {
  if (el) {
    // Two RAFs to clear any in-flight Transition style application.
    requestAnimationFrame(() => requestAnimationFrame(() => el.focus()))
  }
})

async function onBack() {
  const leftId = selectedId.value
  selectionGeneration++
  biometricLoading.value = false
  selectedId.value = null
  password.value = ''
  error.value = null
  // Return focus to the tile the user came from.
  await nextTick()
  tileButtons().find((tile) => tile.dataset.profileId === leftId)?.focus()
}

function tileButtons(): HTMLButtonElement[] {
  // A grid that is still fading out is inert; skip its tiles.
  return [...(pickerRoot.value?.querySelectorAll<HTMLButtonElement>('[data-picker-grid] button') ?? [])]
    .filter((tile) => !tile.closest('[inert]'))
}

function clearFind() {
  query.value = ''
  findInput.value?.focus()
}

function onFindEnter(event: KeyboardEvent) {
  // Enter also commits an input method's composition; that is not a choice.
  if (event.isComposing) return
  const [first, ...others] = visibleProfiles.value
  if (!first) return
  if (others.length === 0) onSelect(first.id)
  else tileButtons()[0]?.focus()
}

// On window, because nothing in the picker has focus when it first opens.
function onPickerKeydown(event: KeyboardEvent) {
  if (selectedId.value || event.defaultPrevented || event.isComposing) return
  if (event.metaKey || event.ctrlKey || event.altKey) return
  const target = event.target
  const onPage = target === document.body
  if (!onPage && !(target instanceof Node && pickerRoot.value?.contains(target))) return

  const inFind = target instanceof HTMLInputElement
  if (event.key === '/' && !inFind && findInput.value) {
    event.preventDefault()
    findInput.value.focus()
    return
  }
  if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) return
  // Left and right move the caret while typing; only Down leaves the field.
  if (inFind && event.key !== 'ArrowDown') return

  const tiles = tileButtons()
  const from = tiles.findIndex((tile) => tile === document.activeElement)
  event.preventDefault()
  if (from < 0) {
    tiles[0]?.focus()
    return
  }
  // Measure the list items: a hovered tile lifts, which would put it in a row of its own.
  const boxes = tiles.map((tile) => (tile.parentElement ?? tile).getBoundingClientRect())
  const next = nextTileIndex(boxes, from, event.key, document.documentElement.dir === 'rtl')
  if (next !== null) tiles[next]?.focus()
  else if (event.key === 'ArrowUp') findInput.value?.focus()
}

function onAddProfile() {
  router.push({ path: '/onboarding', query: { from: 'picker' } })
}

async function openLanding() {
  if (useDeepLinks().hasUnlockDestination()) return
  const path = await profileLanding()
  if (path && !disposed && !useDeepLinks().hasUnlockDestination()) await router.replace(path)
}

async function onUnlock() {
  if (!selectedId.value || password.value.length === 0) return
  unlocking.value = true
  error.value = null
  startUnlockStages()
  try {
    await unlockProfile(selectedId.value, password.value)
    unlockStatus.value = t('onboarding.profileSelect.welcomeBack')
    // Blur the password field *before* navigating away. On macOS a focused
    // password input holds Secure Event Input on; WKWebView can leak that
    // state if the field unmounts while focused, which suppresses global
    // hotkey tools (CGEventTaps) app-wide until restart. Explicitly blurring
    // first makes macOS release it.
    passwordInput.value?.blur()
    await openLanding()
  } catch (e) {
    error.value = errorMessage(e)
    password.value = ''
    await nextTick()
    requestAnimationFrame(() => passwordInput.value?.focus())
  } finally {
    unlocking.value = false
    clearUnlockStages()
  }
}

async function unlockWithBiometric(auto = false) {
  if (!selectedId.value || biometricLoading.value || unlocking.value) return
  biometricLoading.value = true
  if (!auto) error.value = null

  const profileId = selectedId.value
  const generation = selectionGeneration
  let vaultPassword: string
  try {
    vaultPassword = await getVaultPasswordViaBiometric(profileId, 'Unlock Alexandria')
    if (disposed || generation !== selectionGeneration) return
  } catch (e) {
    if (disposed || generation !== selectionGeneration) return
    // Retrieval failed (user cancelled, not enrolled on this device, or
    // missing keychain entitlement). Stay silent on auto; explain on a
    // deliberate tap.
    if (!auto) {
      const msg = errorMessage(e)
      if (/itemnotfound|not found/i.test(msg)) {
        error.value = t('onboarding.profileSelect.biometricNotSetup')
      } else if (/-34018/.test(msg)) {
        error.value = t('onboarding.profileSelect.biometricUnavailable')
      } else if (!/cancel/i.test(msg)) {
        error.value = t('onboarding.profileSelect.biometricFailed', { error: msg })
      }
    }
    biometricLoading.value = false
    return
  }
  biometricLoading.value = false

  // Got a password from the keychain — run the normal unlock against the
  // selected profile, reusing the progress stages.
  unlocking.value = true
  startUnlockStages()
  try {
    await unlockProfile(profileId, vaultPassword)
    unlockStatus.value = t('onboarding.profileSelect.welcomeBack')
    // See onUnlock: release Secure Event Input before unmounting.
    passwordInput.value?.blur()
    await openLanding()
  } catch (e) {
    // Stored credential was rejected by the vault. Drop to the password
    // form; only nag on a deliberate tap.
    if (!auto) {
      error.value = t('onboarding.profileSelect.biometricMismatch')
    }
    password.value = ''
    await nextTick()
    requestAnimationFrame(() => passwordInput.value?.focus())
  } finally {
    unlocking.value = false
    clearUnlockStages()
  }
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && selectedId.value && !showDeleteModal.value && !unlocking.value) {
    event.preventDefault()
    void onBack()
  }
}
</script>

<template>
  <OnboardingShell motto @keydown="onKeydown">
    <header class="ps-top"><BrandLockup /></header>
    <div ref="pickerRoot" class="ps-body">
      <template v-if="!selectedProfile">
        <h1 class="ps-title" data-launch="part">{{ $t('onboarding.profileSelect.heading') }}</h1>
        <p class="ps-intro" data-launch="part">{{ $t('onboarding.profileSelect.subtitle') }}</p>
      </template>

      <Transition name="fade" @before-leave="(el: Element) => el.setAttribute('inert', '')">
        <!-- Picker grid -->
        <div v-if="!selectedProfile" key="grid" data-launch="part">
          <div v-if="showFind" class="ps-find">
            <input
              ref="findInput"
              v-model="query"
              type="search"
              class="input min-h-11"
              :placeholder="$t('onboarding.profileSelect.findLabel')"
              :aria-label="$t('onboarding.profileSelect.findLabel')"
              autocomplete="off"
              autocapitalize="off"
              autocorrect="off"
              spellcheck="false"
              enterkeyhint="go"
              @keydown.enter.prevent="onFindEnter"
              @keydown.esc.prevent="query = ''"
            >
            <div role="status" class="text-center text-sm text-muted-foreground">
              <template v-if="query.trim()">
                <span v-if="visibleProfiles.length" class="sr-only">
                  {{ $t('onboarding.profileSelect.matchCount', { count: visibleProfiles.length }, visibleProfiles.length) }}
                </span>
                <span v-else class="block mt-4">{{ $t('onboarding.profileSelect.noMatches') }}</span>
              </template>
            </div>
            <div v-if="!visibleProfiles.length" class="text-center">
              <button
                type="button"
                class="pressable min-h-11 px-3 rounded-lg text-sm font-medium text-(--app-primary-ink) focus-visible:outline-2 focus-visible:outline-ring"
                @click="clearFind"
              >
                {{ $t('onboarding.profileSelect.clearFind') }}
              </button>
            </div>
          </div>

          <ul class="ps-grid" role="list" data-picker-grid>
            <li v-for="profile in visibleProfiles" :key="profile.id">
              <ProfileTile :profile="profile" @select="onSelect" />
            </li>
            <li>
              <AddProfileTile @click="onAddProfile" />
            </li>
          </ul>

          <p class="ps-hints">
            <span v-if="showFind"><kbd>/</kbd> {{ $t('onboarding.profileSelect.hintFind') }}</span>
            <span><kbd>←</kbd> <kbd>→</kbd> {{ $t('onboarding.profileSelect.hintChoose') }}</span>
            <span><kbd>↵</kbd> {{ $t('onboarding.profileSelect.hintOpen') }}</span>
          </p>
        </div>

        <!-- Password panel -->
        <div
          v-else
          key="unlock"
          class="ps-unlock"
        >
          <ProfileAvatar
            :avatar="selectedProfile.avatar"
            :fallback-name="selectedProfile.display_name"
            :color="selectedProfile.color"
            :seed="selectedProfile.id"
            :size="112"
          />
          <div class="ps-who">
            <h1 class="ps-name">{{ selectedProfile.display_name }}</h1>
            <p class="ps-detail">{{ selectedDetail }}</p>
          </div>

          <form class="w-full space-y-3" @submit.prevent="onUnlock">
            <AppInput
              ref="passwordInput"
              v-model="password"
              type="password"
              :label="selectedProfile.unlock_mode === 'age_appropriate_pin' ? $t('profile.family.pin') : $t('onboarding.password.passwordLabel')"
              :inputmode="selectedProfile.unlock_mode === 'age_appropriate_pin' ? 'numeric' : undefined"
              :error="error ?? ''"
              :disabled="unlocking"
            />
            <div role="status">
              <Transition
                enter-active-class="transition duration-(--duration-fast) ease-out"
                enter-from-class="opacity-0 -translate-y-1"
                enter-to-class="opacity-100 translate-y-0"
                leave-active-class="transition duration-(--duration-fast) ease-in"
                leave-from-class="opacity-100"
                leave-to-class="opacity-0"
              >
                <div
                  v-if="unlocking && unlockStatus"
                  class="flex items-center gap-2 text-xs text-muted-foreground"
                >
                  <span data-progress aria-hidden="true" class="inline-block h-3 w-3 rounded-full border-2 border-current border-e-transparent animate-spin" />
                  <span>{{ unlockStatus }}</span>
                </div>
              </Transition>
              <p v-if="unlocking && slowUnlock" class="mt-3 text-xs text-muted-foreground">
                {{ $t('onboarding.profileSelect.stillUnlocking') }}
              </p>
            </div>
            <div class="flex items-center gap-2">
              <AppButton
                type="button"
                variant="ghost"
                :disabled="unlocking"
                @click="onBack"
              >
                {{ $t('common.actions.back') }}
              </AppButton>
              <AppButton
                type="submit"
                :loading="unlocking"
                :disabled="unlocking || password.length === 0"
                class="flex-1"
              >
                {{ $t('onboarding.profileSelect.unlock') }}
              </AppButton>
            </div>

            <AppButton
              v-if="biometricEnabled"
              type="button"
              variant="secondary"
              class="w-full"
              :loading="biometricLoading"
              :disabled="unlocking || biometricLoading"
              @click="unlockWithBiometric(false)"
            >
              <svg class="me-1.5 h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8">
                <path stroke-linecap="round" stroke-linejoin="round" d="M12 11c-1.1 0-2 .9-2 2v1m4-3c1.1 0 2 .9 2 2v2m-9-5a7 7 0 0110 0M5 8a10 10 0 0114 0M9 19c-.5-1-1-2.2-1-4m8 3a14 14 0 00.5-5" />
              </svg>
              {{ $t('onboarding.profileSelect.unlockBiometric') }}
            </AppButton>

            <div class="pt-6 text-center">
              <button
                type="button"
                class="min-h-11 text-sm text-muted-foreground hover:text-error hover:underline transition-colors disabled:opacity-50"
                :disabled="unlocking || biometricLoading"
                @click="openDeleteModal"
              >
                {{ $t('onboarding.profileSelect.deleteVault') }}
              </button>
            </div>
          </form>
        </div>
      </Transition>
    </div>

    <AppModal
      :open="showDeleteModal"
      :title="$t('onboarding.profileSelect.deleteVaultTitle', { name: selectedProfile?.display_name ?? '' })"
      max-width="26rem"
      @close="closeDeleteModal"
    >
      <div class="space-y-4">
        <AppAlert variant="error">
          {{ $t('onboarding.profileSelect.deleteVaultWarning') }}
        </AppAlert>
        <p class="text-sm text-muted-foreground">
          {{
            selectedProfile?.unlock_mode === 'age_appropriate_pin'
              ? $t('onboarding.profileSelect.deleteVaultEnterPin')
              : $t('onboarding.profileSelect.deleteVaultEnterPassword')
          }}
        </p>
        <form class="space-y-3" @submit.prevent="confirmDeleteVault">
          <AppInput
            v-model="deletePassword"
            type="password"
            :label="selectedProfile?.unlock_mode === 'age_appropriate_pin' ? $t('profile.family.pin') : $t('onboarding.password.passwordLabel')"
            :inputmode="selectedProfile?.unlock_mode === 'age_appropriate_pin' ? 'numeric' : undefined"
            :error="deleteError"
            :disabled="deleting"
          />
          <div class="flex gap-2">
            <AppButton
              type="button"
              variant="ghost"
              class="flex-1"
              :disabled="deleting"
              @click="closeDeleteModal"
            >
              {{ $t('common.actions.cancel') }}
            </AppButton>
            <AppButton
              type="submit"
              variant="danger"
              class="flex-1"
              :loading="deleting"
              :disabled="deleting || deletePassword.length === 0"
            >
              {{ $t('onboarding.profileSelect.deleteVaultConfirm') }}
            </AppButton>
          </div>
        </form>
      </div>
    </AppModal>
  </OnboardingShell>
</template>

<style scoped>
.ps-top { display: flex; justify-content: center; }
.ps-body { position: relative; width: 100%; max-width: 48rem; margin: auto; padding-block: 2.5rem; }
.ps-title { margin: 0; font-size: 1.875rem; font-weight: 600; letter-spacing: -0.02em; line-height: 1.2; text-align: center; color: var(--app-foreground); }
.ps-intro { margin: 0.75rem 0 2.25rem; font-size: 0.875rem; text-align: center; color: var(--app-muted-foreground); }
.ps-find { max-width: 21.25rem; margin: 0 auto 1.75rem; }
.ps-grid { display: flex; flex-wrap: wrap; justify-content: center; gap: 2rem 1.5rem; }
.ps-hints { display: none; }
.ps-unlock { display: grid; justify-items: center; gap: 1rem; width: 100%; max-width: 22rem; margin-inline: auto; }
.ps-who { max-width: 100%; }
.ps-name { margin: 0; font-size: 1.5rem; font-weight: 600; letter-spacing: -0.015em; text-align: center; color: var(--app-foreground); overflow-wrap: anywhere; }
.ps-detail { margin: 0.25rem 0 0; font-size: 0.875rem; text-align: center; color: var(--app-muted-foreground); }
/* Only where a keyboard is the likely input. */
@media (min-width: 900px) and (hover: hover) and (pointer: fine) {
  .ps-hints { display: flex; justify-content: center; gap: 1.25rem; margin-top: 2.75rem; font-size: 0.75rem; color: var(--app-muted-foreground); }
  .ps-hints kbd { padding: 0.125rem 0.375rem; border: 1px solid var(--app-border); border-radius: 0.375rem; background: var(--app-card); }
}
@media (max-width: 899px) {
  /* The password sits in the upper half, clear of the keyboard. */
  .ps-body { margin: 2rem auto 0; padding-top: 0; }
  .ps-title { font-size: 1.5rem; }
  .ps-intro { margin: 0.5rem 0 1.75rem; }
  .ps-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 1.75rem 0.375rem; max-width: 25.625rem; margin-inline: auto; }
}
.fade-enter-active { transition: opacity var(--transition-base), transform var(--transition-base); }
.fade-leave-active { position: absolute; width: 100%; transition: opacity var(--transition-fast); pointer-events: none; }
.fade-enter-from,
.fade-leave-to {
  opacity: 0;
  transform: translateY(4px);
}
</style>
