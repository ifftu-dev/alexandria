<script setup lang="ts">
/**
 * Role-scoped When / If / Then automation settings panel (Track 15).
 *
 * Manages automation rules, live preview/editing (Save/Cancel), automatic
 * local private reminders, and the review-only external message queue with a
 * real manual review/copy/navigate path. Safe mode pauses all automation
 * execution including already-enabled rules.
 */

import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { AppAlert, AppBadge, AppButton, AppInput, AppSwitch, AppTextarea, EmptyState } from '@/components/ui'
import AutomationRuleEditor from '@/components/settings/AutomationRuleEditor.vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useAutomationRules } from '@/composables/useAutomationRules'
import {
  AUTOMATION_WEEKDAYS,
  createDraftRule,
  parseClockMinutes,
  type AutomationEvent,
  type AutomationRule,
  type ExternalMessageReviewItem,
  type ExternalRecipientGroup,
} from '@/domain/automationRules'

const { t } = useI18n()
const router = useRouter()
const { roles } = useAccountStatus()
const {
  rules,
  reminders,
  reviewQueue,
  safeMode,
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

// Real review-only inspector state for external message drafts (never auto-sent).
const reviewingId = ref<string | null>(null)
const reviewSubject = ref('')
const reviewBody = ref('')

function destinationForRecipient(recipient: ExternalRecipientGroup): string {
  switch (recipient) {
    case 'learner':
      return '/instructor/inbox'
    case 'family_member':
      return '/guardian'
    case 'instructor':
      return '/courses'
  }
}

function openDraftReview(draft: ExternalMessageReviewItem) {
  reviewingId.value = draft.id
  reviewSubject.value = draft.subject
  reviewBody.value = draft.body
}

function closeDraftReview() {
  reviewingId.value = null
}

async function copyReviewedDraft(draft: ExternalMessageReviewItem) {
  errorMessage.value = null
  const subject = reviewingId.value === draft.id ? reviewSubject.value : draft.subject
  const body = reviewingId.value === draft.id ? reviewBody.value : draft.body
  const payload = `${subject}\n\n${body}`
  try {
    await navigator.clipboard.writeText(payload)
    statusMessage.value = t('plugins.automation.reviewQueue.copiedStatus')
  } catch {
    errorMessage.value = t('plugins.automation.reviewQueue.copyFailedStatus')
  }
}

function openDraftDestination(draft: ExternalMessageReviewItem) {
  void router.push(destinationForRecipient(draft.recipientGroup))
}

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
  statusMessage.value = t('plugins.automation.cancelledStatus')
}

async function handleSave(rule: AutomationRule) {
  errorMessage.value = null
  try {
    await saveRule(rule)
    editingDraft.value = null
    isEditingExisting.value = false
    statusMessage.value = t('plugins.automation.savedStatus')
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
    statusMessage.value = t('plugins.automation.deletedStatus')
  } catch (e) {
    errorMessage.value = String(e)
  }
}

function formatScheduleSummary(rule: AutomationRule): string | null {
  if (rule.trigger !== 'scheduled_local_time' || !rule.schedule) return null
  const days = rule.schedule.days
    .map((d) => t(`plugins.automation.weekdays.${d}`))
    .join(', ')
  return t('plugins.automation.scheduleSummary', { days, time: rule.schedule.time })
}

function testDateForRule(rule: AutomationRule): Date {
  if (rule.trigger !== 'scheduled_local_time' || !rule.schedule) return new Date()
  const base = new Date(2026, 11, 14, 19, 0, 0, 0) // Mon 2026-12-14 local
  const firstDay = rule.schedule.days[0]
  const offset = firstDay ? AUTOMATION_WEEKDAYS.indexOf(firstDay) : 0
  base.setDate(base.getDate() + Math.max(0, offset))
  const parsed = parseClockMinutes(rule.schedule.time)
  if (parsed !== null) {
    base.setHours(Math.floor(parsed / 60), parsed % 60, 0, 0)
  }
  return base
}

