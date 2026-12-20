<script setup lang="ts">
// One guardian link being made, on either device: the two people and how
// recently each device was heard from, four steps with whose turn it is, and
// what to do now. `entry` null on the adult's side is the paste-a-code step;
// on the learner's side it is a code still being made.
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import type { GuardianActivation } from '@/types'
import { AppButton, AppModal } from '@/components/ui'
import ProfileAvatar from '@/components/profile/ProfileAvatar.vue'
import QrCodeDisplay from '@/components/tutoring/QrCodeDisplay.vue'
import QrCodeScanner from '@/components/tutoring/QrCodeScanner.vue'
import { useProfiles } from '@/composables/useProfiles'
import { useGuardian } from '@/composables/useGuardian'
import { useGuardianActivation } from '@/composables/useGuardianActivation'
import { errorMessage } from '@/utils/errorMessage'
import { ACTIVATION_PICTURES, readInvite } from './activationPictures'

const props = withDefaults(defineProps<{
  side: 'child' | 'guardian'
  entry: GuardianActivation | null
  flat?: boolean
  /** Adult side: a code to start with (a deep link). */
  initialCode?: string
  /** Learner side, no entry yet: the code is being made, or making it failed. */
  making?: boolean
  makeFailed?: boolean
  /** Adult side, paste step: offer Cancel. */
  cancellable?: boolean
  /** Learner side: offer to leave and finish later (the gate). */
  canLeave?: boolean
}>(), { flat: false, initialCode: '', making: false, makeFailed: false, cancellable: false, canLeave: false })

const emit = defineEmits<{
  continue: []
  later: []
  makeCode: []
  linked: []
  cancel: []
}>()

const { t, locale } = useI18n()
const router = useRouter()
const { activeProfile, activeIdentity } = useProfiles()
const { acceptInvite } = useGuardian()
const { now, decide, retry } = useGuardianActivation()

const isChild = computed(() => props.side === 'child')
const step = computed(() => props.entry?.step ?? 'code')

// Adult side, paste step.
const pasted = ref(props.initialCode)
watch(() => props.initialCode, (code) => { if (code) pasted.value = code })
const pastedInvite = computed(() => (pasted.value.trim() ? readInvite(pasted.value) : null))
const linking = ref(false)
const linkError = ref('')
watch(pasted, () => { linkError.value = '' })
const scanning = ref(false)
const scanError = ref('')

const busy = ref(false)
const actionError = ref('')
const copied = ref(false)
const showQr = ref(false)

function sentence(text: string): string {
  return text ? text.charAt(0).toLocaleUpperCase(locale.value) + text.slice(1) : text
}

/** This device's person: display name, then @username, then a neutral "You". */
const myName = computed(() =>
  activeIdentity.value?.display_name || activeProfile.value?.display_name
    || (activeIdentity.value?.username ? `@${activeIdentity.value.username}` : '')
    || t('guardian.activation.you'))
const myNamed = computed(() => !!(activeIdentity.value?.display_name || activeProfile.value?.display_name || activeIdentity.value?.username))
const myInitial = computed(() => (myNamed.value ? Array.from(myName.value.replace(/^@/, ''))[0]?.toLocaleUpperCase(locale.value) ?? '' : ''))
/** A chosen picture or emoji; the default identicon and plain smiley count as none. */
const myAvatar = computed(() => {
  const avatar = activeProfile.value?.avatar
  if (!avatar || avatar.kind === 'identicon' || (avatar.kind === 'emoji' && avatar.value === '🙂')) return null
  return avatar
})
/** The other person's name, or a neutral "your guardian" / "your child". */
const otherName = computed(() =>
  props.entry?.other_name
    || (!isChild.value && !props.entry ? pastedInvite.value?.name : null)
    || t(isChild.value ? 'guardian.activation.someone.guardian' : 'guardian.activation.someone.child'))
const named = computed(() => !!(props.entry?.other_name || (!isChild.value && !props.entry && pastedInvite.value?.name)))
const otherInitial = computed(() => (named.value ? Array.from(otherName.value)[0]?.toLocaleUpperCase(locale.value) ?? '' : ''))

