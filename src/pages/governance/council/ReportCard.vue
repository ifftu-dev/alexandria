<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { shortAge } from '@/utils/shortAge'
import KindIcon from './KindIcon.vue'
import ReportPill from './ReportPill.vue'
import { personById, personName, reportClosed, reportNeeds } from './useCouncils'
import type { CouncilReport, CouncilView } from '@/types'
defineProps<{ report: CouncilReport; council: CouncilView; now: number }>()
const { t, locale } = useI18n()
</script>
<template>
  <router-link :to="`/community/reports/${report.id}`" class="group block rounded-xl bg-card p-4 shadow-sm transition-shadow hover:shadow-md sm:p-5">
    <div class="flex items-start gap-3">
      <KindIcon kind="report" class="hidden sm:flex" />
      <div class="min-w-0 flex-1">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <p class="text-xs text-muted-foreground"><span class="font-medium text-foreground/80">{{ $t('governance.kind.report') }}</span> · {{ personName(t, personById(council, report.source.author_id)) }} · {{ shortAge(t, locale, report.created_at, now) }}</p>
          <ReportPill :report="report" :now="now" />
        </div>
        <h2 class="mt-1.5 text-[15px] font-semibold leading-snug group-hover:text-primary sm:text-base">{{ $t('governance.case.question', { course: report.course.title, source: report.source.title }) }}</h2>
        <p class="mt-1 text-sm text-muted-foreground">{{ $t('governance.report.passageCount', { count: report.matches.length }, report.matches.length) }} <template v-if="!report.public && !reportClosed(report)">{{ $t(report.stage === 'reply' ? 'governance.report.privateAuthors' : 'governance.report.privateCouncil') }}</template></p>
        <p v-if="reportNeeds(report)" class="mt-3 inline-flex items-center gap-1.5 rounded-full bg-governance-muted px-2.5 py-1 text-xs font-semibold text-governance-dark"><span class="h-1.5 w-1.5 rounded-full bg-governance" aria-hidden="true" />{{ $t(`governance.report.needs.${reportNeeds(report)}`) }}</p>
      </div>
    </div>
  </router-link>
</template>
