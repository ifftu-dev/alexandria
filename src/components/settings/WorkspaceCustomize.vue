<script setup lang="ts">
// One workspace's own page: its highlight, menu, phone tabs and start page.
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import AccentDots from '@/components/settings/AccentDots.vue'
import NavigationPersonalizationPanel from '@/components/settings/NavigationPersonalizationPanel.vue'
import { accentFor, setAccentFor } from '@/composables/useAppearance'
import type { WorkspaceId } from '@/workspaces/registry'

const props = defineProps<{ id: WorkspaceId }>()
const { t } = useI18n()
const failed = ref(false)
const accent = computed({
  get: () => accentFor(props.id),
  set: (color) => {
    failed.value = false
    setAccentFor(props.id, color).catch(() => { failed.value = true })
  },
})
</script>

<template>
  <div class="space-y-5">
    <section :aria-label="t('settings.appearance.highlightLabel')">
      <h4 class="mb-2 text-sm font-semibold text-foreground">
        {{ t('settings.appearance.highlightLabel') }}
        <span class="ms-1 font-normal text-muted-foreground">{{ t(`settings.appearance.accents.${accent}`) }} · {{ t('settings.appearance.syncedShort') }}</span>
      </h4>
      <AccentDots v-model="accent" />
      <p v-if="failed" role="alert" class="mt-2 text-sm text-error">{{ t('workspaces.changeFailed') }}</p>
    </section>
    <NavigationPersonalizationPanel :workspace="id" />
  </div>
</template>
