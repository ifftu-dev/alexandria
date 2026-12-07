<script setup lang="ts">
// What the candidate's integrity check sent to the organisation: everything
// that left this device, and nothing else.
import type { SentIntegrityReport } from '@/composables/useInterviewCheck'

defineProps<{ sent: SentIntegrityReport }>()

/** Sentinel's own learner-facing wording for a flag, keyed by its camelCase name. */
function flagKey(flag: string) {
  const camel = flag.replace(/_([a-z0-9])/g, (_, c: string) => c.toUpperCase())
  return `sentinel.flags.items.${camel}.description`
}

function minutes(report: SentIntegrityReport['report']) {
  return Math.max(0, Math.round((report.ended_at - report.started_at) / 60))
}
</script>

<template>
  <section data-testid="integrity-shared">
    <h2 class="text-sm font-semibold text-foreground">{{ $t('tutoring.interviewRoom.check.sharedTitle', { org: sent.organization }) }}</h2>
    <dl class="mt-3 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
      <dt class="text-muted-foreground">{{ $t('tutoring.interviewRoom.check.outcome') }}</dt>
      <dd class="text-foreground">
        {{ sent.report.outcome === 'clear' ? $t('tutoring.interviewRoom.check.clear') : $t('tutoring.interviewRoom.check.flagged') }}<template v-if="sent.report.score !== null"> · {{ sent.report.score }} / 100</template>
      </dd>
      <dt class="text-muted-foreground">{{ $t('tutoring.interviewRoom.check.ran') }}</dt>
      <dd class="text-foreground">{{ $t('tutoring.interviewRoom.check.ranFor', { minutes: minutes(sent.report), snapshots: sent.report.snapshots }) }}</dd>
      <dt class="text-muted-foreground">{{ $t('tutoring.interviewRoom.check.cameraLabel') }}</dt>
      <dd class="text-foreground">{{ sent.report.camera ? $t('tutoring.interviewRoom.check.cameraOn', { percent: sent.report.camera_coverage }) : $t('tutoring.interviewRoom.check.cameraOff') }}</dd>
      <dt class="text-muted-foreground">{{ $t('tutoring.interviewRoom.check.flags') }}</dt>
      <dd class="text-foreground">
        <template v-if="sent.report.flags.length">
          <span v-for="f in sent.report.flags" :key="f.flag" class="block">{{ $te(flagKey(f.flag)) ? $t(flagKey(f.flag)) : $t('interviews.common.unknown') }} × {{ f.count }}</span>
        </template>
        <template v-else>{{ $t('tutoring.interviewRoom.check.none') }}</template>
      </dd>
    </dl>
    <p class="mt-3 text-xs text-muted-foreground">{{ $t('tutoring.interviewRoom.check.sharedNote') }}</p>
  </section>
</template>
