<script setup lang="ts">
// Make a character or choose Folio artwork. Nothing changes outside until
// "Use picture"; closing drops the draft.
import { computed, reactive, ref, useId, watch } from 'vue'

import ProfileAvatar from '@/components/profile/ProfileAvatar.vue'
import CharacterArtworkSvg from '@/components/profile/CharacterArtworkSvg.vue'
import { AppButton, AppModal, AppTabs } from '@/components/ui'
import {
  CREATURES, COATS, SKIES, STARTER_CHARACTERS, TOUCHES,
  characterSeed, parseCharacterSeed, randomCharacter, type Character,
} from '@/utils/characterAvatar'
import { generateAvatarSeed } from '@/utils/profileAvatar'
import { useI18n } from 'vue-i18n'

const props = defineProps<{
  open: boolean
  seed: string
  /** `folio` opens on new artwork rather than on the saved picture. */
  start?: 'saved' | 'folio'
  name: string
  username: string
  /** The choice is being saved; the dialog can't be used or closed meanwhile. */
  saving?: boolean
  /** Why the last save failed. */
  error?: string
}>()
const emit = defineEmits<{ close: []; use: [seed: string] }>()

const { t } = useI18n()
const id = useId()
const tab = ref('character')
const tabs = computed(() => [
  { key: 'character', label: t('onboarding.maker.character') },
  { key: 'folio', label: t('onboarding.maker.folio') },
])

const draft = reactive<Character>({ ...STARTER_CHARACTERS[0]! })
const folios = ref<string[]>([])
const folio = ref('')
const draftSeed = computed(() => tab.value === 'folio' ? folio.value : characterSeed(draft))

const newFolios = (count: number) => Array.from({ length: count }, generateAvatarSeed)

watch(() => props.open, (open) => {
  if (!open) return
  const character = parseCharacterSeed(props.seed)
  Object.assign(draft, character ?? STARTER_CHARACTERS[0]!)
  folios.value = character ? newFolios(4) : [props.seed, ...newFolios(3)]
  folio.value = folios.value[0]!
  tab.value = character && props.start !== 'folio' ? 'character' : 'folio'
}, { immediate: true })

/** The chosen artwork stays when more are drawn. */
function moreFolios() {
  folios.value = [folio.value, ...newFolios(3)]
}
</script>

<template>
  <AppModal :open="open" :title="$t('onboarding.maker.title')" max-width="31rem" phone-sheet @close="emit('close')">
    <div class="am-card">
      <ProfileAvatar :avatar="{ kind: 'folio', value: { seed: draftSeed } }" :fallback-name="name" color="#4f46e5" :size="80" data-maker-preview />
      <p class="am-who">
        <strong>{{ name }}</strong>
        <span v-if="username" dir="ltr">@{{ username }}</span>
      </p>
    </div>

    <AppTabs v-model="tab" :tabs="tabs" :id-prefix="id" class="am-tabs" />

    <div v-if="tab === 'character'" :id="`${id}-panel-character`" role="tabpanel" :aria-labelledby="`${id}-tab-character`">
      <fieldset class="am-group">
        <legend>{{ $t('onboarding.maker.creature') }}</legend>
        <div class="am-choices">
          <label v-for="(creature, i) in CREATURES" :key="creature" class="am-choice">
            <input v-model="draft.creature" type="radio" :name="`${id}-creature`" :value="i" :data-modal-initial-focus="draft.creature === i || undefined" :aria-label="$t(`onboarding.maker.creatures.${creature}`)">
            <span class="am-face"><CharacterArtworkSvg :character="{ ...STARTER_CHARACTERS[i]!, touch: 0 }" /></span>
          </label>
        </div>
      </fieldset>
      <fieldset class="am-group">
        <legend>{{ $t('onboarding.maker.coat') }}</legend>
        <div class="am-choices">
          <label v-for="(coat, i) in COATS" :key="coat.id" class="am-choice">
            <input v-model="draft.coat" type="radio" :name="`${id}-coat`" :value="i" :aria-label="$t(`onboarding.maker.coats.${coat.id}`)">
            <i :style="{ background: coat.color }" />
          </label>
        </div>
      </fieldset>
      <fieldset class="am-group">
        <legend>{{ $t('onboarding.maker.sky') }}</legend>
        <div class="am-choices">
          <label v-for="(sky, i) in SKIES" :key="sky.id" class="am-choice">
            <input v-model="draft.sky" type="radio" :name="`${id}-sky`" :value="i" :aria-label="$t(`onboarding.maker.skies.${sky.id}`)">
            <i :style="{ background: sky.color }" />
          </label>
        </div>
      </fieldset>
      <fieldset class="am-group">
        <legend>{{ $t('onboarding.maker.touch') }}</legend>
        <div class="am-choices am-choices--words">
          <label v-for="(touch, i) in TOUCHES" :key="touch" class="am-choice">
            <input v-model="draft.touch" type="radio" :name="`${id}-touch`" :value="i">
            <span>{{ $t(`onboarding.maker.touches.${touch}`) }}</span>
          </label>
        </div>
      </fieldset>
      <button type="button" class="am-more pressable" data-surprise @click="Object.assign(draft, randomCharacter())">{{ $t('onboarding.maker.surprise') }}</button>
    </div>

    <div v-else :id="`${id}-panel-folio`" role="tabpanel" :aria-labelledby="`${id}-tab-folio`">
      <fieldset class="am-group">
        <legend>{{ $t('onboarding.maker.artwork') }}</legend>
        <div class="am-choices am-choices--art">
          <label v-for="(seed, i) in folios" :key="seed" class="am-choice">
            <input v-model="folio" type="radio" :name="`${id}-folio`" :value="seed" :aria-label="$t('onboarding.look.pictureOption', { n: i + 1 })">
            <ProfileAvatar :avatar="{ kind: 'folio', value: { seed } }" :fallback-name="name" color="#4f46e5" :size="60" />
          </label>
        </div>
      </fieldset>
      <button type="button" class="am-more pressable" data-more-folios @click="moreFolios">{{ $t('onboarding.look.more') }}</button>
    </div>

    <template #footer>
      <p v-if="error" class="am-error" role="alert">{{ error }}</p>
      <div class="am-foot">
        <AppButton type="button" variant="ghost" class="pressable" :disabled="saving" @click="emit('close')">{{ $t('common.actions.cancel') }}</AppButton>
        <AppButton type="button" class="pressable" data-use-picture :loading="saving" @click="emit('use', draftSeed)">{{ $t('onboarding.maker.use') }}</AppButton>
      </div>
    </template>
  </AppModal>
