<script setup lang="ts">
// Theme, dark depth, highlight and text size as pictures of what they do.
// Onboarding and Settings share it. Plain radio groups: one Tab stop each,
// arrow keys to move, and the choice applies as it moves.
import { computed, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { ACCENT_COLORS, UI_FONT_SCALES, type AccentColor, type DarkDepth, type UiFontScale } from '@/composables/useAppearance'
import type { LookTheme } from '@/composables/useOnboardingLook'

/** `scopes` says which choices follow the person and which stay on the device. */
withDefaults(defineProps<{ scopes?: boolean }>(), { scopes: false })
const theme = defineModel<LookTheme>('theme', { required: true })
const accent = defineModel<AccentColor>('accent', { required: true })
const fontScale = defineModel<UiFontScale>('fontScale', { required: true })
/** Left out where dark depth is not offered (onboarding). */
const depth = defineModel<DarkDepth>('depth')

const { t } = useI18n()
const id = useId()
const THEMES: readonly LookTheme[] = ['light', 'dark', 'system']
const DEPTHS: readonly DarkDepth[] = ['pitch', 'black']
const SWATCH: Record<AccentColor, string> = {
  indigo: '#4f46e5', emerald: '#059669', amber: '#d97706', rose: '#e11d48', sky: '#0284c7', violet: '#7c3aed',
  lime: '#c0fe04', magenta: '#ea027e', electric: '#3f01fb', orange: '#ff5c00', black: '#000000',
}
const LETTER: Record<UiFontScale, string> = { sm: '0.875rem', md: '1.0625rem', lg: '1.3125rem', xl: '1.625rem' }
const themeName = (value: LookTheme) => t({ light: 'settings.personalization.themeLight', dark: 'settings.personalization.themeDark', system: 'settings.personalization.themeSystem' }[value])
const scaleName = (value: UiFontScale) => t({ sm: 'settings.appearance.fontScaleSm', md: 'settings.appearance.fontScaleMd', lg: 'settings.appearance.fontScaleLg', xl: 'settings.appearance.fontScaleXl' }[value])
const accentName = computed(() => t(`settings.appearance.accents.${accent.value}`))
</script>

<template>
  <div class="lp">
    <fieldset class="lp-set">
      <legend class="lp-legend">{{ t('settings.personalization.themeTitle') }} <small v-if="scopes">{{ t('settings.appearance.syncedShort') }}</small></legend>
      <div class="lp-themes">
        <label v-for="option in THEMES" :key="option" class="lp-theme pressable">
          <input v-model="theme" type="radio" :name="`${id}-theme`" :value="option" :data-testid="`appearance-theme-${option}`">
          <svg viewBox="0 0 96 56" aria-hidden="true" class="lp-pic" :data-pic="option">
            <template v-for="half in option === 'system' ? (['light', 'dark'] as const) : [option]" :key="half">
              <g :class="`lp-w lp-w--${half}`" :style="option === 'system' && half === 'dark' ? { clipPath: 'polygon(58% 0, 100% 0, 100% 100%, 42% 100%)' } : undefined">
                <rect width="96" height="56" class="lp-w__bg" />
                <rect x="8" y="9" width="30" height="4" rx="2" class="lp-w__ink" />
                <rect x="8" y="19" width="80" height="29" rx="5" class="lp-w__card" />
                <rect x="14" y="26" width="34" height="3.5" rx="1.75" class="lp-w__soft" />
                <rect x="14" y="35" width="24" height="7" rx="3.5" class="lp-w__hi" />
              </g>
            </template>
          </svg>
          <span>{{ themeName(option) }}</span>
        </label>
      </div>
      <div v-if="depth !== undefined" class="lp-depth" :class="{ 'lp-depth--off': theme === 'light' }">
        <span :id="`${id}-depth`" class="lp-depth__label">{{ t('settings.appearance.depthLabel') }} <small v-if="scopes">{{ t('settings.appearance.deviceShort') }}</small></span>
        <div class="lp-depths" role="radiogroup" :aria-labelledby="`${id}-depth`">
          <label v-for="option in DEPTHS" :key="option" class="lp-theme lp-theme--depth pressable">
            <input v-model="depth" type="radio" :name="`${id}-depth`" :value="option" :disabled="theme === 'light'" :data-testid="`appearance-depth-${option}`">
            <svg viewBox="0 0 96 30" aria-hidden="true" class="lp-pic">
              <rect width="96" height="30" fill="#000" />
              <rect x="7" y="6" width="38" height="40" rx="5" :fill="option === 'pitch' ? '#1c1c1c' : '#000'" :stroke="option === 'pitch' ? 'none' : '#3a3a3a'" />
              <rect x="51" y="6" width="38" height="40" rx="5" :fill="option === 'pitch' ? '#1c1c1c' : '#000'" :stroke="option === 'pitch' ? 'none' : '#3a3a3a'" />
              <rect x="13" y="13" width="20" height="4" rx="2" fill="#8c8c8c" />
              <rect x="57" y="13" width="14" height="4" rx="2" class="lp-w__hi" />
            </svg>
            <span>{{ t(option === 'pitch' ? 'settings.appearance.depthPitch' : 'settings.appearance.depthBlack') }}</span>
          </label>
        </div>
      </div>
    </fieldset>

    <fieldset class="lp-set">
      <legend class="lp-legend">{{ t('settings.appearance.highlightLabel') }} <span class="lp-value" data-look-accent>{{ accentName }}</span> <small v-if="scopes">{{ t('settings.appearance.syncedShort') }}</small></legend>
      <div class="lp-dots">
        <label v-for="color in ACCENT_COLORS" :key="color" class="lp-dot pressable" :title="t(`settings.appearance.accents.${color}`)" :style="{ '--dot': SWATCH[color] }">
          <input v-model="accent" type="radio" :name="`${id}-accent`" :value="color" :aria-label="t(`settings.appearance.accents.${color}`)" :data-testid="`appearance-accent-${color}`">
          <span aria-hidden="true" />
        </label>
      </div>
    </fieldset>

    <fieldset class="lp-set">
      <legend class="lp-legend">{{ t('settings.appearance.fontScaleLabel') }} <small v-if="scopes">{{ t('settings.appearance.deviceShort') }}</small></legend>
      <div class="lp-scale">
        <label v-for="scale in UI_FONT_SCALES" :key="scale" class="lp-size pressable">
          <input v-model="fontScale" type="radio" :name="`${id}-scale`" :value="scale" :aria-label="scaleName(scale)" :data-testid="`appearance-font-${scale}`">
          <span aria-hidden="true" :style="{ fontSize: LETTER[scale] }">A</span>
        </label>
      </div>
    </fieldset>
  </div>
</template>

<style scoped>
.lp { display: grid; gap: 1.5rem; }
.lp-set { min-width: 0; }
.lp-legend { margin-bottom: 0.625rem; font-size: 0.875rem; font-weight: 600; color: var(--app-foreground); }
.lp small { margin-inline-start: 0.375rem; font-size: 0.8125rem; font-weight: 400; color: var(--app-muted-foreground); }
.lp-legend .lp-value + small::before { content: '· '; }
.lp-value { margin-inline-start: 0.375rem; font-weight: 400; color: var(--app-muted-foreground); }
.lp input { position: absolute; opacity: 0; pointer-events: none; }

.lp-themes { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 0.625rem; }
.lp-theme { position: relative; display: block; cursor: pointer; font-size: 0.8125rem; text-align: center; color: var(--app-muted-foreground); }
.lp-theme > span { display: block; margin-top: 0.4375rem; overflow-wrap: anywhere; }
.lp-pic {
  display: block;
  width: 100%;
  border-radius: 0.75rem;
  outline: 1px solid color-mix(in srgb, var(--app-foreground) 18%, transparent);
  outline-offset: -1px;
  transition: box-shadow var(--duration-fast);
}
.lp-theme:has(input:checked) { color: var(--app-foreground); font-weight: 600; }
.lp-theme:has(input:checked) .lp-pic { box-shadow: 0 0 0 2px var(--app-background), 0 0 0 4.5px var(--app-primary-ink); }
.lp-theme:has(input:focus-visible) .lp-pic { outline: 3px solid var(--app-ring); outline-offset: 6px; }
.lp-w__hi { fill: var(--app-primary); }
.lp-w--light .lp-w__bg { fill: #f1f0ec; } .lp-w--light .lp-w__card { fill: #fff; }
.lp-w--light .lp-w__ink { fill: #26262b; } .lp-w--light .lp-w__soft { fill: #a4a4ab; }
.lp-w--dark .lp-w__bg { fill: #000; } .lp-w--dark .lp-w__card { fill: #1c1c1c; }
.lp-w--dark .lp-w__ink { fill: #f5f5f5; } .lp-w--dark .lp-w__soft { fill: #6e6e6e; }

.lp-depth { margin-top: 1rem; transition: opacity var(--duration-fast); }
.lp-depth--off { opacity: 0.4; }
.lp-depth__label { display: block; margin-bottom: 0.5rem; font-size: 0.8125rem; color: var(--app-muted-foreground); }
.lp-depths { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 0.625rem; }

.lp { container-type: inline-size; }
.lp-dots { display: grid; grid-template-columns: repeat(11, minmax(0, 1fr)); max-width: 32rem; margin-inline-start: -0.375rem; }
@container (max-width: 25rem) { .lp-dots { grid-template-columns: repeat(6, minmax(0, 1fr)); } }
.lp-dot { display: grid; place-items: center; height: 2.75rem; cursor: pointer; position: relative; }
.lp-dot > span {
  width: 1.875rem;
  height: 1.875rem;
  border-radius: 50%;
  background: var(--dot);
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--app-foreground) 28%, transparent);
  transition: box-shadow var(--duration-fast), scale var(--duration-fast);
}
.lp-dot:has(input:checked) > span { scale: 0.86; box-shadow: 0 0 0 3px var(--app-background), 0 0 0 5.5px var(--app-foreground); }
.lp-dot:has(input:focus-visible) > span { box-shadow: 0 0 0 3px var(--app-background), 0 0 0 7px var(--app-ring); }

.lp-scale { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); padding: 0.25rem; border-radius: 0.875rem; background: var(--app-muted); }
.lp-size { position: relative; display: grid; place-items: center; min-height: 2.75rem; border-radius: 0.6875rem; cursor: pointer; font-weight: 600; color: var(--app-muted-foreground); }
.lp-size:has(input:checked) { background: var(--app-primary); color: var(--app-primary-foreground); }
.lp-size:has(input:focus-visible) { outline: 2px solid var(--app-ring); outline-offset: 2px; }
</style>
