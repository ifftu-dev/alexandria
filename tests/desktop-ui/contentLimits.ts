import { readFile } from 'node:fs/promises'

// Plugin and package files as the scheme handlers serve them. The browser
// checks cannot run the handlers, so this builds the same responses from the
// same scripts and policies, read from their sources.
// `served-responses.json`, which the handlers themselves write
// (`untrusted_page.rs`), holds the two to each other (`served-responses.spec.ts`).

const source = (path: string) => readFile(new URL(`../../src-tauri/src/${path}`, import.meta.url), 'utf8')

const withLimits = async (script: string) =>
  `(function () {\n'use strict';\n${await source('network_interfaces.js')}${await source('content_limits.js')}${script}})();\n`

const packageBootstrap = async () => withLimits(await source('package_serving/bootstrap.js'))
export const pluginBootstrap = async () => withLimits(await source('plugins/bootstrap.js'))

/**
 * Which limits a response has. `app`: all of them. `no trusted types`: as an
 * engine without Trusted Types takes it, which ignores those directives (see
 * `withoutTrustedTypes`). `none`: the file as it is under the rest of the
 * policy, for the controls.
 */
export type Limits = 'app' | 'no trusted types' | 'none'

/** Takes Trusted Types away from a page's every frame, to go with `no trusted types`. */
export const withoutTrustedTypes = () => {
  Reflect.deleteProperty(window, 'trustedTypes')
  Reflect.deleteProperty(Window.prototype, 'trustedTypes')
}

/** The markup rules the handlers apply to what they serve, from the script that applies them in the page. */
async function inertMarkup(markup: string): Promise<string> {
  const read = new Function(`${await source('content_limits.js')}; return readMarkup`)() as (text: string) => { markup: string }
  return read(markup).markup
}

/** `script` as the document's first element, after a doctype and what may stand before one. */
function insertFirst(page: string, script: string): string {
  const start = /^\uFEFF?(?:\s|<!--[\s\S]*?-->|<\?[^>]*>)*<!doctype[^>]*>/i.exec(page)?.[0]
    ?? (page.startsWith('\uFEFF') ? '\uFEFF' : '')
  return start + script + page.slice(start.length)
}

/** A string constant from a Rust source. */
export async function constant(path: string, name: string): Promise<string> {
  const found = new RegExp(`const ${name}: &str = "((?:[^"\\\\]|\\\\[\\s\\S])*)";`).exec(await source(path))
  if (found?.[1] === undefined) throw new Error(`${name} not found in ${path}`)
  return found[1].replace(/\\\n\s*/g, '')
}

