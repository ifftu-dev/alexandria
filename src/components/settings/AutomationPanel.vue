<script setup lang="ts">
/**
 * Role-scoped When / If / Then automation settings panel (Track 15).
 *
 * Manages automation rules, live preview/editing (Save/Cancel), automatic
 * local private reminders, and the explicit-review queue for external message
 * drafts. Prohibited actions (permission grants, grade publication, child
 * approvals) are enforced in domain validation and execution.
 */

import { ref } from 'vue'
import { AppAlert, AppBadge, AppButton, AppSwitch, EmptyState } from '@/components/ui'
import AutomationRuleEditor from '@/components/settings/AutomationRuleEditor.vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useAutomationRules } from '@/composables/useAutomationRules'
import {
  createDraftRule,
  type AutomationEvent,
  type AutomationRule,
} from '@/domain/automationRules'
import { usePluginAutomationI18n } from '@/domain/pluginAutomationMessages'

const { pt } = usePluginAutomationI18n()
const { roles } = useAccountStatus()
const {
  rules,
  reminders,
  reviewQueue,
  saveRule,
  setRuleEnabled,
  deleteRule,
  executeRule,
  completeReminder,
  dismissReminder,
  approveReviewItem,
  dismissReviewItem,
} = useAutomationRules()

const editingDraft = ref<AutomationRule | null>(null)
const isEditingExisting = ref(false)
const statusMessage = ref('')
const errorMessage = ref<string | null>(null)

function startCreate() {
  errorMessage.value = null
  statusMessage.value = ''
  const defaultRole = roles.value[0] ?? 'learner'
  editingDraft.value = createDraftRule(defaultRole)
  isEditingExisting.value = false
}

function startEdit(rule: AutomationRule) {
  errorMessage.value = null
  statusMessage.value = ''
  editingDraft.value = {
    ...rule,
    conditions: rule.conditions.map((c) => ({ ...c })),
    action: { ...rule.action },
  }
  isEditingExisting.value = true
}

function cancelEdit() {
  editingDraft.value = null
  isEditingExisting.value = false
  statusMessage.value = pt('automation.cancelledStatus')
}

async function handleSave(rule: AutomationRule) {
  errorMessage.value = null
  try {
    await saveRule(rule)
    editingDraft.value = null
    isEditingExisting.value = false
    statusMessage.value = pt('automation.savedStatus')
  } catch (e) {
    errorMessage.value = String(e)
  }
}

async function handleToggleEnabled(ruleId: string, enabled: boolean) {
  errorMessage.value = null
  try {
    await setRuleEnabled(ruleId, enabled)
  } catch (e) {
    errorMessage.value = String(e)
  }
}

async function handleDelete(ruleId: string) {
  errorMessage.value = null
  try {
    await deleteRule(ruleId)
    statusMessage.value = pt('automation.deletedStatus')
  } catch (e) {
    errorMessage.value = String(e)
  }
}

async function handleRunTest(rule: AutomationRule) {
  errorMessage.value = null
  const testEvent: AutomationEvent = {
    trigger: rule.trigger,
    hoursUntilDue: 6,
    pendingCount: 3,
    daysInactive: 5,
    quietHoursActive: false,
    topic: '',
    occurredAt: new Date().toISOString(),
  }
  try {
    const result = await executeRule(rule, testEvent)
    if (result.outcome === 'executed_local_reminder') {
      statusMessage.value = pt('automation.ranReminderStatus')
    } else if (result.outcome === 'queued_external_review') {
      statusMessage.value = pt('automation.ranReviewStatus')
    } else if (
      result.outcome === 'blocked_prohibited_action' ||
      result.outcome === 'blocked_role_mismatch'
    ) {
      statusMessage.value = pt('automation.ranBlockedStatus', { reason: result.outcome })
    } else {
      statusMessage.value = pt('automation.ranNoMatchStatus')
    }
  } catch (e) {
    errorMessage.value = String(e)
  }
}

