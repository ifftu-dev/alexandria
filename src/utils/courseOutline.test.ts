import { describe, expect, it } from 'vitest'
import { parseOutline } from './courseOutline'

describe('parseOutline', () => {
  it('reads headings as chapters and list items as lessons', () => {
    expect(parseOutline('# Leaves\n- Simple leaves\n* Margins\n\n## Roots\n1. Taproots\n2) Fibrous roots')).toEqual([
      { title: 'Leaves', lessons: ['Simple leaves', 'Margins'] },
      { title: 'Roots', lessons: ['Taproots', 'Fibrous roots'] },
    ])
  })

  it('treats a first plain line as a chapter and later ones as lessons', () => {
    expect(parseOutline('Getting started\nWhy notebooks\nTools')).toEqual([
      { title: 'Getting started', lessons: ['Why notebooks', 'Tools'] },
    ])
  })

  it('keeps lessons that come before any heading in an untitled chapter', () => {
    expect(parseOutline('- Welcome\n# Part one\n- Lesson')).toEqual([
      { title: '', lessons: ['Welcome'] },
      { title: 'Part one', lessons: ['Lesson'] },
    ])
  })

  it('skips empty headings and blank lines', () => {
    expect(parseOutline('#\n\n   \n-   ')).toEqual([])
  })
})
