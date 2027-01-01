<script setup lang="ts">
// Every highlight as a dot. One radio group: one Tab stop, arrow keys to move.
import { useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { ACCENT_COLORS, type AccentColor } from '@/composables/useAppearance'

const accent = defineModel<AccentColor>({ required: true })
const { t } = useI18n()
const id = useId()
const SWATCH: Record<AccentColor, string> = {
  indigo: '#4f46e5', emerald: '#059669', amber: '#d97706', teal: '#0d9488', rose: '#e11d48', sky: '#0284c7', violet: '#7c3aed',
  lime: '#c0fe04', magenta: '#ea027e', electric: '#3f01fb', orange: '#ff5c00', black: '#000000',
}
</script>

<template>
  <div class="accent-dots">
    <div>
      <label v-for="color in ACCENT_COLORS" :key="color" class="accent-dot pressable" :title="t(`settings.appearance.accents.${color}`)" :style="{ '--dot': SWATCH[color] }">
        <input v-model="accent" type="radio" :name="id" :value="color" :aria-label="t(`settings.appearance.accents.${color}`)" :data-testid="`appearance-accent-${color}`">
        <span aria-hidden="true" />
      </label>
    </div>
  </div>
</template>

<style scoped>
.accent-dots { container-type: inline-size; }
.accent-dots > div { display: grid; grid-template-columns: repeat(12, minmax(0, 1fr)); max-width: 35rem; margin-inline-start: -0.375rem; }
@container (max-width: 27rem) { .accent-dots > div { grid-template-columns: repeat(6, minmax(0, 1fr)); } }
.accent-dot { display: grid; place-items: center; height: 2.75rem; cursor: pointer; position: relative; }
.accent-dot input { position: absolute; opacity: 0; pointer-events: none; }
.accent-dot > span {
  width: 1.875rem;
  height: 1.875rem;
  border-radius: 50%;
  background: var(--dot);
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--app-foreground) 28%, transparent);
  transition: box-shadow var(--duration-fast), scale var(--duration-fast);
}
.accent-dot:has(input:checked) > span { scale: 0.86; box-shadow: 0 0 0 3px var(--app-background), 0 0 0 5.5px var(--app-foreground); }
.accent-dot:has(input:focus-visible) > span { box-shadow: 0 0 0 3px var(--app-background), 0 0 0 7px var(--app-ring); }
</style>
