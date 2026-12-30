<script setup lang="ts">
// The colour of the progress bar on course covers.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChoiceRow } from '@/components/ui'
import { COVER_PROGRESS_COLORS, useCoverProgressColor } from '@/composables/useDisplayChoices'

const { t } = useI18n()
const color = useCoverProgressColor()
const options = computed(() => COVER_PROGRESS_COLORS.map(value => ({ value, label: t(`settings.appearance.progressColors.${value}`) })))
</script>

<template>
  <ChoiceRow v-model="color" :label="t('settings.appearance.progressShort')" :options="options" :note="t('settings.appearance.syncedShort')" test-id="appearance-progress" class="max-w-md" />
</template>