const presence = computed(() => props.entry?.presence ?? 'never')
const presenceText = computed(() => {
  if (presence.value === 'open') return t('guardian.activation.presence.open')
  const seen = props.entry?.other_seen_at ? Date.parse(props.entry.other_seen_at) : NaN
  if (presence.value === 'seen' && !Number.isNaN(seen)) {
    const minutes = Math.round((now.value - seen) / 60000)
    const rtf = new Intl.RelativeTimeFormat(locale.value, { numeric: 'auto' })
    const when = minutes < 60
      ? rtf.format(-Math.max(1, minutes), 'minute')
      : minutes < 60 * 24 ? rtf.format(-Math.round(minutes / 60), 'hour') : rtf.format(-Math.round(minutes / 1440), 'day')
    return t('guardian.activation.presence.seen', { when })
  }
  return t('guardian.activation.presence.never')
})

const steps = computed(() => {
  const name = otherName.value
  return isChild.value
    ? [t('guardian.activation.steps.child.code'), sentence(t('guardian.activation.steps.child.adds', { name })),
        t('guardian.activation.steps.child.yes'), t('guardian.activation.steps.linked')]
    : [sentence(t('guardian.activation.steps.guardian.code', { name })), t('guardian.activation.steps.guardian.add', { name }),
        sentence(t('guardian.activation.steps.guardian.yes', { name })), t('guardian.activation.steps.linked')]
})
const current = computed(() => {
  switch (step.value) {
    case 'code': case 'reaching': return 1
    case 'confirm': return 2
    case 'finishing': return 3
    case 'away': return props.entry?.answered ? 3 : 2
    case 'linked': return 4
  }
  return 1
})
const myTurn = computed(() => (isChild.value && step.value === 'confirm') || (!isChild.value && step.value === 'code'))
const connector = computed(() => {
  if (step.value === 'linked') return 'linked'
  if (step.value === 'away') return 'broken'
  if (step.value === 'reaching' || step.value === 'finishing') return 'trying'
  return presence.value === 'open' ? 'ready' : 'idle'
})
const pictures = computed(() => (props.entry?.pictures ?? []).map(key => ({
  key, emoji: ACTIVATION_PICTURES[key] ?? '', word: sentence(t(`guardian.activation.pictures.${key}`)),
})))

const nextTry = computed(() => {
  const at = props.entry?.next_retry_at ? Date.parse(props.entry.next_retry_at) : NaN
  if (Number.isNaN(at)) return null
  return Math.max(0, Math.ceil((at - now.value) / 1000))
})
const expiry = computed(() => {
  const at = props.entry?.expires_at ? new Date(props.entry.expires_at) : null
  return at ? new Intl.DateTimeFormat(locale.value, { month: 'short', day: 'numeric' }).format(at) : ''
})

async function copyCode() {
  if (!props.entry?.code) return
  try {
    await navigator.clipboard.writeText(props.entry.code)
    copied.value = true
    setTimeout(() => { copied.value = false }, 2000)
  } catch (e) {
    actionError.value = errorMessage(e)
  }
}

async function answer(accept: boolean) {
  if (!props.entry?.offer_id) return
  busy.value = true
  actionError.value = ''
  try { await decide(props.entry.offer_id, accept) } catch (e) { actionError.value = errorMessage(e) } finally { busy.value = false }
}

async function tryNow() {
  if (!props.entry) return
  actionError.value = ''
  try { await retry(props.entry.id) } catch (e) { actionError.value = errorMessage(e) }
}

async function link() {
  const code = pasted.value.trim()
  if (!code) return
  if (!readInvite(code)) {
    linkError.value = t('guardian.activation.guardian.badCode')
    return
  }
  linking.value = true
  linkError.value = ''
  try {
    await acceptInvite(code)
    await useGuardianActivation().refresh()
    pasted.value = ''
    emit('linked')
  } catch (e) {
    linkError.value = errorMessage(e)
  } finally {
    linking.value = false
  }
}

function scanned(value: string) {
  scanning.value = false
  pasted.value = value
}

