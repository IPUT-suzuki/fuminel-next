// WebDriver（W3C）で動かすブラウザのための層。試験が使う Playwright の `page` と `context` の一部をまねる（#239、#248）。
//
// 外の道具に頼らず、`fetch` で WebDriver の窓口（safaridriver など）へ直接頼む。Playwright に無い WebDriver 特有の事情は、ここで吸収する。
// - ページの中の関数は、本文を台本に埋めて送る（`eval` や `new Function` を使わないので、ページの CSP に止められない）
// - WebDriver は `undefined` を `null` で返す。値に印を付けて送り受けし、試験の側で区別が付くようにする
// - 開く前の台本とエラーの集め方は、配る側（試験のサーバー）が `index.html` に差し込む（`collect.mjs`）
// - 1つの session に、窓（タブ）を何枚も持つ。ページごとに、操作の前に窓を切り替える
import { collectScript } from './collect.mjs'

const wait = (ms) => new Promise((done) => setTimeout(done, ms))

/** W3C のキーの値。Playwright のキーの名前から引く。 */
const KEYS = {
  Backspace: '\uE003',
  Tab: '\uE004',
  Enter: '\uE007',
  Shift: '\uE008',
  Control: '\uE009',
  Alt: '\uE00A',
  Escape: '\uE00C',
  Space: ' ',
  PageUp: '\uE00E',
  PageDown: '\uE00F',
  End: '\uE010',
  Home: '\uE011',
  ArrowLeft: '\uE012',
  ArrowUp: '\uE013',
  ArrowRight: '\uE014',
  ArrowDown: '\uE015',
  Insert: '\uE016',
  F10: '\uE03A',
  Delete: '\uE017',
  Meta: '\uE03D',
}
const keyValue = (name) => {
  if (KEYS[name]) return KEYS[name]
  if ([...name].length === 1) return name
  throw new Error(`未対応のキー：${name}`)
}

// --- 値の印付け（ページの中と外で同じ関数を使う） ---

/** JSON にできない値（`undefined`・NaN・無限大・-0・BigInt・型付き配列）に印を付ける。 */
export function tag(value) {
  if (value === undefined || typeof value === 'function' || typeof value === 'symbol') return { $: 'u' }
  if (typeof value === 'number') {
    return Number.isFinite(value) && !Object.is(value, -0) ? value : { $: 'n', v: Object.is(value, -0) ? '-0' : String(value) }
  }
  if (typeof value === 'bigint') return { $: 'b', v: String(value) }
  if (value === null || typeof value !== 'object') return value
  if (Array.isArray(value)) return value.map(tag)
  if (ArrayBuffer.isView(value)) return { $: 't', v: Array.from(value) }
  if (value instanceof Error) return { $: 'e', v: String(value.stack || value) }
  const out = {}
  for (const key of Object.keys(value)) out[key] = tag(value[key])
  return out
}

/** `tag` の逆。 */
export function untag(value) {
  if (value === null || typeof value !== 'object') return value
  if (Array.isArray(value)) return value.map(untag)
  if (typeof value.$ === 'string' && Object.keys(value).every((key) => key === '$' || key === 'v')) {
    if (value.$ === 'u') return undefined
    if (value.$ === 'n') return Number(value.v)
    if (value.$ === 'b') return BigInt(value.v)
    if (value.$ === 't') return value.v
    if (value.$ === 'e') return new Error(value.v)
  }
  const out = {}
  for (const key of Object.keys(value)) out[key] = untag(value[key])
  return out
}

/** ページが貯めた出来事を取り出す。移り変わりは、前のページが sessionStorage に残したものも含める。 */
const DRAIN = `
  const out = window.__events ? window.__events.splice(0) : []
  try {
    const list = JSON.parse(sessionStorage.getItem('__check_nav') || '[]')
    if (list.length) {
      sessionStorage.removeItem('__check_nav')
      for (const url of list) out.push(['nav', url])
    }
  } catch (error) {}
  return out`

/** ページの中で動く台本の頭。値の印付けを入れる。 */
const PRELUDE = `${tag}\n${untag}\n`

const looksLikeFunction = (text) => /^\s*(async\s+)?(function\b|\([^)]*\)\s*=>|[\w$]+\s*=>)/.test(text)

