import { readFile } from 'node:fs/promises'
import { expect, test } from '@playwright/test'
import { packageRefusal, packageResponse, pluginError, pluginResponse } from './contentLimits'

// The responses the browser checks are served against what the scheme handlers
// answer for the same files (`served-responses.json`, written by the test of
// the same name in `untrusted_page.rs`).

interface Recorded { file: string, text: string, package: Answer, plugin: Answer }
interface Answer { type: string, policy: string, body: string }

test('the checks serve what the handlers serve', async () => {
  const recorded = JSON.parse(await readFile(new URL('./served-responses.json', import.meta.url), 'utf8')) as Recorded[]
  expect(recorded.length).toBeGreaterThan(5)
  for (const { file, text, ...answers } of recorded) {
    const missing = file === 'missing.html'
    const fromPackage = missing ? await packageRefusal() : await packageResponse(file, Buffer.from(text), 'PREFIX')
    const fromPlugin = missing ? await pluginError() : await pluginResponse(file, Buffer.from(text), 'OWN')
    const answer = (served: typeof fromPackage): Answer => ({
      type: served.contentType,
      policy: served.headers['Content-Security-Policy'] ?? '',
      body: String(served.body).replace(/<script nonce="harness">[\s\S]*?<\/script>/, 'BOOTSTRAP'),
    })
    expect(answer(fromPackage), file).toEqual(answers.package)
    expect(answer(fromPlugin), file).toEqual(answers.plugin)
  }
})