function openNotebook() {
  if (props.entry) void router.push(`/guardian/child/${props.entry.id}`)
}
</script>

<template>
  <section
    class="tracker text-start"
    :class="flat ? 'tracker-flat' : 'card'"
    :data-state="step"
    :data-side="side"
    data-testid="activation-tracker"
  >
    <!-- The two people, each with how recently their device was heard from. -->
    <div class="flex items-start gap-2 sm:gap-4">
      <div class="person">
        <div class="avatar">
          <ProfileAvatar
            v-if="activeProfile && myAvatar"
            :avatar="myAvatar"
            :color="activeProfile.color"
            :fallback-name="myName"
            :seed="activeProfile.id"
            :size="52"
          />
          <span v-else class="avatar-blank" :class="isChild ? 'other-child' : 'other-adult'">
            <span v-if="myInitial">{{ myInitial }}</span>
            <svg v-else class="size-6" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><circle cx="12" cy="8" r="4" /><path d="M4 20c1.5-3.5 4.5-5 8-5s6.5 1.5 8 5" stroke-linecap="round" /></svg>
          </span>
          <span class="dot dot-open presence-pulse" />
        </div>
        <div class="text-sm font-semibold text-foreground max-w-full break-words line-clamp-2" data-testid="activation-me">{{ myName }}</div>
        <div class="text-xs text-muted-foreground">{{ $t('guardian.activation.thisDevice') }}</div>
      </div>

      <div class="connector" :data-kind="connector" aria-hidden="true">
        <span class="line" data-progress />
        <span class="badge">
          <svg v-if="connector === 'linked'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4"><path d="M5 12.5l4.5 4.5L19 7.5" stroke-linecap="round" stroke-linejoin="round" /></svg>
          <svg v-else-if="connector === 'broken'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 7v6m0 4h.01" stroke-linecap="round" /></svg>
          <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M13.2 10.8a4 4 0 00-5.66 0l-2.83 2.83a4 4 0 105.66 5.66l1.06-1.06M10.8 13.2a4 4 0 005.66 0l2.83-2.83a4 4 0 10-5.66-5.66l-1.06 1.06" stroke-linecap="round" stroke-linejoin="round" /></svg>
        </span>
      </div>

      <div class="person" data-testid="activation-other">
        <div class="avatar other" :class="isChild ? 'other-adult' : 'other-child'">
          <span v-if="otherInitial">{{ otherInitial }}</span>
          <svg v-else class="size-6" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><circle cx="12" cy="8" r="4" /><path d="M4 20c1.5-3.5 4.5-5 8-5s6.5 1.5 8 5" stroke-linecap="round" /></svg>
          <span class="dot" :class="[`dot-${presence}`, { 'presence-pulse': presence === 'open' }]" />
        </div>
        <div class="text-sm font-semibold text-foreground max-w-full break-words line-clamp-2">{{ sentence(otherName) }}</div>
        <div class="text-xs" :class="presence === 'open' ? 'text-success-text' : 'text-muted-foreground'" data-testid="activation-presence">{{ presenceText }}</div>
      </div>
    </div>

    <!-- Four steps; the current one says whose turn it is. -->
    <ol class="steps">
      <li
        v-for="(label, i) in steps"
        :key="i"
        class="step"
        :class="{ done: i < current || step === 'linked', now: i === current && step !== 'linked', blocked: i === current && step === 'away' }"
        :aria-current="i === current && step !== 'linked' ? 'step' : undefined"
      >
        <span class="mark">
          <svg v-if="i < current || step === 'linked'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3"><path d="M5 12.5l4.5 4.5L19 7.5" stroke-linecap="round" stroke-linejoin="round" /></svg>
          <template v-else>{{ i + 1 }}</template>
        </span>
        <span class="label">{{ label }}</span>
      </li>
    </ol>

    <!-- What to do now. -->
    <div
      class="panel"
      :class="{ 'panel-turn': myTurn, 'panel-ok': step === 'linked', 'panel-warn': step === 'away' }"
      aria-live="polite"
      data-testid="activation-panel"
    >
      <span v-if="step !== 'linked'" class="chip" :class="myTurn ? 'chip-turn' : 'chip-wait'">
        {{ myTurn ? $t('guardian.activation.turn.yours') : step === 'away' ? $t('guardian.activation.turn.paused') : $t('guardian.activation.turn.waiting', { name: otherName }) }}
      </span>

      <!-- LEARNER -->
      <template v-if="isChild">
        <template v-if="step === 'code'">
          <h2 class="ptitle">{{ $t('guardian.activation.child.codeTitle', { name: otherName }) }}</h2>
          <template v-if="entry?.code">
            <code class="codebox" data-testid="activation-code">{{ entry.code }}</code>
            <div class="flex flex-wrap gap-2">
              <AppButton size="sm" @click="copyCode">{{ copied ? $t('guardian.activation.child.copied') : $t('guardian.activation.child.copy') }}</AppButton>
              <AppButton size="sm" variant="outline" @click="showQr = true">{{ $t('guardian.activation.child.showQr') }}</AppButton>
            </div>
            <p class="pnote">{{ $t('guardian.activation.child.codeNote', { name: otherName }) }}</p>
          </template>
          <template v-else-if="making">
            <p class="pbody flex items-center gap-2"><span class="spin" data-progress aria-hidden="true" />{{ $t('guardian.activation.child.making') }}</p>
            <div class="codebox codebox-empty" aria-hidden="true" />
          </template>
          <template v-else>
            <p class="pbody">{{ makeFailed ? $t('guardian.activation.child.makeFailed') : $t('guardian.activation.child.makeBody') }}</p>
            <div><AppButton @click="emit('makeCode')">{{ makeFailed ? $t('guardian.activation.child.tryAgain') : $t('guardian.activation.child.make') }}</AppButton></div>
          </template>
        </template>
        <template v-else-if="step === 'reaching'">
          <h2 class="ptitle"><span class="spin" data-progress aria-hidden="true" />{{ sentence($t('guardian.activation.child.reachingTitle', { name: otherName })) }}</h2>
          <p class="pbody">{{ $t('guardian.activation.child.reachingBody') }}</p>
        </template>
        <template v-else-if="step === 'confirm'">
          <h2 class="ptitle">{{ named ? $t('guardian.activation.child.confirmTitle', { name: otherName }) : $t('guardian.activation.child.confirmTitleUnnamed') }}</h2>
          <p class="pbody">{{ $t('guardian.activation.child.confirmBody', { name: otherName }) }}</p>
          <div class="words" data-testid="activation-pictures">
            <span v-for="p in pictures" :key="p.key" class="word"><span class="text-2xl" aria-hidden="true">{{ p.emoji }}</span>{{ p.word }}</span>
          </div>
          <p class="pnote">{{ sentence($t('guardian.activation.child.consentShort', { name: otherName })) }}</p>
          <details class="disclosure" data-testid="activation-consent">
            <summary>{{ sentence($t('guardian.activation.child.consentMore', { name: otherName })) }}</summary>
            <p class="pnote">{{ $t('guardian.consent.identity') }} {{ $t('learn.notebook.activeExample') }}</p>
          </details>
          <div class="choice">
            <AppButton :disabled="busy" @click="answer(true)">{{ named ? $t('guardian.activation.child.yes', { name: otherName }) : $t('guardian.activation.child.yesUnnamed') }}</AppButton>
            <AppButton variant="outline" :disabled="busy" @click="answer(false)">{{ $t('guardian.activation.child.no') }}</AppButton>
          </div>
        </template>
        <template v-else-if="step === 'finishing'">
          <h2 class="ptitle"><span class="spin" data-progress aria-hidden="true" />{{ $t('guardian.activation.finishingTitle', { name: otherName }) }}</h2>
          <p class="pbody">{{ $t('guardian.activation.finishingBody') }}</p>
          <div class="bar"><span class="bar-fill" data-progress /></div>
        </template>
        <template v-else-if="step === 'linked'">
          <div class="celebrate" aria-hidden="true">✓</div>
          <h2 class="ptitle justify-center text-center">{{ $t('guardian.activation.child.linkedTitle', { name: otherName }) }}</h2>
          <p class="pbody text-center">{{ sentence($t('guardian.activation.child.linkedBody', { name: otherName })) }}</p>
          <div class="flex justify-center"><AppButton @click="emit('continue')">{{ $t('guardian.activation.child.continue') }}</AppButton></div>
        </template>
        <template v-else-if="step === 'away'">
          <h2 class="ptitle">{{ sentence($t('guardian.activation.awayTitle', { name: otherName })) }}</h2>
          <p class="pbody">{{ $t('guardian.activation.awayBody', { name: otherName }) }}</p>
          <div v-if="canLeave" class="flex flex-wrap gap-2"><AppButton size="sm" variant="outline" @click="emit('later')">{{ $t('guardian.activation.child.later') }}</AppButton></div>
        </template>
      </template>

      <!-- ADULT -->
      <template v-else>
        <template v-if="step === 'code'">
          <h2 class="ptitle">{{ named ? $t('guardian.activation.guardian.codeTitle', { name: otherName }) : $t('guardian.activation.guardian.codeTitleUnnamed') }}</h2>
          <p class="pbody">{{ sentence($t('guardian.activation.guardian.codeBody', { name: otherName, title: sentence($t('guardian.activation.child.codeTitle', { name: $t('guardian.activation.someone.guardian') })) })) }}</p>
          <form class="flex flex-col sm:flex-row gap-2" @submit.prevent="link">
            <input
              v-model="pasted"
              class="input flex-1 min-w-0"
              :placeholder="$t('guardian.activation.guardian.paste')"
              :aria-label="$t('guardian.activation.guardian.codeLabel')"
              autocomplete="off"
              spellcheck="false"
              data-testid="activation-code-input"
            >
            <div class="flex gap-2">
              <AppButton type="submit" class="flex-1 sm:flex-none" :loading="linking" :disabled="!pasted.trim()">
                {{ named ? $t('guardian.activation.guardian.link', { name: otherName }) : $t('guardian.children.linkChild') }}
              </AppButton>
              <AppButton variant="outline" type="button" @click="scanError = ''; scanning = true">{{ $t('guardian.activation.guardian.scan') }}</AppButton>
            </div>
          </form>
          <div v-if="cancellable" class="-mt-1">
            <button type="button" class="text-sm text-muted-foreground hover:text-foreground underline-offset-2 hover:underline" @click="emit('cancel')">{{ $t('common.actions.cancel') }}</button>
          </div>
          <p v-if="linkError" class="text-sm text-error" role="alert">{{ linkError }}</p>
        </template>
        <template v-else-if="step === 'reaching'">
          <h2 class="ptitle"><span class="spin" data-progress aria-hidden="true" />{{ sentence($t('guardian.activation.guardian.reachingTitle', { name: otherName })) }}</h2>
          <p class="pbody">
            {{ $t('guardian.activation.askOpen', { name: otherName }) }}
            <template v-if="nextTry !== null"> {{ nextTry > 0 ? $t('guardian.activation.guardian.nextTry', { n: nextTry }) : $t('guardian.activation.guardian.tryingNow') }}</template>
          </p>
          <div class="flex flex-wrap gap-2"><AppButton size="sm" variant="outline" @click="tryNow">{{ $t('guardian.activation.guardian.tryNow') }}</AppButton></div>
        </template>
        <template v-else-if="step === 'confirm'">
          <h2 class="ptitle">{{ sentence($t('guardian.activation.guardian.confirmTitle', { name: otherName })) }}</h2>
          <p class="pbody">{{ sentence($t('guardian.activation.guardian.confirmBody', { name: otherName })) }}</p>
          <div class="words" data-testid="activation-pictures">
            <span v-for="p in pictures" :key="p.key" class="word"><span class="text-2xl" aria-hidden="true">{{ p.emoji }}</span>{{ p.word }}</span>
          </div>
        </template>
        <template v-else-if="step === 'finishing'">
          <h2 class="ptitle"><span class="spin" data-progress aria-hidden="true" />{{ $t('guardian.activation.finishingTitle', { name: otherName }) }}</h2>
          <p class="pbody">{{ $t('guardian.activation.finishingBody') }}</p>
          <div class="bar"><span class="bar-fill" data-progress /></div>
        </template>
        <template v-else-if="step === 'linked'">
          <div class="celebrate" aria-hidden="true">✓</div>
          <h2 class="ptitle justify-center text-center">{{ sentence($t('guardian.activation.guardian.linkedTitle', { name: otherName })) }}</h2>
          <p class="pbody text-center">{{ sentence($t('guardian.activation.guardian.linkedBody', { name: otherName })) }}</p>
          <div class="flex justify-center"><AppButton @click="openNotebook">{{ $t('guardian.activation.guardian.open', { name: otherName }) }}</AppButton></div>
        </template>
        <template v-else-if="step === 'away'">
          <h2 class="ptitle">{{ sentence($t('guardian.activation.awayTitle', { name: otherName })) }}</h2>
          <p class="pbody">{{ $t('guardian.activation.awayBody', { name: otherName }) }}</p>
          <div class="flex flex-wrap gap-2"><AppButton size="sm" variant="outline" @click="tryNow">{{ $t('guardian.activation.guardian.tryNow') }}</AppButton></div>
        </template>
      </template>
      <p v-if="actionError" class="text-sm text-error" role="alert">{{ actionError }}</p>
    </div>

    <p v-if="step !== 'linked'" class="foot">
      <template v-if="isChild">{{ expiry ? $t('guardian.activation.child.foot', { date: expiry }) : $t('guardian.activation.child.footNoDate') }}</template>
      <template v-else>{{ $t('guardian.activation.guardian.foot') }}</template>
    </p>

    <AppModal :open="showQr" :title="$t('guardian.activation.child.qrTitle')" max-width="24rem" @close="showQr = false">
      <p class="text-sm text-muted-foreground">{{ sentence($t('guardian.activation.child.qrBody', { name: otherName })) }}</p>
      <div class="mt-4 flex justify-center">
        <QrCodeDisplay :value="entry?.code ?? ''" :size="260" />
      </div>
      <template #footer>
        <div class="flex justify-end"><AppButton class="min-h-11" @click="showQr = false">{{ $t('common.actions.done') }}</AppButton></div>
      </template>
    </AppModal>
    <AppModal :open="scanning" :title="$t('guardian.activation.guardian.scanTitle')" max-width="24rem" @close="scanning = false">
      <QrCodeScanner v-if="scanning" @scan="scanned" @error="(message: string) => { scanError = message }" />
      <p v-if="scanError" class="mt-2 text-xs text-error">{{ scanError }}</p>
      <template #footer>
        <div class="flex justify-end"><AppButton variant="outline" class="min-h-11" @click="scanning = false">{{ $t('common.actions.cancel') }}</AppButton></div>
      </template>
    </AppModal>
  </section>
