<script setup lang="ts">
// Where an opening, its link and the Opportunities pages lead on a profile
// that has none. Nothing is read from anywhere.
import { useRouter } from 'vue-router'
import { AppButton, EmptyState } from '@/components/ui'

const router = useRouter()
</script>

<template>
  <EmptyState illustration="search" :title="$t('opportunities.unavailable')" data-testid="openings-unavailable">
    <template #action>
      <AppButton class="max-md:min-h-11" @click="router.push({ name: 'home' })">{{ $t('common.notFound.goHome') }}</AppButton>
    </template>
  </EmptyState>
</template>
