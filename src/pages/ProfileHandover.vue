<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useProfiles } from '@/composables/useProfiles'
import { useGuardian } from '@/composables/useGuardian'
import type { AssessmentDisclosurePreview, PauseNoticePreview, ProfileUnlockMode } from '@/types'
import { AppButton, AppInput } from '@/components/ui'
import NotebookAccessNotice from '@/components/profile/NotebookAccessNotice.vue'
import { errorMessage } from '@/utils/errorMessage'

const router = useRouter()
const { t, locale } = useI18n()
const { activeProfile, completeProfileHandover } = useProfiles()
const { previewAssessmentDisclosure, previewPauseLink } = useGuardian()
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
  <main class="mx-auto max-w-xl space-y-5 p-5">
    <h1 class="text-2xl font-semibold">{{ $t('profile.family.handover') }} · {{ activeProfile?.display_name }}</h1>
    <nav class="flex flex-wrap gap-4">
      <RouterLink class="text-primary underline" to="/safety/help">{{ $t('profile.family.help') }}</RouterLink>
      <AppButton type="button" @click="readAloud">{{ $t('profile.family.listen') }}</AppButton>
    </nav>
    <div ref="practice" class="space-y-4">
      <h2 ref="heading" tabindex="-1" class="text-lg font-semibold">{{ $t(`profile.family.steps.${step}`) }}</h2>
      <form v-if="step === 'adult'" class="space-y-4" @submit.prevent="advance('assessment')">
        <NotebookAccessNotice />
        <AppInput v-model="current" name="current" type="password" :label="$t('profile.family.assistedPassword')" required autocomplete="off" />
        <AppButton type="submit" :disabled="!loaded || !current">{{ $t('common.actions.continue') }}</AppButton>
      </form>
      <template v-else-if="step === 'assessment'">
        <p>{{ $t('profile.family.audience', { names: audience }) }}</p>
        <AppButton type="button" variant="outline" v-for="a in adults" :key="a.link_id" :data-answer="a.link_id" :aria-pressed="found.includes(a.link_id)" @click="pickRecipient(a.link_id)">{{ a.recipient_name }}</AppButton>
        <AppButton type="button" variant="outline" @click="pickRecipient()">{{ $t('profile.family.nobody') }}</AppButton>
      </template>
      <template v-else-if="step === 'drawing'">
        <AppButton type="button" variant="outline" data-answer="private" @click="advance('pause')">{{ $t('profile.family.keepDrawing') }}</AppButton>
        <AppButton type="button" variant="outline" @click="feedback = $t('profile.family.tryAgain')">{{ $t('profile.family.sendDrawing') }}</AppButton>
      </template>
      <template v-else-if="step === 'pause'">
        <p v-if="exampleAdult">{{ $t('profile.family.practicePause', { name: exampleAdult }) }}</p>
        <p v-else>{{ $t('profile.family.futurePause') }}</p>
        <AppButton type="button" variant="outline" data-answer="pause" @click="advance('review')">{{ $t('profile.family.pause') }}</AppButton>
        <AppButton type="button" variant="outline" @click="feedback = $t('profile.family.tryAgain')">{{ $t('profile.family.keep') }}</AppButton>
      </template>
      <form v-else class="space-y-4" @submit.prevent="finish">
        <label>{{ $t('profile.family.method') }}
          <select v-model="method" class="input">
            <option value="password">{{ $t('onboarding.password.passwordLabel') }}</option>
            <option value="age_appropriate_pin">{{ $t('profile.family.pin') }}</option>
          </select>
        </label>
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
    <p role="status">{{ feedback }}</p>
    <p v-if="error" role="alert">{{ error }}</p>
    <AppButton v-if="!loaded && error" @click="load">{{ $t('common.actions.retry') }}</AppButton>
  </main>
</template>

<style scoped>
select { display: block; width: 100%; }
.btn { margin-inline-end: .45rem; margin-block: .2rem; }
label { display: block; margin-block: .4rem; }
input[type=radio] { margin-inline-end: .5rem; }
</style>
