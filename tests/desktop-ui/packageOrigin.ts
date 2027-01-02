import { readFile } from 'node:fs/promises'
import type { Page } from '@playwright/test'
import { packageRefusal, packageResponse } from './contentLimits'

// Serves the package origin the fake hosts hand out (`launch-N/` under
// `http://scorm-package.test`) from a fixture package on disk (the player
// fixture unless told otherwise), as
// the package player spec does: reserved files from the app's serving
// directory and every response as the scheme handler answers
// (`packageResponse`). Any other request is refused and recorded.

export const PACKAGE_ORIGIN = 'http://scorm-package.test'
const serving = new URL('../../src-tauri/src/package_serving/', import.meta.url)
const reserved: Record<string, URL> = {
  'clear.html': new URL('clear.html', serving),
  'wrapper.html': new URL('wrapper.html', serving),
  'wrapper.js': new URL('wrapper.js', serving),
  'scorm12.min.js': new URL('../../resources/scorm-again/scorm12.min.js', serving),
  'scorm2004.min.js': new URL('../../resources/scorm-again/scorm2004.min.js', serving),
}

export async function servePackageOrigin(page: Page, fixture = 'package-player') {
  const packageFiles = new URL(`./${fixture}/package/`, import.meta.url)
  const refused: string[] = []
  await page.route('**/*', async (route) => {
    const url = new URL(route.request().url())
    if (url.hostname === '127.0.0.1') return route.continue()
    const match = url.origin === PACKAGE_ORIGIN ? /^\/(launch-\d+)\/(.+)$/.exec(url.pathname) : null
    if (!match) {
      refused.push(url.href)
      return route.abort()
    }
    const [, prefix, path] = match as unknown as [string, string, string]
    const file = path.startsWith('_alexandria/') ? reserved[path.slice('_alexandria/'.length)] : new URL(path, packageFiles)
    let body: Buffer
    try {
      if (path === '_alexandria/bootstrap.js') body = Buffer.alloc(0)
      else if (!file) throw new Error('not reserved')
      else body = await readFile(file)
    } catch {
      refused.push(url.href)
      return route.fulfill(await packageRefusal())
    }
    await route.fulfill(await packageResponse(path, body, prefix))
  })
  return { refused }
}
