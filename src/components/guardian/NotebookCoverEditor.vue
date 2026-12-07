<script setup lang="ts">
import { ref } from 'vue'
import { AppButton, AppInput } from '@/components/ui'
import { useGuardian } from '@/composables/useGuardian'
import type { NotebookCover as Cover } from '@/types'
import NotebookCover from './NotebookCover.vue'

const { getMyCover, setMyCover } = useGuardian()
const cover = ref<Cover | null>(null)
const busy = ref(false)
const failed = ref(false)
const saved = ref(false)
async function load(event: Event) {
  if (!(event.currentTarget as HTMLDetailsElement).open || cover.value) return
  failed.value = false
  try { cover.value = await getMyCover() } catch { failed.value = true }
}
async function save() {
  if (!cover.value) return
  busy.value = true
  failed.value = false
  try {
    await setMyCover({ ...cover.value })
    saved.value = true
  } catch { failed.value = true } finally { busy.value = false }
}
async function chooseImage(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file || !cover.value) return
  busy.value = true
  failed.value = false
  const url = URL.createObjectURL(file)
  try {
    if (!['image/jpeg', 'image/png', 'image/webp'].includes(file.type) || file.size > 12 * 1024 * 1024) throw Error()
    const image = new Image()
    image.src = url
    await image.decode()
    const canvas = document.createElement('canvas')
    canvas.width = 144
    canvas.height = 180
    const context = canvas.getContext('2d')
    if (!context) throw Error()
    const scale = Math.max(canvas.width / image.width, canvas.height / image.height)
    context.fillStyle = '#fff'
    context.fillRect(0, 0, canvas.width, canvas.height)
    const width = image.width * scale
    const height = image.height * scale
    context.drawImage(image, (canvas.width - width) / 2, (canvas.height - height) / 2, width, height)
    cover.value.cover_image = canvas.toDataURL('image/jpeg', 0.8)
  } catch { failed.value = true } finally {
    URL.revokeObjectURL(url)
    input.value = ''
    busy.value = false
  }
}
</script>
<template>
  <details class="rounded-xl border border-border bg-card p-4" @toggle="load">
    <summary class="cursor-pointer font-medium">{{ $t('guardian.notebook.myCover') }}</summary>
    <form v-if="cover" class="mt-3 space-y-3" @submit.prevent="save" @input="saved = false">
      <p class="text-sm">{{ $t('guardian.notebook.coverAudience') }}</p>
      <NotebookCover :cover="cover" />
      <fieldset :disabled="busy" class="grid gap-3 sm:grid-cols-2">
        <label class="grid gap-1">{{ $t('guardian.notebook.artwork') }}
          <select v-model="cover.cover_preset" class="input" @change="cover.cover_image = null">
            <option value="paper_fox">{{ $t('guardian.notebook.fox') }}</option>
            <option value="garden">{{ $t('guardian.notebook.garden') }}</option>
            <option value="stars">{{ $t('guardian.notebook.stars') }}</option>
          </select>
        </label>
        <label class="grid min-w-0 gap-1">{{ $t('guardian.notebook.photo') }}
          <input type="file" class="min-w-0" accept="image/jpeg,image/png,image/webp" @change="chooseImage">
        </label>
        <AppButton v-if="cover.cover_image" type="button" variant="outline" @click="cover.cover_image = null; saved = false">{{ $t('common.actions.remove') }}</AppButton>
        <label class="grid gap-1">{{ $t('guardian.notebook.colour') }}
          <select v-model="cover.accent_color" class="input">
            <option value="copper">{{ $t('guardian.notebook.copper') }}</option>
            <option value="teal">{{ $t('guardian.notebook.teal') }}</option>
            <option value="violet">{{ $t('guardian.notebook.violet') }}</option>
          </select>
        </label>
        <label class="grid gap-1">{{ $t('guardian.notebook.pattern') }}
          <select v-model="cover.chart_pattern" class="input">
            <option value="solid">{{ $t('guardian.notebook.solid') }}</option>
            <option value="striped">{{ $t('guardian.notebook.striped') }}</option>
            <option value="dotted">{{ $t('guardian.notebook.dotted') }}</option>
          </select>
        </label>
        <AppInput v-model="cover.cover_story" :maxlength="160" :label="$t('guardian.notebook.story')" />
      </fieldset>
      <AppButton type="submit" :disabled="busy">{{ $t('common.actions.save') }}</AppButton>
      <span v-if="saved" role="status">{{ $t('common.actions.done') }}</span>
    </form>
    <p v-if="failed" role="alert">{{ $t('guardian.notebook.unavailable') }}</p>
  </details>
</template>
