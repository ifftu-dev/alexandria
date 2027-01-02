<script setup lang="ts">
// The words, picture and recording of one scene.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput, AppTextarea } from '@/components/ui'
import ActivityFields from '../drafts/ActivityFields.vue'
import type { FieldValue } from '../drafts/activityFields'
import RecordScene from './RecordScene.vue'
import { PICTURE_FIELDS, settle } from './pictureFields'
import { blankPicture, headingOf } from '@/media-studio/blank'
import { LAYOUT_IDS, MAX_NARRATION, type LayoutId, type Picture, type Recording, type Scene } from '@/media-studio/model'
import type { Clip } from '@/media-studio/encode'
import { openDoubts } from '@/media-studio/numbers'
import { sentences } from '@/media-studio/timing'
import { recordingFits } from '@/composables/useVideoProject'

const scene = defineModel<Scene>({ required: true })
const props = defineProps<{
  language: string
  /** No voice reads this video, so every scene needs a recording. */
  mustRecord: boolean
  load: () => Promise<readonly Clip[]>
  store: (clip: Clip) => Promise<Recording>
}>()
const emit = defineEmits<{ redraft: [] }>()
const { t } = useI18n()
const change = (next: Partial<Scene>) => { scene.value = { ...scene.value, ...next } }
const doubts = computed(() => openDoubts(scene.value))
const said = computed(() => sentences(scene.value.narration, props.language))
// The form changes values only, within the layout's own fields.
const fields = computed(() => { const { layout: _, ...rest } = scene.value.picture; return rest as unknown as FieldValue })
const setFields = (next: FieldValue | undefined) => change({ picture: settle({ layout: scene.value.picture.layout, ...(next as object) } as Picture) })
const setLayout = (layout: LayoutId) => change({ picture: blankPicture(layout, headingOf(scene.value.picture) || scene.value.title) })
</script>

<template>
  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2"><label class="flex items-center gap-2 text-sm"><input type="checkbox" class="accent-primary" :checked="scene.locked" @change="change({ locked: !scene.locked })">{{ t('instructor.studio.video.lock') }}</label><AppButton type="button" size="sm" variant="ghost" :disabled="scene.locked" data-scene-redraft @click="emit('redraft')">{{ t('instructor.studio.video.draft.scene') }}</AppButton></div>
    <div v-if="doubts.length" class="space-y-2 rounded-lg border border-warning/40 bg-warning/10 p-3 text-sm" data-scene-doubts>
      <p>{{ t('instructor.studio.video.draft.doubts', { numbers: doubts.join(' · ') }) }}</p>
      <AppButton type="button" size="sm" variant="secondary" @click="change({ doubts: undefined })">{{ t('instructor.studio.video.draft.doubtsRight') }}</AppButton>
    </div>
    <fieldset :disabled="scene.locked" class="min-w-0 space-y-4 disabled:opacity-60">
      <AppInput :model-value="scene.title" :label="t('instructor.studio.video.sceneName')" :maxlength="60" @update:model-value="title => change({ title })" />
      <AppTextarea :model-value="scene.narration" :label="t('instructor.studio.video.words')" :rows="5" :maxlength="MAX_NARRATION" data-scene-words @update:model-value="narration => change({ narration })" />
      <RecordScene
        :key="scene.id" :sentences="said" :recording="scene.recording" :fits="recordingFits(scene)" :disabled="scene.locked || !said.length" :language="language" :load="load" :store="store"
        @change="recording => change({ recording })"
      />
      <p v-if="mustRecord && !scene.recording" class="text-xs text-muted-foreground">{{ t('instructor.studio.video.mustRecord') }}</p>
      <label class="block border-t border-border pt-4 text-sm"><span class="mb-1 block">{{ t('instructor.studio.video.picture.label') }}</span>
        <select class="w-full rounded-lg border border-border bg-background p-2" :value="scene.picture.layout" data-scene-layout @change="setLayout(($event.target as HTMLSelectElement).value as LayoutId)"><option v-for="layout in LAYOUT_IDS" :key="layout" :value="layout">{{ t(`instructor.studio.video.picture.layouts.${layout}`) }}</option></select>
      </label>
      <ActivityFields name="picture" :schema="PICTURE_FIELDS[scene.picture.layout]" :value="fields" editing words="instructor.studio.video.picture" @update:value="setFields" />
    </fieldset>
  </div>
</template>
