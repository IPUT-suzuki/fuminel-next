// 試作（#239）：本物の Safari を safaridriver（WebDriver）で動かし、試験が使う Playwright の page と context の一部をまねる。
//
// 設計を決めるための試作で、今ある試験を1つずつ流せるかを見るだけのもの。試験が使う機能のうち、ここに無いものは
// 「未対応」で失敗させる。残すか消すかは #239 の設計のコメントに書く。
//
// Safari の WebDriver は、1台の機械で同時に1つの session しか持てず、session を閉じると保存した中身も消える。
// そこで、1つの session を使い回し、`borrow` は session を作り直して何も保存していない状態にし、
// `launch` の「閉じて開き直す」は、空のタブを1つ残して残りのタブを閉じることでまねる（ブラウザの中身は残る）。
import { remote } from 'webdriverio'

/** Playwright のキーの名前から、W3C WebDriver のキーの値へ。 */
const KEYS = {
  Backspace: '', Tab: '', Enter: '', Shift: '', Control: '', Alt: '',
  Escape: '', PageUp: '', PageDown: '', End: '', Home: '', ArrowLeft: '',
  ArrowUp: '', ArrowRight: '', ArrowDown: '', Delete: '', Meta: '',
}
const keyValue = (name) => {
  if (KEYS[name]) return KEYS[name]
  if ([...name].length === 1) return name
  throw new Error(`未対応のキー：${name}`)
}
const wait = (ms) => new Promise((done) => setTimeout(done, ms))

let session
const start = async () => {
  session = await remote({ logLevel: 'warn', capabilities: { browserName: 'safari' } })
  return session
}
const end = async () => {
  await session?.deleteSession().catch(() => {})
  session = undefined
}

class Page {
  constructor(context, handle) {
    this.context = context
    this.handle = handle
    this.size = { width: 900, height: 640 }
    this.listeners = { pageerror: [], console: [], dialog: [] }
    this.keyboard = {
      press: (key) => this.keys(key, ['down', 'up']),
      down: (key) => this.keys(key, ['down']),
      up: (key) => this.keys(key, ['up']),
      type: async (text) => {
        for (const char of text) await this.keys(char, ['down', 'up'])
      },
    }
    this.mouse = {
      at: { x: 0, y: 0 },
      move: (x, y) => this.pointer([{ type: 'pointerMove', x: Math.round(x), y: Math.round(y), origin: 'viewport', duration: 0 }], { x, y }),
      down: () => this.pointer([{ type: 'pointerDown', button: 0 }]),
      up: () => this.pointer([{ type: 'pointerUp', button: 0 }]),
      click: (x, y, { clickCount = 1 } = {}) =>
        this.pointer(
          [
            { type: 'pointerMove', x: Math.round(x), y: Math.round(y), origin: 'viewport', duration: 0 },
            ...Array.from({ length: clickCount }, () => [{ type: 'pointerDown', button: 0 }, { type: 'pointerUp', button: 0 }]).flat(),
          ],
          { x, y },
        ),
      wheel: () => Promise.reject(new Error('未対応：mouse.wheel')),
    }
  }

  async focus() {
    if (this.context.current !== this.handle) {
      await session.switchToWindow(this.handle)
      this.context.current = this.handle
    }
  }

  async keys(combo, phases) {
    await this.focus()
    const names = combo.split('+')
    const actions = []
    if (phases.includes('down')) for (const name of names) actions.push({ type: 'keyDown', value: keyValue(name) })
    if (phases.includes('up')) for (const name of [...names].reverse()) actions.push({ type: 'keyUp', value: keyValue(name) })
    await session.performActions([{ type: 'key', id: 'keyboard', actions }])
    if (phases.includes('up')) await session.releaseActions()
  }

  async pointer(actions, at) {
    await this.focus()
    await session.performActions([{ type: 'pointer', id: 'mouse', parameters: { pointerType: 'mouse' }, actions }])
    if (at) this.mouse.at = at
  }

  on(name, listener) {
    if (!this.listeners[name]) throw new Error(`未対応の出来事：${name}`)
    this.listeners[name].push(listener)
  }

  addInitScript() {
    // 本番では、配る側（serve）が index.html に差し込む形にする（設計のコメント）
    throw new Error('未対応：addInitScript')
  }

  async goto(url) {
    await this.focus()
    await session.navigateTo(url)
    await this.watchErrors()
  }

  async reload() {
    await this.focus()
    await session.refresh()
    await this.watchErrors()
  }

  /** ページのエラーを集める。本番では、開く前に差し込む（今は開いたあとなので、開く途中のエラーは拾えない）。 */
  async watchErrors() {
    await session.execute(() => {
      if (window.__errors) return
      window.__errors = []
      addEventListener('error', (event) => window.__errors.push(String(event.message)))
      addEventListener('unhandledrejection', (event) => window.__errors.push(String(event.reason)))
      const error = console.error.bind(console)
      console.error = (...args) => {
        window.__errors.push(args.map(String).join(' '))
        error(...args)
      }
    })
  }

