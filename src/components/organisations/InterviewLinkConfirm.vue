<script setup lang="ts">
import { onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { ConfirmDialog } from '@/components/ui'
import { useInterviewLinkConfirm } from '@/deeplink/confirmInterviewLink'

// Asks before a link from outside the app contacts the server it names: an
// interview seat, or an opening on a Cloud other than the network's. Mounted
// while a profile is unlocked; locking the profile cancels an open question.
const { t } = useI18n()
const { host, kind, answer } = useInterviewLinkConfirm()

onUnmounted(() => answer(false))
</script>

<template>
  <ConfirmDialog
    :open="host !== null"
    :title="kind === 'opportunity' ? t('opportunities.link.title') : t('organisations.panelLink.title')"
    :confirm-label="kind === 'opportunity' ? t('opportunities.link.open') : t('organisations.panelLink.open')"
    @confirm="answer(true)"
    @cancel="answer(false)"
  >
    <i18n-t :keypath="kind === 'opportunity' ? 'opportunities.link.body' : 'organisations.panelLink.body'" tag="p" class="text-sm text-foreground leading-relaxed" :data-testid="kind === 'opportunity' ? 'opportunity-link-confirm' : 'panel-link-confirm'">
      <template #host><span class="font-mono text-xs bg-muted rounded px-1.5 py-0.5 break-all">{{ host }}</span></template>
    </i18n-t>
  </ConfirmDialog>
</template>
