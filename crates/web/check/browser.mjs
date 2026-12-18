// 試験で使うサーバーとブラウザ、画面の操作。
import { createReadStream, readFileSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import * as playwright from 'playwright'
import { collectScript } from '../../../scripts/browser/env/collect.mjs'
import { backend } from '../../../scripts/browser/env/index.mjs'
import { describe, slack } from '../../../scripts/browser/suite.mjs'

/**
 * 開く前に入れる台本。`Screen.open` が登録し、`?init=<番号>` を付けて開く。配る側が `index.html` の頭に
 * `<script src="/__check/boot.js">` を差し込み、これが番号を `window.name`（タブごとに残り、再読み込みでも消えない）に控え、
 * アドレスから `init` を取り除いてから、`/__check/init-<番号>.js` を読む。ページから見えるアドレスは、試験が頼んだままになる。
 * Playwright の `addInitScript` を使わないので、WebDriver の環境（Safari など）も同じ道を通る。CSP（`script-src 'self'`）のままで動く。
 * WebDriver の環境の `page.addInitScript` も、ここへ登録して同じ道を通る（scripts/browser/env/webdriver.mjs）。
 */
const inits = new Map()
const register = (init) => {
  inits.set(inits.size + 1, typeof init === 'function' ? `(${init})()` : String(init))
  return inits.size
}
/** 環境（`CHECK_ENV`）ごとの動かし方。起動、変換、文字、指。 */
const env = await backend(playwright, undefined, { register, get: (id) => inits.get(id) })
describe({ ブラウザ: env.version(), ...env.notes })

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

/** WebDriver の環境が、エラーなどを貯めるために頭に差し込む台本（scripts/browser/env/collect.mjs）。 */
const collect = env.webdriver ? '<script src="/__check/collect.js"></script>' : ''
const INIT = /^__check\/init-(\d+)\.js$/
const BOOT = `(() => {
  const id = /[?&]init=(\\d+)/.exec(location.search)
  if (id) {
    window.name = 'check-init:' + id[1]
    const search = location.search.replace(/([?&])init=\\d+&?/, '$1').replace(/[?&]$/, '')
    // collect.js（WebDriver の環境）は history.replaceState を差し替えて、移り変わりに数える。試験の道具の書き換えは数えないよう、元の関数を直に呼ぶ（#367）
    History.prototype.replaceState.call(history, history.state, '', location.pathname + search + location.hash)
  }
  const kept = /^check-init:(\\d+)$/.exec(window.name)
  if (kept) document.write('<script src="/__check/init-' + kept[1] + '.js"><\\/script>')
})()`

/**
 * `asked` に、頼まれたファイルの名前が順に入る。版のフォルダ（v/<番号>/）の中のものは、フォルダを除いた名前で入る。
 * フォルダも含めた名前は `raw` に入る。`root` を替えると、以後はそちらのフォルダを配る（版の入れ替えのまね）。
 * `answer(name)` が返すもので、応答を変える：'hold'（`held` に入れて待たせる。送るか切るかは試験が決める）、
 * 数（その状態で失敗）、文字列（別の中身）、ほか（ふつうに配る）
 * `open` は、まだ返し終えていない頼みの数（`hold` で待たせているものも含む）。
 */
export const serve = async () => {
  const state = { asked: [], raw: [], held: [], open: 0, root: dist, answer: () => undefined }
  faults.worker = undefined
  const server = createServer((request, response) => {
    const { pathname, searchParams } = new URL(request.url, 'http://localhost')
    state.open += 1
    response.on('close', () => (state.open -= 1))
    const name = pathname === '/' ? 'index.html' : pathname.slice(1)
    // 試験の道具の頼み。配るものの記録には入れない
    const script = name.match(INIT)
    if (name === '__check/collect.js') {
      response.writeHead(200, { 'content-type': 'text/javascript', 'cache-control': 'no-store' })
      return response.end(collectScript)
    }
    if (name === '__check/boot.js') {
      response.writeHead(200, { 'content-type': 'text/javascript', 'cache-control': 'no-store' })
      return response.end(BOOT)
    }
    if (script) {
      response.writeHead(200, { 'content-type': 'text/javascript', 'cache-control': 'no-store' })
      return response.end(inits.get(Number(script[1])) ?? '')
    }
    const headers = {
      'content-type': types[extname(name)] ?? 'application/octet-stream',
      'content-security-policy': policy,
      'cache-control': checked,
    }
    // 裏の処理を、壊れたまねをするものに替える（`faulty`）。Playwright は `route` で替えるが、WebDriver の環境には無い。
    // 代わりに、ここで替えて返す。あとから壊す試験もあるので、ブラウザの控えに残さず、毎回ここへ頼ませる。
    // 控えを使わない分、頼みの記録（`raw`・`asked`）にも入れない（Chromium では、控えがあれば頼まれないため）
    if (WORKER.test(name) && env.webdriver) {
      return readFile(join(state.root, name), 'utf8').then(
        (text) => {
          response.writeHead(200, { ...headers, 'content-type': 'text/javascript', 'cache-control': 'no-store' })
          response.end(faults.worker === undefined ? text : brokenWorker(faults.worker))
        },
        () => response.writeHead(404).end(),
      )
    }
    state.raw.push(name)
    state.asked.push(name.replace(inVersion, ''))
    const send = () =>
      createReadStream(join(state.root, name))
        .on('open', () => {
          const cache = name.startsWith('fonts/') ? kept : inVersion.test(name) ? versioned : name === 'boot.js' && searchParams.has('v') ? booted : null
          response.writeHead(200, cache ? { ...headers, 'cache-control': cache } : headers)
        })
        .on('error', () => response.writeHead(404).end())
        .pipe(response)
    const answer = state.answer(name)
    if (name === 'index.html' && answer === undefined) {
      // 台本を読む道具を頭に差し込んで返す
      readFile(join(state.root, name), 'utf8').then(
        (html) => {
          response.writeHead(200, headers).end(html.replace(/<head>/, `<head>${collect}<script src="/__check/boot.js"></script>`))
        },
        () => response.writeHead(404).end(),
      )
    } else if (answer === 'hold') state.held.push({ send, cut: () => response.destroy() })
    else if (typeof answer === 'number') response.writeHead(answer).end()
    else if (typeof answer === 'string') {
      // 試験が替えた index.html にも、エラーや移り変わりを貯める道具を入れる（WebDriver の環境だけ。Playwright は別の道で受ける）
      const body = name === 'index.html' && env.webdriver ? answer.replace(/<head>/, `<head>${collect}<script src="/__check/boot.js"></script>`) : answer
      response.writeHead(200, headers).end(body)
    }
    else send()
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address()
  return Object.assign(state, {
    port,
    url: `http://127.0.0.1:${port}`,
    fonts: () => state.asked.filter((name) => name.startsWith('fonts/')),
    parts: () => state.asked.filter((name) => name.startsWith('fonts/part-')),
    reset: () => {
      faults.worker = undefined
      Object.assign(state, { asked: [], raw: [], held: [], root: dist, answer: () => undefined })
    },
    dist,
    close: () => server.close(),
  })
}

/**
 * 題名のボタンの上の1点。左の帯（パソコン、幅72）や「本棚へ」（スマホ、幅56）の右にあり、題名が1字で
 * ボタンがいちばん狭くなっても（44）、パソコンとスマホのどちらでも当たる。
 */
export const TITLE_AT = [100, 24]

export const borrow = (options) => env.borrow(options)
export const launch = (options) => env.launch(options)
export const launchScaled = (scale) => env.launchScaled(scale)

/**
 * 前のタブを閉じた直後に開くタブは、前のタブの鍵（書く権利）が放されてから開く（#353）。
 *
 * WebDriver（Safari）は、窓を閉じる命令が返っても、ページと Worker が無くなるまで1秒ほどかかり、鍵はそのあとに放される。
 * 本物のタブでも、鍵が取れないまま1秒たつと「読むだけ」で開く（`crates/platform-web/src/worker.rs` の `REOPEN`）。
 * 前のタブが閉じきる前に開くと、試験の打鍵が本文に入らない。生きているタブが無いときだけ待つ（2つ目のタブを開く試験は待たない）。
 * 鍵は、同じ origin のページから調べる。アプリを開く前に、試験の道具の台本のアドレスへ移って調べる。
 */
const releasedLocks = async (page, context, url) => {
  const closedAt = context.closedAt
  if (!closedAt || context.pages().length > 1) return
  const start = Date.now()
  await page.goto(`${url}/__check/boot.js`)
  const held = () =>
    page.evaluate(async () => (await navigator.locks.query()).held.filter((lock) => lock.name.startsWith('fuminel-')).map((lock) => lock.name))
  let names = await held()
  const first = names
  const end = start + 20000 * slack
  while (names.length > 0 && Date.now() < end) {
    await new Promise((done) => setTimeout(done, 50))
    names = await held()
  }
  if (names.length > 0) throw new Error(`前のタブを閉じてから${Date.now() - closedAt}ms たっても、鍵が放されない：${names}`)
  // 事実の記録：前のタブを閉じてから、最初に調べるまでと、鍵が放されるまで（待ったときは、待った分も）
  console.log(`　　前のタブの鍵：閉じてから${start - closedAt}ms で調べると${first.length > 0 ? `まだ持たれていた。${Date.now() - closedAt}ms で放された（${first}）` : '放されていた'}`)
}

/**
 * 画面1つ。`url` に `?check` を付けて開く。
 *
 * `query` に `work=` が無ければ `work=work` を足し、作品を直接開く（アドレスに作品が無いと、本棚から始まる）。
 * 本棚から始めるときは、`Screen.openShelf` を使う。
 */
export class Screen {
  static async open(context, url, init, query = '') {
    return Screen.#start(context, url, init, `?check${query.includes('work=') ? query : `${query}&work=work`}`)
  }

  /** 作品を指さずに開く。本棚から始まる。 */
  static async openShelf(context, url, init, query = '') {
    return Screen.#start(context, url, init, `?check${query}`)
  }

  static async #start(context, url, init, query) {
    const page = await context.newPage()
    const screen = new Screen(page)
    page.on('pageerror', (error) => screen.errors.push(String(error)))
    page.on('console', (message) => {
      if (message.type() === 'error') screen.errors.push(message.text())
    })
    await env.attach(screen, context)
    await releasedLocks(page, context, url)
    // 広い画面では、作品を開くと目次が開く。既存の試験は、目次が閉じた画面（本文が左の帯のすぐ右から始まる）を前提にしているので、
    // 試験が決めていなければ閉じておく。目次の試験は、`fuminel-side` を `open` にして始める
    const closed = `localStorage.getItem('fuminel-side') ?? localStorage.setItem('fuminel-side', 'closed')`
    await page.goto(`${url}/${query}&init=${register(`${closed};${typeof init === 'function' ? `(${init})()` : (init ?? '')}`)}`)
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
    return this.#read()
  }

  async #read() {
    return JSON.parse(await this.page.evaluate(() => window.fuminel.probe()))
  }

  text() {
    return this.page.evaluate(() => window.fuminel.text())
  }

  /**
   * 状態が `test` を満たし、その絵が出るまで待つ。
   * 待つ間は、描き終わりを待たずに状態だけを読む。満たしたときにだけ描き終わりを待ち、読み直して、
   * 描き終えた状態でも満たしていれば返す（操作の効きが出る前の古い状態で満たしたときは、待ち続ける）。
   */
  async until(test, timeout = 15000 * slack) {
    const end = Date.now() + timeout
    for (;;) {
      let now = await this.#read()
      if (test(now)) {
        // 状態が変わった直後は、前の絵のままのボタンが残っていて、押しても効かない
        await this.settle()
        const drawn = await this.#read()
        if (test(drawn)) return drawn
        now = drawn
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

  /**
   * ページが頼んだ短い `setTimeout` が1つも残らなくなるまで待つ（`trackTimers` を入れたときだけ）。
   * 画面の大きさや指の知らせに続く読み直しは、描く・時間を置く、の順に進み、時間を置く所がもう無ければ、続きは起きない。
   * 「このあと頼みが増えない」ことを、決まった時間でなく、続きが無くなったことで確かめる。
   */
  async idle(what = '頼んだ時間が、まだ残っている', timeout = 20000 * slack) {
    // 描く側の続き（2コマ）が、時間を置く側を頼むのを待ってから数える
    await this.settle()
    await eventually(() => this.page.evaluate(() => window.timers()), (count) => count === 0, what, timeout)
    await this.settle()
  }

  /**
   * `act` を行い、画面が描き直されて（描いた回数が増えて）、描くのが止まるまで待つ。画面の大きさやキーボードの高さを替えたあとの、組み直しを待つのに使う。
   * 組み直す必要の無い替え方では描く回数が増えないので、`timeout` で切り上げる。
   */
  async repainted(act, timeout = 1500 * slack) {
    const { paints } = await this.probe()
    await act()
    await this.until((now) => now.paints > paints, timeout).catch(() => {})
    return this.quiet(200)
  }

  /**
   * 描くのが止まるまで待つ。`span` ミリ秒のあいだ描いた回数が変わらなければ止まったと見なし、そのときの状態を返す。
   * 混んだ機械では、組み残りを組み終えるのが遅れる。決まった時間だけ待つ代わりに、止まるのを待つ。
   * `timeout` までに止まらなければ、描き続けている（落ちる）。
   */
  async quiet(span = 500, timeout = 20000 * slack) {
    const end = Date.now() + timeout
    // 読むたびに描き終わりを待つ。待たずに読むと、操作の効きが遅れて描かれる混んだ機械で、描く前の回数を見て早く止まったと見なす
    let now = await this.probe()
    let since = Date.now()
    while (Date.now() - since < span) {
      if (Date.now() > end) throw new Error(`${timeout}ミリ秒たっても描くのが止まらない：${JSON.stringify(now)}`)
      await new Promise((done) => setTimeout(done, 20))
      const next = await this.probe()
      if (next.paints !== now.paints) since = Date.now()
      now = next
    }
    return now
  }

  /** 変換の途中の文字を入れる。環境によって、ブラウザの変換のまねか、ページの中で出来事を作るかが変わる。 */
  compose(text) {
    return env.compose(this, text)
  }

  /** 変換を確定する。変換中でなければ、そのまま打つ。 */
  commit(text) {
    return env.commit(this, text)
  }

  /**
   * 指の出来事を1つ送る。`type` は `touchStart`・`touchMove`・`touchEnd`・`touchCancel`、
   * `points` は `[x, y]` か、指の番号を付けた `{ id, x, y }` の並び。`timestamp`（秒）で出来事の時刻を決められる。
   */
  touch(type, points = [], options) {
    return env.touch(this, type, points, options)
  }

  /** パソコンはマウス、スマホは指で、`spot`（`x`・`y`）を軽く押す。 */
  #press(spot, phone) {
    return phone
      ? Promise.all([this.touch('touchStart', [[spot.x, spot.y]]), this.touch('touchEnd')])
      : this.page.mouse.click(spot.x, spot.y)
  }

  /**
   * 目次の上の「…」から「題名を変える」の窓を開き、欄の字を全部選ぶ（作品の題名は、帯でなく目次から直す。#468）。
   * 目次が閉じていれば開く。スマホでは、目次が全面に開いたままになる（`closeSide` で閉じる）。
   */
  async openWorkTitle(phone = false) {
    let now = await this.until((now) => now.place === 'work')
    // 窓が開いたままなら、欄の字を選び直すだけ
    if (now.workRename) return this.press('Control+a')
    if (now.side !== 'toc') {
      now = await this.until((now) => (phone ? now.spots?.['bar:toc'] : now.railTocX !== undefined))
      await this.#press(phone ? now.spots['bar:toc'] : { x: now.railTocX, y: now.railTocY }, phone)
    }
    now = await this.until((now) => now.side === 'toc' && now.spots?.['side:more'])
    await this.#press(now.spots['side:more'], phone)
    now = await this.until((now) => now.workMenu && now.spots?.['menu:work-rename'])
    await this.#press(now.spots['menu:work-rename'], phone)
    await this.until((now) => now.workRename && now.spots?.['rename:ok'])
    await this.press('Control+a')
  }

  /** 目次の面を閉じる。パソコンは左の帯の「目次」をもう一度、スマホは面の「閉じる」。 */
  async closeSide(phone = false) {
    const now = await this.until((now) => now.side === 'toc' && (phone ? now.spots?.['side:close'] : now.railTocX !== undefined))
    await this.#press(phone ? now.spots['side:close'] : { x: now.railTocX, y: now.railTocY }, phone)
    await this.until((now) => now.side !== 'toc')
  }

  /**
   * ソフトキーボードの消す操作。キーはどれか分からない印（`Unidentified`・229）で届き、消すのはブラウザが入力欄にする。
   * 入力欄の中身を見て決めるので、写しが空だと、何も消えない。ブラウザの変換の仕組み（CDP）が使える環境だけ。
   */
  async imeBackspace() {
    const key = { key: 'Unidentified', code: '', windowsVirtualKeyCode: 229 }
    await this.cdp.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', ...key, commands: ['deleteBackward'] })
    await this.cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', ...key })
    await this.settle()
  }

  /** ブラウザの貼り付けと同じ出来事を送る。長い文を、クリップボードを通さずに入れる。 */
  async paste(text) {
    await this.page.evaluate((text) => {
      const data = new DataTransfer()
      data.setData('text/plain', text)
      const event = new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true })
      const field = document.querySelector('textarea')
      if (!field) throw new Error(`入力欄が無い：${location.href}、${document.readyState}、${document.body?.innerText.slice(0, 120)}`)
      field.dispatchEvent(event)
    }, text)
    await this.settle()
  }

  press(...keys) {
    return keys.reduce((before, key) => before.then(() => this.page.keyboard.press(key)), Promise.resolve())
  }
}

// 裏の処理を、壊れたまねをするものに替える。Playwright は `route` で替える。
// WebDriver の環境には `route` が無いので、配る側（`serve`）が、頼まれた `worker.js` を替えて返す。
const WORKER = /^(v\/[0-9a-f]{16}\/)?worker\.js$/
const faults = { worker: undefined }
const platformWorker = new URL('../../platform-web/web/worker.js', import.meta.url)
const brokenWorker = (code) => readFileSync(platformWorker, 'utf8').replace('try {', `${code}\ntry {`)
export const faulty = async (context, code) => {
  if (!context.route) return void (faults.worker = code)
  const worker = await readFile(platformWorker, 'utf8')
  await context.route('**/worker.js', (route) =>
    route.fulfill({ contentType: 'text/javascript', body: `${worker.replace('try {', `${code}\ntry {`)}` }),
  )
}
/** `faulty` で替えたものを戻す。 */
export const healthy = async (context) => {
  if (!context.unroute) return void (faults.worker = undefined)
  await context.unroute('**/worker.js')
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
 * ページが頼んだ `setTimeout` のうち、まだ来ていない短い（5秒以下の）ものを数える。開く前の台本に `(${trackTimers})()` で入れる。
 * `window.timers()` が数を返す。`Screen.idle` が、「このあと、時間を置いて起きることはもう無い」と確かめるのに使う。
 * 読み込みの上限（10秒）など、長い待ちは数えない。再試行の間隔（1・2・4秒…）は数える。
 */
export const trackTimers = () => {
  const waiting = new Map()
  const { setTimeout: later, clearTimeout: cancel } = window
  window.setTimeout = (run, ms, ...rest) => {
    const id = later(() => {
      waiting.delete(id)
      return run(...rest)
    }, ms)
    waiting.set(id, ms)
    return id
  }
  window.clearTimeout = (id) => {
    waiting.delete(id)
    return cancel(id)
  }
  window.timers = () => [...waiting.values()].filter((ms) => !(ms > 5000)).length
}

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
/**
 * `read()` の返すものが `test` を満たすまで待ち、そのときの値を返す。上限までに満たさなければ、`what` と今の値を出して落ちる。
 * 画面の状態に出ないもの（クリップボード、保存先、送った回数など）を待つのに使う。画面の状態なら `screen.until`。
 */
export const eventually = async (read, test, what, timeout = 15000 * slack) => {
  const end = Date.now() + timeout
  for (;;) {
    const now = await read()
    if (test(now)) return now
    if (Date.now() > end) throw new Error(`${what}：${JSON.stringify(now)}`)
    await new Promise((done) => setTimeout(done, 20))
  }
}

/**
 * `read()` の返すものが、`span` ミリ秒のあいだ変わらなくなるまで待ち、そのときの値を返す。上限までに止まらなければ、`what` と今の値を出して落ちる。
 * 裏の処理が書き終えるのを待つのに使う（書き終えたかが、画面の状態や1つの値に出ないとき）。
 */
export const steady = async (read, span, what, timeout = 20000 * slack) => {
  const end = Date.now() + timeout
  let last = JSON.stringify(await read())
  let since = Date.now()
  for (;;) {
    await new Promise((done) => setTimeout(done, 20))
    const now = await read()
    if (JSON.stringify(now) !== last) [last, since] = [JSON.stringify(now), Date.now()]
    else if (Date.now() - since >= span) return now
    if (Date.now() > end) throw new Error(`${what}：${last}`)
  }
}

/** 見えている範囲の下 `hidden` を隠す。 */
export const keyboard = async (screen, hidden, top) => {
  // 組み直しは間を空けて行われる（150ミリ秒ごと）。組み直して描くのを待ち、描くのが止まるまで待つ
  await screen.repainted(() => screen.page.evaluate(([hidden, top]) => window.keyboard(hidden, top), [hidden, top]))
}
