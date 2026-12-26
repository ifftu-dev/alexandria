<script setup lang="ts">
// Shown for any path no route matches. Retired routes are deleted rather than
// redirected, so a stale deep link from an earlier release lands here instead
// of being quietly rewritten to a page that may no longer mean the same thing.
import { useRouter } from 'vue-router'
import { AppButton, EmptyState } from '@/components/ui'

const router = useRouter()
</script>

<template>
  <EmptyState illustration="search" :title="$t('common.notFound.title')" :description="$t('common.notFound.body')">
    <template #action>
      <AppButton @click="router.push({ name: 'home' })">{{ $t('common.notFound.goHome') }}</AppButton>
    </template>
  </EmptyState>
</template>