</template>

<style scoped>
/* The picture being made stays in view while its choices scroll. */
.am-card { position: sticky; top: 0; z-index: 2; display: flex; align-items: center; gap: 1rem; padding-block-end: 0.75rem; background: var(--app-card); }
.am-who { display: grid; min-width: 0; margin: 0; overflow-wrap: anywhere; color: var(--app-foreground); }
.am-who span { font-size: 0.875rem; color: var(--app-muted-foreground); text-align: start; }
.am-tabs { width: 100%; }
.am-tabs :deep(.tab) { min-height: 2.75rem; }
.am-group { min-width: 0; margin: 0.875rem 0 0; padding: 0; border: 0; }
.am-group legend { padding: 0; font-size: 0.875rem; font-weight: 600; color: var(--app-foreground); }
.am-choices { display: grid; grid-template-columns: repeat(8, minmax(0, 1fr)); gap: 0.25rem; margin-top: 0.25rem; }
.am-choice { position: relative; display: grid; place-items: center; min-width: 2.75rem; min-height: 2.75rem; border-radius: 0.75rem; cursor: pointer; }
.am-choice input { position: absolute; inset: 0; width: 100%; height: 100%; margin: 0; opacity: 0; cursor: pointer; }
.am-choice > :not(input) { pointer-events: none; }
.am-choice:hover { background: var(--app-muted); }
.am-choice:has(input:checked) { box-shadow: inset 0 0 0 2px var(--app-primary-ink); }
.am-choice:has(input:focus-visible) { outline: 2px solid var(--app-ring); outline-offset: 2px; }
.am-choice i { width: 1.75rem; height: 1.75rem; border: 1px solid color-mix(in srgb, var(--app-foreground) 30%, transparent); border-radius: 50%; }
.am-face { width: 2.375rem; height: 2.375rem; overflow: hidden; border-radius: 50%; }
.am-choices--words { display: flex; flex-wrap: wrap; }
.am-choices--words .am-choice { padding-inline: 0.75rem; font-size: 0.875rem; color: var(--app-foreground); }
.am-choices--art { display: flex; flex-wrap: wrap; gap: 0.5rem; }
.am-choices--art .am-choice { padding: 0.375rem; border-radius: 50%; }
.am-more { min-height: 2.75rem; margin-top: 0.5rem; padding: 0; border: 0; background: none; font-size: 0.875rem; font-weight: 600; color: var(--app-primary-ink); cursor: pointer; }
.am-error { margin: 0 0 0.75rem; font-size: 0.875rem; color: var(--app-error-text); }
.am-foot { display: flex; justify-content: flex-end; gap: 0.75rem; }
.am-foot .btn { min-height: 2.75rem; }
@media (max-width: 480px) {
  .am-choices { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  .am-foot .btn-primary { flex: 1; }
}
</style>
