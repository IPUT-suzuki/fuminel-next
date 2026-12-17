// 試験で使うサーバーとブラウザ。
import { createReadStream } from 'node:fs'
import { mkdtemp, readFile, rm } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import * as playwright from 'playwright'
import { collectScript } from '../../../scripts/browser/env/collect.mjs'
import { backend, env } from '../../../scripts/browser/env/index.mjs'
import { describe } from '../../../scripts/browser/suite.mjs'

const target = process.env.CARGO_TARGET_DIR ?? fileURLToPath(new URL('../../../target', import.meta.url))
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm' }

/** BROWSER に firefox か webkit を渡すと、Chromium の代わりに使う。 */
export const engine = process.env.BROWSER ?? 'chromium'
/** 環境（`CHECK_ENV`）ごとの動かし方。Playwright の Chromium 以外（Firefox・WebKit）を使うときは持たない。 */
const driver = engine === 'chromium' ? await backend(playwright, env.name) : undefined
// 使った版を、要約に書く
describe({ ブラウザ: driver ? driver.version() : engine, ...driver?.notes })

/** `tell` は、ページが /tell に送ったものを受け取る。 */
export const serve = async (tell) => {
  const server = createServer((request, response) => {
    const { pathname, searchParams } = new URL(request.url, 'http://localhost')
    if (tell && pathname === '/tell') {
      tell(searchParams)
      return response.writeHead(204).end()
    }
    const name = pathname === '/' ? 'index.html' : pathname.slice(1)
    // WebDriver の環境は、エラーなどを貯める台本を頭に差し込む（scripts/browser/env/collect.mjs）
    if (name === '__check/collect.js') return response.writeHead(200, { 'content-type': 'text/javascript' }).end(collectScript)
    if (driver?.webdriver && name === 'index.html') {
      return readFile(join(target, 'platform-web', name), 'utf8').then(
        (html) => response.writeHead(200, { 'content-type': types['.html'] }).end(html.replace(/(<html[^>]*>)/, '$1<script src="/__check/collect.js"></script>')),
        () => response.writeHead(404).end(),
      )
    }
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

/** `path` は、保存を残す場所。WebDriver の環境は、ブラウザの中に残るので使わない（同じ `path` なら、前の session を使い回す）。 */
export const launch = (path, args = []) =>
  driver?.launchKept
    ? driver.launchKept(path)
    : playwright[engine].launchPersistentContext(path, engine === 'chromium' ? { channel: 'chromium', args } : {})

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
/** 打ってみる。書けないタブなら偽。 */
export const tryType = (page, text) => page.evaluate((text) => window.app.type_text(text), text)
/** 打つ。書けなければ失敗にする。気付かずに進むと、打ったつもりで試すことになる。 */
export const type = async (page, text) => {
  if (!(await tryType(page, text))) throw new Error(`書けないときに打った：${text}`)
}
export const takeOver = (page) => page.evaluate(() => window.app.take_over())

// --- 本棚 ---

/** 本棚を開いたページ。`work` を渡すと、その作品も開く。渡さなければ本棚だけ。 */
export const openShelf = async (context, url, query = {}) => {
  const page = await context.newPage()
  const nowork = 'work' in query ? {} : { nowork: '1' }
  await page.goto(`${url}/?${new URLSearchParams({ shelf: '1', ...nowork, ...query })}`)
  await page.waitForFunction(() => window.app && window.app.shelf_state()[0] !== 'opening')
  // 作品は別の裏の処理が開くので、本棚よりあとになることがある
  if ('work' in query) await ready(page)
  return page
}

const toRow = ([name, title, count, changed, opened, missing]) => ({ name, title, count, changed, opened, missing })

export const shelfRows = async (page, trash = false) =>
  (await page.evaluate((trash) => (trash ? window.app.shelf_trash_rows() : window.app.shelf_rows()), trash)).map(toRow)

/** 一覧が `check` を満たすまで待つ。満たさなければ、最後の一覧を添えて失敗にする。 */
export const untilRows = async (page, check, { trash = false, timeout = 15_000 } = {}) => {
  const end = Date.now() + timeout
  for (;;) {
    const rows = await shelfRows(page, trash)
    if (check(rows)) return rows
    if (Date.now() > end) throw new Error(`一覧がそろわない：${JSON.stringify(rows)}`)
    await page.waitForTimeout(50)
  }
}

export const shelfState = async (page) => {
  const [access, saved, problem, loaded] = await page.evaluate(() => window.app.shelf_state())
  return { access, saved, problem, loaded }
}

/** 本棚に、開いている作品を写せるまで待つ（保存が済むと写せる）。 */
export const mirror = async (page, name, wrote = true, force = false) => {
  const end = Date.now() + 15_000
  while (!(await page.evaluate(([name, wrote, force]) => window.app.shelf_mirror(name, wrote, force), [name, wrote, force]))) {
    if (Date.now() > end) throw new Error(`${name} を本棚に写せない`)
    await page.waitForTimeout(50)
  }
}

/** 本棚の操作が返す、`ok` か、できなかった理由。 */
export const shelfDo = (page, operation, name) => page.evaluate(([operation, name]) => window.app[`shelf_${operation}`](name), [operation, name])

/** 完全に消す結果が届くまで待つ。 */
export const outcome = async (page, name, timeout = 20_000) => {
  const end = Date.now() + timeout
  for (;;) {
    const found = (await page.evaluate(() => window.app.shelf_outcomes())).find(([found]) => found === name)
    if (found) return found[1]
    if (Date.now() > end) throw new Error(`${name} の結果が届かない`)
    await page.waitForTimeout(50)
  }
}

export const setTitle = (page, title) => page.evaluate((title) => window.app.set_title(title), title)

/** 端末の置き場にある作品のフォルダの名前。 */
export const folders = (page) =>
  page.evaluate(async () => {
    const root = await navigator.storage.getDirectory()
    const names = []
    try {
      const works = await root.getDirectoryHandle('works')
      for await (const name of works.keys()) names.push(name)
    } catch (error) {
      if (error.name !== 'NotFoundError') throw error
    }
    return names.sort()
  })

/** 作品のフォルダの中のファイルの名前と大きさ。無ければ null。 */
export const files = (page, name, parent = 'works') =>
  page.evaluate(
    async ([name, parent]) => {
      const root = await navigator.storage.getDirectory()
      try {
        const directory = await (parent ? (await root.getDirectoryHandle(parent)).getDirectoryHandle(name) : root.getDirectoryHandle(name))
        const sizes = {}
        for await (const [file, handle] of directory.entries()) sizes[file] = (await handle.getFile()).size
        return sizes
      } catch (error) {
        if (error.name === 'NotFoundError') return null
        throw error
      }
    },
    [name, parent],
  )