</template>

<style scoped>
.tracker { padding: 1.25rem; display: flex; flex-direction: column; gap: 1.25rem; }
@media (min-width: 640px) { .tracker { padding: 1.5rem; } }
.tracker.tracker-flat { padding: 0; }
.person { display: flex; flex-direction: column; align-items: center; gap: 2px; width: 5.5rem; flex-shrink: 0; text-align: center; min-width: 0; }
.avatar { position: relative; width: 3.25rem; height: 3.25rem; border-radius: 9999px; display: grid; place-items: center; margin-bottom: 6px; }
.other { font-size: 1.2rem; font-weight: 700; }
.avatar-blank { width: 100%; height: 100%; border-radius: inherit; display: grid; place-items: center; font-size: 1.2rem; font-weight: 700; }
.other-adult { color: var(--color-primary-foreground); background: var(--color-primary); }
.other-child { color: var(--color-success); background: color-mix(in oklab, var(--color-success) 14%, transparent); }
.dot { position: absolute; right: 1px; bottom: 1px; width: 14px; height: 14px; border-radius: 9999px; box-shadow: 0 0 0 3px var(--color-card); }
.dot-open { background: var(--color-success); }
.dot-seen { background: var(--color-warning); }
.dot-never { background: color-mix(in oklab, var(--color-muted-foreground) 45%, transparent); }
.presence-pulse::after { content: ''; position: absolute; inset: 0; border-radius: 9999px; background: var(--color-success); animation: presence-pulse 2s cubic-bezier(0, 0, .2, 1) infinite; opacity: .6; }
@keyframes presence-pulse { 75%, 100% { transform: scale(2); opacity: 0; } }

