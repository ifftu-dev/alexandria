<script setup lang="ts">
// What others may do with a course, and everything its lessons build on.
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import { courseCredits, creditLine, type CourseCredit } from '@/utils/credits'
import { useWorkspace } from '@/composables/useWorkspace'
import CreditTitle from './CreditTitle.vue'
import ReuseLessonsModal from './ReuseLessonsModal.vue'
import type { Course, Element } from '@/types'

const props = defineProps<{ course: Course; lessons: Element[]; own: boolean }>()

const { t, locale } = useI18n()
const { isAdded } = useWorkspace()
const credits = computed(() => courseCredits(props.lessons))
const reusing = ref(false)
const canReuse = computed(() => isAdded('teach') && !props.own && props.course.status === 'published'
  && Boolean(props.course.content_cid && props.course.licence && props.course.licence !== 'all-rights-reserved'))

function usedIn(credit: CourseCredit): string {
  const lessons = credit.lessons.map(n => n.toLocaleString(locale.value)).join(t('credits.listSeparator'))
  return t(`credits.usedIn.${credit.source.use}`, { lessons }, credit.lessons.length)
}
</script>

<template>
  <div class="card space-y-3 p-4" data-course-credits>
    <h2 class="text-sm font-semibold text-foreground">{{ $t('credits.cardHeading') }}</h2>
    <div class="flex items-center justify-between gap-3">
      <div class="min-w-0">
        <p class="text-sm font-medium">{{ course.licence ? $t(`credits.licence.${course.licence}.name`) : $t('credits.noLicence') }}</p>
        <p class="text-xs text-muted-foreground">{{ course.licence ? $t(`credits.licence.${course.licence}.allows`) : $t('credits.noLicenceHelp') }}</p>
      </div>
      <AppButton v-if="canReuse" size="sm" variant="outline" class="shrink-0" @click="reusing = true">{{ $t('credits.reuse.open') }}</AppButton>
    </div>
    <ul v-if="credits.length" class="space-y-2 border-t border-border/50 pt-3">
      <li v-for="(credit, i) in credits" :key="i">
        <p class="break-words text-xs font-medium"><CreditTitle :source="credit.source" :title="credit.source.title" /></p>
        <p class="break-words text-xs text-muted-foreground">{{ [creditLine(credit.source, $t), usedIn(credit)].filter(Boolean).join(' · ') }}</p>
      </li>
    </ul>
    <ReuseLessonsModal v-if="reusing" :course="course" @close="reusing = false" />
  </div>
</template>
