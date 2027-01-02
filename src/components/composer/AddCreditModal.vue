<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput, AppModal } from '@/components/ui'
import { LICENCES } from '@/utils/credits'
import type { LessonSource, Licence, SourceKind, SourceUse } from '@/types'

defineProps<{ saving: boolean; error: string }>()
const emit = defineEmits<{ close: []; add: [LessonSource] }>()

const KINDS: readonly SourceKind[] = ['web', 'paper', 'book', 'course', 'other']
const USES: readonly SourceUse[] = ['quoted', 'adapted', 'permission']

const { t } = useI18n()
const form = reactive({
  kind: 'web' as SourceKind, title: '', authors: '', year: '', url: '', licence: '' as Licence | '', use: 'quoted' as SourceUse,
})
const tried = ref(false)

const problems = computed(() => ({
  title: form.title.trim() ? '' : t('credits.form.needsTitle'),
  year: !form.year.trim() || /^\d{1,4}$/.test(form.year.trim()) ? '' : t('credits.form.badYear'),
  url: !form.url.trim() || isWebAddress(form.url.trim()) ? '' : t('credits.form.badLink'),
}))

function isWebAddress(value: string): boolean {
  try {
    return ['https:', 'http:'].includes(new URL(value).protocol)
  } catch {
    return false
  }
}

function submit() {
  tried.value = true
  if (Object.values(problems.value).some(Boolean)) return
  const optional = (value: string) => value.trim() || undefined
  emit('add', {
    kind: form.kind,
    title: form.title.trim(),
    authors: optional(form.authors),
    year: form.year.trim() ? Number(form.year.trim()) : undefined,
    url: optional(form.url),
    licence: form.licence || undefined,
    use: form.use,
  })
}
</script>

<template>
  <AppModal open :title="$t('credits.add')" max-width="32rem" @close="emit('close')">
    <form class="space-y-4" novalidate @submit.prevent="submit">
      <div class="grid gap-4 sm:grid-cols-2">
        <label class="block"><span class="label text-xs text-muted-foreground">{{ $t('credits.form.kind') }}</span>
          <select v-model="form.kind" class="input w-full">
            <option v-for="kind in KINDS" :key="kind" :value="kind">{{ $t(`credits.kind.${kind}`) }}</option>
          </select>
        </label>
        <label class="block"><span class="label text-xs text-muted-foreground">{{ $t('credits.form.use') }}</span>
          <select v-model="form.use" class="input w-full">
            <option v-for="use in USES" :key="use" :value="use">{{ $t(`credits.use.${use}`) }}</option>
          </select>
        </label>
      </div>
      <AppInput v-model="form.title" :label="$t('credits.form.title')" :maxlength="300" :error="tried ? problems.title : ''" />
      <div class="grid gap-4 sm:grid-cols-[1fr_7rem]">
        <AppInput v-model="form.authors" :label="$t('credits.form.authors')" :maxlength="300" />
        <AppInput v-model="form.year" :label="$t('credits.form.year')" inputmode="numeric" :maxlength="4" :error="tried ? problems.year : ''" />
      </div>
      <AppInput v-model="form.url" type="url" :label="$t('credits.form.link')" :maxlength="2048" :error="tried ? problems.url : ''" />
      <label class="block"><span class="label text-xs text-muted-foreground">{{ $t('credits.form.licence') }}</span>
        <select v-model="form.licence" class="input w-full">
          <option value="">{{ $t('credits.form.licenceUnknown') }}</option>
          <option v-for="licence in LICENCES" :key="licence" :value="licence">{{ $t(`credits.licence.${licence}.name`) }}</option>
        </select>
      </label>
      <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
      <div class="flex justify-end gap-2">
        <AppButton type="button" variant="ghost" @click="emit('close')">{{ $t('common.actions.cancel') }}</AppButton>
        <AppButton type="submit" :loading="saving">{{ $t('credits.add') }}</AppButton>
      </div>
    </form>
  </AppModal>
</template>
