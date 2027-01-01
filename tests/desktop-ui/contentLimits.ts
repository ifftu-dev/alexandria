import { readFile } from 'node:fs/promises'

// The scripts plugin and package pages are served with, put together from
// their sources as `untrusted_page.rs` does, so the browser checks run what
// the app runs.

const source = (path: string) => readFile(new URL(`../../src-tauri/src/${path}`, import.meta.url), 'utf8')

const withLimits = async (script: string) => `(function () {\n'use strict';\n${await source('content_limits.js')}${script}})();\n`

export const packageBootstrap = async () => withLimits(await source('package_serving/bootstrap.js'))
export const pluginBootstrap = async () => withLimits(await source('plugins/bootstrap.js'))

/** The markup rules the handlers apply to what they serve, from the script that applies them in the page. */
export async function inertMarkup(markup: string): Promise<string> {
  const read = new Function(`${await source('content_limits.js')}; return readMarkup`)() as (text: string) => { markup: string }
  return read(markup).markup
}

/** A policy constant from the plugin scheme handler. */
export async function pluginPolicy(name: string): Promise<string> {
  const found = new RegExp(`const ${name}: &str = "((?:[^"\\\\]|\\\\[\\s\\S])*)";`).exec(await source('plugins/asset_protocol.rs'))
  if (found?.[1] === undefined) throw new Error(`${name} not found in asset_protocol.rs`)
  return found[1].replace(/\\\n\s*/g, '')
}

/**
 * One response of the plugin scheme as the handler builds it: `own` is where
 * the plugin's files are.
 */
export async function pluginResponse(path: string, body: Buffer, own: string) {
  const isPage = path.endsWith('.html')
  const isScript = path.endsWith('.js')
  const nonce = 'harness'
  const pagePolicy = (await pluginPolicy('PAGE_POLICY')).replace(/\{own\}/g, own).replace(/\{nonce\}/g, nonce)
  const policy = isPage ? pagePolicy + await pluginPolicy('PAGE_POLICY_EXTRA') : isScript ? pagePolicy : await pluginPolicy('INERT_POLICY')
  let content: string | Buffer = body
  if (isPage) {
    const script = `<script nonce="${nonce}">${await pluginBootstrap()}</script>`
    const page = await inertMarkup(body.toString('utf8'))
    const doctype = /^\s*<!doctype[^>]*>/i.exec(page)?.[0] ?? ''
    content = doctype + script + page.slice(doctype.length)
  }
  return {
    body: content,
    contentType: isPage ? 'text/html; charset=utf-8'
      : isScript ? 'application/javascript'
        : path.endsWith('.css') ? 'text/css'
          : path.endsWith('.svg') ? 'image/svg+xml'
            : 'text/plain',
    headers: { 'Content-Security-Policy': policy, 'Access-Control-Allow-Origin': '*' },
  }
}