/** `execute/async` で、関数を動かして値を受け取る。 */
const run = async (driver, body, arg) => {
  const result = await driver.session('POST', '/execute/async', { script: `${PRELUDE}${body}`, args: [tag(arg)] })
  if (result && 'fail' in result) throw new Error(String(result.fail))
  return untag(result?.ok)
}

// --- ページ ---

/** `keep` が数える、残した写真の数。 */
const shots = {}

class Page {
  constructor(context, handle) {
    this.context = context
    this.driver = context.driver
    this.handle = handle
    this.size = { ...context.size }
    this.listeners = {}
    this.waiting = {}
    this.inits = []
    this.media = {}
    this.closed = false
    this.frame = { url: () => this.last ?? '' }
    this.keyboard = {
      press: (key) => this.keys(key, ['down', 'up']),
      down: (key) => this.keys(key, ['down']),
      up: (key) => this.keys(key, ['up']),
      type: async (text) => {
        for (const char of text) {
          // キーボードに無い字（日本語など）は、文字だけを入れる出来事にする
          if (char.codePointAt(0) > 0x7f) await this.insertText(char)
          else await this.keys(char, ['down', 'up'])
        }
      },
      insertText: (text) => this.insertText(text),
    }
    this.mouse = {
      move: async (x, y, { steps = 1 } = {}) => {
        const from = this.at ?? { x, y }
        for (let step = 1; step <= steps; step++) {
          const at = { x: from.x + ((x - from.x) * step) / steps, y: from.y + ((y - from.y) * step) / steps }
          await this.pointer([this.moveTo(at)], at)
        }
      },
      down: ({ button = 'left' } = {}) => this.pointer([{ type: 'pointerDown', button: BUTTONS[button] }]),
      up: ({ button = 'left' } = {}) => this.pointer([{ type: 'pointerUp', button: BUTTONS[button] }]),
      click: (x, y, { button = 'left', clickCount = 1 } = {}) => {
        const at = { x, y }
        const press = Array.from({ length: clickCount }, () => [
          { type: 'pointerDown', button: BUTTONS[button] },
          { type: 'pointerUp', button: BUTTONS[button] },
        ]).flat()
        return this.pointer([this.moveTo(at), ...press], at)
      },
      wheel: (deltaX, deltaY) =>
        this.act(async () => {
          const { x = 0, y = 0 } = this.at ?? {}
          await this.driver.session('POST', '/actions', {
            actions: [
              {
                type: 'wheel',
                id: 'wheel',
                actions: [{ type: 'scroll', x: Math.round(x), y: Math.round(y), deltaX: Math.round(deltaX), deltaY: Math.round(deltaY), origin: 'viewport', duration: 0 }],
              },
            ],
          })
          // 続けて回すと、前の回の状態が残って、2回目からは動かない（診断：diag-safari.mjs）。回すたびに放す
          await this.driver.session('DELETE', '/actions')
          await this.drain()
        }),
    }
  }

  moveTo({ x, y }) {
    return { type: 'pointerMove', x: Math.round(x), y: Math.round(y), origin: 'viewport', duration: 0 }
  }

  /**
   * この窓を操作の相手にして、`fn` を動かす。
   * session には「今の窓」が1つしか無いので、ページをまたぐ操作が混ざらないよう、1つずつ順に動かす。
   */
  act(fn) {
    return this.context.lock(async () => {
      if (this.closed) throw new Error('閉じたページを使った')
      if (this.context.current !== this.handle) {
        await this.driver.session('POST', '/window', { handle: this.handle })
        this.context.current = this.handle
      }
      try {
        return await fn()
      } catch (error) {
        // 窓が無いと言われたときは、窓の様子を添える（どの窓が、いつ無くなったかを知るため）
        if (!/no such window/.test(String(error?.message))) throw error
        const handles = await this.driver.session('GET', '/window/handles').catch((reason) => `取れない ${reason.message}`)
        error.message += `\n窓の様子：このページ ${this.handle}、今の窓 ${this.context.current}、残っている窓 ${JSON.stringify(handles)}、ページの数 ${this.context.pages_.length}、閉じた ${this.closed}、最後のアドレス ${this.last}`
        throw error
      }
    })
  }

