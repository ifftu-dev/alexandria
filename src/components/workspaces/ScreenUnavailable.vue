<script setup lang="ts">
// Stands in for a screen this person holds no right to, and says what it is.
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import WorkspaceIcon from '@/components/workspaces/WorkspaceIcon.vue'
import { useWorkspace } from '@/composables/useWorkspace'
import { WORKSPACES, type WorkspaceId } from '@/workspaces/registry'
import type { RouteRight } from '@/router/routeRights'

const props = defineProps<{ id: WorkspaceId; right: RouteRight }>()
const { t } = useI18n()
const { add, open } = useWorkspace()
const busy = ref(false)
const failed = ref(false)

async function accept() {
  busy.value = true
  failed.value = false
  try {
    await add(props.id)
    open(props.id)
  } catch {
    failed.value = true
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <section class="mx-auto flex max-w-md flex-col items-center gap-3 py-16 text-center" data-testid="screen-unavailable">
    <WorkspaceIcon :id="id" tile />
    <h1 class="text-lg font-semibold text-foreground">{{ t('workspaces.unavailable.title', { name: t(WORKSPACES[id].nameKey) }) }}</h1>
    <p class="text-sm text-muted-foreground">{{ t(`workspaces.unavailable.${right}`, { name: t(WORKSPACES[id].nameKey) }) }}</p>
    <p v-if="failed" role="alert" class="text-sm text-error">{{ t('workspaces.changeFailed') }}</p>
    <div class="mt-2 flex flex-wrap justify-center gap-2">
      <AppButton variant="ghost" class="phone:min-h-11" @click="$router.push('/home')">{{ t('nav.primary.home') }}</AppButton>
      <AppButton class="phone:min-h-11" :disabled="busy" @click="accept">{{ t('workspaces.addNamed', { name: t(WORKSPACES[id].nameKey) }) }}</AppButton>
    </div>
  </section>
</template>
