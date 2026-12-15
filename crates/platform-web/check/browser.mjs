// 試験で使うサーバーとブラウザ。
import { createReadStream } from 'node:fs'
import { mkdtemp, rm } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import * as playwright from 'playwright'

const target = process.env.CARGO_TARGET_DIR ?? fileURLToPath(new URL('../../../target', import.meta.url))
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm' }

/** `tell` は、ページが /tell に送ったものを受け取る。 */
export const serve = async (tell) => {
  const server = createServer((request, response) => {
    const { pathname, searchParams } = new URL(request.url, 'http://localhost')
    if (tell && pathname === '/tell') {
      tell(searchParams)
      return response.writeHead(204).end()
    }
    const name = pathname === '/' ? 'index.html' : pathname.slice(1)
    createReadStream(join(target, 'platform-web', name))
      .on('open', () => response.writeHead(200, { 'content-type': types[extname(name)] }))
      .on('error', () => response.writeHead(404).end())
      .pipe(response)
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  return server
}

/** 中身をディスクに残す、空のプロフィール。 */
export const profile = async () => {
  const path = await mkdtemp(join(process.env.PROFILE_DIR ?? tmpdir(), 'fuminel-storage-'))
  return { path, remove: () => rm(path, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }) }
}

/** BROWSER に firefox か webkit を渡すと、Chromium の代わりに使う。 */
export const engine = process.env.BROWSER ?? 'chromium'

export const launch = (path, args = []) =>
  playwright[engine].launchPersistentContext(path, engine === 'chromium' ? { channel: 'chromium', args } : {})

const states = (page) => page.evaluate(() => window.app.state())

export const open = async (context, url, query = {}) => {
  const page = await context.newPage()
  await page.goto(`${url}/?${new URLSearchParams(query)}`)
  await ready(page)
  return page
}

export const ready = async (page) => {
  await page.waitForFunction(() => window.app && window.app.state()[0] !== 'opening')
  return states(page)
}

export const until = (page, access) =>
  page.waitForFunction((access) => window.app.state()[0] === access, access)

export const saved = (page) => page.waitForFunction(() => window.app.state()[1])

export const state = async (page) => {
  const [access, saved, problem] = await states(page)
  return { access, saved, problem }
}

export const text = (page) => page.evaluate(() => window.app.text())
export const type = (page, text) => page.evaluate((text) => window.app.type_text(text), text)
export const takeOver = (page) => page.evaluate(() => window.app.take_over())
