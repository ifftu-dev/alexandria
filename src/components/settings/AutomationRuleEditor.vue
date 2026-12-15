<script setup lang="ts">
/**
 * Role-scoped When / If / Then automation rule editor with user-selectable
 * local days/time schedule, real conditions, live dry-run preview, and
 * Save / Cancel controls.
 */

import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppAlert, AppBadge, AppButton, AppInput, AppSwitch, AppTextarea } from '@/components/ui'
import {
  AUTOMATION_WEEKDAYS,
  parseClockMinutes,
  previewAutomationRule,
  triggersForRole,
  validateAutomationRule,
  WEEKDAY_SCHEDULE_PRESET,
  type AutomationAction,
  type AutomationActionKind,
  type AutomationCondition,
  type AutomationConditionKind,
  type AutomationEvent,
  type AutomationRule,
  type AutomationTriggerKind,
  type AutomationValidationError,
  type AutomationWeekday,
  type ExternalRecipientGroup,
} from '@/domain/automationRules'
import type { AccountRole } from '@/types'

const props = defineProps<{
  initialRule: AutomationRule
  activeRoles: readonly AccountRole[]
  isEditing: boolean
  safeMode?: boolean
}>()

const emit = defineEmits<{
  (e: 'save', rule: AutomationRule): void
  (e: 'cancel'): void
}>()

const { t } = useI18n()

const name = ref(props.initialRule.name)
const role = ref<AccountRole>(props.initialRule.role)
const enabled = ref(props.initialRule.enabled)
const trigger = ref<AutomationTriggerKind>(props.initialRule.trigger)
const scheduleDays = ref<AutomationWeekday[]>(
  props.initialRule.schedule?.days.length
    ? [...props.initialRule.schedule.days]
    : [...WEEKDAY_SCHEDULE_PRESET],
)
const scheduleTime = ref(props.initialRule.schedule?.time ?? '19:00')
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

const newConditionKind = ref<AutomationConditionKind>('due_revision_cards_gte')
const validationErrors = ref<readonly AutomationValidationError[]>([])

// Live preview sample event inputs matching real trigger payloads (zero side effects).
const sampleDueRevisionCards = ref(3)
const samplePendingCount = ref(3)
const sampleUpcomingFamilyEvents = ref(2)
const sampleQuietHoursActive = ref(false)
const sampleTopic = ref('')

const availableTriggers = computed(() => triggersForRole(role.value))

watch(role, (nextRole) => {
  const validTriggers = triggersForRole(nextRole)
  if (!validTriggers.some((spec) => spec.kind === trigger.value) && validTriggers[0]) {
    trigger.value = validTriggers[0].kind
  }
})

function toggleWeekday(day: AutomationWeekday) {
  if (scheduleDays.value.includes(day)) {
    scheduleDays.value = scheduleDays.value.filter((d) => d !== day)
  } else {
    scheduleDays.value = AUTOMATION_WEEKDAYS.filter(
      (d) => d === day || scheduleDays.value.includes(d),
    )
  }
}

function applyWeekdaysPreset() {
  scheduleDays.value = [...WEEKDAY_SCHEDULE_PRESET]
}

function applyEveryDayPreset() {
  scheduleDays.value = [...AUTOMATION_WEEKDAYS]
}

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
  ...(trigger.value === 'scheduled_local_time'
    ? { schedule: { days: [...scheduleDays.value], time: scheduleTime.value } }
    : {}),
  conditions: conditions.value,
  action: currentAction.value,
  updatedAt: props.initialRule.updatedAt,
}))

/** Build a deterministic local Date matching the first selected weekday + time for live preview. */
function previewClockDate(): Date {
  const base = new Date(2026, 11, 14, 19, 0, 0, 0) // Mon 2026-12-14 local
  const firstDay = scheduleDays.value[0]
  const dayOffset = firstDay ? AUTOMATION_WEEKDAYS.indexOf(firstDay) : 0
  base.setDate(base.getDate() + Math.max(0, dayOffset))
  const parsedMinutes = parseClockMinutes(scheduleTime.value)
  if (parsedMinutes !== null) {
    base.setHours(Math.floor(parsedMinutes / 60), parsedMinutes % 60, 0, 0)
  }
  return base
}