  async drainErrors() {
    const errors = await session.execute(() => (window.__errors ?? []).splice(0))
    for (const error of errors ?? []) for (const listener of this.listeners.pageerror) listener(error)
  }

  async evaluate(fn, arg) {
    await this.focus()
    const value =
      typeof fn === 'function' ? await session.execute(fn, arg) : await session.execute(`return (${fn})`)
    await this.drainErrors()
    return value ?? undefined
  }

  async waitForFunction(fn, arg, { timeout = 30000, polling = 50 } = {}) {
    const end = Date.now() + timeout
    for (;;) {
      const value = await this.evaluate(fn, arg)
      if (value) return { jsonValue: async () => value }
      if (Date.now() > end) throw new Error(`${fn} が ${timeout}ms たっても真にならない`)
      await wait(polling)
    }
  }

  async waitForSelector(selector, { state = 'attached', timeout = 30000 } = {}) {
    const gone = state === 'detached' || state === 'hidden'
    await this.waitForFunction(
      ([selector, gone]) => (document.querySelector(selector) ? !gone : gone),
      [selector, gone],
      { timeout },
    )
  }

  waitForTimeout(ms) {
    return wait(ms)
  }

  viewportSize() {
    return this.size
  }

  /** 窓の外枠の分を測って足し、中の大きさを合わせる。 */
  async setViewportSize({ width, height }) {
    await this.focus()
    for (let i = 0; i < 3; i++) {
      const outer = await session.getWindowSize()
      const inner = await session.execute(() => ({ width: innerWidth, height: innerHeight }))
      if (inner.width === width && inner.height === height) break
      await session.setWindowSize(outer.width + width - inner.width, outer.height + height - inner.height)
    }
    this.size = { width, height }
  }

  async screenshot({ path } = {}) {
    await this.focus()
    return path ? session.saveScreenshot(path) : Buffer.from(await session.takeScreenshot(), 'base64')
  }

  async close() {
    await this.focus()
    await session.closeWindow()
    this.context.pages_ = this.context.pages_.filter((page) => page !== this)
    this.context.current = undefined
  }

  bringToFront() {
    return this.focus()
  }
}

class Context {
  constructor(options = {}) {
    this.options = options
    this.pages_ = []
    this.current = undefined
    this.unused = undefined
  }

  /** `persistent` なら、Playwright の launchPersistentContext のように、始めの空のページを1つ持つ。 */
  async init(persistent = false) {
    const handle = await session.getWindowHandle()
    this.current = handle
    if (persistent) this.pages_ = [new Page(this, handle)]
    else this.unused = handle
    return this
  }

  pages() {
    return this.pages_
  }

  async newPage() {
    let handle = this.unused
    this.unused = undefined
    if (!handle) {
      ;({ handle } = await session.createWindow('tab'))
      await session.switchToWindow(handle)
      this.current = handle
    }
    const page = new Page(this, handle)
    this.pages_.push(page)
    if (this.options.viewport) await page.setViewportSize(this.options.viewport)
    return page
  }

  newCDPSession() {
    throw new Error('未対応：CDP は Chromium だけ')
  }

  route() {
    throw new Error('未対応：route（本番では、配る側で中身を替える）')
  }

  /** タブを全部閉じる。session は残すので、保存した中身も残る（ブラウザを閉じて開き直すまね）。 */
  async closeTabs() {
    const { handle } = await session.createWindow('tab')
    for (const old of await session.getWindowHandles()) {
      if (old === handle) continue
      await session.switchToWindow(old)
      await session.closeWindow()
    }
    await session.switchToWindow(handle)
    this.current = handle
    if (this.options.persistent) this.pages_ = [new Page(this, handle)]
    else {
      this.pages_ = []
      this.unused = handle
    }
  }
}

/** 何も保存していないブラウザ。session を作り直す。 */
export const borrow = async (options) => {
  await end()
  await start()
  const context = await new Context(options).init()
  return { context, close: end }
}

/** 保存したものが残るブラウザ。`restart` はタブを閉じて開き直す。 */
export const launch = async (options) => {
  await end()
  await start()
  const context = await new Context(options).init()
  return {
    context,
    restart: async () => {
      await context.closeTabs()
      return context
    },
    close: end,
  }
}

/**
 * platform-web の試験の `launch(path)` の代わり。同じ `path` なら、前の session を使い回し、タブだけ閉じた状態から始める。
 * 返す context の `close` は、session を残してタブだけ閉じる。
 */
let kept
export const launchKept = async (path) => {
  if (kept?.path === path && session) {
    return kept.context
  }
  await end()
  await start()
  const context = await new Context({ persistent: true }).init(true)
  context.close = () => context.closeTabs()
  kept = { path, context }
  return context
}

export const quit = end

/** 調べもの用：今の session。 */
export const current = () => session
