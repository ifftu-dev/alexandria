<script setup lang="ts" generic="T extends string">
defineProps<{ options: { value: T; title: string; hint: string }[]; label: string }>()
const chosen = defineModel<T | null>({ required: true })
</script>
<template>
  <div class="mt-3 space-y-2" role="radiogroup" :aria-label="label">
    <button v-for="o in options" :key="o.value" type="button" role="radio" :aria-checked="chosen === o.value" class="block w-full rounded-xl border-2 px-3 py-2.5 text-start transition-colors" :class="chosen === o.value ? 'border-primary bg-primary/10' : 'border-border hover:border-foreground/30'" @click="chosen = o.value">
      <span class="block text-sm font-semibold">{{ o.title }}</span><span class="block text-xs text-muted-foreground">{{ o.hint }}</span>
    </button>
  </div>
</template>