  async keys(combo, phases) {
    // 貼り付けは、macOS の Safari では Command+V。試験の Control+V は、貼り付けの出来事を送って代わりにする
    if (/^(Control|Meta)\+[vV]$/.test(combo)) return phases.includes('down') ? this.context.synthetic.paste(this) : undefined
    // `Control++` のような、字の `+` は分けない
    const names = combo.length > 1 && combo.endsWith('++') ? [...combo.slice(0, -2).split('+'), '+'] : combo.split('+')
    // WebDriver に無いキーは、キーの出来事をページの中で作って送る
    if (names.length === 1 && SYNTHETIC_KEYS[names[0]]) return this.context.synthetic.key(this, names[0], phases)
    const actions = []
    if (phases.includes('down')) for (const name of names) actions.push({ type: 'keyDown', value: keyValue(name) })
    if (phases.includes('up')) for (const name of [...names].reverse()) actions.push({ type: 'keyUp', value: keyValue(name) })
    await this.act(async () => {
      await this.driver.session('POST', '/actions', { actions: [{ type: 'key', id: 'keyboard', actions }] })
      await this.drain()
    })
  }

  async pointer(actions, at) {
    await this.act(async () => {
      await this.driver.session('POST', '/actions', {
        actions: [{ type: 'pointer', id: 'mouse', parameters: { pointerType: 'mouse' }, actions }],
      })
      if (at) this.at = at
      await this.drain()
    })
  }

  // --- 出来事 ---

  on(name, listener) {
    ;(this.listeners[name] ??= []).push(listener)
    return this
  }

  once(name, listener) {
    const wrapper = (...args) => {
      this.off(name, wrapper)
      return listener(...args)
    }
    return this.on(name, wrapper)
  }

  off(name, listener) {
    this.listeners[name] = (this.listeners[name] ?? []).filter((one) => one !== listener)
    return this
  }

  emit(name, ...args) {
    for (const listener of [...(this.listeners[name] ?? [])]) listener(...args)
    for (const resolve of this.waiting[name]?.splice(0) ?? []) resolve(args[0])
  }

  /** 出来事が起きるまで待つ。`close` は、このページを閉じたとき。ページから来る出来事（`download`）は、待つ間に受け取りに行く。 */
  waitForEvent(name, { timeout = 30_000 } = {}) {
    if (name === 'crash') return new Promise(() => {})
    return new Promise((resolve, reject) => {
      let poll
      const done = (value) => {
        clearInterval(poll)
        clearTimeout(timer)
        resolve(value)
      }
      const timer = setTimeout(() => {
        clearInterval(poll)
        reject(new Error(`${name} の出来事が ${timeout}ms 来ない`))
      }, timeout)
      ;(this.waiting[name] ??= []).push(done)
      if (name === 'download') poll = setInterval(() => this.act(() => this.drain()).catch(() => {}), 100)
    })
  }

  /** ページが貯めた出来事（エラー・コンソール・移動・書き出し）を受け取って知らせる。 */
  async drain() {
    if (this.closed || this.draining) return
    this.draining = true
    try {
      const events = await this.driver.session('POST', '/execute/sync', { script: DRAIN, args: [] })
      for (const [kind, ...rest] of events ?? []) {
        if (kind === 'pageerror') this.emit('pageerror', rest[0])
        else if (kind === 'console') this.emit('console', { type: () => rest[0], text: () => rest[1] })
        else if (kind === 'nav') {
          this.last = rest[0]
          this.emit('framenavigated', this.frame)
        } else if (kind === 'download') {
          const [name, base64] = rest
          this.emit('download', {
            suggestedFilename: () => name,
            path: async () => {
              const { mkdtemp, writeFile } = await import('node:fs/promises')
              const { tmpdir } = await import('node:os')
              const { join } = await import('node:path')
              const file = join(await mkdtemp(join(tmpdir(), 'fuminel-download-')), name.replaceAll('/', '_') || 'download')
              await writeFile(file, Buffer.from(base64, 'base64'))
              return file
            },
          })
        }
      }
    } catch (error) {
      // 移っている途中などで台本が動かないときは、次の機会にする
      if (!/no such window|no such execution context|unknown error|javascript error|stale|unexpected alert/i.test(String(error.code ?? error.message))) throw error
    } finally {
      this.draining = false
    }
  }

  mainFrame() {
    return this.frame
  }

  // --- 開く前の台本 ---

  addInitScript(init, arg) {
    this.inits.push(typeof init === 'function' ? `(${init})(${JSON.stringify(arg ?? null)})` : String(init))
    return Promise.resolve()
  }

  /** 見た目の設定（明暗・動きを減らす）を、`matchMedia` の差し替えで伝える。 */
  async emulateMedia(media) {
    Object.assign(this.media, media)
    if (this.last !== undefined) await this.evaluate(mediaPatch, this.media)
  }