.connector { position: relative; flex: 1; height: 3.25rem; display: grid; place-items: center; min-width: 3rem; }
.connector .line { position: absolute; left: 0; right: 0; top: 50%; height: 2px; transform: translateY(-50%);
  background-image: linear-gradient(90deg, var(--lc) 50%, transparent 50%); background-size: 10px 2px; --lc: color-mix(in oklab, var(--color-muted-foreground) 40%, transparent); }
.connector[data-kind='ready'] .line { --lc: color-mix(in oklab, var(--color-primary) 55%, transparent); }
.connector[data-kind='trying'] .line { --lc: var(--color-primary); animation: link-dash .8s linear infinite; }
.connector[data-kind='linked'] .line { background: var(--color-success); }
.connector[data-kind='broken'] .line { --lc: var(--color-warning); }
@keyframes link-dash { to { background-position: 10px 0; } }
.connector .badge { position: relative; width: 2rem; height: 2rem; border-radius: 9999px; display: grid; place-items: center; background: var(--color-card); border: 1px solid var(--color-border); color: var(--color-muted-foreground); }
.connector .badge svg { width: 1rem; height: 1rem; }
.connector[data-kind='trying'] .badge, .connector[data-kind='ready'] .badge { color: var(--app-primary-ink); border-color: color-mix(in oklab, var(--color-primary) 40%, transparent); }
.connector[data-kind='linked'] .badge { color: var(--color-success-foreground); background: var(--color-success); border-color: transparent; }
.connector[data-kind='broken'] .badge { color: var(--color-warning-text); border-color: var(--color-warning); }

