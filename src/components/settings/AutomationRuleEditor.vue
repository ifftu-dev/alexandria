<script setup lang="ts">
/**
 * Role-scoped When / If / Then automation rule editor with live dry-run preview
 * and Save / Cancel controls.
 */

import { computed, ref, watch } from 'vue'
import { AppAlert, AppBadge, AppButton, AppInput, AppSwitch, AppTextarea } from '@/components/ui'
import {
  previewAutomationRule,
  triggersForRole,
  validateAutomationRule,
  type AutomationAction,
  type AutomationActionKind,
  type AutomationCondition,
  type AutomationConditionKind,
  type AutomationEvent,
  type AutomationRule,
  type AutomationTriggerKind,
  type AutomationValidationError,
  type ExternalRecipientGroup,
} from '@/domain/automationRules'
import { usePluginAutomationI18n } from '@/domain/pluginAutomationMessages'
import type { AccountRole } from '@/types'

const props = defineProps<{
  initialRule: AutomationRule
  activeRoles: readonly AccountRole[]
  isEditing: boolean
}>()

const emit = defineEmits<{
  (e: 'save', rule: AutomationRule): void
  (e: 'cancel'): void
}>()

const { pt } = usePluginAutomationI18n()

const name = ref(props.initialRule.name)
const role = ref<AccountRole>(props.initialRule.role)
const enabled = ref(props.initialRule.enabled)
const trigger = ref<AutomationTriggerKind>(props.initialRule.trigger)
const conditions = ref<AutomationCondition[]>(
  props.initialRule.conditions.map((c) => ({ ...c })),
)
const actionKind = ref<AutomationActionKind>(props.initialRule.action.kind)

const reminderTitle = ref(
  props.initialRule.action.kind === 'local_private_reminder'
    ? props.initialRule.action.title
    : '',
)
const reminderNote = ref(
  props.initialRule.action.kind === 'local_private_reminder'
    ? props.initialRule.action.note
    : '',
)
const recipientGroup = ref<ExternalRecipientGroup>(
  props.initialRule.action.kind === 'draft_external_message'
    ? props.initialRule.action.recipientGroup
    : 'instructor',
)
const messageSubject = ref(
  props.initialRule.action.kind === 'draft_external_message'
    ? props.initialRule.action.subject
    : '',
)
const messageBody = ref(
  props.initialRule.action.kind === 'draft_external_message'
    ? props.initialRule.action.body
    : '',
)

const newConditionKind = ref<AutomationConditionKind>('hours_until_due_lte')
const validationErrors = ref<readonly AutomationValidationError[]>([])

// Live preview sample event inputs (no persistence side effects).
const sampleHoursUntilDue = ref(12)
const samplePendingCount = ref(3)
const sampleDaysInactive = ref(4)
const sampleQuietHoursActive = ref(false)
const sampleTopic = ref('')

const availableTriggers = computed(() => triggersForRole(role.value))

watch(role, (nextRole) => {
  const validTriggers = triggersForRole(nextRole)
  if (!validTriggers.some((t) => t.kind === trigger.value) && validTriggers[0]) {
    trigger.value = validTriggers[0].kind
  }
})

const currentAction = computed<AutomationAction>(() => {
  if (actionKind.value === 'local_private_reminder') {
    return {
      kind: 'local_private_reminder',
      title: reminderTitle.value,
      note: reminderNote.value,
    }
  }
  return {
    kind: 'draft_external_message',
    recipientGroup: recipientGroup.value,
    subject: messageSubject.value,
    body: messageBody.value,
  }
})

const draftRule = computed<AutomationRule>(() => ({
  id: props.initialRule.id,
  name: name.value,
  role: role.value,
  enabled: enabled.value,
  trigger: trigger.value,
  conditions: conditions.value,
  action: currentAction.value,
  updatedAt: props.initialRule.updatedAt,
}))

