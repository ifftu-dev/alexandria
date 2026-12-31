<script setup lang="ts">
import { AppButton } from '@/components/ui'
import type { CouncilView } from '@/types'
defineProps<{ council: CouncilView; busy: boolean }>()
defineEmits<{ follow: [following: boolean] }>()
</script>
<template>
  <section class="rounded-xl bg-card p-4 shadow-sm">
    <h2 class="text-sm font-semibold">{{ $t(council.following ? 'governance.follow.on' : 'governance.follow.off') }}</h2>
    <p class="mt-1 text-xs text-muted-foreground">{{ $t(council.following ? 'governance.follow.onBody' : 'governance.follow.offBody') }}</p>
    <AppButton size="sm" :variant="council.following ? 'outline' : 'primary'" class="mt-3 w-full" :disabled="busy" @click="$emit('follow', !council.following)">{{ $t(council.following ? 'governance.follow.stop' : 'governance.follow.start') }}</AppButton>
  </section>
</template>
