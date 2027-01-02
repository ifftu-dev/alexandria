import type { Picture, VideoPlan } from './model'
import { HEIGHT, WIDTH, Stage, type Canvas2D } from './stage'
import type { SceneTiming } from './timing'
import { drawBars, drawCompare, drawDecision, drawFormula, drawQuestion, drawSchedule, drawSteps, drawTitle } from './layouts/diagrams'
import { drawStory } from './layouts/story'

const FADE = 0.35

function drawPicture(s: Stage, picture: Picture): void {
  switch (picture.layout) {
    case 'title': return drawTitle(s, picture)
    case 'story': return drawStory(s, picture)
    case 'steps': return drawSteps(s, picture)
    case 'compare': return drawCompare(s, picture)
    case 'bars': return drawBars(s, picture)
    case 'formula': return drawFormula(s, picture)
    case 'schedule': return drawSchedule(s, picture)
    case 'decision': return drawDecision(s, picture)
    case 'question': return drawQuestion(s, picture)
  }
}

/** Draws one scene at `time` seconds from its start. The preview and the finished video both use this. */
export function drawScene(c: Canvas2D, plan: VideoPlan, index: number, timing: SceneTiming, time: number): void {
  const scene = plan.scenes[index]
  if (!scene) return
  c.save()
  c.globalAlpha = 1
  const stage = new Stage(c, plan.palette, plan.language, time, timing.duration, timing.cues)
  stage.backdrop()
  const last = index === plan.scenes.length - 1
  const out = last ? 1 : Math.min(1, Math.max(0, (timing.duration - time) / FADE))
  c.globalAlpha = Math.min(1, time / FADE + (index === 0 ? 1 : 0)) * out
  drawPicture(stage, scene.picture)
  c.restore()
}

/** Draws the whole video at `time` seconds. */
export function drawAt(c: Canvas2D, plan: VideoPlan, timings: readonly SceneTiming[], time: number): void {
  let index = timings.findIndex(t => time < t.start + t.duration)
  if (index < 0) index = timings.length - 1
  const timing = timings[index]
  if (timing) drawScene(c, plan, index, timing, Math.min(time - timing.start, timing.duration))
  else c.clearRect(0, 0, WIDTH, HEIGHT)
}