async function handleRunTest(rule: AutomationRule) {
  errorMessage.value = null
  const testNow = testDateForRule(rule)
  const testEvent: AutomationEvent = {
    trigger: rule.trigger,
    dueRevisionCards: 2,
    pendingCount: 3,
    upcomingFamilyEvents: 2,
    quietHoursActive: false,
    topic: '',
    occurredAt: testNow.toISOString(),
  }
  try {
    const result = await executeRule(rule, testEvent, { now: testNow })
    if (result.outcome === 'executed_local_reminder') {
      statusMessage.value = t('plugins.automation.ranReminderStatus')
    } else if (result.outcome === 'queued_external_review') {
      statusMessage.value = t('plugins.automation.ranReviewStatus')
    } else if (result.outcome === 'blocked_safe_mode') {
      statusMessage.value = t('plugins.automation.ranSafeModeStatus')
    } else if (result.outcome === 'skipped_duplicate') {
      statusMessage.value = t('plugins.automation.ranDuplicateStatus')
    } else if (
      result.outcome === 'blocked_prohibited_action' ||
      result.outcome === 'blocked_role_mismatch'
    ) {
      statusMessage.value = t('plugins.automation.ranBlockedStatus', { reason: result.outcome })
    } else {
      statusMessage.value = t('plugins.automation.ranNoMatchStatus')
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
          {{ t('plugins.automation.heading') }}
        </h2>
        <p class="text-sm text-muted-foreground">
          {{ t('plugins.automation.intro') }}
        </p>
      </div>
      <AppButton
        v-if="!editingDraft"
        size="sm"
        variant="primary"
        data-testid="automation-new-rule"
        @click="startCreate"
      >
        {{ t('plugins.automation.newRule') }}
      </AppButton>
    </header>

    <AppAlert v-if="safeMode" variant="warning" data-testid="automation-safe-mode-banner">
      {{ t('plugins.automation.safeModePausedBanner') }}
    </AppAlert>

    <AppAlert variant="info" data-testid="automation-policy-banner">
      <p class="font-medium">{{ t('plugins.automation.policyBannerTitle') }}</p>
      <p class="mt-1 text-xs">{{ t('plugins.automation.policyBannerBody') }}</p>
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
      :safe-mode="safeMode"
      @save="handleSave"
      @cancel="cancelEdit"
    />

    <!-- Rules list -->
    <div v-else>
      <EmptyState
        v-if="rules.length === 0"
        :title="t('plugins.automation.emptyTitle')"
        :description="t('plugins.automation.emptyDesc')"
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
                <AppBadge variant="secondary">{{ t(`plugins.automation.roles.${rule.role}`) }}</AppBadge>
                <AppBadge :variant="rule.action.kind === 'local_private_reminder' ? 'success' : 'warning'">
                  {{
                    rule.action.kind === 'local_private_reminder'
                      ? t('plugins.automation.badges.autoLocal')
                      : t('plugins.automation.badges.explicitReview')
                  }}
                </AppBadge>
                <AppBadge v-if="!rule.enabled || safeMode" variant="warning">
                  {{ t('plugins.automation.badges.disabled') }}
                </AppBadge>
              </div>
              <p class="text-xs text-muted-foreground">
                {{ t(`plugins.automation.triggers.${rule.trigger}`) }}
              </p>
              <p v-if="formatScheduleSummary(rule)" class="text-xs text-muted-foreground" data-testid="rule-schedule-summary">
                {{ formatScheduleSummary(rule) }}
              </p>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <AppSwitch
                :model-value="rule.enabled"
                :label="`${t('plugins.automation.enabledLabel')}: ${rule.name}`"
                @update:model-value="(v: boolean) => handleToggleEnabled(rule.id, v)"
              />
              <AppButton
                size="sm"
                variant="outline"
                :disabled="!rule.enabled || safeMode"
                :data-testid="`rule-run-${rule.id}`"
                @click="handleRunTest(rule)"
              >
                {{ t('plugins.automation.runNow') }}
              </AppButton>
              <AppButton size="sm" variant="ghost" @click="startEdit(rule)">
                {{ t('plugins.automation.editRule') }}
              </AppButton>
              <AppButton size="sm" variant="danger" @click="handleDelete(rule.id)">
                {{ t('plugins.automation.deleteRule') }}
              </AppButton>
            </div>
          </div>
        </li>
      </ul>
    </div>

    <!-- Local private reminders (automatic) -->
    <section class="space-y-3 border-t border-border pt-5" aria-labelledby="automation-reminders-heading">
      <h3 id="automation-reminders-heading" class="text-sm font-semibold text-foreground">
        {{ t('plugins.automation.reminders.heading') }}
      </h3>
      <p v-if="reminders.length === 0" class="text-xs text-muted-foreground">
        {{ t('plugins.automation.reminders.empty') }}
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
                {{ t('plugins.automation.reminders.completedBadge') }}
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
              {{ t('plugins.automation.reminders.complete') }}
            </AppButton>
            <AppButton size="sm" variant="ghost" @click="handleReminderAction(() => dismissReminder(item.id))">
              {{ t('plugins.automation.reminders.dismiss') }}
            </AppButton>
          </div>
        </li>
      </ul>
    </section>

    <!-- External message review queue (always review-only, never auto-sent) -->
    <section class="space-y-3 border-t border-border pt-5" aria-labelledby="automation-review-queue-heading">
      <div>
        <h3 id="automation-review-queue-heading" class="text-sm font-semibold text-foreground">
          {{ t('plugins.automation.reviewQueue.heading') }}
        </h3>
        <p class="mt-0.5 text-xs text-muted-foreground">
          {{ t('plugins.automation.reviewQueue.intro') }}
        </p>
      </div>
      <p v-if="reviewQueue.length === 0" class="text-xs text-muted-foreground">
        {{ t('plugins.automation.reviewQueue.empty') }}
      </p>
      <ul v-else class="space-y-3" data-testid="automation-review-queue-list">
        <li
          v-for="draft in reviewQueue"
          :key="draft.id"
          class="rounded-xl border border-border bg-card/40 p-4 space-y-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-2">
              <p class="text-sm font-semibold text-foreground">{{ draft.subject }}</p>
              <AppBadge :variant="draft.status === 'pending_review' ? 'warning' : 'success'">
                {{
                  draft.status === 'pending_review'
                    ? t('plugins.automation.reviewQueue.pendingBadge')
                    : t('plugins.automation.reviewQueue.approvedBadge')
                }}
              </AppBadge>
            </div>
            <span class="text-xs text-muted-foreground">
              {{ t('plugins.automation.reviewQueue.recipientLine', { recipient: t(`plugins.automation.recipients.${draft.recipientGroup}`) }) }}
            </span>
          </div>

          <p v-if="reviewingId !== draft.id" class="text-xs text-muted-foreground whitespace-pre-wrap">
            {{ draft.body }}
          </p>

          <!-- Real manual review workspace (review-only, copy & navigate, never auto-send) -->
          <div
            v-else
            class="rounded-lg border border-border bg-background/60 p-3 space-y-3"
            :data-testid="`review-workspace-${draft.id}`"
          >
            <p class="text-xs text-muted-foreground">
              {{ t('plugins.automation.reviewQueue.reviewOnlyNotice') }}
            </p>
            <AppInput
              v-model="reviewSubject"
              :aria-label="t('plugins.automation.editor.messageSubjectLabel')"
              :data-testid="`review-subject-${draft.id}`"
            />
            <AppTextarea
              v-model="reviewBody"
              :rows="3"
              :aria-label="t('plugins.automation.editor.messageBodyLabel')"
              :data-testid="`review-body-${draft.id}`"
            />
            <div class="flex flex-wrap items-center gap-2">
              <AppButton
                size="sm"
                variant="outline"
                :data-testid="`review-copy-${draft.id}`"
                @click="copyReviewedDraft(draft)"
              >
                {{ t('plugins.automation.reviewQueue.copyDraft') }}
              </AppButton>
              <AppButton
                size="sm"
                variant="ghost"
                :data-testid="`review-open-${draft.id}`"
                @click="openDraftDestination(draft)"
              >
                {{ t('plugins.automation.reviewQueue.openSurface') }}
              </AppButton>
              <AppButton size="sm" variant="ghost" @click="closeDraftReview">
                {{ t('plugins.automation.reviewQueue.closeReview') }}
              </AppButton>
            </div>
          </div>

          <div class="flex flex-wrap items-center justify-end gap-2 pt-1">
            <AppButton
              v-if="reviewingId !== draft.id"
              size="sm"
              variant="outline"
              :data-testid="`review-inspect-${draft.id}`"
              @click="openDraftReview(draft)"
            >
              {{ t('plugins.automation.reviewQueue.reviewAction') }}
            </AppButton>
            <AppButton
              v-if="draft.status === 'pending_review'"
              size="sm"
              variant="primary"
              :data-testid="`review-approve-${draft.id}`"
              @click="handleReminderAction(() => approveReviewItem(draft.id))"
            >
              {{ t('plugins.automation.reviewQueue.approve') }}
            </AppButton>
            <AppButton
              size="sm"
              variant="ghost"
              :data-testid="`review-discard-${draft.id}`"
              @click="handleReminderAction(() => dismissReviewItem(draft.id))"
            >
              {{ t('plugins.automation.reviewQueue.discard') }}
            </AppButton>
          </div>
        </li>
      </ul>
    </section>
  </section>
</template>