  /** 開く前に入れる台本をまとめ、アドレスに番号を付ける。 */
  withInits(url) {
    const { scripts } = this.context
    const found = /[?&]init=(\d+)/.exec(url)
    const own = [
      ...this.context.inits,
      ...(Object.keys(this.context.media).length || Object.keys(this.media).length
        ? [`(${mediaPatch})(${JSON.stringify({ ...this.context.media, ...this.media })})`]
        : []),
      ...this.inits,
    ]
    if (!own.length) return url
    const source = [...own, ...(found ? [scripts.get(Number(found[1]))] : [])].join(';\n')
    const id = scripts.register(source)
    if (found) return url.replace(/([?&])init=\d+/, `$1init=${id}`)
    const hash = url.indexOf('#')
    const [base, tail] = hash < 0 ? [url, ''] : [url.slice(0, hash), url.slice(hash)]
    return `${base}${base.includes('?') ? '&' : '?'}init=${id}${tail}`
  }

  // --- 移る ---

  go(method, path, body) {
    return this.act(async () => {
      await this.driver.session(method, path, body)
      await this.drain()
    }).then(() => (path === '/url' || path === '/refresh' ? this.loaded(body?.url) : undefined))
  }

  /** 移った先の文書が読み終わるまで待つ。まだ前の文書（空のページ）のうちに次の操作へ進まないため。 */
  async loaded(url) {
    try {
      await this.waitForFunction(
        (url) => {
          if (document.readyState !== 'complete') return false
          if (!url) return true
          const target = new URL(url)
          return location.origin === target.origin && location.pathname === target.pathname
        },
        url,
        { timeout: 15_000 },
      )
    } catch (error) {
      // 移れなかったページ（つながらない先など）でも、操作を続けられるようにする
      if (!/^Timeout/.test(error.message)) throw error
    }
  }

  goto(url) {
    return this.go('POST', '/url', { url: this.withInits(url) })
  }

  reload() {
    return this.go('POST', '/refresh', {})
  }

  goBack() {
    return this.go('POST', '/back', {})
  }

  goForward() {
    return this.go('POST', '/forward', {})
  }

  url() {
    return this.act(() => this.driver.session('GET', '/url'))
  }

  // --- ページの中を動かす ---

  evaluate(fn, arg) {
    const source = typeof fn === 'function' || looksLikeFunction(String(fn)) ? `(${fn})` : `(() => (${fn}))`
    return this.act(() =>
      run(
        this.driver,
        `const done = arguments[arguments.length - 1]
      const input = untag(arguments[0])
      const f = ${source}
      Promise.resolve()
        .then(() => f(input))
        .then((value) => done({ ok: tag(value) }), (error) => done({ fail: String(error && error.name ? error.name + ': ' + error.message + '\\n' + (error.stack || '') : error) }))`,
        arg,
      ).finally(() => this.drain()),
    )
  }

  /**
   * `fn` が真を返すまで待つ。待つ間も、ほかのページの操作が割り込めるよう、1秒ずつに区切ってページの中で待つ。
   */
  async waitForFunction(fn, arg, { timeout = 30_000 } = {}) {
    const source = typeof fn === 'function' || looksLikeFunction(String(fn)) ? `(${fn})` : `(() => (${fn}))`
    const end = Date.now() + timeout
    for (;;) {
      const slice = Math.max(0, Math.min(1000, end - Date.now()))
      let found
      try {
        found = await this.act(() =>
          run(
            this.driver,
            `const done = arguments[arguments.length - 1]
        const input = untag(arguments[0].arg)
        const limit = arguments[0].slice
        const f = ${source}
        const end = Date.now() + limit
        const poll = async () => {
          for (;;) {
            const value = await f(input)
            if (value) return { value }
            if (Date.now() >= end) return { late: true }
            await new Promise((resolve) => setTimeout(resolve, 16))
          }
        }
        poll().then((result) => done({ ok: tag(result) }), (error) => done({ fail: String(error && error.name ? error.name + ': ' + error.message + '\\n' + (error.stack || '') : error) }))`,
            { arg, slice },
          ).finally(() => this.drain()),
        )
      } catch (error) {
        // ページが移っている最中は、窓の中の台本が止められる。次の区切りでやり直す
        if (!/no such window|no such execution context/.test(String(error?.message)) || Date.now() >= end) throw error
        await wait(100)
        continue
      }
      // ページが移った直後は、台本が答えを返さないことがある。次の区切りでやり直す
      if (!found) {
        if (Date.now() >= end) throw new Error(`Timeout ${timeout}ms exceeded.`)
        await wait(100)
        continue
      }
      if (!found.late) return { jsonValue: async () => found.value }
      if (Date.now() >= end) throw new Error(`Timeout ${timeout}ms exceeded.`)
    }
  }

