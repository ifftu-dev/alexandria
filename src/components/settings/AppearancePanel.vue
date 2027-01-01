<script setup lang="ts">
// Settings → Personalization → Look: choices on one side, a small Home in the
// current look beside them. Every choice applies at once.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppSwitch, ChoiceRow } from '@/components/ui'
import AppPreview from '@/components/settings/AppPreview.vue'
import LocaleDropdown from '@/components/settings/LocaleDropdown.vue'
import LookPicker from '@/components/settings/LookPicker.vue'
import MotionSettings from '@/components/ui/MotionSettings.vue'
import { useTheme } from '@/composables/useTheme'
import { UI_DENSITIES, useAppearance, type UiDensity } from '@/composables/useAppearance'
import { useProfiles } from '@/composables/useProfiles'

const { t } = useI18n()
const { theme: storedTheme, setTheme } = useTheme()
const theme = computed({ get: () => storedTheme.value, set: setTheme })
const { density, fontScale, darkDepth, highContrast, reduceTransparency, resetAppearance } = useAppearance()
const { activeProfile } = useProfiles()
const firstName = computed(() => activeProfile.value?.display_name.trim().split(/\s+/)[0] ?? '')

const DENSITY_LABEL: Record<UiDensity, string> = {
  compact: 'settings.appearance.densityCompact',
  comfortable: 'settings.appearance.densityComfortable',
  spacious: 'settings.appearance.densitySpacious',
}
const densities = computed(() => UI_DENSITIES.map(value => ({ value, label: t(DENSITY_LABEL[value]) })))
</script>

<template>
  <div class="look" data-settings-group="appearance">
    <div class="look-preview" data-testid="appearance-preview">
      <AppPreview :name="firstName" />
    </div>

    <div class="look-controls">
      <LookPicker v-model:theme="theme" v-model:font-scale="fontScale" v-model:depth="darkDepth" scopes />
      <router-link to="/settings/workspaces" class="look-line look-link" data-testid="appearance-highlights">
        <span>{{ t('settings.appearance.highlightLabel') }}<small>{{ t('workspaces.settings.highlightPointer') }}</small></span>
        <svg class="size-4 shrink-0 text-muted-foreground rtl:rotate-180" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg>
      </router-link>
      <ChoiceRow v-model="density" :label="t('settings.appearance.densityLabel')" :options="densities" :note="t('settings.appearance.deviceShort')" test-id="appearance-density" />
      <div class="look-line" data-settings-group="language">
        <span>{{ t('common.language.label') }}</span>
        <LocaleDropdown />
      </div>

      <section class="look-sight" :aria-label="t('settings.appearance.sight')">
        <h4>{{ t('settings.appearance.sight') }} <small>{{ t('settings.appearance.deviceShort') }}</small></h4>
        <label class="look-line">
          <span>{{ t('settings.appearance.highContrast') }}<small>{{ t('settings.appearance.highContrastHint') }}</small></span>
          <AppSwitch v-model="highContrast" :label="t('settings.appearance.highContrast')" data-testid="appearance-high-contrast" />
        </label>
        <label class="look-line">
          <span>{{ t('settings.appearance.reduceTransparency') }}<small>{{ t('settings.appearance.reduceTransparencyHint') }}</small></span>
          <AppSwitch v-model="reduceTransparency" :label="t('settings.appearance.reduceTransparency')" data-testid="appearance-reduce-transparency" />
        </label>
        <MotionSettings />
      </section>
      <AppButton variant="ghost" size="sm" class="justify-self-start" data-testid="appearance-reset-btn" @click="resetAppearance">
        {{ t('settings.appearance.resetAppearance') }}
      </AppButton>
    </div>
  </div>
</template>

<style scoped>
.look { display: grid; gap: 2rem; }
.look-controls { display: grid; align-content: start; gap: 1.75rem; min-width: 0; }
.look-preview { min-width: 0; }
.look-line { display: flex; align-items: center; justify-content: space-between; gap: 1rem; font-size: 0.875rem; font-weight: 600; color: var(--app-foreground); }
label.look-line { cursor: pointer; }
.look-line small { display: block; margin-top: 0.125rem; font-size: 0.8125rem; font-weight: 400; line-height: 1.4; color: var(--app-muted-foreground); }
.look-line :deep(.locale-dd__menu) { inset-inline: auto 0; transform: none; }
.look-sight { display: grid; gap: 1.25rem; padding-top: 1.5rem; border-top: 1px solid var(--app-border); }
.look-sight h4 { font-size: 0.875rem; font-weight: 600; color: var(--app-foreground); }
.look-sight h4 small { margin-inline-start: 0.375rem; font-weight: 400; color: var(--app-muted-foreground); }
/* The preview keeps up beside the choices on a desktop. On a phone the page
   itself wears each choice, so a strip of the sample is enough, and it scrolls
   away with the page. */
@media (min-width: 1100px) {
  .look { grid-template-columns: minmax(0, 1fr) minmax(0, 23rem); }
  .look-preview { order: 2; position: sticky; top: 0.5rem; align-self: start; }
}
@media (max-width: 1099px) {
  .look { gap: 1.5rem; }
  .look-preview :deep(.ap) { width: 100%; box-shadow: none; }
  .look-preview :deep(:is(.ap-bar, .ap-hi, .ap-row)) { display: none; }
  .look-preview :deep(.ap-body) { padding: 0; }
}
</style>
