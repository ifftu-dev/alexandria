<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useProfiles } from '@/composables/useProfiles'
import { useGuardian } from '@/composables/useGuardian'
import type { AssessmentDisclosurePreview, PauseNoticePreview, ProfileUnlockMode } from '@/types'
import { AppButton, AppInput, ChoiceRow } from '@/components/ui'
import NotebookAccessNotice from '@/components/profile/NotebookAccessNotice.vue'
import { errorMessage } from '@/utils/errorMessage'

const router = useRouter()
const { t, locale } = useI18n()
const { activeProfile, completeProfileHandover } = useProfiles()
const { previewAssessmentDisclosure, previewPauseLink } = useGuardian()
const STEPS = ['adult', 'assessment', 'drawing', 'pause', 'review'] as const
const step = ref<'adult' | 'assessment' | 'drawing' | 'pause' | 'review'>('adult')
const adults = ref<AssessmentDisclosurePreview[]>([])
const notices = ref<Record<string, PauseNoticePreview>>({})
const choices = ref<Record<string, 'keep' | 'pause'>>({})
const found = ref<string[]>([])
const method = ref<ProfileUnlockMode>('password')
const current = ref('')
const secret = ref('')
const confirmation = ref('')
const busy = ref(false)
const loaded = ref(false)
const error = ref('')
const feedback = ref('')
const practice = ref<HTMLElement | null>(null)
const heading = ref<HTMLElement | null>(null)
const recipients = computed(() => adults.value.filter(a => a.will_share))
const audience = computed(() => recipients.value.map(a => a.recipient_name).join(', ') || t('profile.family.nobody'))
const exampleAdult = computed(() => adults.value.find(a => a.link_status === 'active')?.recipient_name)
const valid = computed(() => loaded.value && !busy.value && current.value !== secret.value &&
  secret.value === confirmation.value &&
  (method.value === 'age_appropriate_pin' ? /^\d{6,12}$/.test(secret.value) : secret.value.length >= 12) &&
  adults.value.every(a => choices.value[a.link_id]))

async function load() {
  error.value = ''
  loaded.value = false
  try {
    const links = await previewAssessmentDisclosure(crypto.randomUUID(), false)
    const entries = await Promise.all(links.filter(a => a.link_status === 'active').map(async a =>
      [a.link_id, await previewPauseLink(a.link_id)] as const))
    adults.value = links
    notices.value = Object.fromEntries(entries)
    choices.value = {}
    loaded.value = true
  } catch (e) { error.value = errorMessage(e) }
}
onMounted(load)
const methods = computed(() => [
  { value: 'password' as const, label: t('onboarding.password.passwordLabel') },
  { value: 'age_appropriate_pin' as const, label: t('profile.family.pin') },
])
function stopReading() { window.speechSynthesis?.cancel() }
onUnmounted(stopReading)
async function advance(next: typeof step.value) {
  stopReading()
  step.value = next
  feedback.value = ''
  await nextTick()
  heading.value?.focus()
}
function pickRecipient(id?: string) {
  if (id && recipients.value.some(a => a.link_id === id)) {
    if (!found.value.includes(id)) found.value.push(id)
    if (found.value.length < recipients.value.length) return
  } else if (id || recipients.value.length) {
    feedback.value = t('profile.family.tryAgain')
    return
  }
  void advance('drawing')
}
function readAloud() {
  const synth = window.speechSynthesis
  const voice = synth?.getVoices().find(v => v.localService && v.lang.split('-')[0] === locale.value.split('-')[0])
  if (!voice || !practice.value) {
    feedback.value = t('profile.family.screenReader')
    return
  }
  stopReading()
  const speech = new SpeechSynthesisUtterance(practice.value.innerText || practice.value.textContent || '')
  speech.voice = voice
  speech.lang = voice.lang
  synth.speak(speech)
}
async function finish() {
  if (!valid.value) return
  busy.value = true
  error.value = ''
  try {
    const reviews = adults.value.map(a => {
      const decision = choices.value[a.link_id]
      if (!decision) throw new Error(t('profile.family.steps.review'))
      return { link_id: a.link_id, previous_status: a.link_status, decision }
    })
    await completeProfileHandover(current.value, method.value, secret.value, reviews)
    current.value = secret.value = confirmation.value = ''
    await router.replace('/profiles')
  } catch (e) {
    const message = errorMessage(e)
    await load()
    error.value = message
    found.value = []
    await advance('adult')
  } finally { busy.value = false }
}
</script>