  async waitForSelector(selector, { state = 'attached', timeout = 30_000 } = {}) {
    const gone = state === 'detached' || state === 'hidden'
    await this.waitForFunction(
      ([selector, gone, visible]) => {
        const element = document.querySelector(selector)
        if (gone) return !element
        if (!element) return false
        return visible ? element.getClientRects().length > 0 && getComputedStyle(element).visibility !== 'hidden' : true
      },
      [selector, gone, state === 'visible'],
      { timeout },
    )
  }

  waitForTimeout(ms) {
    return wait(ms)
  }

  locator(selector) {
    return {
      count: () => this.evaluate((selector) => document.querySelectorAll(selector).length, selector),
      boundingBox: () =>
        this.evaluate((selector) => {
          const element = document.querySelector(selector)
          if (!element) return null
          const { x, y, width, height } = element.getBoundingClientRect()
          return { x, y, width, height }
        }, selector),
    }
  }

  textContent(selector) {
    return this.evaluate((selector) => document.querySelector(selector)?.textContent ?? null, selector)
  }

  innerText(selector) {
    return this.evaluate((selector) => document.querySelector(selector)?.innerText ?? null, selector)
  }

  isVisible(selector) {
    return this.evaluate((selector) => {
      const element = document.querySelector(selector)
      return !!element && element.getClientRects().length > 0 && getComputedStyle(element).visibility !== 'hidden'
    }, selector)
  }

  async click(selector) {
    const at = await this.evaluate((selector) => {
      const element = document.querySelector(selector)
      if (!element) return null
      element.scrollIntoView({ block: 'center', inline: 'center' })
      const { x, y, width, height } = element.getBoundingClientRect()
      return { x: x + width / 2, y: y + height / 2 }
    }, selector)
    if (!at) throw new Error(`${selector} が無い`)
    await this.mouse.click(at.x, at.y)
  }

  /** 文字を入れる出来事を、ページの中で作って送る（`synthetic.mjs`）。 */
  insertText(text) {
    return this.context.synthetic.commit({ page: this }, text)
  }

  viewportSize() {
    return this.size
  }

  /** 窓の外枠の分を測って足し、中の大きさを合わせる。 */
  setViewportSize({ width, height }) {
    return this.act(async () => {
      for (let i = 0; i < 4; i++) {
        const outer = await this.driver.session('GET', '/window/rect')
        const inner = await this.driver.session('POST', '/execute/sync', { script: 'return [innerWidth, innerHeight]', args: [] })
        if (inner[0] === width && inner[1] === height) break
        await this.driver.session('POST', '/window/rect', { width: outer.width + width - inner[0], height: outer.height + height - inner[1] })
      }
      this.size = { width, height }
      this.context.size = { width, height }
    })
  }

  /** 見えている範囲の絵。`clip` は、ページの座標での切り取り。 */
  screenshot({ path, clip } = {}) {
    // 写真に画面の絵が写らない環境では、画素で比べる試験は、確かめられない。比べる前に、対象外として止める
    if (this.context.options.paint === false) {
      const error = new Error('画面の写真は使えない')
      error.outOfScope =
        '対象外（途中から）：WebDriver の写真に、画面の canvas が写らない（GPU の無い macOS の機械。2D も WebGL も白く写る）。画素で比べる試験は Chromium で見る'
      return Promise.reject(error)
    }
    return this.act(async () => {
      const base64 = await this.driver.session('GET', '/screenshot')
      let bytes = Buffer.from(base64, 'base64')
      await this.keep(bytes, clip)
      if (clip) {
        const { crop } = await import('./png.mjs')
        const inner = await this.driver.session('POST', '/execute/sync', { script: 'return [innerWidth, innerHeight]', args: [] })
        bytes = crop(bytes, clip, inner)
      }
      if (path) await (await import('node:fs/promises')).writeFile(path, bytes)
      return bytes
    })
  }

