<script setup lang="ts">
// A phone hub's heading. On a learner's phone the top bar gives its space to
// the workspace, so the page names itself; elsewhere in the phone layout the
// top bar already carries the title.
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import { useNavigationLayout } from '@/composables/useNavigationLayout'
import { usePhoneShell } from '@/composables/usePhoneLayout'
import { usePlatform } from '@/composables/usePlatform'

defineProps<{ title: string }>()

const route = useRoute()
const phone = usePhoneShell()
const { isMobilePlatform } = usePlatform()
const { activeRole, mobileTabs } = useNavigationLayout()
const titled = computed(() => !phone.value || (
  isMobilePlatform && activeRole.value === 'learner' &&
  mobileTabs.value.some((tab) => tab.path === route.path.replace(/\/$/, ''))
))
</script>

<template>
  <header class="flex min-h-11 flex-wrap items-center justify-between gap-x-3 gap-y-2">
    <h1 v-if="titled" class="font-serif text-2xl font-bold leading-tight tracking-tight text-foreground">{{ title }}</h1>
    <div class="ms-auto flex flex-wrap items-center justify-end gap-2 empty:hidden"><slot /></div>
  </header>
</template>
