#!/usr/bin/env node
// Rebuild the open-licence lesson clips used by the example courses.
//
// Reads demo-world/content/open-videos.json, downloads each source file, checks
// its SHA-1, and writes one silent clip per entry to demo-world/content/videos/.
// The clip's duration, width and height are recorded back into the JSON.
// Requires FFmpeg with libx264 and libvpx-vp9.
//
// Usage: node scripts/generate-open-videos.mjs [--sources <dir>] [video-id ...]
//
// Sources are kept in <dir> (default: a folder in the system temp directory)
// under their SHA-1, so a second run downloads nothing.

import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const CONTENT = resolve(import.meta.dirname, '../demo-world/content')
const SPEC = join(CONTENT, 'open-videos.json')
const ENCODERS = {
  mp4: ['-c:v', 'libx264', '-preset', 'veryslow', '-profile:v', 'high', '-movflags', '+faststart'],
  webm: ['-c:v', 'libvpx-vp9', '-b:v', '0', '-deadline', 'good', '-cpu-used', '1', '-row-mt', '1'],
}

const args = process.argv.slice(2)
const at = args.indexOf('--sources')
const sources = at < 0 ? join(tmpdir(), 'open-video-sources') : resolve(args.splice(at, 2)[1])
mkdirSync(sources, { recursive: true })

async function download(source) {
  const file = join(sources, source.sha1)
  if (!existsSync(file)) {
    const response = await fetch(source.file, { headers: { 'user-agent': 'open-course-media-build/1.0' } })
    if (!response.ok) throw new Error(`${source.file}: HTTP ${response.status}`)
    const bytes = Buffer.from(await response.arrayBuffer())
    const sha1 = createHash('sha1').update(bytes).digest('hex')
    if (sha1 !== source.sha1) throw new Error(`${source.file}: SHA-1 is ${sha1}, expected ${source.sha1}`)
    writeFileSync(file, bytes)
  }
  return file
}

/** Join the kept parts, then change speed, crop, size and frame rate. */
function filter({ parts, slow = 1, crop, width, height, scaler = 'lanczos', fps }) {
  const cuts = parts.map(([from, to], n) => `[0:v]trim=${from}:${to},setpts=PTS-STARTPTS[p${n}]`)
  const joined = `${parts.map((_, n) => `[p${n}]`).join('')}concat=n=${parts.length}:v=1:a=0`
  const finish = [`setpts=${slow}*PTS`, ...(crop ? [`crop=${crop}`] : []), `scale=${width}:${height}:flags=${scaler}`, 'setsar=1', `fps=${fps}`, 'format=yuv420p']
  return [...cuts, `${joined},${finish.join(',')}[out]`].join(';')
}

const spec = JSON.parse(readFileSync(SPEC, 'utf8'))
const only = new Set(args)
for (const video of spec.videos.filter(v => !only.size || only.has(v.id))) {
  const { build } = video
  const input = await download(spec.sources[video.source])
  const output = join(CONTENT, 'videos', `${video.id}.${video.format}`)
  execFileSync('ffmpeg', [
    '-nostdin', '-v', 'error', '-y', '-i', input,
    '-filter_complex', filter(build), '-map', '[out]', '-an', '-map_metadata', '-1', '-fflags', '+bitexact',
    ...ENCODERS[video.format], '-crf', String(build.crf), '-g', String(build.fps * 4), output,
  ], { stdio: ['ignore', 'ignore', 'inherit'] })
  const probe = JSON.parse(execFileSync('ffprobe', ['-v', 'error', '-of', 'json', '-show_entries', 'format=duration:stream=codec_type,width,height', output]).toString())
  if (probe.streams.length !== 1) throw new Error(`${video.id}: expected one silent video stream`)
  video.duration_seconds = Math.round(Number(probe.format.duration))
  video.width = probe.streams[0].width
  video.height = probe.streams[0].height
  console.log(`${video.id}: ${video.duration_seconds}s ${video.width}x${video.height}`)
}
writeFileSync(SPEC, `${JSON.stringify(spec, null, 2)}\n`)
