<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { AppButton, AppBadge, AppSwitch } from '@/components/ui'
import MotionSettings from '@/components/ui/MotionSettings.vue'
import { useTheme } from '@/composables/useTheme'
import {
  ACCENT_COLORS,
  UI_DENSITIES,
  UI_FONT_SCALES,
  useAppearance,
  type AccentColor,
  type UiDensity,
  type UiFontScale,
} from '@/composables/useAppearance'

const { t } = useI18n()
const { theme, setTheme } = useTheme()
const {
  accent,
  density,
  fontScale,
  highContrast,
  reduceTransparency,
  resetAppearance,
} = useAppearance()

const THEME_OPTIONS: readonly ('light' | 'dark' | 'system')[] = ['light', 'dark', 'system']

const ACCENT_SWATCHES: Record<AccentColor, string> = {
  indigo: 'rgb(79, 70, 229)',
  emerald: 'rgb(5, 150, 105)',
  amber: 'rgb(217, 119, 6)',
  rose: 'rgb(225, 29, 72)',
  sky: 'rgb(2, 132, 199)',
  violet: 'rgb(124, 58, 237)',
}

function themeLabel(opt: 'light' | 'dark' | 'system'): string {
  if (opt === 'light') return t('settings.personalization.themeLight')
  if (opt === 'dark') return t('settings.personalization.themeDark')
  return t('settings.personalization.themeSystem')
}

function densityLabel(d: UiDensity): string {
  if (d === 'compact') return t('settings.appearance.densityCompact')
  if (d === 'spacious') return t('settings.appearance.densitySpacious')
  return t('settings.appearance.densityComfortable')
}

function fontScaleLabel(s: UiFontScale): string {
  if (s === 'sm') return t('settings.appearance.fontScaleSm')
  if (s === 'lg') return t('settings.appearance.fontScaleLg')
  if (s === 'xl') return t('settings.appearance.fontScaleXl')
  return t('settings.appearance.fontScaleMd')
}
</script>