const sampleEvent = computed<AutomationEvent>(() => ({
  trigger: trigger.value,
  hoursUntilDue: sampleHoursUntilDue.value,
  pendingCount: samplePendingCount.value,
  daysInactive: sampleDaysInactive.value,
  quietHoursActive: sampleQuietHoursActive.value,
  topic: sampleTopic.value,
  occurredAt: new Date().toISOString(),
}))

const previewResult = computed(() =>
  previewAutomationRule(draftRule.value, sampleEvent.value, props.activeRoles),
)

const CONDITION_KINDS: readonly AutomationConditionKind[] = [
  'hours_until_due_lte',
  'pending_count_gte',
  'days_inactive_gte',
  'outside_quiet_hours',
  'topic_contains',
]

function addCondition() {
  switch (newConditionKind.value) {
    case 'hours_until_due_lte':
      conditions.value.push({ kind: 'hours_until_due_lte', thresholdHours: 24 })
      break
    case 'pending_count_gte':
      conditions.value.push({ kind: 'pending_count_gte', minCount: 2 })
      break
    case 'days_inactive_gte':
      conditions.value.push({ kind: 'days_inactive_gte', minDays: 3 })
      break
    case 'outside_quiet_hours':
      conditions.value.push({ kind: 'outside_quiet_hours', enabled: true })
      break
    case 'topic_contains':
      conditions.value.push({ kind: 'topic_contains', query: '' })
      break
  }
}

function removeCondition(index: number) {
  conditions.value.splice(index, 1)
}

function updateConditionValue(index: number, raw: string | boolean) {
  const current = conditions.value[index]
  if (!current) return
  switch (current.kind) {
    case 'hours_until_due_lte': {
      const n = Number(raw)
      if (Number.isFinite(n)) {
        conditions.value[index] = {
          kind: 'hours_until_due_lte',
          thresholdHours: Math.max(1, Math.min(720, Math.round(n))),
        }
      }
      break
    }
    case 'pending_count_gte': {
      const n = Number(raw)
      if (Number.isFinite(n)) {
        conditions.value[index] = {
          kind: 'pending_count_gte',
          minCount: Math.max(1, Math.min(500, Math.round(n))),
        }
      }
      break
    }
    case 'days_inactive_gte': {
      const n = Number(raw)
      if (Number.isFinite(n)) {
        conditions.value[index] = {
          kind: 'days_inactive_gte',
          minDays: Math.max(1, Math.min(365, Math.round(n))),
        }
      }
      break
    }
    case 'outside_quiet_hours':
      conditions.value[index] = { kind: 'outside_quiet_hours', enabled: Boolean(raw) }
      break
    case 'topic_contains':
      conditions.value[index] = { kind: 'topic_contains', query: String(raw) }
      break
  }
}

function formatValidationError(err: AutomationValidationError): string {
  switch (err.code) {
    case 'name_required':
      return pt('automation.validation.nameRequired')
    case 'role_not_held':
      return pt('automation.validation.roleNotHeld')
    case 'trigger_role_mismatch':
      return pt('automation.validation.triggerRoleMismatch')
    case 'reminder_title_required':
      return pt('automation.validation.reminderTitleRequired')
    case 'message_subject_required':
      return pt('automation.validation.messageSubjectRequired')
    case 'message_body_required':
      return pt('automation.validation.messageBodyRequired')
    case 'prohibited_action':
      return pt('automation.validation.prohibitedAction', { action: err.action })
  }
}

function onSave() {
  const check = validateAutomationRule(draftRule.value, props.activeRoles)
  if (!check.valid) {
    validationErrors.value = check.errors
    return
  }
  validationErrors.value = []
  emit('save', draftRule.value)
}
</script>