<template>
  <main class="ho">
    <header class="ho-head">
      <h1 class="ho-who">{{ $t('profile.family.handover') }} · {{ activeProfile?.display_name }}</h1>
      <RouterLink class="ho-help" to="/safety/help">{{ $t('profile.family.help') }}</RouterLink>
      <AppButton type="button" size="sm" variant="outline" class="shrink-0 whitespace-nowrap" @click="readAloud">{{ $t('profile.family.listen') }}</AppButton>
    </header>
    <div class="ho-dots">
      <span class="sr-only">{{ $t('onboarding.stepOf', { current: STEPS.indexOf(step) + 1, total: STEPS.length }) }}</span>
      <i v-for="(name, i) in STEPS" :key="name" aria-hidden="true" :class="{ on: i <= STEPS.indexOf(step) }" />
    </div>
    <div ref="practice" class="ho-step">
      <h2 ref="heading" tabindex="-1" class="ho-title">{{ $t(`profile.family.steps.${step}`) }}</h2>
      <form v-if="step === 'adult'" class="space-y-4" @submit.prevent="advance('assessment')">
        <NotebookAccessNotice />
        <AppInput v-model="current" name="current" type="password" :label="$t('profile.family.assistedPassword')" required autocomplete="off" />
        <AppButton type="submit" :disabled="!loaded || !current">{{ $t('common.actions.continue') }}</AppButton>
      </form>
      <template v-else-if="step === 'assessment'">
        <p>{{ $t('profile.family.audience', { names: audience }) }}</p>
        <button type="button" class="ho-choice pressable" v-for="a in adults" :key="a.link_id" :data-answer="a.link_id" :aria-pressed="found.includes(a.link_id)" @click="pickRecipient(a.link_id)">{{ a.recipient_name }}</button>
        <button type="button" class="ho-choice pressable" @click="pickRecipient()">{{ $t('profile.family.nobody') }}</button>
      </template>
      <template v-else-if="step === 'drawing'">
        <button type="button" class="ho-choice pressable" data-answer="private" @click="advance('pause')">{{ $t('profile.family.keepDrawing') }}</button>
        <button type="button" class="ho-choice pressable" @click="feedback = $t('profile.family.tryAgain')">{{ $t('profile.family.sendDrawing') }}</button>
      </template>
      <template v-else-if="step === 'pause'">
        <p v-if="exampleAdult">{{ $t('profile.family.practicePause', { name: exampleAdult }) }}</p>
        <p v-else>{{ $t('profile.family.futurePause') }}</p>
        <button type="button" class="ho-choice pressable" data-answer="pause" @click="advance('review')">{{ $t('profile.family.pause') }}</button>
        <button type="button" class="ho-choice pressable" @click="feedback = $t('profile.family.tryAgain')">{{ $t('profile.family.keep') }}</button>
      </template>
      <form v-else class="space-y-4" @submit.prevent="finish">
        <ChoiceRow v-model="method" :label="$t('profile.family.method')" :options="methods" />
        <AppInput v-model="secret" name="new" type="password" :label="method === 'password' ? $t('onboarding.password.passwordPlaceholder') : $t('profile.family.pin')" autocomplete="new-password" :inputmode="method === 'age_appropriate_pin' ? 'numeric' : 'text'" />
        <AppInput v-model="confirmation" name="confirm" type="password" :label="$t('profile.family.repeat')" autocomplete="new-password" :inputmode="method === 'age_appropriate_pin' ? 'numeric' : 'text'" />
        <fieldset v-for="a in adults" :key="a.link_id">
          <legend>{{ a.recipient_name }} · {{ a.will_share ? $t('profile.family.receives') : $t('profile.family.off') }}</legend>
          <label><input v-model="choices[a.link_id]" type="radio" :name="a.link_id" value="keep">{{ $t('profile.family.keep') }}</label>
          <label v-if="a.link_status === 'active'"><input v-model="choices[a.link_id]" type="radio" :name="a.link_id" value="pause">{{ $t('profile.family.pause') }}</label>
          <p v-if="choices[a.link_id] === 'pause' && notices[a.link_id]" class="text-sm">{{ $t('profile.family.pauseNotice', { name: a.recipient_name, count: notices[a.link_id]?.pending_discard_count }) }}</p>
        </fieldset>
        <AppButton type="submit" :disabled="!valid">{{ $t('profile.family.finish') }}</AppButton>
      </form>
    </div>
    <p role="status" class="ho-feedback">{{ feedback }}</p>
    <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
    <AppButton v-if="!loaded && error" @click="load">{{ $t('common.actions.retry') }}</AppButton>
  </main>
</template>

<style scoped>
.ho { display: grid; gap: 1.25rem; max-width: 34rem; margin-inline: auto; padding: 1.5rem 1.25rem 2.5rem; }
.ho-head { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem 0.75rem; }
.ho-who { flex: 1 1 100%; margin: 0; font-size: 0.875rem; font-weight: 500; color: var(--app-muted-foreground); }
.ho-dots { display: flex; gap: 0.375rem; }
.ho-dots i { flex: 1; height: 0.3125rem; border-radius: 1rem; background: var(--app-muted); }
.ho-dots i.on { background: var(--app-primary); }
.ho-step { display: grid; gap: 1rem; }
.ho-title { margin: 0; font-size: 1.5rem; font-weight: 600; letter-spacing: -0.015em; line-height: 1.25; outline: none; }
.ho-choice { min-height: 4rem; padding: 0.75rem 1.25rem; border: 1px solid color-mix(in srgb, var(--app-foreground) 22%, transparent); border-radius: 1rem; background: var(--app-card); font-size: 1.0625rem; font-weight: 600; text-align: start; color: var(--app-foreground); cursor: pointer; }
.ho-choice:hover { border-color: var(--app-primary-ink); }
.ho-choice[aria-pressed="true"] { border-color: transparent; background: var(--app-primary); color: var(--app-primary-foreground); }
.ho-feedback { min-height: 1.25rem; font-size: 0.9375rem; font-weight: 600; }
.ho-help { display: inline-flex; align-items: center; min-height: 2.75rem; padding-inline: 1.125rem; border: 1px solid color-mix(in srgb, var(--app-foreground) 28%, transparent); border-radius: 999px; font-size: 0.875rem; font-weight: 600; color: var(--app-foreground); }
label { display: block; margin-block: 0.4rem; }
input[type=radio] { margin-inline-end: 0.5rem; }
</style>
