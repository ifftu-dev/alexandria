import { describe, expect, it } from 'vitest'
import reply from '../../crates/alexandria-studio/tests/fixtures/scene-draft.json'
import pictures from '../../crates/alexandria-studio/src/drafts/pictures.json'
import { PICTURE_FIELDS } from '@/components/composer/video/pictureFields'
import { placeScene, placeScenes } from './draft'
import { LAYOUT_IDS, readPlan, type Scene, type VideoPlan } from './model'
import { doubtful, openDoubts, workOut } from './numbers'

const LESSON = 'Maya sent 1,200 customers an offer, and 240 bought. Without it, 16% bought. She tests for 7 days.'
const own = (title: string, locked = false): Scene => ({ id: title, title, narration: 'Mine.', locked, picture: { layout: 'title', heading: title, detail: '' } })
const plan = (...scenes: Scene[]): VideoPlan => ({ version: 1, title: 'Offers', language: 'en', palette: 'indigo', voice: null, sayings: [], scenes })
const title = (heading: string): Pick<Scene, 'narration' | 'picture'> => ({ narration: '', picture: { layout: 'title', heading, detail: '' } })

describe('a drafted plan', () => {
  it('fits the plan the page reads, scene by scene', () => {
    const scenes = placeScenes(plan(own('a')), reply, LESSON)
    expect(readPlan({ ...plan(), scenes }).scenes).toEqual(scenes)
    expect(scenes.map(scene => scene.picture.layout).sort()).toEqual([...LAYOUT_IDS].sort())
    expect(scenes.filter(scene => scene.doubts).map(scene => [scene.title, scene.doubts])).toEqual([['The plan', ['1.5']]])
  })

  it('leaves locked scenes as they are, where they are', () => {
    const before = plan(own('first', true), own('second'), own('third', true))
    const scenes = placeScenes(before, reply, LESSON)
    expect(scenes).toHaveLength(reply.scenes.length + 2)
    expect(scenes[0]).toBe(before.scenes[0])
    expect(scenes[2]).toBe(before.scenes[2])
    expect(scenes.some(scene => scene.id === 'second')).toBe(false)
  })

  it('never outgrows the longest plan', () => {
    const before = plan(...Array.from({ length: 19 }, (_, i) => own(`s${i}`, true)))
    expect(placeScenes(before, reply, LESSON)).toHaveLength(20)
  })

  it('replaces one scene and no other', () => {
    const before = plan(own('first'), own('second'), own('third', true))
    const scenes = placeScene(before, 'second', { scenes: [reply.scenes[2]] }, LESSON)
    expect(scenes.map(scene => scene.title)).toEqual(['first', 'How to check', 'third'])
    expect(placeScene(before, 'third', { scenes: [reply.scenes[2]] }, LESSON)[2]).toBe(before.scenes[2])
  })

  it('is limited to what the form can show', () => {
    type Schema = Record<string, unknown> & { properties?: Record<string, Schema>, items?: Schema }
    const plain = ({ type, enum: allowed, minItems, maxItems, maxLength, properties, items }: Schema, name = ''): unknown => JSON.parse(JSON.stringify({
      type, enum: allowed, minItems, maxItems, maxLength,
      ...(name === 'at' ? { optional: true } : {}),
      properties: properties && Object.fromEntries(Object.entries(properties).filter(([key]) => key !== 'layout').map(([key, value]) => [key, plain(value, key)])),
      items: items && plain(items),
    }))
    for (const layout of LAYOUT_IDS) expect(plain(pictures[layout] as unknown as Schema), layout).toEqual(PICTURE_FIELDS[layout])
  })
})

describe('numbers in a drafted scene', () => {
  it('come from the lesson, however it writes them', () => {
    expect(doubtful(title('1200 customers, 240 bought'), LESSON, [])).toEqual([])
    expect(doubtful(title('₹389050'), 'Total revenue was ₹3,89,050.', [])).toEqual([])
    expect(doubtful(title('1.200,5'), 'Ventas de 1200,5 euros', [])).toEqual([])
    expect(doubtful(title('१२०० ग्राहक'), LESSON, [])).toEqual([])
    expect(doubtful(title('1,200'), '১২০০ জন', [])).toEqual([])
    expect(doubtful(title('1300 customers'), LESSON, [])).toEqual(['1300'])
  })

  it('or follow from it by a sum that is right', () => {
    const from = (sum: string, result: number) => doubtful(title(`${result}% bought`), LESSON, [{ result, from: sum }])
    expect(from('240 / 1,200 * 100', 20)).toEqual([])
    expect(from('(1200 − 240) ÷ 1200 × 100 = 80', 80)).toEqual([])
    expect(from('240 / 1200 * 100', 25)).toEqual(['25'])
    expect(from('240 / 960 * 100', 25)).toEqual(['25'])
    expect(from('a quarter', 25)).toEqual(['25'])
    // Rounded as far as it is written.
    expect(from('16 / 7', 2.3)).toEqual([])
    expect(from('16 / 7', 2.4)).toEqual(['2.4'])
  })

  it('count in bars and in what is said, but not in the timing', () => {
    const bars: Scene['picture'] = { layout: 'bars', heading: 'Bought', prefix: '', suffix: '%', series: ['Offer'], groups: [{ label: 'All', values: [37], at: 9 }] }
    expect(doubtful({ narration: 'In 52 shops.', picture: bars }, LESSON, [])).toEqual(['37', '52'])
  })

  it('stop being doubtful once they are gone', () => {
    const scene = { ...own('a'), narration: 'It rose by 37.', doubts: ['37', '52'] }
    expect(openDoubts(scene)).toEqual(['37'])
    expect(openDoubts({ ...scene, narration: 'It rose.' })).toEqual([])
  })

  it('reads sums with brackets, signs and percentages', () => {
    expect(workOut('-(2 + 3) * 4')?.value).toBe(-20)
    expect(workOut('25% * 80')?.value).toBe(20)
    for (const broken of ['', '2 +', '(2', '2 / 0', 'x + 1', '2 2']) expect(workOut(broken), broken).toBeNull()
  })
})
