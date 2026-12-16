// 試験で使うサーバーとブラウザ、画面の操作。
import { createReadStream } from 'node:fs'
import { mkdtemp, readFile, rm } from 'node:fs/promises'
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

// dev のページと同じ決まりで読めるかも、一緒に確かめる
const caddy = await readFile(new URL('../../../deploy/Caddyfile', import.meta.url), 'utf8')
const [, policy] = caddy.match(/Content-Security-Policy "(.+)"/)
const [, checked] = caddy.match(/\?Cache-Control "(.+)"/)
const [, kept] = caddy.match(/@fonts Cache-Control "(.+)"/)

/**
 * `asked` に、頼まれたファイルの名前が順に入る。
 * `answer(name)` が返すもので、応答を変える：'hold'（`held` に入れて待たせる。送るか切るかは試験が決める）、
 * 数（その状態で失敗）、文字列（別の中身）、ほか（ふつうに配る）
 */
export const serve = async () => {
  const state = { asked: [], held: [], answer: () => undefined }
  const server = createServer((request, response) => {
    const { pathname } = new URL(request.url, 'http://localhost')
    const name = pathname === '/' ? 'index.html' : pathname.slice(1)
    state.asked.push(name)
    const headers = {
      'content-type': types[extname(name)] ?? 'application/octet-stream',
      'content-security-policy': policy,
      'cache-control': checked,
    }
    const send = () =>
      createReadStream(join(dist, name))
        .on('open', () => response.writeHead(200, name.startsWith('fonts/') ? { ...headers, 'cache-control': kept } : headers))
        .on('error', () => response.writeHead(404).end())
        .pipe(response)
    const answer = state.answer(name)
    if (answer === 'hold') state.held.push({ send, cut: () => response.destroy() })
    else if (typeof answer === 'number') response.writeHead(answer).end()
    else if (typeof answer === 'string') response.writeHead(200, headers).end(answer)
    else send()
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address()
  return Object.assign(state, {
    port,
    url: `http://127.0.0.1:${port}`,
    fonts: () => state.asked.filter((name) => name.startsWith('fonts/')),
    parts: () => state.asked.filter((name) => name.startsWith('fonts/part-')),
    reset: () => Object.assign(state, { asked: [], held: [], answer: () => undefined }),
    close: () => server.close(),
  })
}

/** 保存したものがディスクに残るブラウザ。 */
export const launch = async (options = {}) => {
  const path = await mkdtemp(join(process.env.PROFILE_DIR ?? tmpdir(), 'fuminel-web-'))
  const start = () => chromium.launchPersistentContext(path, {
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
  let context = await start()
  /** ブラウザを閉じて、同じ端末で開き直す。 */
  const restart = async () => {
    await context.close()
    return (context = await start())
  }
  const close = async () => {
    await context.close()
    await rm(path, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 })
  }
  return { context, restart, close }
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
    await this.page.waitForSelector('#loading', { state: 'detached' })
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
    const end = Date.now() + timeout
    for (;;) {
      const now = await this.probe()
      if (test(now)) return now
      if (Date.now() > end) throw new Error(`${test} にならない：${JSON.stringify(now)}`)
      await new Promise((done) => setTimeout(done, 20))
    }
  }

  saved() {
    return this.until((now) => now.saved)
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

// 裏の処理を、壊れたまねをするものに替える
export const faulty = async (context, code) => {
  const worker = await readFile(new URL('../../platform-web/web/worker.js', import.meta.url), 'utf8')
  await context.route('**/worker.js', (route) =>
    route.fulfill({ contentType: 'text/javascript', body: `${worker.replace('try {', `${code}\ntry {`)}` }),
  )
}
export const channel = `const channel = new BroadcastChannel('faults')`
export const tell = (screen, message) =>
  screen.page.evaluate((message) => {
    const channel = new BroadcastChannel('faults')
    channel.postMessage(message)
    channel.close()
  }, message)

/** `tell` で何か伝えると、裏の処理が止まる。 */
export const killable = `${channel}
  channel.onmessage = () => { throw new Error('試験のために止める') }`
