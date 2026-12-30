import * as tf from '@tensorflow/tfjs-core'
import '@tensorflow/tfjs-backend-webgl'
import '@tensorflow/tfjs-backend-cpu'
import { loadGraphModel } from '@tensorflow/tfjs-converter'
import graph from 'pose-graph'
import weights from 'pose-weights'
import { FULL_FRAME, cropAround } from '../ui/motion.js'

/** Compile the model's GPU programs off the main thread. Left to the first
 *  picture, a device that has not run them before (they are cached after that)
 *  freezes for as long as the compiler takes, 12 seconds on a fast laptop. */
async function compile(model, canvas) {
  let output, read
  tf.env().set('ENGINE_COMPILE_ONLY', true)
  try {
    output = tf.tidy(() =>
      model.execute(tf.expandDims(tf.browser.fromPixels(canvas), 0)),
    )
    // Reading the result has a program of its own. The numbers are garbage.
    read = output.data()
  } finally {
    tf.env().set('ENGINE_COMPILE_ONLY', false)
  }
  await read
  output.dispose()
  const start = performance.now()
  await tf.backend().checkCompileCompletionAsync()
  tf.backend().getUniformLocations()
  // On WebKit the first draw still builds Metal pipelines. Reading that
  // draw back immediately blocks even fenceSync, freezing the live preview.
  // Submit a blank frame without a readback and let the GPU work while the
  // UI paints. Only a cold compile needs this. Its duration estimates the
  // pipeline work (roughly 1.6x here), never a correctness requirement.
  const compileMs = performance.now() - start
  if (compileMs < 100 || !navigator.vendor?.includes('Apple')) return
  await tf.nextFrame()
  tf.tidy(() => {
    model.execute(tf.expandDims(tf.browser.fromPixels(canvas), 0))
  })
  tf.backend().gpgpu.gl.flush()
  await new Promise(resolve => setTimeout(resolve, Math.min(compileMs * 1.65, 2500)))
}

export async function openDetector() {
  if (!(await tf.setBackend('webgl'))) await tf.setBackend('cpu')
  const model = await loadGraphModel(
    tf.io.fromMemory({
      modelTopology: graph.modelTopology,
      weightSpecs: graph.weightsManifest[0].weights,
      weightData: weights.buffer,
    }),
  )
  const size = 256
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = size
  const ctx = canvas.getContext('2d', { willReadFrequently: true })
  if (tf.getBackend() === 'webgl') await compile(model, canvas)
  let crop = FULL_FRAME
  return {
    // Keypoints are [x, y, score]: x and y on a 0–1000 square that letterboxes the camera frame,
    // which preserves angles on portrait and landscape cameras, and score from 0 to 100.
    async detect(video) {
      // One unit of that square in video pixels, and where the frame's corner lies on it.
      const unit = Math.max(video.videoWidth, video.videoHeight) / 1000
      const left = (1000 - video.videoWidth / unit) / 2
      const top = (1000 - video.videoHeight / unit) / 2
      const { x, y, size: span } = crop
      const zoom = size / span
      ctx.resetTransform()
      ctx.fillStyle = 'black'
      ctx.fillRect(0, 0, size, size)
      ctx.setTransform(
        zoom / unit,
        0,
        0,
        zoom / unit,
        (left - x) * zoom,
        (top - y) * zoom,
      )
      ctx.drawImage(video, 0, 0, video.videoWidth, video.videoHeight)
      const output = tf.tidy(() =>
        model.execute(tf.expandDims(tf.browser.fromPixels(canvas), 0)),
      )
      try {
        const data = await output.data()
        const pose = Array.from({ length: 17 }, (_, i) => [
          x + data[3 * i + 1] * span,
          y + data[3 * i] * span,
          Math.round(data[3 * i + 2] * 100),
        ])
        crop = cropAround(pose)
        return pose
      } finally {
        output.dispose()
      }
    },
    close() {
      model.dispose()
    },
  }
}
