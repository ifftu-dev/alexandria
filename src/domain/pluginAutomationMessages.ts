/**
 * Standalone English i18n catalog for Track 15 (plugin safe mode, permissions,
 * widget configuration, and role-scoped automation).
 *
 * Integration point: merge these nested entries into `src/locales/en/settings.json`
 * and `src/locales/en/plugins.json` (and add matching translations / pending
 * prefixes) when combining tracks. Until merged, `usePluginAutomationI18n()`
 * checks global `vue-i18n` first (`te(key)`) and falls back to this catalog.
 */

import { useI18n } from 'vue-i18n'

export const TRACK15_MESSAGES = {
  plugins: {
    safeMode: {
      heading: 'Safety & permissions',
      intro: 'Control how community plugins run on this device and manage granted permissions. Plugins always remain sandboxed with no internet access and no new credential authority.',
      toggleLabel: 'Plugin safe mode',
      toggleDesc: 'Pause community plugins on this device while keeping built-in activities working. New capability grants are blocked while safe mode is on.',
      activeBadge: 'Safe mode on',
      activeBanner: 'Safe mode is active on this device. Community plugins are paused and cannot mount or request new permissions until you turn safe mode off.',
      pausedBySafeMode: 'Paused by safe mode',
      hostBlocked: 'Safe mode is enabled on this device. Turn off Plugin safe mode in Settings → Plugins to run community plugins.',
      persistentGrantsLabel: 'Allow "Always allow" permissions',
      persistentGrantsDesc: 'When turned off, new plugin permissions only apply for the current session or once, and are not saved across sessions.',
      persistentGrantsOffNote: 'Persistent permissions are turned off. New requests can only be allowed for this session or once.',
      summaryLine: '{plugins} installed ({community} community) · {grants} active permission grant(s)',
      revokeAll: 'Revoke all permissions',
      revokeAllForPlugin: 'Revoke all for this plugin',
      revokeAllTitle: 'Revoke all plugin permissions?',
      revokeAllBody: 'This turns off all {count} granted permission(s) across installed plugins. Each plugin will ask again the next time it needs access.',
      revokedAllSuccess: 'Revoked {count} permission grant(s).',
      statusUpdated: 'Plugin safety setting updated.',
    },
  },
  widgets: {
    heading: 'Dashboard widgets',
    intro: 'Choose which widgets are enabled for your active roles and configure how much detail each one shows. Your dashboard layout uses these preferences.',
    roleScopeNote: 'Showing widgets available for your active roles: {roles}.',
    emptyTitle: 'No configurable widgets',
    emptyDesc: 'No widgets are available for your current roles.',
    enabledLabel: 'Show widget',
    moveUp: 'Move {name} up',
    moveDown: 'Move {name} down',
    resetWidget: 'Reset widget',
    resetAll: 'Reset all to defaults',
    save: 'Save changes',
    cancel: 'Cancel',
    unsavedBanner: 'You have unsaved widget configuration changes.',
    savedStatus: 'Widget configuration saved.',
    cancelledStatus: 'Discarded unsaved widget changes.',
    resetStatus: 'Restored default widget configuration.',
    items: {
      continue_learning: {
        title: 'Continue learning',
        description: 'Resume your most recent lessons and active courses.',
        maxItems: 'Maximum courses shown',
        showProgressBar: 'Show progress bar',
      },
      upcoming_deadlines: {
        title: 'Upcoming deadlines',
        description: 'Track due lessons, assessments, and personal learning goals.',
        horizonDays: 'Look-ahead window',
        includeCompleted: 'Include completed items',
      },
      skill_progress: {
        title: 'Skill progress',
        description: 'Snapshot of recently practiced skills and mastery milestones.',
        displayStyle: 'Display style',
        showTargets: 'Highlight learning targets',
      },
      review_inbox: {
        title: 'Instructor review inbox',
        description: 'Pending learner submissions waiting for your review.',
        maxItems: 'Maximum submissions shown',
        onlyUnassigned: 'Only show unassigned submissions',
      },
      family_planner: {
        title: 'Family planner summary',
        description: 'Upcoming shared family learning activities and goals.',
        horizonDays: 'Look-ahead window',
        compactMode: 'Compact rows',
      },
      automation_reminders: {
        title: 'Private reminders',
        description: 'Local reminders created by your automation rules on this device.',
        maxItems: 'Maximum reminders shown',
        showCompleted: 'Show completed reminders',
      },
    },
    options: {
      days3: '3 days',
      days7: '7 days',
      days14: '14 days',
      styleCompact: 'Compact',
      styleDetailed: 'Detailed',
    },
  },
  automation: {
    heading: 'Role-scoped automation',
    intro: 'Create simple When / If / Then rules for your active roles. Local private reminders run automatically on this device. External messaging always stops for your explicit review.',
    policyBannerTitle: 'Automation safety boundaries',
    policyBannerBody: 'Local private reminders run automatically. External messages always wait in your review queue and are never sent automatically. Automation can never grant plugin permissions, publish grades or credentials, or approve child requests.',
    newRule: 'New rule',
    editRule: 'Edit rule',
    deleteRule: 'Delete',
    runNow: 'Run test',
    enabledLabel: 'Rule enabled',
    emptyTitle: 'No automation rules yet',
    emptyDesc: 'Create a role-scoped When / If / Then rule to automate local private reminders or draft messages for explicit review.',
    savedStatus: 'Automation rule saved.',
    deletedStatus: 'Automation rule deleted.',
    cancelledStatus: 'Discarded unsaved rule changes.',
    ranReminderStatus: 'Rule ran and created a local private reminder.',
    ranReviewStatus: 'Rule ran and queued an external message for explicit review.',
    ranNoMatchStatus: 'Rule did not match the current test event.',
    ranBlockedStatus: 'Rule was blocked by safety policy: {reason}',
    roles: {
      learner: 'Learner',
      instructor: 'Instructor',
      parent: 'Parent',
    },
    badges: {
      autoLocal: 'Automatic (local private)',
      explicitReview: 'Explicit review required',
      disabled: 'Paused',
    },
    editor: {
      createTitle: 'Create automation rule',
      editTitle: 'Edit automation rule',
      nameLabel: 'Rule name',
      namePlaceholder: 'e.g. Remind me before a lesson deadline',
      roleLabel: 'Role scope',
      whenLabel: 'When (trigger)',
      ifLabel: 'If (conditions)',
      addCondition: 'Add condition',
      removeCondition: 'Remove',
      noConditions: 'No extra conditions — runs whenever the trigger fires.',
      thenLabel: 'Then (action)',
      reminderTitleLabel: 'Reminder title',
      reminderTitlePlaceholder: 'e.g. Finish upcoming lesson',
      reminderNoteLabel: 'Private note',
      reminderNotePlaceholder: 'Optional private note shown only on this device',
      recipientLabel: 'Recipient group',
      messageSubjectLabel: 'Draft subject',
      messageSubjectPlaceholder: 'e.g. Check-in on upcoming work',
      messageBodyLabel: 'Draft message',
      messageBodyPlaceholder: 'Message text placed in your review queue for explicit approval',
      prohibitedNotice: 'Prohibited actions (cannot be automated): granting plugin permissions, publishing grades or credentials, and approving child requests.',
      previewHeading: 'Live preview',
      previewDesc: 'Test this draft against sample event values before saving. Nothing is saved or sent during preview.',
      previewHoursLabel: 'Sample hours until due',
      previewPendingLabel: 'Sample pending items',
      previewInactiveLabel: 'Sample days inactive',
      previewQuietHoursLabel: 'Simulate quiet hours active',
      previewTopicLabel: 'Sample topic or course',
      previewOutcomeLocal: 'Preview: would automatically create a local private reminder on this device.',
      previewOutcomeReview: 'Preview: would queue a draft external message for your explicit review (never auto-sent).',
      previewOutcomeNotMet: 'Preview: conditions not met — no action would run.',
      previewOutcomeBlocked: 'Preview: blocked by policy ({reason}).',
      save: 'Save rule',
      cancel: 'Cancel',
    },
    triggers: {
      lesson_due_soon: 'A lesson or learning goal is due soon',
      study_streak_at_risk: 'Daily study goal is still incomplete',
      review_feedback_received: 'Instructor feedback arrives on my submission',
      submission_waiting_review: 'Learner submissions are waiting for review',
      cohort_inactivity_detected: 'A learner in my course has been inactive',
      family_plan_item_due: 'A shared family planner activity is due soon',
      child_study_goal_summary: 'A weekly child learning summary is ready',
    },
    conditions: {
      hours_until_due_lte: 'Hours until due is at most',
      pending_count_gte: 'Pending item count is at least',
      days_inactive_gte: 'Days inactive is at least',
      outside_quiet_hours: 'Only outside quiet hours',
      topic_contains: 'Topic or course contains',
    },
    actions: {
      local_private_reminder: 'Create a local private reminder (automatic)',
      draft_external_message: 'Draft an external message for explicit review',
    },
    recipients: {
      instructor: 'Course instructor',
      learner: 'Enrolled learner',
      family_member: 'Linked family member',
    },
    reminders: {
      heading: 'Local private reminders',
      empty: 'No local private reminders yet.',
      complete: 'Done',
      dismiss: 'Dismiss',
      completedBadge: 'Completed',
    },
    reviewQueue: {
      heading: 'External message review queue',
      intro: 'Messages drafted by automation never send automatically. Review each draft and approve or discard it.',
      empty: 'No external messages waiting for review.',
      pendingBadge: 'Needs explicit review',
      approvedBadge: 'Approved for manual send',
      approve: 'Approve draft',
      discard: 'Discard',
      recipientLine: 'To: {recipient}',
    },
    validation: {
      nameRequired: 'Enter a rule name.',
      roleNotHeld: 'You can only create rules for roles active on this profile.',
      triggerRoleMismatch: 'The selected trigger does not belong to this role.',
      reminderTitleRequired: 'Enter a title for the local private reminder.',
      messageSubjectRequired: 'Enter a subject for the message draft.',
      messageBodyRequired: 'Enter a message body for the review draft.',
      prohibitedAction: 'This action is prohibited from automation: {action}.',
    },
  },
} as const

type NestedRecord = { readonly [key: string]: string | NestedRecord }

function lookupFallback(path: string): string | null {
  const parts = path.split('.')
  let cursor: string | NestedRecord = TRACK15_MESSAGES
  for (const part of parts) {
    if (typeof cursor !== 'object' || cursor === null || !(part in cursor)) {
      return null
    }
    cursor = cursor[part] as string | NestedRecord
  }
  return typeof cursor === 'string' ? cursor : null
}

function interpolate(template: string, params?: Record<string, string | number>): string {
  if (!params) return template
  return template.replace(/\{(\w+)\}/g, (match, name: string) => {
    const val = params[name]
    return val === undefined ? match : String(val)
  })
}

export function resolveTrack15Message(
  key: string,
  params?: Record<string, string | number>,
): string {
  const raw = lookupFallback(key)
  if (raw === null) return key
  return interpolate(raw, params)
}

export function usePluginAutomationI18n() {
  const { t, te } = useI18n()

  function pt(key: string, params?: Record<string, string | number>): string {
    if (te(key)) {
      return params ? t(key, params) : t(key)
    }
    return resolveTrack15Message(key, params)
  }

  return { pt }
}
