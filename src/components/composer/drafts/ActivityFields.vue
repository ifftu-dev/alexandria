<script setup lang="ts">
// One value of a plugin activity, read or edited by the shape its guide gives.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput, AppTextarea } from '@/components/ui'
import { blank, isCode, isInternal, isScalar, plainName, shownFrom, type FieldSchema, type FieldValue } from './activityFields'

defineOptions({ name: 'ActivityFields' })
const props = withDefaults(defineProps<{
  name: string
  schema: FieldSchema
  /** Absent for an optional number nobody set. */
  value: FieldValue | undefined
  editing: boolean
  number?: number
  /** Where the names of the fields and their choices are translated. */
  words?: string
}>(), { number: undefined, words: 'instructor.studio.drafts.activity' })
const emit = defineEmits<{ 'update:value': [value: FieldValue | undefined] }>()
const { t, te } = useI18n()

const label = computed(() => {
  const key = `${props.words}.fields.${props.name}`
  const text = te(key) || te(key, 'en') ? t(key) : plainName(props.name)
  return props.number ? `${text} ${props.number}` : text
})
const offset = computed(() => shownFrom(props.name, props.schema))
const fields = computed(() => Object.entries(props.schema.properties ?? {}).filter(([name, field]) => !isInternal(name, field)))
const record = computed(() => props.value as Record<string, FieldValue>)
const list = computed(() => props.value as FieldValue[])
const item = computed(() => props.schema.items ?? { type: 'string' as const })
const short = computed(() => isScalar(item.value) && item.value.type !== 'string')
const choiceName = (choice: unknown) => {
  const key = `${props.words}.choices.${props.name}.${choice}`
  return te(key) || te(key, 'en') ? t(key) : String(choice)
}
const text = computed(() => (props.value === undefined ? '' : typeof props.value === 'number' ? String(props.value + offset.value) : String(props.value)))

function setNumber(raw: string) {
  if (!raw.trim() && props.schema.optional) return emit('update:value', undefined)
  const parsed = Number(raw)
  if (raw.trim() && Number.isFinite(parsed)) emit('update:value', parsed - offset.value)
}
function setNumbers(raw: string) {
  const from = shownFrom(props.name, item.value)
  emit('update:value', raw.split(/[\s,،、]+/).filter(Boolean).map(Number).filter(Number.isFinite).map(number => number - from))
}
const numbers = computed(() => list.value.map(number => Number(number) + shownFrom(props.name, item.value)).join(', '))
function withField(key: string, next: FieldValue | undefined): FieldValue {
  const { [key]: _, ...rest } = record.value
  return next === undefined ? rest : { ...record.value, [key]: next }
}
function setItem(index: number, next: FieldValue | undefined) {
  if (next !== undefined) emit('update:value', list.value.map((old, at) => (at === index ? next : old)))
}
</script>

<template>
  <div v-if="schema.type === 'object'" :class="number ? 'grid gap-3 sm:grid-cols-2' : 'space-y-3'" :data-activity-field="name">
    <p v-if="name === 'grader_private'" class="border-t border-border pt-3 text-sm font-semibold">{{ label }}</p>
    <ActivityFields
      v-for="[key, field] in fields"
      :key="key"
      :name="key"
      :schema="field"
      :value="record[key]"
      :editing="editing"
      :words="words"
      :class="{ 'sm:col-span-2': field.type === 'array' }"
      @update:value="next => emit('update:value', withField(key, next))"
    />
  </div>

  <template v-else-if="schema.type === 'array' && short">
    <AppInput v-if="editing" :model-value="numbers" :label="label" :data-activity-field="name" @update:model-value="setNumbers" />
    <div v-else :data-activity-field="name">
      <p class="text-xs font-medium text-muted-foreground">{{ label }}</p>
      <p class="text-sm">{{ numbers || t('instructor.studio.drafts.activity.empty') }}</p>
    </div>
  </template>

  <fieldset v-else-if="schema.type === 'array'" class="min-w-0 space-y-2" :data-activity-field="name">
    <legend class="text-xs font-medium text-muted-foreground">{{ label }}</legend>
    <p v-if="!list.length && !editing" class="text-sm">{{ t('instructor.studio.drafts.activity.empty') }}</p>
    <div v-for="(entry, index) in list" :key="index" class="flex gap-2" :class="item.type === 'object' ? [editing ? 'flex-col' : 'items-start', 'rounded-lg border border-border p-3'] : 'items-start'">
      <span v-if="!editing" class="shrink-0 text-sm text-muted-foreground">{{ index + 1 }}.</span>
      <ActivityFields
        class="min-w-0 flex-1"
        :name="name"
        :number="index + 1"
        :schema="item"
        :value="entry"
        :editing="editing"
        :words="words"
        @update:value="next => setItem(index, next)"
      />
      <AppButton
        v-if="editing"
        type="button"
        variant="ghost"
        size="sm"
        class="self-end"
        :disabled="list.length <= (schema.minItems ?? 0)"
        :aria-label="t('instructor.studio.drafts.activity.removeItem', { name: label, number: index + 1 })"
        @click="emit('update:value', list.filter((_, at) => at !== index))"
      >
        {{ t('common.actions.remove') }}
      </AppButton>
    </div>
    <AppButton
      v-if="editing"
      type="button"
      variant="secondary"
      size="sm"
      :disabled="list.length >= (schema.maxItems ?? Infinity)"
      @click="emit('update:value', [...list, blank(item)])"
    >
      {{ t('instructor.studio.drafts.activity.add', { name: label }) }}
    </AppButton>
  </fieldset>

  <div v-else-if="!editing" class="min-w-0" :data-activity-field="name">
    <p v-if="!number" class="text-xs font-medium text-muted-foreground">{{ label }}</p>
    <pre v-if="isCode(name) && text" class="overflow-x-auto rounded-md bg-muted p-2 font-mono text-xs" dir="ltr">{{ text }}</pre>
    <p v-else class="whitespace-pre-line break-words text-sm">{{ text || t('instructor.studio.drafts.activity.empty') }}</p>
  </div>
  <label v-else-if="schema.enum" class="block text-sm" :data-activity-field="name">
    <span class="mb-1 block">{{ label }}</span>
    <select class="w-full rounded-lg border border-border bg-background p-2" :value="value" @change="emit('update:value', ($event.target as HTMLSelectElement).value)">
      <option v-for="choice in schema.enum" :key="String(choice)" :value="choice">{{ choiceName(choice) }}</option>
    </select>
  </label>
  <label v-else-if="schema.type === 'boolean'" class="flex items-center gap-2 text-sm" :data-activity-field="name">
    <input type="checkbox" :checked="Boolean(value)" @change="emit('update:value', ($event.target as HTMLInputElement).checked)">{{ label }}
  </label>
  <AppInput v-else-if="schema.type !== 'string'" :model-value="text" :label="label" :data-activity-field="name" @update:model-value="setNumber" />
  <AppTextarea
    v-else-if="isCode(name) || (schema.maxLength ?? 0) > 200"
    :model-value="text"
    :label="label"
    :rows="name === 'starter_code' || name === 'source' ? 6 : 2"
    :maxlength="schema.maxLength"
    :data-activity-field="name"
    @update:model-value="next => emit('update:value', next)"
  />
  <AppInput v-else :model-value="text" :label="label" :maxlength="schema.maxLength" :data-activity-field="name" @update:model-value="next => emit('update:value', String(next))" />
</template>
