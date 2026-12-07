<script setup lang="ts">
import { ref, useId } from 'vue'

const generatedId = useId()

interface Props {
  name?: string
  id?: string
  inputmode?: 'numeric' | 'text'
  maxlength?: number
  required?: boolean
  autocomplete?: string
  modelValue: string
  label?: string
  placeholder?: string
  type?: string
  error?: string
  /** A line under the field saying what it means; the error replaces it. */
  hint?: string
  /** A unit shown inside the field, at its end (such as "%"). */
  suffix?: string
  disabled?: boolean
}

withDefaults(defineProps<Props>(), {
  label: '',
  placeholder: '',
  type: 'text',
  error: '',
  hint: '',
  suffix: '',
  disabled: false,
})

defineEmits<{
  'update:modelValue': [value: string]
}>()

const inputEl = ref<HTMLInputElement | null>(null)

function focus() {
  inputEl.value?.focus()
}
function select() {
  inputEl.value?.select()
}
function blur() {
  inputEl.value?.blur()
}

defineExpose({ focus, select, blur })
</script>

<template>
  <div>
    <label v-if="label" :for="id ?? generatedId" class="label text-xs text-muted-foreground">
      {{ label }}
    </label>
    <div :class="{ relative: suffix }">
      <input
        :id="id ?? generatedId"
        :name="name"
        :inputmode="inputmode"
        :maxlength="maxlength"
        :required="required"
        :autocomplete="autocomplete"
        :aria-invalid="error ? true : undefined"
        :aria-describedby="error ? `${id ?? generatedId}-error` : hint ? `${id ?? generatedId}-hint` : undefined"
        ref="inputEl"
        :value="modelValue"
        :type="type"
        :placeholder="placeholder"
        :disabled="disabled"
        class="input"
        :class="{ 'input-error': error }"
        :style="suffix ? { paddingInlineEnd: '2.25rem' } : undefined"
        @input="$emit('update:modelValue', ($event.target as HTMLInputElement).value)"
      >
      <span
        v-if="suffix"
        class="pointer-events-none absolute end-3.5 top-1/2 -translate-y-1/2 text-sm text-muted-foreground"
        aria-hidden="true"
      >{{ suffix }}</span>
    </div>
    <p v-if="error" :id="`${id ?? generatedId}-error`" class="text-xs text-error mt-1">{{ error }}</p>
    <p v-else-if="hint" :id="`${id ?? generatedId}-hint`" class="text-xs text-muted-foreground mt-1">{{ hint }}</p>
  </div>
</template>
