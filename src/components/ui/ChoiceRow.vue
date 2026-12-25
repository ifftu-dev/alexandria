<script setup lang="ts" generic="T extends string">
// A labelled row of choices where one is on: a radio group drawn as one
// segmented control. It wraps to two columns when the labels need the room.
import { useId } from 'vue'

defineProps<{ label: string; options: readonly { value: T; label: string; style?: Record<string, string> }[]; testId?: string; hint?: string; /** A few words beside the label. */ note?: string }>()
const model = defineModel<T>({ required: true })
const id = useId()
</script>

<template>
  <fieldset class="cr" :aria-describedby="hint ? `${id}-hint` : undefined">
    <legend>{{ label }} <small v-if="note">{{ note }}</small></legend>
    <div class="cr-row">
      <label v-for="option in options" :key="option.value" class="pressable">
        <input v-model="model" type="radio" :name="id" :value="option.value" :data-testid="testId ? `${testId}-${option.value}` : undefined">
        <span :style="option.style">{{ option.label }}</span>
      </label>
    </div>
    <p v-if="hint" :id="`${id}-hint`">{{ hint }}</p>
  </fieldset>
</template>

<style scoped>
.cr { min-width: 0; container-type: inline-size; }
.cr legend { margin-bottom: 0.625rem; font-size: 0.875rem; font-weight: 600; color: var(--app-foreground); }
.cr legend small { margin-inline-start: 0.375rem; font-size: 0.8125rem; font-weight: 400; color: var(--app-muted-foreground); }
.cr-row { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(0, 1fr); padding: 0.25rem; border-radius: 0.875rem; background: var(--app-muted); }
.cr label { position: relative; display: grid; place-items: center; min-height: 2.75rem; padding: 0.25rem 0.5rem; border-radius: 0.6875rem; font-size: 0.875rem; font-weight: 500; text-align: center; color: var(--app-muted-foreground); cursor: pointer; overflow-wrap: anywhere; }
.cr input { position: absolute; opacity: 0; pointer-events: none; }
.cr label:has(input:checked) { background: var(--app-primary); color: var(--app-primary-foreground); font-weight: 650; }
.cr label:has(input:focus-visible) { outline: 2px solid var(--app-ring); outline-offset: 2px; }
.cr p { margin: 0.5rem 0 0; font-size: 0.8125rem; color: var(--app-muted-foreground); }
@container (max-width: 20rem) { .cr-row:has(label:nth-child(4)) { grid-auto-flow: row; grid-template-columns: 1fr 1fr; } }
</style>
