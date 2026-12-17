// 試験で使うサーバーとブラウザ、画面の操作。
import { createReadStream } from 'node:fs'
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { execFileSync } from 'node:child_process'
import { _android, chromium } from 'playwright'
import { slack } from '../../../scripts/browser/suite.mjs'

/**
 * 試作（#239）：試験を動かす環境。chromium（既定）、safari（macOS の safaridriver）、android（adb でつないだ端末の Chrome）。
 */
export const env = process.env.CHECK_ENV ?? 'chromium'
const webdriver = env === 'safari' ? await import('./env/webdriver.mjs') : null
let device
const android = async () => {
  if (!device) {
    ;[device] = await _android.devices()
    if (!device) throw new Error('adb でつないだ Android の端末が無い')
  }
  return device
}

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
const [, versioned] = caddy.match(/@versioned Cache-Control "(.+)"/)
const [, booted] = caddy.match(/@boot Cache-Control "(.+)"/)
/** 版の番号のフォルダ（v/<番号>/）の中の名前。 */
const inVersion = /^v\/[0-9a-f]{16}\//

/**
 * `asked` に、頼まれたファイルの名前が順に入る。版のフォルダ（v/<番号>/）の中のものは、フォルダを除いた名前で入る。
 * フォルダも含めた名前は `raw` に入る。`root` を替えると、以後はそちらのフォルダを配る（版の入れ替えのまね）。
 * `answer(name)` が返すもので、応答を変える：'hold'（`held` に入れて待たせる。送るか切るかは試験が決める）、
 * 数（その状態で失敗）、文字列（別の中身）、ほか（ふつうに配る）
 */
