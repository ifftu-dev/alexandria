import { describe, expect, it } from 'vitest'
import type { Element, LessonSource, Licence } from '@/types'
import { courseCredits, licenceMismatches } from './credits'

const source = (over: Partial<LessonSource> = {}): LessonSource =>
  ({ kind: 'course', title: 'Graphs', licence: 'cc-by', use: 'adapted', ...over })
const lesson = (title: string, ...sources: LessonSource[]) => ({ title, sources }) as Element

describe('licenceMismatches', () => {
  const fits = (course: Licence, licence: Licence) =>
    licenceMismatches(course, [lesson('One', source({ licence }))])

  it('asks for the same licence when the source is share-alike or non-commercial', () => {
    expect(fits('cc-by', 'cc-by-sa')).toEqual([{ lesson: 'One', source: 'Graphs', fits: 'cc-by-sa' }])
    expect(fits('cc-by', 'cc-by-nc')[0]?.fits).toBe('cc-by-nc')
    expect(fits('cc-by-sa', 'cc-by-sa')).toEqual([])
  })

  it('accepts CC BY and CC0 work where credit survives', () => {
    for (const course of ['cc-by', 'cc-by-sa', 'cc-by-nc', 'all-rights-reserved'] as const) {
      expect(fits(course, 'cc-by')).toEqual([])
      expect(fits(course, 'cc0')).toEqual([])
    }
    expect(fits('cc0', 'cc-by')[0]?.fits).toBe('cc-by')
  })

  it('names no licence for adapted work that is all rights reserved', () => {
    expect(fits('cc-by', 'all-rights-reserved')[0]?.fits).toBeNull()
  })

  it('leaves quotes and permission alone', () => {
    expect(licenceMismatches('cc-by', [
      lesson('One', source({ licence: 'cc-by-sa', use: 'quoted' }), source({ licence: 'all-rights-reserved', use: 'permission' })),
    ])).toEqual([])
  })
})

describe('courseCredits', () => {
  it('lists a work once with every lesson that uses it the same way', () => {
    const credits = courseCredits([
      lesson('One', source()),
      lesson('Two'),
      lesson('Three', source(), source({ use: 'quoted' })),
    ])
    expect(credits.map(c => [c.source.use, c.lessons])).toEqual([['adapted', [1, 3]], ['quoted', [3]]])
  })
})
