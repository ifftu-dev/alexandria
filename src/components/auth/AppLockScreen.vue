<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { ProfileSummary } from '@/types'
import BlankLayout from '@/layouts/BlankLayout.vue'
import OnboardingShell from '@/components/onboarding/OnboardingShell.vue'
import WalletGrid from '@/components/profile/WalletGrid.vue'
import { sortForPicker } from '@/components/profile/profilePicker'
import BrandLockup from './BrandLockup.vue'
import WindowDragStrip from '@/components/layout/WindowDragStrip.vue'

/** What App.vue shows while a profile locks, and after cleanup failed. */
const props = defineProps<{ state: 'locking' | 'failed'; profiles?: readonly ProfileSummary[] }>()
const { locale } = useI18n()
const visible = computed(() => sortForPicker(props.profiles ?? [], locale.value))
defineEmits<{ retry: [] }>()
</script>

<template>
  <!-- The regular picker mounts only after cleanup. This read-only view has
       no router, shortcuts, biometrics, peer polling or profile IPC. -->
  <BlankLayout v-if="state === 'locking' && visible.length">
    <OnboardingShell quiet motto>
      <header class="ps-top"><BrandLockup /></header>
      <div class="ps-body">
        <h1 class="ps-title">{{ $t('onboarding.profileSelect.heading') }}</h1>
        <p role="status" class="ps-intro flex items-center justify-center gap-2">
          <span data-progress aria-hidden="true" class="size-4 rounded-full border-2 border-primary border-t-transparent animate-spin" />
          {{ $t('common.app.locking') }}
        </p>
        <WalletGrid :profiles="visible" locked />
      </div>
    </OnboardingShell>
  </BlankLayout>
  <div v-else class="flex items-center justify-center h-full bg-background safe-area-top" role="status" aria-live="polite">
    <WindowDragStrip />
    <div class="text-center max-w-sm p-6">
      <template v-if="state === 'failed'">
        <p class="text-sm text-muted-foreground">{{ $t('common.app.lockFailed') }}</p>
        <button type="button" class="mt-4 rounded-lg bg-primary px-4 py-2 text-primary-foreground" @click="$emit('retry')">
          {{ $t('common.actions.retry') }}
        </button>
      </template>
      <template v-else>
        <div data-progress aria-hidden="true" class="w-8 h-8 border-2 border-primary border-t-transparent rounded-full animate-spin mx-auto mb-3" />
        <p class="text-sm text-muted-foreground">{{ $t('common.app.locking') }}</p>
      </template>
    </div>
  </div>
</template>

<style scoped src="../profile/picker.css"></style>