export const serve = async () => {
  const state = { asked: [], raw: [], held: [], root: dist, answer: () => undefined }
  const server = createServer((request, response) => {
    const { pathname, searchParams } = new URL(request.url, 'http://localhost')
    const name = pathname === '/' ? 'index.html' : pathname.slice(1)
    state.raw.push(name)
    state.asked.push(name.replace(inVersion, ''))
    const headers = {
      'content-type': types[extname(name)] ?? 'application/octet-stream',
      'content-security-policy': policy,
      'cache-control': checked,
    }
    const send = () =>
      createReadStream(join(state.root, name))
        .on('open', () => {
          const cache = name.startsWith('fonts/') ? kept : inVersion.test(name) ? versioned : name === 'boot.js' && searchParams.has('v') ? booted : null
          response.writeHead(200, cache ? { ...headers, 'cache-control': cache } : headers)
        })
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
  // Android の端末から、同じ 127.0.0.1:<port> で開けるようにする（localhost なので、https でなくても OPFS が使える）
  if (env === 'android') execFileSync('adb', ['reverse', `tcp:${port}`, `tcp:${port}`])
  return Object.assign(state, {
    port,
    url: `http://127.0.0.1:${port}`,
    fonts: () => state.asked.filter((name) => name.startsWith('fonts/')),
    parts: () => state.asked.filter((name) => name.startsWith('fonts/part-')),
    reset: () => Object.assign(state, { asked: [], raw: [], held: [], root: dist, answer: () => undefined }),
    dist,
    close: () => server.close(),
  })
}

const OPTIONS = { viewport: { width: 900, height: 640 }, permissions: ['clipboard-read', 'clipboard-write'] }
const ARGS = [
  '--use-angle=swiftshader',
  '--enable-unsafe-swiftshader',
  '--disable-features=WebGPU',
  // https でも localhost でもないアドレス。名前を手元のサーバーに向けるだけで、外へは開かない
  '--host-resolver-rules=MAP insecure.test 127.0.0.1',
]

let shared
/**
 * 1つのブラウザの中の、何も保存していない場所。閉じると、保存したものも消える。
 *
 * ブラウザを起動し直さないので、`launch` の半分の時間で済む。
 */
export const borrow = async (options) => {
  if (webdriver) return webdriver.borrow({ ...OPTIONS, ...options })
  if (env === 'android') {
    const context = await (await android()).launchBrowser({ ...OPTIONS, ...options })
    return { context, close: () => context.close() }
  }
  if (!shared?.isConnected()) shared = await chromium.launch({ channel: 'chromium', args: ARGS })
  const context = await shared.newContext({ ...OPTIONS, ...options })
  return { context, close: () => context.close() }
}

/** 保存したものがディスクに残るブラウザ。閉じて開き直せる。 */
export const launch = async ({ args = [], ...options } = {}) => {
  if (webdriver) return webdriver.launch({ ...OPTIONS, ...options })
  if (env === 'android') throw new Error('未対応：Android で閉じて開き直す')
  const path = await mkdtemp(join(process.env.PROFILE_DIR ?? tmpdir(), 'fuminel-web-'))
  const start = () =>
    chromium.launchPersistentContext(path, { channel: 'chromium', ...OPTIONS, ...options, args: [...ARGS, ...args] })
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

/**
 * 画面の拡大率を決めて開くブラウザ。
 *
 * Playwright の `deviceScaleFactor` は拡大率を装うだけで、canvas の実寸が変わらず、本物と違う崩れ方をする（#47）。
 * 途中で変えるには、ブラウザの拡大・縮小を使う。ページからは変えられないので、試験のときだけ拡張機能を入れる。
 */
export const launchScaled = async (scale) => {
  const extension = await mkdtemp(join(tmpdir(), 'fuminel-zoom-'))
  const manifest = { manifest_version: 3, name: 'zoom', version: '1', background: { service_worker: 'zoom.js' } }
  await writeFile(join(extension, 'manifest.json'), JSON.stringify(manifest))
  await writeFile(join(extension, 'zoom.js'), '')
  const { context, close } = await launch({
    viewport: null,
    args: [
      `--force-device-scale-factor=${scale}`,
      '--window-size=900,700',
      `--disable-extensions-except=${extension}`,
      `--load-extension=${extension}`,
    ],
  })
  const worker = context.serviceWorkers()[0] ?? (await context.waitForEvent('serviceworker'))
  const zoom = (rate) =>
    worker.evaluate(async (rate) => {
      for (const { id } of await chrome.tabs.query({})) await chrome.tabs.setZoom(id, rate)
    }, rate)
  return {
    context,
    zoom,
    close: async () => {
      await close()
      await rm(extension, { recursive: true, force: true })
    },
  }
}

/** 画面1つ。`url` に `?check` を付けて開く。 */
export class Screen {
  static async open(context, url, init, query = '') {
    const page = await context.newPage()
    if (init) await page.addInitScript(init)
    const screen = new Screen(page)
    page.on('pageerror', (error) => screen.errors.push(String(error)))
    page.on('console', (message) => {
      if (message.type() === 'error') screen.errors.push(message.text())
    })
    // CDP は Chromium（Android の Chrome を含む）だけ
    screen.cdp = env === 'safari' ? null : await context.newCDPSession(page)
    // `SLOW=6` で、6分の1の速さの端末をまねる。速い機械では出ない、描き直しの遅れを手元で見る
    if (process.env.SLOW) await screen.cdp.send('Emulation.setCPUThrottlingRate', { rate: Number(process.env.SLOW) })
    await page.goto(`${url}/?check${query}`)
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

  /** 状態が `test` を満たし、その絵が出るまで待つ。 */
  async until(test, timeout = 15000 * slack) {
    const end = Date.now() + timeout
    for (;;) {
      const now = await this.probe()
      if (test(now)) {
        // 状態が変わった直後は、前の絵のままのボタンが残っていて、押しても効かない
        await this.settle()
        return now
      }
      if (Date.now() > end) {
        // キーが本文に届いていたかも分かるよう、入力先も出す
        const focus = await this.page.evaluate(() => `${document.activeElement?.tagName}・${document.hasFocus() ? '前面' : '背面'}`)
        throw new Error(`${test} にならない：${JSON.stringify(now)}　入力先 ${focus}`)
      }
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

/**
 * キーボードで見えている範囲が狭くなったまねをする。本物のキーボードは、試験のブラウザでは出せない。
 *
 * iPhone の Safari は、知らせの中で古い `offsetTop` を返したり、キーボードを閉じても戻さなかったりする。
 * `window.glitch(top, ms)` は、`ms` ミリ秒の間だけ `offsetTop` が `top` に見え、そのあと知らせなしで元に戻る。
 * `window.keyboard` の `top` は、本物の値。`window.scrolled` は、ページが `scrollTo` を頼んだ回数。
 * `window.heals = true` にすると、`scrollTo` で `offsetTop` が 0 に戻る。
 */
export const fakeKeyboard = () => {
  const seen = Object.assign(new EventTarget(), {
    offsetLeft: 0, pageLeft: 0, pageTop: 0, scale: 1, hidden: 0, top: 0, glitching: null,
  })
  Object.defineProperty(seen, 'offsetTop', {
    get: () => (seen.glitching && performance.now() < seen.glitching.until ? seen.glitching.top : seen.top),
  })
  Object.defineProperty(seen, 'width', { get: () => innerWidth / seen.scale })
  Object.defineProperty(seen, 'height', { get: () => (innerHeight - seen.hidden) / seen.scale })
  Object.defineProperty(window, 'visualViewport', { value: seen })
  window.keyboard = (hidden, top = 0) => {
    seen.hidden = hidden
    seen.top = top
    seen.dispatchEvent(new Event('resize'))
  }
  window.glitch = (top, ms) => {
    seen.glitching = { top, until: performance.now() + ms }
    seen.dispatchEvent(new Event('scroll'))
  }
  window.scrolled = 0
  window.heals = false
  window.scrollTo = () => {
    window.scrolled += 1
    if (window.heals) {
      seen.top = 0
      seen.dispatchEvent(new Event('scroll'))
    }
  }
}
/** 見えている範囲の下 `hidden` を隠す。 */
export const keyboard = async (screen, hidden, top) => {
  await screen.page.evaluate(([hidden, top]) => window.keyboard(hidden, top), [hidden, top])
  // 組み直しは間を空けて行われるので、落ち着くまで待つ
  await new Promise((done) => setTimeout(done, 200))
  await screen.settle()
}
