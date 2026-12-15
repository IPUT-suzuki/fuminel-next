// 試験で使うサーバーとブラウザ、画面の操作。
import { createReadStream } from 'node:fs'
import { mkdtemp, rm } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'

// CHECK_DIST を渡すと、別のフォルダを配る（直す前の版と比べるとき）
const dist = process.env.CHECK_DIST ?? fileURLToPath(new URL('../../../dist', import.meta.url))
const types = {
  '.html': 'text/html',
  '.css': 'text/css',
  '.js': 'text/javascript',
  '.wasm': 'application/wasm',
}

export const serve = async () => {
  const server = createServer((request, response) => {
    const { pathname } = new URL(request.url, 'http://localhost')
    const name = pathname === '/' ? 'index.html' : pathname.slice(1)
    createReadStream(join(dist, name))
      .on('open', () => response.writeHead(200, { 'content-type': types[extname(name)] ?? 'application/octet-stream' }))
      .on('error', () => response.writeHead(404).end())
      .pipe(response)
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  return server
}

/** 保存したものがディスクに残るブラウザ。 */
export const launch = async (options = {}) => {
  const path = await mkdtemp(join(process.env.PROFILE_DIR ?? tmpdir(), 'fuminel-web-'))
  const context = await chromium.launchPersistentContext(path, {
    channel: 'chromium',
    viewport: { width: 900, height: 640 },
    permissions: ['clipboard-read', 'clipboard-write'],
    ...options,
    args: [
      '--use-angle=swiftshader',
      '--enable-unsafe-swiftshader',
      '--disable-features=WebGPU',
      // https でも localhost でもないアドレス。名前を手元のサーバーに向けるだけで、外へは開かない
      '--host-resolver-rules=MAP insecure.test 127.0.0.1',
    ],
  })
  const close = async () => {
    await context.close()
    await rm(path, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 })
  }
  return { context, close }
}

/** 画面1つ。`url` に `?check` を付けて開く。 */
export class Screen {
  static async open(context, url, init) {
    const page = await context.newPage()
    if (init) await page.addInitScript(init)
    const screen = new Screen(page)
    page.on('pageerror', (error) => screen.errors.push(String(error)))
    page.on('console', (message) => {
      if (message.type() === 'error') screen.errors.push(message.text())
    })
    screen.cdp = await context.newCDPSession(page)
    await page.goto(`${url}/?check`)
    await screen.ready()
    return screen
  }

  constructor(page) {
    this.page = page
    this.errors = []
  }

  async ready() {
    await this.page.waitForFunction(() => window.fuminel && !document.getElementById('loading'))
    await this.settle()
  }

  settle() {
    return this.page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))),
    )
  }

  /** 描き終えた画面の状態。 */
  async probe() {
    await this.settle()
    return JSON.parse(await this.page.evaluate(() => window.fuminel.probe()))
  }

  text() {
    return this.page.evaluate(() => window.fuminel.text())
  }

  /** 状態が `test` を満たすまで待つ。 */
  async until(test, timeout = 15000) {
    await this.page.waitForFunction(
      (test) => new Function('now', `return ${test}`)(JSON.parse(window.fuminel.probe())),
      test,
      { timeout },
    )
    return this.probe()
  }

  saved() {
    return this.until('now.saved')
  }

  compose(text) {
    return this.cdp.send('Input.imeSetComposition', {
      text,
      selectionStart: text.length,
      selectionEnd: text.length,
    })
  }

  /** 変換を確定する。変換中でなければ、そのまま打つ。 */
  commit(text) {
    return this.cdp.send('Input.insertText', { text })
  }

  /** ブラウザの貼り付けと同じ出来事を送る。長い文を、クリップボードを通さずに入れる。 */
  async paste(text) {
    await this.page.evaluate((text) => {
      const data = new DataTransfer()
      data.setData('text/plain', text)
      const event = new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true })
      document.querySelector('textarea').dispatchEvent(event)
    }, text)
    await this.settle()
  }

  press(...keys) {
    return keys.reduce((before, key) => before.then(() => this.page.keyboard.press(key)), Promise.resolve())
  }
}
