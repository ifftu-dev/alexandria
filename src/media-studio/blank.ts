import type { LayoutId, Picture } from './model'

/** A new picture of a layout, filled with the heading it replaces. */
export function blankPicture(layout: LayoutId, heading: string): Picture {
  switch (layout) {
    case 'title': return { layout, heading, detail: '' }
    case 'story': return { layout, place: 'plain', weather: 'clear', sign: '', people: [{ name: '1', look: 'a', mood: 'calm' }] }
    case 'steps': return { layout, heading, items: [{ label: '1', detail: '' }, { label: '2', detail: '' }] }
    case 'compare': return { layout, heading, sides: [{ title: 'A', points: ['1'] }, { title: 'B', points: ['1'] }] }
    case 'bars': return { layout, heading, prefix: '', suffix: '', series: ['A'], groups: [{ label: '1', values: [1] }, { label: '2', values: [2] }] }
    case 'formula': return { layout, heading, lines: [{ left: 'a + b', right: 'c' }] }
    case 'schedule': return { layout, heading, unit: '1', tasks: [{ label: '1', start: 0, length: 2, critical: true }] }
    case 'decision': return { layout, question: heading, branches: [{ answer: 'A', outcome: '1' }, { answer: 'B', outcome: '2' }] }
    case 'question': return { layout, prompt: heading, options: [] }
  }
}

/** The line of a picture that names it. */
export function headingOf(picture: Picture): string {
  switch (picture.layout) {
    case 'story': return picture.sign || (picture.people[0]?.name ?? '')
    case 'decision': return picture.question
    case 'question': return picture.prompt
    default: return picture.heading
  }
}