async function handleReminderAction(action: () => Promise<void>) {
  errorMessage.value = null
  try {
    await action()
  } catch (e) {
    errorMessage.value = String(e)
  }
}
</script>

<template>
  <section class="space-y-6" aria-labelledby="automation-panel-heading">
    <header class="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
      <div class="space-y-1">
        <h2 id="automation-panel-heading" class="text-base font-semibold text-foreground">
          {{ pt('automation.heading') }}
        </h2>
        <p class="text-sm text-muted-foreground">
          {{ pt('automation.intro') }}
        </p>
      </div>
      <AppButton
        v-if="!editingDraft"
        size="sm"
        variant="primary"
        data-testid="automation-new-rule"
        @click="startCreate"
      >
        {{ pt('automation.newRule') }}
      </AppButton>
    </header>

    <AppAlert variant="info" data-testid="automation-policy-banner">
      <p class="font-medium">{{ pt('automation.policyBannerTitle') }}</p>
      <p class="mt-1 text-xs">{{ pt('automation.policyBannerBody') }}</p>
    </AppAlert>

    <AppAlert v-if="errorMessage" variant="error">{{ errorMessage }}</AppAlert>

    <p
      v-if="statusMessage"
      class="text-xs text-success"
      role="status"
      aria-live="polite"
      data-testid="automation-status"
    >
      {{ statusMessage }}
    </p>

    <AutomationRuleEditor
      v-if="editingDraft"
      :initial-rule="editingDraft"
      :active-roles="roles"
      :is-editing="isEditingExisting"
      @save="handleSave"
      @cancel="cancelEdit"
    />

    <!-- Rules list -->
    <div v-else>
      <EmptyState
        v-if="rules.length === 0"
        :title="pt('automation.emptyTitle')"
        :description="pt('automation.emptyDesc')"
      />

      <ul v-else class="space-y-3" data-testid="automation-rules-list">
        <li
          v-for="rule in rules"
          :key="rule.id"
          class="rounded-2xl border border-border bg-card/50 p-4 space-y-3"
          :data-testid="`automation-rule-${rule.id}`"
        >
          <div class="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
            <div class="min-w-0 flex-1 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <h3 class="text-sm font-semibold text-foreground">{{ rule.name }}</h3>
                <AppBadge variant="secondary">{{ pt(`automation.roles.${rule.role}`) }}</AppBadge>
                <AppBadge :variant="rule.action.kind === 'local_private_reminder' ? 'success' : 'warning'">
                  {{
                    rule.action.kind === 'local_private_reminder'
                      ? pt('automation.badges.autoLocal')
                      : pt('automation.badges.explicitReview')
                  }}
                </AppBadge>
                <AppBadge v-if="!rule.enabled" variant="warning">
                  {{ pt('automation.badges.disabled') }}
                </AppBadge>
              </div>
              <p class="text-xs text-muted-foreground">
                {{ pt(`automation.triggers.${rule.trigger}`) }}
              </p>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <AppSwitch
                :model-value="rule.enabled"
                :label="`${pt('automation.enabledLabel')}: ${rule.name}`"
                @update:model-value="(v: boolean) => handleToggleEnabled(rule.id, v)"
              />
              <AppButton
                size="sm"
                variant="outline"
                :disabled="!rule.enabled"
                :data-testid="`rule-run-${rule.id}`"
                @click="handleRunTest(rule)"
              >
                {{ pt('automation.runNow') }}
              </AppButton>
              <AppButton size="sm" variant="ghost" @click="startEdit(rule)">
                {{ pt('automation.editRule') }}
              </AppButton>
              <AppButton size="sm" variant="danger" @click="handleDelete(rule.id)">
                {{ pt('automation.deleteRule') }}
              </AppButton>
            </div>
          </div>
        </li>
      </ul>
    </div>

    <!-- Local private reminders (automatic) -->
    <section class="space-y-3 border-t border-border pt-5" aria-labelledby="automation-reminders-heading">
      <h3 id="automation-reminders-heading" class="text-sm font-semibold text-foreground">
        {{ pt('automation.reminders.heading') }}
      </h3>
      <p v-if="reminders.length === 0" class="text-xs text-muted-foreground">
        {{ pt('automation.reminders.empty') }}
      </p>
      <ul v-else class="space-y-2" data-testid="automation-reminders-list">
        <li
          v-for="item in reminders"
          :key="item.id"
          class="flex flex-col gap-2 rounded-xl border border-border bg-card/40 p-3 sm:flex-row sm:items-center sm:justify-between"
        >
          <div class="min-w-0 space-y-0.5">
            <div class="flex flex-wrap items-center gap-2">
              <p class="text-sm font-medium text-foreground" :class="{ 'line-through opacity-60': item.completed }">
                {{ item.title }}
              </p>
              <AppBadge v-if="item.completed" variant="success">
                {{ pt('automation.reminders.completedBadge') }}
              </AppBadge>
            </div>
            <p v-if="item.note" class="text-xs text-muted-foreground">{{ item.note }}</p>
          </div>
          <div class="flex items-center gap-2">
            <AppButton
              v-if="!item.completed"
              size="sm"
              variant="outline"
              @click="handleReminderAction(() => completeReminder(item.id))"
            >
              {{ pt('automation.reminders.complete') }}
            </AppButton>
            <AppButton size="sm" variant="ghost" @click="handleReminderAction(() => dismissReminder(item.id))">
              {{ pt('automation.reminders.dismiss') }}
            </AppButton>
          </div>
        </li>
      </ul>
    </section>

    <!-- External message review queue (always explicit review) -->
    <section class="space-y-3 border-t border-border pt-5" aria-labelledby="automation-review-queue-heading">
      <div>
        <h3 id="automation-review-queue-heading" class="text-sm font-semibold text-foreground">
          {{ pt('automation.reviewQueue.heading') }}
        </h3>
        <p class="mt-0.5 text-xs text-muted-foreground">
          {{ pt('automation.reviewQueue.intro') }}
        </p>
      </div>
      <p v-if="reviewQueue.length === 0" class="text-xs text-muted-foreground">
        {{ pt('automation.reviewQueue.empty') }}
      </p>
      <ul v-else class="space-y-3" data-testid="automation-review-queue-list">
        <li
          v-for="draft in reviewQueue"
          :key="draft.id"
          class="rounded-xl border border-border bg-card/40 p-4 space-y-2"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-2">
              <p class="text-sm font-semibold text-foreground">{{ draft.subject }}</p>
              <AppBadge :variant="draft.status === 'pending_review' ? 'warning' : 'success'">
                {{
                  draft.status === 'pending_review'
                    ? pt('automation.reviewQueue.pendingBadge')
                    : pt('automation.reviewQueue.approvedBadge')
                }}
              </AppBadge>
            </div>
            <span class="text-xs text-muted-foreground">
              {{ pt('automation.reviewQueue.recipientLine', { recipient: pt(`automation.recipients.${draft.recipientGroup}`) }) }}
            </span>
          </div>
          <p class="text-xs text-muted-foreground whitespace-pre-wrap">{{ draft.body }}</p>
          <div class="flex flex-wrap items-center justify-end gap-2 pt-1">
            <AppButton
              v-if="draft.status === 'pending_review'"
              size="sm"
              variant="primary"
              :data-testid="`review-approve-${draft.id}`"
              @click="handleReminderAction(() => approveReviewItem(draft.id))"
            >
              {{ pt('automation.reviewQueue.approve') }}
            </AppButton>
            <AppButton
              size="sm"
              variant="ghost"
              :data-testid="`review-discard-${draft.id}`"
              @click="handleReminderAction(() => dismissReviewItem(draft.id))"
            >
              {{ pt('automation.reviewQueue.discard') }}
            </AppButton>
          </div>
        </li>
      </ul>
    </section>
  </section>
</template>
