<script setup lang="ts">
// A video lesson's captions: one file for each language, added or removed by
// hand. The backend reads the file, so a broken one is refused with a reason.
import { computed, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { languageName } from '@/composables/useVideoCaptions'
import { APP_LOCALES } from '@/i18n'
import { AppButton } from '@/components/ui'
import type { CaptionTrack, Element } from '@/types'

const props = defineProps<{ element: Element }>()
const emit = defineEmits<{ updated: [Element] }>()

const { invoke } = useLocalApi()
const { t, locale } = useI18n()
const id = useId()

const tracks = computed(() => props.element.captions ?? [])
const languages = computed(() => [...new Set([...APP_LOCALES, ...tracks.value.map(track => track.lang)])])
const lang = ref<string>(locale.value)
const busy = ref(false)
const error = ref('')
const replaces = computed(() => tracks.value.some(track => track.lang === lang.value))
const fileInput = ref<HTMLInputElement | null>(null)

async function save(language: string, file: string | null) {
  busy.value = true
  error.value = ''
  try {
    const captions = await invoke<CaptionTrack[]>('set_video_captions', { elementId: props.element.id, lang: language, file })
    emit('updated', { ...props.element, captions })
  } catch (cause) {
    error.value = t('instructor.editors.video.captionsFailed', { error: String(cause).replace(/^(Error: )?invalid_input: /, '') })
  } finally {
    busy.value = false
  }
}

async function onFile(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (file) await save(lang.value, await file.text())
  input.value = ''
}
</script>

<template>
  <section class="space-y-3" :aria-labelledby="`${id}-heading`">
    <div>
      <h3 :id="`${id}-heading`" class="text-sm font-semibold text-foreground">{{ $t('courses.video.captions') }}</h3>
      <p class="text-xs text-muted-foreground">{{ $t('instructor.editors.video.captionsHint') }}</p>
    </div>

    <ul v-if="tracks.length" class="divide-y divide-border rounded-lg border border-border">
      <li v-for="track in tracks" :key="track.lang" class="flex items-center justify-between gap-3 px-3 py-2 text-sm">
        <span>{{ languageName(track.lang, locale) }}</span>
        <AppButton
          variant="ghost"
          size="xs"
          :disabled="busy"
          :aria-label="$t('instructor.editors.video.captionsRemove', { language: languageName(track.lang, locale) })"
          @click="save(track.lang, null)"
        >
          {{ $t('common.actions.remove') }}
        </AppButton>
      </li>
    </ul>

    <div class="flex flex-wrap items-center gap-2">
      <select
        v-model="lang"
        class="min-w-0 rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground"
        :aria-label="$t('instructor.editors.video.captionsLanguage')"
      >
        <option v-for="code in languages" :key="code" :value="code">{{ languageName(code, locale) }}</option>
      </select>
      <input ref="fileInput" type="file" accept=".vtt,.srt" class="hidden" data-testid="captions-file" @change="onFile">
      <AppButton variant="secondary" size="sm" :loading="busy" @click="fileInput?.click()">
        {{ replaces ? $t('instructor.editors.video.captionsReplace') : $t('instructor.editors.video.captionsAdd') }}
      </AppButton>
    </div>
    <p v-if="error" class="text-sm text-error" role="alert">{{ error }}</p>
  </section>
</template>