.steps { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: .25rem; position: relative; }
.step { display: flex; flex-direction: column; align-items: center; gap: 6px; text-align: center; position: relative; }
.step:not(:last-child)::after { content: ''; position: absolute; top: 13px; left: calc(50% + 17px); right: calc(-50% + 17px); height: 2px; background: var(--color-border); }
.step.done:not(:last-child)::after { background: var(--color-success); }
.mark { width: 28px; height: 28px; border-radius: 9999px; display: grid; place-items: center; font-size: 12px; font-weight: 600; border: 2px solid var(--color-border); color: var(--color-muted-foreground); background: var(--color-card); z-index: 1; }
.mark svg { width: 14px; height: 14px; }
.step.done .mark { background: var(--color-success); border-color: var(--color-success); color: var(--color-success-foreground); }
.step.now .mark { border-color: var(--color-primary); color: var(--app-primary-ink); box-shadow: 0 0 0 4px color-mix(in oklab, var(--color-primary) 18%, transparent); }
.step.blocked .mark { border-color: var(--color-warning); color: var(--color-warning-text); box-shadow: 0 0 0 4px color-mix(in oklab, var(--color-warning) 18%, transparent); }
.label { font-size: 11.5px; line-height: 1.25; color: var(--color-muted-foreground); overflow-wrap: anywhere; }
.step.now .label { color: var(--color-foreground); font-weight: 600; }

