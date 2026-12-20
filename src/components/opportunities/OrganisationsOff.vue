<script setup lang="ts">
/**
 * Said wherever openings would be read while organisations are off: nothing
 * is read from Cloud until they are back on, and copies already kept stay.
 */
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { AppAlert, AppButton } from '@/components/ui'

const { t } = useI18n()
const router = useRouter()
</script>

<template>
  <AppAlert variant="info" data-testid="organisations-off">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <span class="min-w-56 flex-1">
        <span class="block font-medium">{{ t('opportunities.off.title') }}</span>
        <span class="block text-sm">{{ t('opportunities.off.body') }}</span>
      </span>
      <AppButton class="max-md:min-h-11" size="sm" variant="outline" @click="router.push('/settings/organisations')">{{ t('opportunities.off.settings') }}</AppButton>
    </div>
  </AppAlert>
</template>