/** A constant of one or more `(directive, value)` pairs from a Rust source. */
async function directives(path: string, name: string): Promise<[string, string][]> {
  const text = await source(path)
  const found = new RegExp(`const ${name}: [^=]*= ([\\s\\S]*?);\\n`).exec(text)?.[1]
  if (found === undefined) throw new Error(`${name} not found in ${path}`)
  const pairs: [string, string][] = []
  for (const [, directive, value] of found.matchAll(/\(\s*("[^"]*"|[A-Z_]+)\s*,\s*"([^"]*)"\s*,?\s*\)/g)) {
    pairs.push([directive!.startsWith('"') ? directive!.slice(1, -1) : await constant(path, directive!), value!])
  }
  return pairs
}

const join = (pairs: [string, string][]) => pairs.map(pair => pair.filter(Boolean).join(' ')).join('; ')

const trustedTypes = async (limits: Limits) => limits === 'app' ? directives('untrusted_page.rs', 'TRUSTED_TYPES') : []
const notADocument = () => directives('untrusted_page.rs', 'NOT_A_DOCUMENT')

const extension = (path: string) => /\.([^./]+)$/.exec(path)?.[1]?.toLowerCase() ?? ''

const TYPES: Record<string, string> = {
  css: 'text/css', wav: 'audio/wav', png: 'image/png', json: 'application/json', txt: 'text/plain', wasm: 'application/wasm',
}

interface Served { body: string | Buffer, contentType: string, headers: Record<string, string> }

/** One file of a package, as `package_serving/handler.rs` serves it under `prefix`. */
export async function packageResponse(
  path: string, body: Buffer, prefix: string, options: { endpointPort?: string, limits?: Limits } = {},
): Promise<Served> {
  const limits = options.limits ?? 'app'
  const handler = 'package_serving/handler.rs'
  const type = extension(path)
  const isPage = type === 'html' || type === 'htm'
  const isDrawing = type === 'svg'
  const extra = isPage || type === 'pdf' ? await trustedTypes(limits)
    : type === 'js' || type === 'mjs' ? await notADocument()
      : await directives(handler, 'SANDBOXED_POLICY_EXTRA')
  const policy = [...await directives(handler, 'CONTENT_POLICY'), ...(limits === 'none' ? [] : extra)].map(([name, value]): [string, string] =>
    name === 'connect-src' && options.endpointPort !== undefined ? [name, `${value} http://127.0.0.1:${options.endpointPort}`] : [name, value])
  let content: string | Buffer = path === '_alexandria/bootstrap.js' ? await packageBootstrap() : body
  if ((isPage || isDrawing) && limits !== 'none') content = await inertMarkup(body.toString('utf8'))
  if (isPage && limits !== 'none') content = insertFirst(String(content), `<script src="/${prefix}/_alexandria/bootstrap.js"></script>`)
  return {
    body: content,
    contentType: isPage ? 'text/html'
      : isDrawing ? 'image/svg+xml'
        : type === 'js' || type === 'mjs' ? 'text/javascript'
          : type === 'pdf' ? 'application/pdf'
            : TYPES[type] ?? 'application/octet-stream',
    headers: { 'Content-Security-Policy': join(policy), 'Permissions-Policy': await constant(handler, 'PERMISSIONS_POLICY') },
  }
}

/** What the package handler answers for anything it does not serve. */
export async function packageRefusal() {
  const { headers } = await packageResponse('refusal.txt', Buffer.alloc(0), '')
  return { status: 404, body: '', contentType: 'text/plain', headers }
}

/** One file of a plugin, as `plugins/asset_protocol.rs` serves it: `own` is where the plugin's files are. */
export async function pluginResponse(path: string, body: Buffer, own: string, limits: Limits = 'app'): Promise<Served> {
  const handler = 'plugins/asset_protocol.rs'
  const type = extension(path)
  const isPage = type === 'html' || type === 'htm'
  const isScript = type === 'js' || type === 'mjs'
  const nonce = 'harness'
  const pagePolicy = (await constant(handler, 'PAGE_POLICY')).replace(/\{own\}/g, own).replace(/\{nonce\}/g, nonce)
  const policy = isPage ? [pagePolicy, join(await trustedTypes(limits))].filter(Boolean).join('; ')
    : isScript ? `${pagePolicy}; ${join(await notADocument())}`
      : limits === 'none' ? '' : await constant(handler, 'INERT_POLICY')
  let content: string | Buffer = body
  if ((isPage || type === 'svg') && limits !== 'none') content = await inertMarkup(body.toString('utf8'))
  if (isPage && limits !== 'none') content = insertFirst(String(content), `<script nonce="${nonce}">${await pluginBootstrap()}</script>`)
  return {
    body: content,
    contentType: isPage ? 'text/html; charset=utf-8'
      : isScript ? 'application/javascript; charset=utf-8'
        : type === 'svg' ? 'image/svg+xml'
          : type === 'css' || type === 'txt' || type === 'json' ? `${TYPES[type]}; charset=utf-8`
            : TYPES[type] ?? 'application/octet-stream',
    headers: { 'Access-Control-Allow-Origin': '*', ...(policy ? { 'Content-Security-Policy': policy } : {}) },
  }
}

/** What the plugin handler answers for anything it does not serve. */
export const pluginError = async () => ({ status: 404, ...await pluginResponse('error.txt', Buffer.from('plugin asset not found'), '') })
