<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import { useGuardian } from '@/composables/useGuardian'
import { useProfiles } from '@/composables/useProfiles'
import type { PauseNoticePreview } from '@/types'

const { guardians, loaded, refreshLinks, previewPauseLink, pauseLink, resumeLink } = useGuardian()
const { activeProfile } = useProfiles()
const { t, locale } = useI18n()
const ownUnlock = computed(() => {
  const profile = activeProfile.value
  return !!profile && 'management_mode' in profile && profile.management_mode === 'self_managed'
    && 'unlock_mode' in profile && (profile.unlock_mode === 'password' || profile.unlock_mode === 'age_appropriate_pin')
})
const notice = ref<PauseNoticePreview | null>(null)
const resumeId = ref('')
const privateReason = ref('')
const error = ref('')
const busy = ref(false)
const disclosure = ref<HTMLElement | null>(null)
const speechAvailable = typeof speechSynthesis !== 'undefined' && typeof SpeechSynthesisUtterance !== 'undefined'
let speaking = false

function listen() {
  if (!speechAvailable || !disclosure.value) return
  const voices = speechSynthesis.getVoices()
  const local = voices.find(voice => voice.localService && voice.lang.split('-')[0] === locale.value.split('-')[0])
  if (!local) { error.value = t('learn.notebook.noVoice'); return }
  speechSynthesis.cancel()
  const utterance = new SpeechSynthesisUtterance(disclosure.value.textContent ?? '')
  utterance.voice = local
  utterance.lang = local.lang
  speaking = true
  utterance.onend = () => { speaking = false }
  speechSynthesis.speak(utterance)
}
onMounted(() => { void refreshLinks(); if (speechAvailable) speechSynthesis.getVoices() })
onUnmounted(() => { if (speaking) speechSynthesis.cancel() })

function cancel() {
  notice.value = null
  resumeId.value = ''
  privateReason.value = ''
}
async function change(action: () => Promise<unknown>) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try { await action() } catch (e) { error.value = String(e) }
  finally { busy.value = false }
}
function previewPause(id: string) {
  cancel()
  void change(async () => { notice.value = await previewPauseLink(id) })
}
function confirmPause(id: string) {
  void change(async () => { await pauseLink(id, privateReason.value.trim() || null); cancel() })
}
function confirmResume(id: string) {
  void change(async () => { await resumeLink(id); cancel() })
}
</script>

<template>
  <section class="space-y-3 rounded-xl border border-border p-4">
    <div ref="disclosure" class="space-y-3">
      <h2 class="text-lg font-semibold">{{ $t('learn.notebook.who') }}</h2>
      <p>{{ $t('learn.notebook.recall') }} · {{ $t('learn.notebook.local') }}</p>
      <p v-if="ownUnlock">{{ $t('learn.notebook.ownUnlock') }}</p>
      <p>{{ $t('learn.notebook.deviceAccess') }}</p>
      <p v-if="loaded && !guardians.length">{{ $t('learn.notebook.noAdults') }}</p>
      <article v-for="adult in guardians" :key="adult.id" class="space-y-2 border-t border-border py-2">
        <h3 class="break-words font-semibold">{{ adult.peer_display_name || adult.peer_did }} · {{ $t('learn.notebook.linked') }}</h3>
        <p>{{ $t(adult.status === 'active' ? 'learn.notebook.activeExample' : 'learn.notebook.noUpdate') }}</p>
        <AppButton v-if="adult.status === 'active'" data-pause variant="outline" :disabled="busy" @click="previewPause(adult.id)">{{ $t('learn.notebook.pause') }}</AppButton>
        <AppButton v-if="adult.status === 'paused'" variant="outline" :disabled="busy" @click="cancel(); resumeId = adult.id">{{ $t('learn.notebook.resume') }}</AppButton>
        <div v-if="notice?.link_id === adult.id" class="space-y-2">
          <strong>{{ notice.recipient_name }}</strong>
          <blockquote class="border-s-2 ps-3">{{ notice.notice_text }}</blockquote>
          <p>{{ $t('learn.notebook.pauseEffect', { count: notice.pending_discard_count }) }}</p>
          <label class="block">{{ $t('learn.notebook.privateReason') }}
            <textarea v-model="privateReason" maxlength="1000" class="input block w-full" />
          </label>
          <AppButton data-confirm-pause :disabled="busy" @click="confirmPause(adult.id)">{{ $t('common.actions.confirm') }}</AppButton>
          <AppButton variant="outline" :disabled="busy" @click="cancel">{{ $t('common.actions.cancel') }}</AppButton>
        </div>
        <div v-if="resumeId === adult.id" class="space-y-2">
          <p>{{ $t('learn.notebook.resumeEffect') }}</p>
          <AppButton :disabled="busy" @click="confirmResume(adult.id)">{{ $t('common.actions.confirm') }}</AppButton>
          <AppButton variant="outline" :disabled="busy" @click="cancel">{{ $t('common.actions.cancel') }}</AppButton>
        </div>
        <slot name="actions" :adult="adult" />
      </article>
    </div>
    <AppButton v-if="speechAvailable" data-listen variant="outline" @click="listen">{{ $t('learn.notebook.listen') }}</AppButton>
    <p v-if="error" role="alert">{{ error }}</p>
  </section>
</template>