.panel { border: 1px solid var(--color-border); border-radius: 0.9rem; padding: 1rem; display: flex; flex-direction: column; gap: .7rem; background: color-mix(in oklab, var(--color-muted) 30%, transparent); }
.panel-turn { border-color: color-mix(in oklab, var(--color-primary) 45%, transparent); background: color-mix(in oklab, var(--color-primary) 7%, transparent); }
.panel-ok { border-color: color-mix(in oklab, var(--color-success) 45%, transparent); background: color-mix(in oklab, var(--color-success) 8%, transparent); align-items: stretch; }
.panel-warn { border-color: color-mix(in oklab, var(--color-warning) 55%, transparent); background: color-mix(in oklab, var(--color-warning) 8%, transparent); }
.chip { align-self: flex-start; font-size: 11px; font-weight: 600; letter-spacing: .02em; padding: 3px 9px; border-radius: 9999px; }
.chip-turn { background: var(--color-primary); color: var(--color-primary-foreground); }
.chip-wait { background: color-mix(in oklab, var(--color-muted-foreground) 14%, transparent); color: var(--color-muted-foreground); }
.panel-warn .chip-wait { background: color-mix(in oklab, var(--color-warning) 22%, transparent); color: var(--color-warning-text); }
.ptitle { display: flex; align-items: center; gap: .55rem; font-size: 1.05rem; font-weight: 700; color: var(--color-foreground); overflow-wrap: anywhere; }
.pbody { font-size: .875rem; color: var(--color-muted-foreground); }
.pnote { font-size: .78rem; color: var(--color-muted-foreground); }
.codebox { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; border-radius: .6rem; padding: .7rem .8rem; font-family: var(--font-mono, ui-monospace, monospace); font-size: .75rem; color: var(--color-foreground); background: var(--color-card); border: 1px dashed var(--color-border); user-select: all; }
.codebox-empty { height: 2.4rem; }
.input { min-height: 2.75rem; border-radius: .55rem; border: 1px solid var(--color-border); background: var(--color-card); padding: 0 .8rem; font-size: .875rem; color: var(--color-foreground); }
.input:focus { outline: 2px solid color-mix(in oklab, var(--color-primary) 45%, transparent); outline-offset: 1px; }
.disclosure { margin-top: -.35rem; }
.disclosure summary { cursor: pointer; width: fit-content; font-size: .8rem; font-weight: 600; color: var(--app-primary-ink); border-radius: .3rem; }
.disclosure summary:focus-visible { outline: 2px solid color-mix(in oklab, var(--color-primary) 45%, transparent); outline-offset: 2px; }
.disclosure[open] summary { margin-bottom: .35rem; }
/* Yes and No side by side on a phone, so both stay above the fold. */
.choice { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: .5rem; }
.choice :deep(.btn) { padding-inline: .75rem; text-align: center; overflow-wrap: anywhere; }
@media (min-width: 640px) { .choice { display: flex; flex-wrap: wrap; } }
.words { display: flex; gap: .5rem; }
.word { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: center; gap: 2px; padding: .6rem .3rem; border-radius: .75rem; background: var(--color-card); border: 1px solid var(--color-border); font-size: .8rem; font-weight: 600; color: var(--color-foreground); text-align: center; overflow-wrap: anywhere; }
.spin { width: 1rem; height: 1rem; border-radius: 9999px; border: 2px solid color-mix(in oklab, var(--color-primary) 25%, transparent); border-top-color: var(--color-primary); animation: tracker-spin .8s linear infinite; flex-shrink: 0; }
@keyframes tracker-spin { to { transform: rotate(360deg); } }
.bar { height: 6px; border-radius: 9999px; background: color-mix(in oklab, var(--color-primary) 15%, transparent); overflow: hidden; }
.bar-fill { display: block; height: 100%; width: 40%; border-radius: inherit; background: var(--color-primary); animation: tracker-bar 1.6s ease-in-out infinite; }
@keyframes tracker-bar { from { transform: translateX(-100%); } to { transform: translateX(250%); } }
.celebrate { margin: .5rem auto 0; width: 3.5rem; height: 3.5rem; border-radius: 9999px; display: grid; place-items: center; font-size: 1.6rem; font-weight: 800; color: var(--color-success-foreground); background: var(--color-success); box-shadow: 0 0 0 8px color-mix(in oklab, var(--color-success) 18%, transparent); }
.foot { font-size: .75rem; color: var(--color-muted-foreground); text-align: center; }
@media (max-width: 639px) {
  .tracker { gap: .9rem; }
  .word { flex-direction: row; justify-content: center; gap: .35rem; padding: .45rem .3rem; }
}
</style>