<template>
  <div class="space-y-6" data-settings-group="appearance">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div>
        <h4 class="settings-group-title">{{ t('settings.appearance.title') }}</h4>
        <p class="text-xs text-muted-foreground">{{ t('settings.appearance.subtitle') }}</p>
      </div>
      <AppButton variant="ghost" size="xs" data-testid="appearance-reset-btn" @click="resetAppearance">
        {{ t('settings.appearance.resetAppearance') }}
      </AppButton>
    </div>

    <div class="grid gap-6 lg:grid-cols-2">
      <!-- Controls -->
      <div class="space-y-5 rounded-xl border border-border bg-card p-4">
        <!-- Theme -->
        <div class="space-y-2">
          <span class="block text-sm font-medium text-foreground">{{ t('settings.personalization.themeTitle') }}</span>
          <div class="grid grid-cols-3 gap-2">
            <button
              v-for="opt in THEME_OPTIONS"
              :key="opt"
              type="button"
              class="pressable selection-indicator rounded-lg border px-3 py-2 text-xs font-medium capitalize transition-colors"
              :class="theme === opt
                ? 'border-primary bg-primary/10 text-primary'
                : 'border-border bg-background text-muted-foreground hover:text-foreground'"
              :aria-pressed="theme === opt"
              :data-testid="`appearance-theme-${opt}`"
              @click="setTheme(opt)"
            >
              {{ themeLabel(opt) }}
            </button>
          </div>
        </div>

        <!-- Accent swatches -->
        <div class="space-y-2">
          <div class="flex items-center justify-between">
            <span class="text-sm font-medium text-foreground">{{ t('settings.appearance.accentLabel') }}</span>
            <span class="text-[11px] text-muted-foreground">{{ t('settings.appearance.accentHint') }}</span>
          </div>
          <div class="flex flex-wrap gap-2">
            <button
              v-for="c in ACCENT_COLORS"
              :key="c"
              type="button"
              class="pressable inline-flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors"
              :class="accent === c
                ? 'border-primary bg-primary/10 text-foreground'
                : 'border-border bg-background text-muted-foreground hover:text-foreground'"
              :aria-pressed="accent === c"
              :data-testid="`appearance-accent-${c}`"
              @click="accent = c"
            >
              <span class="h-3.5 w-3.5 rounded-full border border-black/15" :style="{ backgroundColor: ACCENT_SWATCHES[c] }" />
              <span>{{ t(`settings.appearance.accents.${c}`) }}</span>
            </button>
          </div>
        </div>

        <!-- Density -->
        <div class="space-y-2">
          <div class="flex items-center justify-between">
            <span class="text-sm font-medium text-foreground">{{ t('settings.appearance.densityLabel') }}</span>
            <span class="text-[11px] text-muted-foreground">{{ t('settings.appearance.densityHint') }}</span>
          </div>
          <div class="grid grid-cols-3 gap-2">
            <button
              v-for="d in UI_DENSITIES"
              :key="d"
              type="button"
              class="pressable rounded-lg border px-3 py-2 text-xs font-medium transition-colors"
              :class="density === d
                ? 'border-primary bg-primary/10 text-primary'
                : 'border-border bg-background text-muted-foreground hover:text-foreground'"
              :aria-pressed="density === d"
              :data-testid="`appearance-density-${d}`"
              @click="density = d"
            >
              {{ densityLabel(d) }}
            </button>
          </div>
        </div>

        <!-- Font scale -->
        <div class="space-y-2">
          <span class="block text-sm font-medium text-foreground">{{ t('settings.appearance.fontScaleLabel') }}</span>
          <div class="grid grid-cols-4 gap-2">
            <button
              v-for="s in UI_FONT_SCALES"
              :key="s"
              type="button"
              class="pressable rounded-lg border px-2.5 py-2 text-xs font-medium transition-colors"
              :class="fontScale === s
                ? 'border-primary bg-primary/10 text-primary'
                : 'border-border bg-background text-muted-foreground hover:text-foreground'"
              :aria-pressed="fontScale === s"
              :data-testid="`appearance-font-${s}`"
              @click="fontScale = s"
            >
              {{ fontScaleLabel(s) }}
            </button>
          </div>
        </div>

        <!-- Accessibility switches (immediate) -->
        <div class="space-y-3 border-t border-border/60 pt-3">
          <div class="flex items-start justify-between gap-4">
            <div class="min-w-0">
              <p class="text-sm font-medium text-foreground">{{ t('settings.appearance.highContrast') }}</p>
              <p class="text-xs text-muted-foreground">{{ t('settings.appearance.highContrastHint') }}</p>
            </div>
            <AppSwitch
              :model-value="highContrast"
              :label="t('settings.appearance.highContrast')"
              data-testid="appearance-high-contrast"
              @update:model-value="(v: boolean) => (highContrast = v)"
            />
          </div>

          <div class="flex items-start justify-between gap-4">
            <div class="min-w-0">
              <p class="text-sm font-medium text-foreground">{{ t('settings.appearance.reduceTransparency') }}</p>
              <p class="text-xs text-muted-foreground">{{ t('settings.appearance.reduceTransparencyHint') }}</p>
            </div>
            <AppSwitch
              :model-value="reduceTransparency"
              :label="t('settings.appearance.reduceTransparency')"
              data-testid="appearance-reduce-transparency"
              @update:model-value="(v: boolean) => (reduceTransparency = v)"
            />
          </div>
        </div>
      </div>

      <!-- Live Accessibility & Appearance Preview -->
      <div class="space-y-4">
        <div class="rounded-xl border border-border bg-card p-4 space-y-3" data-testid="appearance-preview">
          <div class="flex items-center justify-between gap-2">
            <div>
              <h5 class="text-sm font-semibold text-foreground">{{ t('settings.appearance.previewTitle') }}</h5>
              <p class="text-xs text-muted-foreground">{{ t('settings.appearance.previewSubtitle') }}</p>
            </div>
            <AppBadge variant="primary">{{ t('settings.appearance.previewBadge') }}</AppBadge>
          </div>

          <div class="rounded-lg border border-border bg-background p-4 space-y-3">
            <div class="flex items-center justify-between gap-2">
              <h6 class="text-base font-semibold text-foreground">{{ t('settings.appearance.previewSampleHeading') }}</h6>
              <span class="rounded-full bg-primary/15 px-2 py-0.5 text-xs font-medium text-primary">
                {{ t(`settings.appearance.accents.${accent}`) }}
              </span>
            </div>
            <p class="text-sm text-muted-foreground leading-relaxed">
              {{ t('settings.appearance.previewSampleBody') }}
            </p>
            <div class="flex flex-wrap items-center gap-2 pt-1">
              <AppButton size="sm">{{ t('settings.appearance.previewPrimaryBtn') }}</AppButton>
              <AppButton variant="outline" size="sm">{{ t('settings.appearance.previewSecondaryBtn') }}</AppButton>
            </div>
          </div>
        </div>

        <MotionSettings />
      </div>
    </div>
  </div>
</template>
