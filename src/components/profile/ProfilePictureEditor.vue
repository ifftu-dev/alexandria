<script setup lang="ts">
// The buttons that change the open profile's picture. Shuffle saves new Folio
// artwork at once. A character took choices to make, so there it opens the
// maker on new artwork instead of writing over it. In the maker nothing is
// saved until "Use picture"; a save that fails keeps the draft to try again.
import { computed, ref } from 'vue'

import { AppButton } from '@/components/ui'
import { useProfiles } from '@/composables/useProfiles'
import { avatarCharacter } from '@/utils/characterAvatar'
import { generateAvatarSeed, resolveAvatarSeed } from '@/utils/profileAvatar'

import AvatarMaker from './AvatarMaker.vue'

defineProps<{ shuffleLabel: string }>()

const { activeProfile, activeIdentity, displayName, setProfileAvatar } = useProfiles()

const open = ref(false)
const start = ref<'saved' | 'folio'>('saved')
const saving = ref(false)
const failed = ref(false)
const seed = computed(() => resolveAvatarSeed(activeProfile.value?.avatar, activeProfile.value?.id ?? ''))

function edit(from: 'saved' | 'folio' = 'saved') {
  failed.value = false
  start.value = from
  open.value = true
}

function close() {
  if (!saving.value) open.value = false
}

function shuffle() {
  if (avatarCharacter(activeProfile.value?.avatar)) edit('folio')
  else void save(generateAvatarSeed())
}

async function save(chosen: string) {
  const profile = activeProfile.value
  if (!profile || saving.value) return
  if (profile.avatar.kind === 'folio' && profile.avatar.value.seed === chosen) return close()
  saving.value = true
  failed.value = false
  try {
    await setProfileAvatar(profile.id, { kind: 'folio', value: { seed: chosen } })
    open.value = false
  } catch (cause) {
    console.error('Failed to save the profile picture:', cause)
    failed.value = true
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <template v-if="activeProfile">
    <AppButton size="sm" variant="outline" type="button" data-shuffle-picture :loading="saving && !open" @click="shuffle">
      {{ shuffleLabel }}
    </AppButton>
    <AppButton size="sm" variant="outline" type="button" aria-haspopup="dialog" data-edit-picture :disabled="saving && !open" @click="edit()">
      {{ $t('onboarding.maker.open') }}
    </AppButton>
    <p v-if="failed && !open" class="w-full text-end text-xs text-error" role="alert">{{ $t('onboarding.maker.failed') }}</p>
    <AvatarMaker
      :open="open"
      :start="start"
      :seed="seed"
      :name="displayName ?? activeProfile.display_name"
      :username="activeIdentity?.username ?? ''"
      :saving="saving"
      :error="failed ? $t('onboarding.maker.failed') : ''"
      @close="close"
      @use="save"
    />
  </template>
</template>