  /** `CHECK_SHOTS` があれば、撮った写真を（切り取る前のまま）そこへ残す。落ちた試験で、何が写っていたかを見るため。 */
  async keep(bytes, clip) {
    const folder = process.env.CHECK_SHOTS
    if (!folder || (shots.count ??= 0) >= 150) return
    const { mkdir, writeFile, appendFile } = await import('node:fs/promises')
    const name = `${String(++shots.count).padStart(3, '0')}.png`
    await mkdir(folder, { recursive: true })
    await writeFile(`${folder}/${name}`, bytes)
    await appendFile(`${folder}/index.log`, `${name} ${new Date().toISOString()} clip=${JSON.stringify(clip)} 窓=${JSON.stringify(this.size)}\n`)
  }

  bringToFront() {
    return this.act(() => this.driver.session('POST', '/execute/sync', { script: 'window.focus()', args: [] }))
  }

  async close() {
    if (this.closed) return
    await this.act(async () => {
      // 窓が1つも無くなると session が終わる。空のタブを1つ残してから閉じる
      const handles = await this.driver.session('GET', '/window/handles')
      if (handles.length === 1) {
        const { handle } = await this.driver.session('POST', '/window/new', { type: 'window' })
        this.context.unused = handle
      }
      this.closed = true
      // 閉じたあとは「今の窓」が無くなり、次の操作（新しい窓を開くなど）が「no such window」になる。残った窓へ移しておく
      const remaining = await this.driver.session('DELETE', '/window')
      this.context.closedAt = Date.now()
      this.context.pages_ = this.context.pages_.filter((page) => page !== this)
      const next = remaining?.[0] ?? this.context.unused
      if (next) await this.driver.session('POST', '/window', { handle: next })
      this.context.current = next
    })
    this.emit('close', this)
  }
}

const BUTTONS = { left: 0, middle: 1, right: 2 }

/** WebDriver のキーに無く、キーの出来事をページの中で作るもの（`synthetic.mjs`）。 */
const SYNTHETIC_KEYS = { ContextMenu: true }

/** `matchMedia` の差し替え。明暗（`colorScheme`）と動きを減らす（`reducedMotion`）だけを替え、ほかはそのまま。 */
function mediaPatch(media) {
  const key = { colorScheme: 'prefers-color-scheme', reducedMotion: 'prefers-reduced-motion' }
  // 指定が無ければ、Playwright と同じく「動きを減らす」を求めない（collect.mjs と同じ）
  const values = { 'prefers-reduced-motion': 'no-preference' }
  for (const [name, feature] of Object.entries(key)) if (media[name]) values[feature] = media[name]
  const original = (window.__matchMedia ??= window.matchMedia.bind(window))
  window.matchMedia = (query) => {
    const found = /\(\s*(prefers-color-scheme|prefers-reduced-motion)\s*:\s*([\w-]+)\s*\)/.exec(query)
    if (!found || !(found[1] in values)) return original(query)
    const listeners = new Set()
    return {
      matches: values[found[1]] === found[2],
      media: query,
      onchange: null,
      addEventListener: (type, listener) => listeners.add(listener),
      removeEventListener: (type, listener) => listeners.delete(listener),
      addListener: (listener) => listeners.add(listener),
      removeListener: (listener) => listeners.delete(listener),
      dispatchEvent: () => false,
    }
  }
}

// --- context ---

class Context {
  constructor(driver, synthetic, scripts, options = {}) {
    this.driver = driver
    this.synthetic = synthetic
    this.scripts = scripts
    this.options = options
    this.pages_ = []
    this.current = undefined
    this.unused = undefined
    /** 窓を閉じる命令が返った時刻。ページが無くなる（鍵が放される）のは、これより遅れる（#353）。 */
    this.closedAt = undefined
    this.inits = []
    this.media = {}
    this.size = options.viewport ?? { width: 900, height: 640 }
    this.queue = Promise.resolve()
    if (options.colorScheme) this.media.colorScheme = options.colorScheme
    if (options.reducedMotion) this.media.reducedMotion = options.reducedMotion
  }

  /** 別の session へ付け替える。前の session のタブは、もう無い。 */
  rebind(driver) {
    this.driver = driver
    this.pages_ = []
    this.current = undefined
    this.unused = undefined
    this.closedAt = undefined
    this.queue = Promise.resolve()
  }

