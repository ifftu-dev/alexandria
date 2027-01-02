// Licences and credits: what fits what, and how a credit reads.

import type { Composer } from 'vue-i18n'
import type { Element, LessonSource, Licence } from '@/types'

export const LICENCES: readonly Licence[] = ['cc-by', 'cc0', 'cc-by-sa', 'cc-by-nc', 'all-rights-reserved']

type Translate = Composer['t']

/** Who made it, where it is from and its licence: "Graph search by Leo Fischer · CC BY". */
export function creditLine(source: LessonSource, t: Translate): string {
  const course = source.ref?.course_title
  const by = source.authors
  const from = source.kind === 'course' && course
    ? by ? t('credits.courseBy', { course, authors: by }) : course
    : by ? t(`credits.by.${source.kind}`, { authors: by }) : source.kind === 'other' ? '' : t(`credits.kind.${source.kind}`)
  const dated = !source.year ? from : from ? t('credits.dated', { from, year: source.year }) : String(source.year)
  return [dated, source.licence && t(`credits.licence.${source.licence}.name`)].filter(Boolean).join(' · ')
}

export interface LicenceMismatch {
  lesson: string
  source: string
  /** The course licence that would fit; `null` when only the owner's permission would do. */
  fits: Licence | null
}

/** The course licences that may carry an adaptation of a work under `licence`. */
function fitting(licence: Licence): { ok: (course: Licence) => boolean, fits: Licence | null } {
  switch (licence) {
    case 'cc0': return { ok: () => true, fits: 'cc0' }
    case 'cc-by': return { ok: course => course !== 'cc0', fits: 'cc-by' }
    case 'cc-by-sa':
    case 'cc-by-nc': return { ok: course => course === licence, fits: licence }
    case 'all-rights-reserved': return { ok: () => false, fits: null }
  }
}

/** Adapted work whose licence the course's own licence does not honour. */
export function licenceMismatches(course: Licence, lessons: readonly Element[]): LicenceMismatch[] {
  return lessons.flatMap(lesson => (lesson.sources ?? []).flatMap((source) => {
    if (source.use !== 'adapted' || !source.licence) return []
    const { ok, fits } = fitting(source.licence)
    return ok(course) ? [] : [{ lesson: lesson.title, source: source.title, fits }]
  }))
}

export interface CourseCredit {
  source: LessonSource
  /** 1-based places of the lessons that use it, in course order. */
  lessons: number[]
}

/** Every credit of a course once, with the lessons that use it in the same way. */
export function courseCredits(lessons: readonly Element[]): CourseCredit[] {
  const credits = new Map<string, CourseCredit>()
  lessons.forEach((lesson, index) => {
    for (const source of lesson.sources ?? []) {
      const key = JSON.stringify([source.kind, source.title, source.authors, source.url, source.use, source.ref?.lesson_id])
      const known = credits.get(key)
      if (!known) credits.set(key, { source, lessons: [index + 1] })
      else if (!known.lessons.includes(index + 1)) known.lessons.push(index + 1)
    }
  })
  return [...credits.values()]
}
