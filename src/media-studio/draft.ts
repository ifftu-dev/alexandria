// Places scenes an AI model drafted into a plan.
import { doubtful, type Working } from './numbers'
import { MAX_SCENES, PlanError, readPlan, type Scene, type VideoPlan } from './model'

interface Drafted { title: string, narration: string, picture: Scene['picture'], workings: Working[] }

/** The drafted scenes as the plan holds them, with their doubtful numbers. */
function readDraft(reply: unknown, lesson: string, plan: VideoPlan): Scene[] {
  const scenes = (reply as { scenes?: unknown } | null)?.scenes
  if (!Array.isArray(scenes) || !scenes.length) throw new PlanError('the draft has no scenes')
  const drafted = scenes as Drafted[]
  const checked = readPlan({ ...plan, scenes: drafted.map(scene => ({ ...scene, id: crypto.randomUUID(), locked: false, doubts: undefined, recording: undefined })) })
  return checked.scenes.map((scene, i) => {
    const doubts = doubtful(scene, lesson, drafted[i]!.workings ?? [])
    return doubts.length ? { ...scene, doubts } : scene
  })
}

/** A new draft of the whole video. Locked scenes stay, each in its place. */
export function placeScenes(plan: VideoPlan, reply: unknown, lesson: string): Scene[] {
  const kept = plan.scenes.flatMap((scene, index) => (scene.locked ? [{ scene, index }] : []))
  const scenes = readDraft(reply, lesson, plan).slice(0, MAX_SCENES - kept.length)
  for (const { scene, index } of kept) scenes.splice(index, 0, scene)
  return scenes
}

/** A new draft of one scene, in place of the one it was asked for. */
export function placeScene(plan: VideoPlan, id: string, reply: unknown, lesson: string): Scene[] {
  const [drafted] = readDraft(reply, lesson, plan)
  return plan.scenes.map(scene => (scene.id === id && !scene.locked ? drafted! : scene))
}