  /** `persistent` なら、Playwright の launchPersistentContext のように、始めの空のページを1つ持つ。 */
  async init(persistent = false) {
    this.current = await this.driver.session('GET', '/window')
    if (persistent) this.pages_ = [new Page(this, this.current)]
    else this.unused = this.current
    return this
  }

  pages() {
    return this.pages_
  }

  /** `fn` を、前の操作が済んでから1つずつ動かす。 */
  lock(fn) {
    const running = this.queue.then(fn, fn)
    this.queue = running.catch(() => {})
    return running
  }

  async newPage() {
    const handle = await this.lock(async () => {
      let handle = this.unused
      this.unused = undefined
      if (!handle) {
        ;({ handle } = await this.driver.session('POST', '/window/new', { type: 'window' }))
        await this.driver.session('POST', '/window', { handle })
        this.current = handle
      }
      return handle
    })
    const page = new Page(this, handle)
    this.pages_.push(page)
    await page.setViewportSize(this.size)
    return page
  }

  addInitScript(init, arg) {
    this.inits.push(typeof init === 'function' ? `(${init})(${JSON.stringify(arg ?? null)})` : String(init))
    return Promise.resolve()
  }

  newCDPSession() {
    throw new Error('未対応：CDP は Chromium だけ（試験の `needs` に `cdp` を書く）')
  }

  /** タブを全部閉じて、空のタブを1つ残す。session は残すので、保存した中身も残る（ブラウザを閉じて開き直すまね）。 */
  closeTabs() {
    return this.lock(async () => {
      for (const page of this.pages_) {
        page.closed = true
        page.emit('close', page)
      }
      const { handle } = await this.driver.session('POST', '/window/new', { type: 'window' })
      for (const old of await this.driver.session('GET', '/window/handles')) {
        if (old === handle) continue
        await this.driver.session('POST', '/window', { handle: old })
        await this.driver.session('DELETE', '/window')
      }
      await this.driver.session('POST', '/window', { handle })
      this.current = handle
      if (this.options.persistent) this.pages_ = [new Page(this, handle)]
      else {
        this.pages_ = []
        this.unused = handle
      }
    })
  }
}

/**
 * WebDriver の環境の、ブラウザを開く部分。
 *
 * `start()` は、新しい session を作った `Driver` を返す。`synthetic` は、変換と文字の出来事を作る（`synthetic.mjs`）。
 * `scripts` は、開く前の台本の置き場（`register(source)` が番号を返し、`get(番号)` が本文を返す）。
 */
export const webdriver = ({ start, synthetic, scripts, paint = true }) => {
  let driver
  const end = async () => {
    await driver?.end()
    driver = undefined
  }
  /** 何も保存していないブラウザ。session を作り直す。 */
  const borrow = async (options) => {
    await end()
    driver = await start()
    const context = await new Context(driver, synthetic, scripts, { ...options, paint }).init()
    return { context, close: end }
  }
  /** 保存したものが残るブラウザ。`restart` は、タブを閉じて開き直す。 */
  const launch = async (options = {}) => {
    await end()
    driver = await start()
    const context = await new Context(driver, synthetic, scripts, { ...options, persistent: true, paint }).init(true)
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
   * 返す context の `close` は、session を残してタブだけ閉じる（Safari は、session を閉じると保存した中身も消える）。
   */
  // `path` が替わったら、session を作り直す（空のプロフィールで始めるまね）。試験は前の `context` を持ち続けるので、
  // 返す `context` は1つを使い回し、新しい session へ付け替える
  let kept
  const launchKept = async (path) => {
    // 試験の名前を集めるだけのとき（CHECK_LIST。parallel.mjs）は、試験を動かさないので、ブラウザを起こさない。
    // 起こすと、safaridriver が間に合わず落ち、名前の一覧が欠けて、台の割り当てが台ごとに食い違う（#353 の調べで見つけた）
    if (process.env.CHECK_LIST) {
      const idle = new Context(undefined, synthetic, scripts, { persistent: true, paint })
      idle.close = async () => {}
      return idle
    }
    if (kept?.path === path && driver?.id) return kept.context
    await end()
    driver = await start()
    const context = kept?.context ?? new Context(driver, synthetic, scripts, { persistent: true, paint })
    context.rebind(driver)
    await context.init(true)
    context.close = () => context.closeTabs()
    kept = { path, context }
    return context
  }
  return { borrow, launch, launchKept, quit: end, collectScript }
}