<template>
  <form
    class="rounded-2xl border border-border bg-card/60 p-4 sm:p-5 space-y-5"
    data-testid="automation-rule-editor"
    @submit.prevent="onSave"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="text-base font-semibold text-foreground">
        {{ isEditing ? pt('automation.editor.editTitle') : pt('automation.editor.createTitle') }}
      </h3>
      <AppBadge :variant="actionKind === 'local_private_reminder' ? 'success' : 'warning'">
        {{
          actionKind === 'local_private_reminder'
            ? pt('automation.badges.autoLocal')
            : pt('automation.badges.explicitReview')
        }}
      </AppBadge>
    </div>

    <AppAlert v-if="validationErrors.length > 0" variant="error" data-testid="editor-validation-errors">
      <ul class="list-disc ps-4 space-y-1 text-xs">
        <li v-for="(err, idx) in validationErrors" :key="idx">{{ formatValidationError(err) }}</li>
      </ul>
    </AppAlert>

    <!-- Name & Role -->
    <div class="grid gap-4 sm:grid-cols-2">
      <div class="space-y-1.5">
        <label for="automation-rule-name" class="text-xs font-medium text-foreground">
          {{ pt('automation.editor.nameLabel') }}
        </label>
        <AppInput
          id="automation-rule-name"
          v-model="name"
          :placeholder="pt('automation.editor.namePlaceholder')"
          data-testid="editor-name-input"
        />
      </div>

      <div class="space-y-1.5">
        <label for="automation-rule-role" class="text-xs font-medium text-foreground">
          {{ pt('automation.editor.roleLabel') }}
        </label>
        <select
          id="automation-rule-role"
          v-model="role"
          class="input w-full"
          data-testid="editor-role-select"
        >
          <option v-for="r in activeRoles" :key="r" :value="r">
            {{ pt(`automation.roles.${r}`) }}
          </option>
        </select>
      </div>
    </div>

    <!-- WHEN -->
    <div class="space-y-1.5">
      <label for="automation-rule-trigger" class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
        {{ pt('automation.editor.whenLabel') }}
      </label>
      <select
        id="automation-rule-trigger"
        v-model="trigger"
        class="input w-full"
        data-testid="editor-trigger-select"
      >
        <option v-for="spec in availableTriggers" :key="spec.kind" :value="spec.kind">
          {{ pt(spec.labelKey) }}
        </option>
      </select>
    </div>

    <!-- IF -->
    <div class="space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ pt('automation.editor.ifLabel') }}
        </span>
        <div class="flex flex-wrap items-center gap-2">
          <select
            v-model="newConditionKind"
            :aria-label="pt('automation.editor.ifLabel')"
            class="input text-xs"
            data-testid="editor-add-condition-select"
          >
            <option v-for="kind in CONDITION_KINDS" :key="kind" :value="kind">
              {{ pt(`automation.conditions.${kind}`) }}
            </option>
          </select>
          <AppButton size="sm" variant="outline" data-testid="editor-add-condition" @click="addCondition">
            {{ pt('automation.editor.addCondition') }}
          </AppButton>
        </div>
      </div>

      <p v-if="conditions.length === 0" class="text-xs text-muted-foreground">
        {{ pt('automation.editor.noConditions') }}
      </p>

      <ul v-else class="space-y-2">
        <li
          v-for="(cond, idx) in conditions"
          :key="`${cond.kind}-${idx}`"
          class="flex flex-col gap-2 rounded-xl border border-border bg-background/60 p-3 sm:flex-row sm:items-center sm:justify-between"
        >
          <span class="text-xs font-medium text-foreground">
            {{ pt(`automation.conditions.${cond.kind}`) }}
          </span>
          <div class="flex flex-wrap items-center gap-2">
            <input
              v-if="cond.kind === 'hours_until_due_lte'"
              type="number"
              min="1"
              max="720"
              :value="cond.thresholdHours"
              :aria-label="pt('automation.conditions.hours_until_due_lte')"
              class="input w-24 text-xs"
              @change="updateConditionValue(idx, ($event.target as HTMLInputElement).value)"
            >
            <input
              v-else-if="cond.kind === 'pending_count_gte'"
              type="number"
              min="1"
              max="500"
              :value="cond.minCount"
              :aria-label="pt('automation.conditions.pending_count_gte')"
              class="input w-24 text-xs"
              @change="updateConditionValue(idx, ($event.target as HTMLInputElement).value)"
            >
            <input
              v-else-if="cond.kind === 'days_inactive_gte'"
              type="number"
              min="1"
              max="365"
              :value="cond.minDays"
              :aria-label="pt('automation.conditions.days_inactive_gte')"
              class="input w-24 text-xs"
              @change="updateConditionValue(idx, ($event.target as HTMLInputElement).value)"
            >
            <AppSwitch
              v-else-if="cond.kind === 'outside_quiet_hours'"
              :model-value="cond.enabled"
              :label="pt('automation.conditions.outside_quiet_hours')"
              @update:model-value="(v: boolean) => updateConditionValue(idx, v)"
            />
            <input
              v-else
              type="text"
              :value="cond.query"
              :aria-label="pt('automation.conditions.topic_contains')"
              class="input w-40 text-xs"
              @input="updateConditionValue(idx, ($event.target as HTMLInputElement).value)"
            >
            <AppButton size="sm" variant="ghost" @click="removeCondition(idx)">
              {{ pt('automation.editor.removeCondition') }}
            </AppButton>
          </div>
        </li>
      </ul>
    </div>

    <!-- THEN -->
    <div class="space-y-3">
      <label for="automation-rule-action" class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
        {{ pt('automation.editor.thenLabel') }}
      </label>
      <select
        id="automation-rule-action"
        v-model="actionKind"
        class="input w-full"
        data-testid="editor-action-select"
      >
        <option value="local_private_reminder">{{ pt('automation.actions.local_private_reminder') }}</option>
        <option value="draft_external_message">{{ pt('automation.actions.draft_external_message') }}</option>
      </select>

      <div v-if="actionKind === 'local_private_reminder'" class="space-y-3">
        <div class="space-y-1.5">
          <label for="automation-reminder-title" class="text-xs font-medium text-foreground">
            {{ pt('automation.editor.reminderTitleLabel') }}
          </label>
          <AppInput
            id="automation-reminder-title"
            v-model="reminderTitle"
            :placeholder="pt('automation.editor.reminderTitlePlaceholder')"
            data-testid="editor-reminder-title"
          />
        </div>
        <div class="space-y-1.5">
          <label for="automation-reminder-note" class="text-xs font-medium text-foreground">
            {{ pt('automation.editor.reminderNoteLabel') }}
          </label>
          <AppTextarea
            id="automation-reminder-note"
            v-model="reminderNote"
            :placeholder="pt('automation.editor.reminderNotePlaceholder')"
            :rows="2"
            data-testid="editor-reminder-note"
          />
        </div>
      </div>

      <div v-else class="space-y-3">
        <div class="space-y-1.5">
          <label for="automation-recipient-group" class="text-xs font-medium text-foreground">
            {{ pt('automation.editor.recipientLabel') }}
          </label>
          <select
            id="automation-recipient-group"
            v-model="recipientGroup"
            class="input w-full"
            data-testid="editor-recipient-select"
          >
            <option value="instructor">{{ pt('automation.recipients.instructor') }}</option>
            <option value="learner">{{ pt('automation.recipients.learner') }}</option>
            <option value="family_member">{{ pt('automation.recipients.family_member') }}</option>
          </select>
        </div>
        <div class="space-y-1.5">
          <label for="automation-message-subject" class="text-xs font-medium text-foreground">
            {{ pt('automation.editor.messageSubjectLabel') }}
          </label>
          <AppInput
            id="automation-message-subject"
            v-model="messageSubject"
            :placeholder="pt('automation.editor.messageSubjectPlaceholder')"
            data-testid="editor-message-subject"
          />
        </div>
        <div class="space-y-1.5">
          <label for="automation-message-body" class="text-xs font-medium text-foreground">
            {{ pt('automation.editor.messageBodyLabel') }}
          </label>
          <AppTextarea
            id="automation-message-body"
            v-model="messageBody"
            :placeholder="pt('automation.editor.messageBodyPlaceholder')"
            :rows="3"
            data-testid="editor-message-body"
          />
        </div>
      </div>

      <p class="text-xs text-muted-foreground" data-testid="editor-prohibited-notice">
        {{ pt('automation.editor.prohibitedNotice') }}
      </p>
    </div>

    <!-- Live Preview -->
    <div class="rounded-xl border border-border bg-background/50 p-4 space-y-3" data-testid="editor-preview">
      <div>
        <h4 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ pt('automation.editor.previewHeading') }}
        </h4>
        <p class="mt-0.5 text-xs text-muted-foreground">
          {{ pt('automation.editor.previewDesc') }}
        </p>
      </div>

      <div class="grid gap-3 sm:grid-cols-3">
        <label class="space-y-1 text-xs text-muted-foreground">
          <span>{{ pt('automation.editor.previewHoursLabel') }}</span>
          <input
            v-model.number="sampleHoursUntilDue"
            type="number"
            min="0"
            max="720"
            class="input w-full text-xs"
            data-testid="preview-hours-input"
          >
        </label>
        <label class="space-y-1 text-xs text-muted-foreground">
          <span>{{ pt('automation.editor.previewPendingLabel') }}</span>
          <input
            v-model.number="samplePendingCount"
            type="number"
            min="0"
            max="500"
            class="input w-full text-xs"
            data-testid="preview-pending-input"
          >
        </label>
        <label class="space-y-1 text-xs text-muted-foreground">
          <span>{{ pt('automation.editor.previewInactiveLabel') }}</span>
          <input
            v-model.number="sampleDaysInactive"
            type="number"
            min="0"
            max="365"
            class="input w-full text-xs"
            data-testid="preview-inactive-input"
          >
        </label>
      </div>

      <div class="flex flex-wrap items-center justify-between gap-3">
        <label class="flex items-center gap-2 text-xs text-foreground">
          <AppSwitch
            :model-value="sampleQuietHoursActive"
            :label="pt('automation.editor.previewQuietHoursLabel')"
            @update:model-value="(v: boolean) => (sampleQuietHoursActive = v)"
          />
          <span>{{ pt('automation.editor.previewQuietHoursLabel') }}</span>
        </label>

        <input
          v-model="sampleTopic"
          type="text"
          :placeholder="pt('automation.editor.previewTopicLabel')"
          :aria-label="pt('automation.editor.previewTopicLabel')"
          class="input text-xs sm:w-52"
        >
      </div>

      <AppAlert
        v-if="previewResult.outcome === 'executed_local_reminder'"
        variant="success"
        data-testid="preview-outcome"
      >
        {{ pt('automation.editor.previewOutcomeLocal') }}
      </AppAlert>
      <AppAlert
        v-else-if="previewResult.outcome === 'queued_external_review'"
        variant="warning"
        data-testid="preview-outcome"
      >
        {{ pt('automation.editor.previewOutcomeReview') }}
      </AppAlert>
      <AppAlert
        v-else-if="previewResult.outcome === 'conditions_not_met'"
        variant="info"
        data-testid="preview-outcome"
      >
        {{ pt('automation.editor.previewOutcomeNotMet') }}
      </AppAlert>
      <AppAlert
        v-else-if="previewResult.outcome === 'blocked_prohibited_action' || previewResult.outcome === 'blocked_role_mismatch'"
        variant="error"
        data-testid="preview-outcome"
      >
        {{ pt('automation.editor.previewOutcomeBlocked', { reason: previewResult.outcome }) }}
      </AppAlert>
    </div>

    <!-- Save / Cancel -->
    <div class="flex flex-wrap items-center justify-end gap-2 border-t border-border/60 pt-3">
      <AppButton variant="outline" size="sm" data-testid="editor-cancel" @click="emit('cancel')">
        {{ pt('automation.editor.cancel') }}
      </AppButton>
      <AppButton type="submit" variant="primary" size="sm" data-testid="editor-save">
        {{ pt('automation.editor.save') }}
      </AppButton>
    </div>
  </form>
</template>