const previewNow = computed(() =>
  trigger.value === 'scheduled_local_time' ? previewClockDate() : new Date(),
)

const sampleEvent = computed<AutomationEvent>(() => ({
  trigger: trigger.value,
  dueRevisionCards: sampleDueRevisionCards.value,
  pendingCount: samplePendingCount.value,
  upcomingFamilyEvents: sampleUpcomingFamilyEvents.value,
  quietHoursActive: sampleQuietHoursActive.value,
  topic: sampleTopic.value,
  occurredAt: previewNow.value.toISOString(),
}))

const previewResult = computed(() =>
  previewAutomationRule(draftRule.value, sampleEvent.value, props.activeRoles, {
    safeMode: props.safeMode,
    now: previewNow.value,
  }),
)

const CONDITION_KINDS: readonly AutomationConditionKind[] = [
  'due_revision_cards_gte',
  'pending_count_gte',
  'upcoming_family_events_gte',
  'outside_quiet_hours',
  'topic_contains',
]

function addCondition() {
  switch (newConditionKind.value) {
    case 'due_revision_cards_gte':
      conditions.value.push({ kind: 'due_revision_cards_gte', minCount: 1 })
      break
    case 'pending_count_gte':
      conditions.value.push({ kind: 'pending_count_gte', minCount: 1 })
      break
    case 'upcoming_family_events_gte':
      conditions.value.push({ kind: 'upcoming_family_events_gte', minCount: 1 })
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
    case 'due_revision_cards_gte':
    case 'pending_count_gte':
    case 'upcoming_family_events_gte': {
      const n = Number(raw)
      if (Number.isFinite(n)) {
        conditions.value[index] = {
          kind: current.kind,
          minCount: Math.max(1, Math.min(500, Math.round(n))),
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
      return t('plugins.automation.validation.nameRequired')
    case 'role_not_held':
      return t('plugins.automation.validation.roleNotHeld')
    case 'trigger_role_mismatch':
      return t('plugins.automation.validation.triggerRoleMismatch')
    case 'schedule_days_required':
      return t('plugins.automation.validation.scheduleDaysRequired')
    case 'schedule_time_invalid':
      return t('plugins.automation.validation.scheduleTimeInvalid')
    case 'reminder_title_required':
      return t('plugins.automation.validation.reminderTitleRequired')
    case 'message_subject_required':
      return t('plugins.automation.validation.messageSubjectRequired')
    case 'message_body_required':
      return t('plugins.automation.validation.messageBodyRequired')
    case 'prohibited_action':
      return t('plugins.automation.validation.prohibitedAction', { action: err.action })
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
        {{ isEditing ? t('plugins.automation.editor.editTitle') : t('plugins.automation.editor.createTitle') }}
      </h3>
      <AppBadge :variant="actionKind === 'local_private_reminder' ? 'success' : 'warning'">
        {{
          actionKind === 'local_private_reminder'
            ? t('plugins.automation.badges.autoLocal')
            : t('plugins.automation.badges.explicitReview')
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
          {{ t('plugins.automation.editor.nameLabel') }}
        </label>
        <AppInput
          id="automation-rule-name"
          v-model="name"
          :placeholder="t('plugins.automation.editor.namePlaceholder')"
          data-testid="editor-name-input"
        />
      </div>

      <div class="space-y-1.5">
        <label for="automation-rule-role" class="text-xs font-medium text-foreground">
          {{ t('plugins.automation.editor.roleLabel') }}
        </label>
        <select
          id="automation-rule-role"
          v-model="role"
          class="input w-full"
          data-testid="editor-role-select"
        >
          <option v-for="r in activeRoles" :key="r" :value="r">
            {{ t(`plugins.automation.roles.${r}`) }}
          </option>
        </select>
      </div>
    </div>

    <!-- WHEN -->
    <div class="space-y-3">
      <div class="space-y-1.5">
        <label for="automation-rule-trigger" class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ t('plugins.automation.editor.whenLabel') }}
        </label>
        <select
          id="automation-rule-trigger"
          v-model="trigger"
          class="input w-full"
          data-testid="editor-trigger-select"
        >
          <option v-for="spec in availableTriggers" :key="spec.kind" :value="spec.kind">
            {{ t(spec.labelKey) }}
          </option>
        </select>
      </div>

      <!-- Local days & time schedule picker -->
      <div
        v-if="trigger === 'scheduled_local_time'"
        class="rounded-xl border border-border bg-background/50 p-3 space-y-3"
        data-testid="editor-schedule-section"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="text-xs font-medium text-foreground">
            {{ t('plugins.automation.editor.scheduleDaysLabel') }}
          </span>
          <div class="flex flex-wrap gap-1.5">
            <AppButton size="sm" variant="ghost" data-testid="schedule-preset-weekdays" @click="applyWeekdaysPreset">
              {{ t('plugins.automation.editor.presetWeekdays') }}
            </AppButton>
            <AppButton size="sm" variant="ghost" data-testid="schedule-preset-everyday" @click="applyEveryDayPreset">
              {{ t('plugins.automation.editor.presetEveryDay') }}
            </AppButton>
          </div>
        </div>

        <div class="flex flex-wrap gap-1.5" role="group" :aria-label="t('plugins.automation.editor.scheduleDaysLabel')">
          <button
            v-for="day in AUTOMATION_WEEKDAYS"
            :key="day"
            type="button"
            :aria-pressed="scheduleDays.includes(day)"
            :data-testid="`schedule-day-${day}`"
            class="pressable min-h-9 rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors"
            :class="
              scheduleDays.includes(day)
                ? 'border-primary bg-primary text-primary-foreground'
                : 'border-border bg-background text-muted-foreground hover:text-foreground'
            "
            @click="toggleWeekday(day)"
          >
            {{ t(`plugins.automation.weekdays.${day}`) }}
          </button>
        </div>

        <div class="flex flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <label for="automation-schedule-time" class="text-xs font-medium text-foreground">
            {{ t('plugins.automation.editor.scheduleTimeLabel') }}
          </label>
          <input
            id="automation-schedule-time"
            v-model="scheduleTime"
            type="time"
            class="input sm:w-36 text-xs"
            data-testid="schedule-time-input"
          >
        </div>

        <p class="text-xs text-muted-foreground" data-testid="schedule-foreground-notice">
          {{ t('plugins.automation.editor.foregroundNotice') }}
        </p>
      </div>
    </div>

    <!-- IF -->
    <div class="space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ t('plugins.automation.editor.ifLabel') }}
        </span>
        <div class="flex flex-wrap items-center gap-2">
          <select
            v-model="newConditionKind"
            :aria-label="t('plugins.automation.editor.ifLabel')"
            class="input text-xs"
            data-testid="editor-add-condition-select"
          >
            <option v-for="kind in CONDITION_KINDS" :key="kind" :value="kind">
              {{ t(`plugins.automation.conditions.${kind}`) }}
            </option>
          </select>
          <AppButton size="sm" variant="outline" data-testid="editor-add-condition" @click="addCondition">
            {{ t('plugins.automation.editor.addCondition') }}
          </AppButton>
        </div>
      </div>

      <p v-if="conditions.length === 0" class="text-xs text-muted-foreground">
        {{ t('plugins.automation.editor.noConditions') }}
      </p>

      <ul v-else class="space-y-2">
        <li
          v-for="(cond, idx) in conditions"
          :key="`${cond.kind}-${idx}`"
          class="flex flex-col gap-2 rounded-xl border border-border bg-background/60 p-3 sm:flex-row sm:items-center sm:justify-between"
        >
          <span class="text-xs font-medium text-foreground">
            {{ t(`plugins.automation.conditions.${cond.kind}`) }}
          </span>
          <div class="flex flex-wrap items-center gap-2">
            <input
              v-if="
                cond.kind === 'due_revision_cards_gte' ||
                cond.kind === 'pending_count_gte' ||
                cond.kind === 'upcoming_family_events_gte'
              "
              type="number"
              min="1"
              max="500"
              :value="cond.minCount"
              :aria-label="t(`plugins.automation.conditions.${cond.kind}`)"
              class="input w-24 text-xs"
              @change="updateConditionValue(idx, ($event.target as HTMLInputElement).value)"
            >
            <AppSwitch
              v-else-if="cond.kind === 'outside_quiet_hours'"
              :model-value="cond.enabled"
              :label="t('plugins.automation.conditions.outside_quiet_hours')"
              @update:model-value="(v: boolean) => updateConditionValue(idx, v)"
            />
            <input
              v-else
              type="text"
              :value="cond.query"
              :aria-label="t('plugins.automation.conditions.topic_contains')"
              class="input w-40 text-xs"
              @input="updateConditionValue(idx, ($event.target as HTMLInputElement).value)"
            >
            <AppButton size="sm" variant="ghost" @click="removeCondition(idx)">
              {{ t('plugins.automation.editor.removeCondition') }}
            </AppButton>
          </div>
        </li>
      </ul>
    </div>

    <!-- THEN -->
    <div class="space-y-3">
      <label for="automation-rule-action" class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
        {{ t('plugins.automation.editor.thenLabel') }}
      </label>
      <select
        id="automation-rule-action"
        v-model="actionKind"
        class="input w-full"
        data-testid="editor-action-select"
      >
        <option value="local_private_reminder">{{ t('plugins.automation.actions.local_private_reminder') }}</option>
        <option value="draft_external_message">{{ t('plugins.automation.actions.draft_external_message') }}</option>
      </select>

      <div v-if="actionKind === 'local_private_reminder'" class="space-y-3">
        <div class="space-y-1.5">
          <label for="automation-reminder-title" class="text-xs font-medium text-foreground">
            {{ t('plugins.automation.editor.reminderTitleLabel') }}
          </label>
          <AppInput
            id="automation-reminder-title"
            v-model="reminderTitle"
            :placeholder="t('plugins.automation.editor.reminderTitlePlaceholder')"
            data-testid="editor-reminder-title"
          />
        </div>
        <div class="space-y-1.5">
          <label for="automation-reminder-note" class="text-xs font-medium text-foreground">
            {{ t('plugins.automation.editor.reminderNoteLabel') }}
          </label>
          <AppTextarea
            id="automation-reminder-note"
            v-model="reminderNote"
            :placeholder="t('plugins.automation.editor.reminderNotePlaceholder')"
            :rows="2"
            data-testid="editor-reminder-note"
          />
        </div>
      </div>

      <div v-else class="space-y-3">
        <div class="space-y-1.5">
          <label for="automation-recipient-group" class="text-xs font-medium text-foreground">
            {{ t('plugins.automation.editor.recipientLabel') }}
          </label>
          <select
            id="automation-recipient-group"
            v-model="recipientGroup"
            class="input w-full"
            data-testid="editor-recipient-select"
          >
            <option value="instructor">{{ t('plugins.automation.recipients.instructor') }}</option>
            <option value="learner">{{ t('plugins.automation.recipients.learner') }}</option>
            <option value="family_member">{{ t('plugins.automation.recipients.family_member') }}</option>
          </select>
        </div>
        <div class="space-y-1.5">
          <label for="automation-message-subject" class="text-xs font-medium text-foreground">
            {{ t('plugins.automation.editor.messageSubjectLabel') }}
          </label>
          <AppInput
            id="automation-message-subject"
            v-model="messageSubject"
            :placeholder="t('plugins.automation.editor.messageSubjectPlaceholder')"
            data-testid="editor-message-subject"
          />
        </div>
        <div class="space-y-1.5">
          <label for="automation-message-body" class="text-xs font-medium text-foreground">
            {{ t('plugins.automation.editor.messageBodyLabel') }}
          </label>
          <AppTextarea
            id="automation-message-body"
            v-model="messageBody"
            :placeholder="t('plugins.automation.editor.messageBodyPlaceholder')"
            :rows="3"
            data-testid="editor-message-body"
          />
        </div>
      </div>

      <p class="text-xs text-muted-foreground" data-testid="editor-prohibited-notice">
        {{ t('plugins.automation.editor.prohibitedNotice') }}
      </p>
    </div>

    <!-- Live Preview -->
    <div class="rounded-xl border border-border bg-background/50 p-4 space-y-3" data-testid="editor-preview">
      <div>
        <h4 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ t('plugins.automation.editor.previewHeading') }}
        </h4>
        <p class="mt-0.5 text-xs text-muted-foreground">
          {{ t('plugins.automation.editor.previewDesc') }}
        </p>
      </div>

      <div class="grid gap-3 sm:grid-cols-3">
        <label class="space-y-1 text-xs text-muted-foreground">
          <span>{{ t('plugins.automation.editor.previewDueCardsLabel') }}</span>
          <input
            v-model.number="sampleDueRevisionCards"
            type="number"
            min="0"
            max="500"
            class="input w-full text-xs"
            data-testid="preview-due-cards-input"
          >
        </label>
        <label class="space-y-1 text-xs text-muted-foreground">
          <span>{{ t('plugins.automation.editor.previewPendingLabel') }}</span>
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
          <span>{{ t('plugins.automation.editor.previewFamilyEventsLabel') }}</span>
          <input
            v-model.number="sampleUpcomingFamilyEvents"
            type="number"
            min="0"
            max="500"
            class="input w-full text-xs"
            data-testid="preview-family-events-input"
          >
        </label>
      </div>

      <div class="flex flex-wrap items-center justify-between gap-3">
        <label class="flex items-center gap-2 text-xs text-foreground">
          <AppSwitch
            :model-value="sampleQuietHoursActive"
            :label="t('plugins.automation.editor.previewQuietHoursLabel')"
            data-testid="preview-quiet-hours-switch"
            @update:model-value="(v: boolean) => (sampleQuietHoursActive = v)"
          />
          <span>{{ t('plugins.automation.editor.previewQuietHoursLabel') }}</span>
        </label>

        <input
          v-model="sampleTopic"
          type="text"
          :placeholder="t('plugins.automation.editor.previewTopicLabel')"
          :aria-label="t('plugins.automation.editor.previewTopicLabel')"
          class="input text-xs sm:w-52"
          data-testid="preview-topic-input"
        >
      </div>

      <AppAlert
        v-if="previewResult.outcome === 'executed_local_reminder'"
        variant="success"
        data-testid="preview-outcome"
      >
        {{ t('plugins.automation.editor.previewOutcomeLocal') }}
      </AppAlert>
      <AppAlert
        v-else-if="previewResult.outcome === 'queued_external_review'"
        variant="warning"
        data-testid="preview-outcome"
      >
        {{ t('plugins.automation.editor.previewOutcomeReview') }}
      </AppAlert>
      <AppAlert
        v-else-if="previewResult.outcome === 'conditions_not_met'"
        variant="info"
        data-testid="preview-outcome"
      >
        {{ t('plugins.automation.editor.previewOutcomeNotMet') }}
      </AppAlert>
      <AppAlert
        v-else-if="previewResult.outcome === 'skipped_schedule_not_due'"
        variant="info"
        data-testid="preview-outcome"
      >
        {{ t('plugins.automation.editor.previewOutcomeScheduleNotDue') }}
      </AppAlert>
      <AppAlert
        v-else-if="previewResult.outcome === 'blocked_safe_mode'"
        variant="warning"
        data-testid="preview-outcome"
      >
        {{ t('plugins.automation.editor.previewOutcomeSafeMode') }}
      </AppAlert>
      <AppAlert
        v-else-if="previewResult.outcome === 'blocked_prohibited_action' || previewResult.outcome === 'blocked_role_mismatch'"
        variant="error"
        data-testid="preview-outcome"
      >
        {{ t('plugins.automation.editor.previewOutcomeBlocked', { reason: previewResult.outcome }) }}
      </AppAlert>
    </div>

    <!-- Save / Cancel -->
    <div class="flex flex-wrap items-center justify-end gap-2 border-t border-border/60 pt-3">
      <AppButton variant="outline" size="sm" data-testid="editor-cancel" @click="emit('cancel')">
        {{ t('plugins.automation.editor.cancel') }}
      </AppButton>
      <AppButton type="submit" variant="primary" size="sm" data-testid="editor-save">
        {{ t('plugins.automation.editor.save') }}
      </AppButton>
    </div>
  </form>
</template>
