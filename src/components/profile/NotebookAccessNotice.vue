<script setup lang="ts">
import { useProfiles } from '@/composables/useProfiles'
const { activeProfile } = useProfiles()
</script>

<template>
  <p class="text-sm text-muted-foreground">
    {{ activeProfile?.management_mode === 'adult_managed' ? $t('profile.family.assistedAccess') : $t('profile.family.personalAccess') }}
  </p>
</template>
