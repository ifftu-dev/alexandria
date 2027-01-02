<script setup lang="ts">
// The licence a course is published under, and lessons that do not fit it.
import { computed, ref } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { LICENCES, licenceMismatches } from '@/utils/credits'
import type { Course, Element, Licence } from '@/types'

const props = defineProps<{ course: Course; lessons: Element[] }>()
const emit = defineEmits<{ updated: [Course] }>()

const { invoke } = useLocalApi()
const error = ref('')
const saving = ref<Licence | null>(null)
const selected = computed(() => saving.value ?? props.course.licence ?? null)
const mismatches = computed(() => selected.value ? licenceMismatches(selected.value, props.lessons) : [])

async function choose(licence: Licence) {
  if (saving.value || licence === props.course.licence) return
  saving.value = licence
  error.value = ''
  try {
    emit('updated', await invoke<Course>('update_course', { courseId: props.course.id, req: { licence } }))
  } catch (e) {
    error.value = String(e)
  } finally {
    saving.value = null
  }
}

/** Arrow keys move the choice, as in any group of radio buttons. */
function move(event: KeyboardEvent, index: number) {
  const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[event.key]
  if (!step) return
  event.preventDefault()
  const next = (index + step + LICENCES.length) % LICENCES.length
  const buttons = (event.currentTarget as HTMLElement).parentElement?.querySelectorAll<HTMLElement>('[role=radio]')
  buttons?.[next]?.focus()
  const licence = LICENCES[next]
  if (licence) void choose(licence)
}
</script>

<template>
  <section class="rounded-xl border border-border bg-card p-4 sm:p-5" data-licence-picker>
    <h3 id="licence-heading" class="font-semibold">{{ $t('credits.licenceHeading') }}</h3>
    <p class="mt-1 text-sm text-muted-foreground">{{ $t('credits.licenceHelp') }}</p>
    <div class="mt-4 grid gap-2 md:grid-cols-2 xl:grid-cols-3" role="radiogroup" aria-labelledby="licence-heading">
      <button
        v-for="(licence, index) in LICENCES"
        :key="licence"
        type="button"
        role="radio"
        :aria-checked="selected === licence"
        :tabindex="(selected ?? LICENCES[0]) === licence ? 0 : -1"
        class="rounded-lg border-2 px-3 py-2.5 text-start transition-colors"
        :class="selected === licence ? 'border-primary bg-primary/10' : 'border-border hover:bg-muted/40'"
        @click="choose(licence)"
        @keydown="move($event, index)"
      >
        <span class="text-sm font-semibold">{{ $t(`credits.licence.${licence}.name`) }}{{ ' ' }}<small v-if="licence === 'cc-by'" class="ms-1 font-normal text-muted-foreground">{{ $t('credits.suggested') }}</small></span>
        <span class="mt-0.5 block text-xs text-muted-foreground">{{ $t(`credits.licence.${licence}.pick`) }}</span>
      </button>
    </div>
    <ul v-if="mismatches.length" class="mt-4 space-y-1 rounded-lg bg-muted/50 p-3 text-sm" data-licence-mismatches>
      <li v-for="(m, i) in mismatches" :key="i">
        {{ m.fits
          ? $t('credits.mismatch', { lesson: m.lesson, source: m.source, licence: $t(`credits.licence.${m.fits}.name`) })
          : $t('credits.mismatchPermission', { lesson: m.lesson, source: m.source }) }}
      </li>
    </ul>
    <p v-if="error" role="alert" class="mt-3 text-sm text-error">{{ error }}</p>
  </section>
</template>
