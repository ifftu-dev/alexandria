<script setup lang="ts">
// The whole video's choices: its language, who speaks, its colours, and how
// the voice should say a name.
import { computed, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput } from '@/components/ui'
import { useStudioVoice } from '@/composables/useStudioVoice'
import { languageName } from '@/composables/useVideoCaptions'
import { APP_LOCALES } from '@/locales/meta'
import { MAX_SAYINGS, type VideoPlan } from '@/media-studio/model'
import VoicePack from './VoicePack.vue'
import { COVER_PALETTES, COVER_PALETTE_IDS } from '@/utils/courseCover'

const plan = defineModel<VideoPlan>({ required: true })
const { t, locale } = useI18n()
const voice = useStudioVoice()
onMounted(() => voice.refresh())

const base = (language: string) => language.split('-')[0]
const speakers = computed(() => (voice.status.value?.offered ? voice.status.value.speakers.filter(s => base(s.language) === base(plan.value.language)) : []))
const change = (next: Partial<VideoPlan>) => { plan.value = { ...plan.value, ...next } }

function setLanguage(language: string) {
  const first = voice.status.value?.offered ? voice.status.value.speakers.find(s => base(s.language) === base(language)) : undefined
  change({ language, voice: plan.value.voice && first ? first.id : null })
}
function setSaying(index: number, part: 'written' | 'spoken', text: string) {
  change({ sayings: plan.value.sayings.map((saying, i) => (i === index ? { ...saying, [part]: text } : saying)) })
}
</script>

<template>
  <div class="space-y-4" data-video-settings>
    <AppInput :model-value="plan.title" :label="t('instructor.studio.video.title')" :maxlength="120" @update:model-value="title => change({ title })" />
    <div class="grid gap-3 sm:grid-cols-2">
      <label class="block text-sm"><span class="mb-1 block">{{ t('instructor.studio.video.language') }}</span>
        <select class="w-full rounded-lg border border-border bg-background p-2" :value="base(plan.language)" @change="setLanguage(($event.target as HTMLSelectElement).value)"><option v-for="language in APP_LOCALES" :key="language" :value="language">{{ languageName(language, locale) }}</option></select>
      </label>
      <label class="block text-sm"><span class="mb-1 block">{{ t('instructor.studio.video.voice.label') }}</span>
        <select class="w-full rounded-lg border border-border bg-background p-2" :value="plan.voice ?? ''" data-video-voice @change="change({ voice: ($event.target as HTMLSelectElement).value || null })">
          <option value="">{{ t('instructor.studio.video.voice.mine') }}</option>
          <option v-for="speaker in speakers" :key="speaker.id" :value="speaker.id">{{ t('instructor.studio.video.voice.ai', { name: speaker.name }) }}</option>
        </select>
      </label>
    </div>
    <p v-if="voice.status.value?.offered && !speakers.length" class="text-xs text-muted-foreground">{{ t('instructor.studio.video.voice.none') }}</p>

    <VoicePack v-if="plan.voice && voice.status.value && voice.status.value.state !== 'ready'" />

    <fieldset class="text-sm"><legend class="mb-1">{{ t('instructor.studio.video.colours') }}</legend>
      <div class="flex flex-wrap gap-2">
        <label v-for="id in COVER_PALETTE_IDS" :key="id" class="cursor-pointer rounded-full border-2 p-0.5 has-focus-visible:ring-2 has-focus-visible:ring-ring" :class="plan.palette === id ? 'border-primary' : 'border-transparent'">
          <input type="radio" class="sr-only" name="video-palette" :checked="plan.palette === id" :aria-label="t(`instructor.studio.video.palette.${id}`)" @change="change({ palette: id })">
          <svg viewBox="0 0 28 28" class="size-7" aria-hidden="true"><circle cx="14" cy="14" r="14" :fill="COVER_PALETTES[id].background" /><circle cx="14" cy="14" r="5" :fill="COVER_PALETTES[id].accent" /></svg>
        </label>
      </div>
    </fieldset>

    <details v-if="plan.voice" class="text-sm">
      <summary class="cursor-pointer">{{ t('instructor.studio.video.sayings.title') }}</summary>
      <p class="mt-2 text-xs text-muted-foreground">{{ t('instructor.studio.video.sayings.help') }}</p>
      <div v-for="(saying, i) in plan.sayings" :key="i" class="mt-2 flex flex-wrap items-end gap-2">
        <AppInput class="min-w-28 flex-1" :model-value="saying.written" :label="t('instructor.studio.video.sayings.written')" :maxlength="60" @update:model-value="text => setSaying(i, 'written', text)" />
        <AppInput class="min-w-28 flex-1" :model-value="saying.spoken" :label="t('instructor.studio.video.sayings.spoken')" :maxlength="120" @update:model-value="text => setSaying(i, 'spoken', text)" />
        <AppButton type="button" size="sm" variant="ghost" @click="change({ sayings: plan.sayings.filter((_, at) => at !== i) })">{{ t('common.actions.remove') }}</AppButton>
      </div>
      <AppButton type="button" class="mt-2" size="sm" variant="secondary" :disabled="plan.sayings.length >= MAX_SAYINGS" @click="change({ sayings: [...plan.sayings, { written: '', spoken: '' }] })">{{ t('instructor.studio.video.sayings.add') }}</AppButton>
    </details>
  </div>
</template>
