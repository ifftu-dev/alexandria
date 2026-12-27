<script setup lang="ts">
import { computed, reactive, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'

const props = defineProps<{
  modelValue: string
  maxAge?: number
  /** Report an empty or unfinished date too, once the form was submitted. */
  checked?: boolean
}>()
const emit = defineEmits<{ 'update:modelValue': [value: string]; submit: [] }>()
const { locale } = useI18n()
const fields = ['day', 'month', 'year'] as const
type Field = typeof fields[number]
const placeholders = computed(() => {
  switch (locale.value) {
    case 'fr': return { day: 'JJ', month: 'MM', year: 'AAAA' }
    case 'es': return { day: 'DD', month: 'MM', year: 'AAAA' }
    case 'zh': return { day: '日', month: '月', year: '年' }
    default: return { day: 'DD', month: 'MM', year: 'YYYY' }
  }
})
const parts = reactive({ day: '', month: '', year: '' })
const inputs = ref<HTMLInputElement[]>([])
const errorId = useId()
const pasteError = ref(false)
const pad = (s: string) => s.padStart(2, '0')

function digits(value: string) {
  // Keyboards for the supported locales may send native numerals.
  return value.normalize('NFKC').replace(/[٠-٩۰-۹०-९০-৯౦-౯]/g, c => {
    const n = c.charCodeAt(0)
    return String(n - [0x0c66, 0x09e6, 0x0966, 0x06f0, 0x0660].find(start => n >= start)!)
  })
}

const complete = computed(() => !!parts.day && !!parts.month && parts.year.length === 4)
const iso = computed(() => {
  if (!complete.value || pasteError.value) return ''
  const value = `${parts.year}-${pad(parts.month)}-${pad(parts.day)}`
  const born = new Date(value + 'T00:00:00Z')
  const today = new Date().toISOString().slice(0, 10)
  if (!Number.isFinite(born.getTime()) || born.toISOString().slice(0, 10) !== value || value > today) return ''
  const age = Number(today.slice(0, 4)) - Number(parts.year) - Number(today.slice(5) < value.slice(5))
  return age <= (props.maxAge ?? 120) ? value : ''
})
const invalid = computed(() => pasteError.value || ((complete.value || props.checked) && !iso.value))
const preview = computed(() => iso.value && new Intl.DateTimeFormat(locale.value, {
  day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC',
}).format(new Date(iso.value + 'T00:00:00Z')))

watch(() => props.modelValue, value => {
  // An empty echo during an edit must not clear the remaining segments.
  if (value === iso.value) return
  const [year = '', month = '', day = ''] = value.split('-')
  Object.assign(parts, { year, month, day })
  pasteError.value = false
}, { immediate: true })
watch(iso, value => {
  if (value !== props.modelValue) emit('update:modelValue', value)
})

function focusPart(index: number) {
  const input = inputs.value[index]
  input?.focus()
  input?.select()
}

function enterDate(value: string) {
  const isoParts = /^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})$/.exec(value)
  const local = /^(\d{1,2})[-/. ](\d{1,2})[-/. ](\d{4})$/.exec(value) ?? /^(\d{2})(\d{2})(\d{4})$/.exec(value)
  if (isoParts) Object.assign(parts, { year: isoParts[1], month: pad(isoParts[2]!), day: pad(isoParts[3]!) })
  else if (local) Object.assign(parts, { day: pad(local[1]!), month: pad(local[2]!), year: local[3] })
  pasteError.value = !isoParts && !local
}

function onPaste(event: ClipboardEvent, field: Field) {
  const text = digits(event.clipboardData?.getData('text') ?? '').trim()
  if (!text) return
  event.preventDefault()
  if (/^\d+$/.test(text) && text.length <= (field === 'year' ? 4 : 2)) {
    parts[field] = text
    pasteError.value = false
  } else enterDate(text)
}

function onInput(event: Event, field: Field, index: number) {
  const input = event.target as HTMLInputElement
  const text = digits(input.value)
  const limit = field === 'year' ? 4 : 2
  if (text.length >= 8) {
    enterDate(text)
    input.value = parts[field]
    return
  }
  pasteError.value = false
  const value = text.replace(/\D/g, '').slice(0, limit)
  if (input.value !== value) input.value = value
  const expanding = value.length > parts[field].length
  parts[field] = value
  if (expanding && value.length === limit && field !== 'year' &&
      (event as InputEvent).inputType === 'insertText') focusPart(index + 1)
}

function onKey(event: KeyboardEvent, field: Field, index: number) {
  if (event.isComposing) return
  if (event.key === 'Backspace' && !parts[field] && index > 0) {
    event.preventDefault()
    focusPart(index - 1)
  } else if (['/', '.', '-', 'Enter'].includes(event.key)) {
    event.preventDefault()
    if (event.key === 'Enter' && iso.value) emit('submit')
    else if (parts[field]) focusPart(index + 1)
  }
}

function padPart(field: Field) {
  if (field !== 'year' && parts[field]) parts[field] = pad(parts[field])
}
</script>

<template>
  <fieldset class="min-w-0">
    <legend class="sr-only">{{ $t('onboarding.birthdate.label') }}</legend>
    <div class="birthdate-grid" dir="ltr">
      <label v-for="(field, index) in fields" :key="field" class="min-w-0">
        <span class="block text-sm text-muted-foreground mb-2" dir="auto">{{ $t(`common.birthdate.${field}`) }}</span>
        <input
          ref="inputs"
          class="bd-input"
          type="text"
          inputmode="numeric"
          :name="'bday-' + field"
          :autocomplete="'bday-' + field"
          :enterkeyhint="field === 'year' ? 'done' : 'next'"
          :placeholder="placeholders[field]"
          :value="parts[field]"
          :aria-invalid="invalid"
          :aria-describedby="invalid ? errorId : undefined"
          @click="inputs[index]?.select()"
          @input="onInput($event, field, index)"
          @paste="onPaste($event, field)"
          @keydown="onKey($event, field, index)"
          @blur="padPart(field)"
        />
      </label>
    </div>
    <div class="mt-3 min-h-6 text-sm" aria-live="polite">
      <p v-if="invalid" :id="errorId" class="text-destructive">{{ $t('onboarding.errors.birthdateInvalid') }}</p>
      <div v-else-if="preview" class="flex flex-wrap items-baseline justify-between gap-1">
        <strong class="font-medium text-foreground">{{ preview }}</strong>
        <slot />
      </div>
    </div>
  </fieldset>
</template>

<style scoped>
.birthdate-grid {
  display: grid;
  grid-template-columns: 1fr 1fr 1.45fr;
  gap: clamp(.5rem, 2vw, 1rem);
}
.bd-input {
  width: 100%;
  min-height: 3.5rem;
  padding: .625rem .25rem;
  text-align: center;
  font-size: 1.25rem;
  font-variant-numeric: tabular-nums;
  letter-spacing: .06em;
  border-radius: .75rem;
  border: 1px solid var(--app-input);
  background: var(--app-background);
  color: var(--app-foreground);
  caret-color: var(--app-primary-ink);
  transition: border-color var(--duration-fast), box-shadow var(--duration-fast);
}
.bd-input::placeholder { color: var(--app-muted-foreground); font-size: 1rem; }
.bd-input[aria-invalid="true"] { border-color: var(--app-destructive); }
.bd-input:focus { outline: 2px solid var(--app-primary); outline-offset: 2px; }
</style>
