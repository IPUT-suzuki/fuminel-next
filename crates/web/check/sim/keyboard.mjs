// iPad・iPhone のシミュレーターの Safari で、指とキーボードの操作を送り、本文に字が入るかを見る（#151・#144）。
// macOS で、Appium（XCUITest ドライバー）を 127.0.0.1:4723 に起動してから動かす。手順は .github/workflows/sim.yml。
//
// 使い方：node keyboard.mjs <ipad|iphone> <写真と記録のフォルダ>
//
// ipad：外付けのキーボードをつないだ iPad。A：押さずに打つ、なぞる、打つ（キーボードの帯が出ていない状態）。
//       B：本文を押す、打つ、なぞる、打つ、長押し、打つ、押す、打つ（帯が出ている状態）。
//       キーは IOHID のキーボードの出来事（USB のキーボードと同じ形）で送るので、画面のキーボードを通らない。
// iphone：画面のキーボードだけの iPhone。押して出す、閉じる、また押す、を3回くり返し、出したままなぞって打つ。
//         閉じたままなぞってもキーボードが出ず、そのあと押せば出ることも見る（#144）。
//
// 期待どおりでなければ、終わりの値を 1 にする（#151）。
//   ipad：B の、なぞったあと・長押ししたあと・押し直したあとに打った字が、本文に入ること。
//         A（押さずに打つ）は、起動してすぐの Safari では、ページが入れたフォーカスにキーが届かないことがあるので、
//         記録するだけで判定しない。外付けのキーボードの帯が出ているか（見えている高さ）も、記録するだけ。
//   iphone：3回の「押す→出る→打つ→閉じる」、出したままなぞって打つ、閉じたままなぞると出ず、そのあと押すと出て打てること。
import { execFileSync } from 'node:child_process'
import { createReadStream } from 'node:fs'
import { mkdir, readFile, writeFile, appendFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { remote } from 'webdriverio'

const [mode, out] = process.argv.slice(2)
if (!['ipad', 'iphone'].includes(mode) || !out) {
  console.error('使い方：node keyboard.mjs <ipad|iphone> <フォルダ>')
  process.exit(2)
}
await mkdir(out, { recursive: true })
const label = mode

// 組んだ dist を配る。localhost なので、https でなくても OPFS と暗号が使える
const dist = process.env.CHECK_DIST ?? fileURLToPath(new URL('../../../../dist', import.meta.url))
const types = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.wasm': 'application/wasm' }
// ページの頭に、開く前の台本を差し込む：エラーと警告を window.simLog に集める
const init = `window.simLog = []
for (const level of ['error', 'warn']) {
  const original = console[level]
  console[level] = (...args) => { window.simLog.push(level + ': ' + args.map(String).join(' ')); original.apply(console, args) }
}
addEventListener('error', (event) => window.simLog.push('onerror: ' + event.message))
addEventListener('unhandledrejection', (event) => window.simLog.push('rejection: ' + event.reason))
// このシミュレーターは、描画を失う（Mac 側の SimMetalHost が落ちる。#357）。失ったことは記録に残すだけにし、
// アプリの「画面を描けません」の窓は出さない（本文が隠れる）。ここで確かめるのは入力だけ。main.js より先に受けるよう capture で付ける
addEventListener('gpuigraphicslost', (event) => {
  window.simGraphicsLost = event.detail?.phase ?? 'unknown'
  window.simLog.push('graphics-lost: ' + window.simGraphicsLost)
  event.preventDefault()
  event.stopImmediatePropagation()
}, true)`
const server = createServer(async (request, response) => {
  const { pathname } = new URL(request.url, 'http://localhost')
  const name = pathname === '/' ? 'index.html' : pathname.slice(1)
  if (name === '__sim/init.js') return response.writeHead(200, { 'content-type': 'text/javascript' }).end(init)
  if (name === 'index.html') {
    const html = await readFile(join(dist, name), 'utf8')
    return response.writeHead(200, { 'content-type': 'text/html' }).end(html.replace('<head>', '<head><script src="/__sim/init.js"></script>'))
  }
  createReadStream(join(dist, name))
    .on('open', () => response.writeHead(200, { 'content-type': types[extname(name)] ?? 'application/octet-stream' }))
    .on('error', () => response.writeHead(404).end())
    .pipe(response)
})
await new Promise((done) => server.listen(0, '127.0.0.1', done))
const url = `http://localhost:${server.address().port}/?check&work=work`

// シミュレーターの版は固定しない（.claude/rules/tests.md の「環境の版」）。入っている中でいちばん新しい正式版の
// iOS を選ぶ。ベータは、名前か版に beta・RC の印があるか、ビルド番号が小文字で終わる（Apple のベータの付け方）もの
const stable = (runtime) =>
  !/beta|rc|preview/i.test(`${runtime.name} ${runtime.version}`) && !/[a-z]$/.test(runtime.buildversion ?? '')
const pick = () => {
  const list = (what) => JSON.parse(execFileSync('xcrun', ['simctl', 'list', what, 'available', '-j'], { encoding: 'utf8' }))
  const { runtimes } = list('runtimes')
  const { devices } = list('devices')
  const order = (a, b) => b.version.localeCompare(a.version, undefined, { numeric: true })
  const ios = runtimes.filter((runtime) => runtime.platform === 'iOS' && runtime.isAvailable && stable(runtime)).sort(order)
  const wanted = mode === 'ipad' ? [/^iPad Air/, /^iPad \(/, /^iPad/] : [/^iPhone \d+$/, /^iPhone/]
  for (const runtime of ios) {
    for (const pattern of wanted) {
      const device = (devices[runtime.identifier] ?? []).find((d) => pattern.test(d.name))
      if (device) return { ...device, platformVersion: runtime.version, build: runtime.buildversion }
    }
  }
  throw new Error(`${mode} のシミュレーターが無い（正式版の iOS：${ios.map((r) => r.version).join(', ') || 'なし'}）`)
}
const device = pick()
const run = (command, ...args) => execFileSync(command, args, { encoding: 'utf8' }).trim().replace(/\s+/g, ' ')
const versions = {
  runner: `${process.env.ImageOS ?? '?'} ${process.env.ImageVersion ?? ''}`.trim(),
  macos: run('sw_vers', '-productVersion'),
  xcode: run('xcodebuild', '-version'),
  device: device.name,
  ios: `${device.platformVersion}（${device.build}）`,
}
console.log(`版：${JSON.stringify(versions)}`)

// 段階ごとの時間を出す（#361）。落ちたとき、どの段階で時間が掛かったかを記録から読めるようにする
const started = Date.now()
const stage = (what) => console.log(`段階：${what}（${Math.round((Date.now() - started) / 1000)}秒）`)

// シミュレーターを、session を頼む前に起こし、起動が終わる（データの移行まで）のを待つ（#361）。
// 起動したての macOS のランナーでは、初めの起動に4〜7分掛かる。これを Appium の session の中でやると、
// session の応答が返るまでの時間が、Appium の接続の上限（--keep-alive-timeout の既定 600 秒）を超えて切られる。
// bootstatus -b は、起動していなければ起動し、終わるまで待つ。終わらなければ、状態を出して落とす
try {
  execFileSync('xcrun', ['simctl', 'bootstatus', device.udid, '-b'], { encoding: 'utf8', timeout: 10 * 60 * 1000, stdio: ['ignore', 'ignore', 'pipe'] })
} catch (error) {
  console.error(`シミュレーターが10分で起動し終わらない：${run('xcrun', 'simctl', 'list', 'devices', device.udid)}\n${error.message}`)
  process.exit(1)
}
stage(`シミュレーター ${device.name} が起動し終わった`)

const driver = await remote({
  hostname: '127.0.0.1',
  port: 4723,
  path: '/',
  logLevel: 'warn',
  // 失敗したときに自動でやり直さない。やり直すと、前の session がまだ同じシミュレーターを使っている間に
  // 2つ目の session ができ、WebDriverAgent が取り合って、別の落ち方（No targets found for app）になる（#361）
  connectionRetryCount: 0,
  connectionRetryTimeout: 15 * 60 * 1000,
  capabilities: {
    platformName: 'iOS',
    browserName: 'Safari',
    'appium:automationName': 'XCUITest',
    'appium:udid': device.udid,
    'appium:platformVersion': device.platformVersion,
    // iPad は外付けのキーボードをつなぐ。iPhone は画面のキーボードだけ
    'appium:connectHardwareKeyboard': mode === 'ipad',
    'appium:forceSimulatorSoftwareKeyboardPresence': mode !== 'ipad',
    'appium:wdaLaunchTimeout': 10 * 60 * 1000,
    'appium:wdaConnectionTimeout': 10 * 60 * 1000,
    'appium:simulatorStartupTimeout': 10 * 60 * 1000,
    'appium:newCommandTimeout': 600,
    // 作品の URL は、下の deepLink で見えるタブに開く。ここにも同じ URL を渡すと、同じ作品を2つのタブが開き、
    // 書ける手（書けるタブを1つに限る仕組み）を取り合って、片方が「読むだけ」になる（#361）
    'appium:safariInitialUrl': 'about:blank',
    'appium:webviewConnectTimeout': 120 * 1000,
  },
})
stage('Appium の session ができた')

const wait = (ms) => new Promise((done) => setTimeout(done, ms))
const native = () => driver.switchAppiumContext('NATIVE_APP')
// Safari は、見えていないページも持っている。開いた URL のページを選ぶ
let page = null
const web = async () => {
  if (!page) {
    for (let i = 0; !page; i++) {
      const contexts = await driver.execute('mobile: getContexts', { waitForWebviewMs: 5000 })
      page = contexts.find((context) => String(context.url ?? '').includes('/?check'))?.id
      if (!page && i > 20) throw new Error(`Safari のページが見えない：${JSON.stringify(contexts)}`)
      if (!page) await wait(1000)
    }
    console.log(`ページ：${page}`)
  }
  await driver.switchAppiumContext(page)
}

/** ページの中の状態。本文、入力先、見えている範囲の高さ、ページが受けた出来事。 */
const state = async () => {
  await web()
  return driver.execute(() => {
    const events = window.simEvents.splice(0)
    return {
      text: window.fuminel.text() ?? '',
      active: document.activeElement?.tagName ?? null,
      viewport: Math.round(visualViewport.height),
      inner: innerHeight,
      events,
    }
  })
}

const rows = []
const record = async (step, extra = {}) => {
  const now = await state()
  await native()
  const keyboard = await driver.isKeyboardShown()
  const row = { step, ...now, keyboard, ...extra }
  rows.push(row)
  await driver.saveScreenshot(join(out, `${String(rows.length).padStart(2, '0')}-${label}.png`))
  console.log(JSON.stringify({ ...row, text: row.text.slice(-8), events: row.events.map((e) => `${e.type}:${e.key ?? e.pointer ?? e.target}@${e.viewport}`) }))
  return row
}

let failed = false
try {
  // 読み終えるまで待ち、出来事を記録する仕掛けと、なぞれるだけの本文を入れる
  // 初めの URL は見えないページに読まれることがあるので、見えるタブで開き直す
  await native()
  await driver.execute('mobile: deepLink', { url, bundleId: 'com.apple.mobilesafari' })
  await web()
  // 入力欄と、大きさの決まった canvas ができ、作品が開く（本文を読める）まで待つ（早すぎると canvas が 1x1 で入力欄がまだ無い。
  // 作品が開く前は、本文が null で、貼り付けも押しも本文に届かない）。起動して初めの Safari は遅いので、3分まで待つ。
  // 1回の確認に時間が掛かることがあるので、回数でなく時刻で区切る。落ちたときは、どれが足りないかを出す
  const readiness = () => ({
    fuminel: !!window.fuminel,
    loadingGone: !document.getElementById('loading'),
    textarea: !!document.querySelector('textarea'),
    canvas: [...document.querySelectorAll('canvas')].some((canvas) => canvas.width > 1),
    text: !!window.fuminel && window.fuminel.text() != null,
    // 書けるタブが自分だけか。別のタブが書く手を持っていると「読むだけ」で開き、貼り付けも打鍵も本文に入らない
    mode: window.fuminel ? JSON.parse(window.fuminel.probe()).mode : null,
    readyState: document.readyState,
    log: (window.simLog ?? []).slice(-5),
    lost: window.simGraphicsLost ?? null,
  })
  const ok = (r) => r.fuminel && r.loadingGone && r.textarea && r.canvas && r.text && r.mode === 'Writable'
  let last = null
  for (const end = Date.now() + 3 * 60 * 1000; Date.now() < end; await wait(100)) {
    last = await driver.execute(readiness)
    // 起動の時点で失われた回は、3分待たずに落とす（#357）。画面を描けないので、入力も確かめられない
    if (last.lost === 'init') throw new Error('シミュレーターの描画が起動の時点で失われた（#357、SimMetalHost）')
    if (ok(last)) break
  }
  if (!ok(last)) {
    const contexts = await driver.execute('mobile: getContexts', { waitForWebviewMs: 0 }).catch((error) => error.message)
    throw new Error(`ページが3分で読み終わらない（書けるまで待った）：${JSON.stringify(last)}\n開いているページ：${JSON.stringify(contexts)}`)
  }
  stage('ページを読み終えた')
  versions.safari = await driver.execute(() => navigator.userAgent.match(/Version\/[\d.]+/)?.[0] ?? navigator.userAgent)
  await wait(1500)
  const drawn = await driver.execute(() => ({
    gpu: 'gpu' in navigator && !!navigator.gpu,
    canvases: [...document.querySelectorAll('canvas')].map((c) => `${c.width}x${c.height}:${c.getAttribute('data-backend') ?? ''}`),
    coarse: matchMedia('(pointer: coarse)').matches,
    touchPoints: navigator.maxTouchPoints,
    platform: navigator.platform,
    probe: window.fuminel.probe(),
    log: window.simLog,
  }))
  console.log(`描画：${JSON.stringify({ ...drawn, probe: undefined })}`)
  rows.push({ drawn })
  await driver.execute(() => {
    window.simEvents = []
    for (const type of ['keydown', 'beforeinput', 'focusin', 'focusout', 'pointerdown', 'pointerup', 'pointercancel']) {
      document.addEventListener(type, (event) => {
        window.simEvents.push({
          type,
          key: event.key,
          data: event.data,
          pointer: event.pointerType,
          target: event.target?.tagName,
          viewport: Math.round(visualViewport.height),
        })
      }, true)
    }
  })
  // 貼り付ける。起動してすぐの Safari では、貼り付けが空振りすることがあるので、本文が入るまで繰り返す
  for (let i = 1; ; i++) {
    await driver.execute(() => {
      const data = new DataTransfer()
      data.setData('text/plain', '吾輩は猫である。名前はまだ無い。\n'.repeat(60))
      // Safari は ClipboardEvent を作るときの clipboardData を捨てるので、作ったあとに持たせる
      const paste = new ClipboardEvent('paste', { bubbles: true, cancelable: true })
      if (!paste.clipboardData) Object.defineProperty(paste, 'clipboardData', { value: data })
      document.querySelector('textarea').dispatchEvent(paste)
    })
    await wait(1000)
    if ((await driver.execute(() => window.fuminel.text() ?? '')).length > 0) break
    if (i >= 10) throw new Error('貼り付けても本文が入らない')
    console.log(`貼り付けが入らない（${i}回目）。もう一度`)
  }
  await wait(500)

  // 指の操作は、Safari の外から XCTest で送る。ページには本物の指の出来事として届く
  await native()
  // Safari には表示の面がいくつかある。いちばん大きいものがページ
  const rects = []
  for (const view of await driver.findElements('-ios class chain', '**/XCUIElementTypeWebView')) {
    rects.push(await driver.getElementRect(view['element-6066-11e4-a52e-4f735466cecf'] ?? view.ELEMENT))
  }
  const rect = rects.sort((a, b) => b.width * b.height - a.width * a.height)[0]
  console.log(`ページの面：${JSON.stringify(rects)}`)
  const center = { x: Math.round(rect.x + rect.width / 2), y: Math.round(rect.y + rect.height / 2) }
  const touch = async (moves) => {
    await native()
    await driver.performActions([{ type: 'pointer', id: 'finger', parameters: { pointerType: 'touch' }, actions: moves }])
    await driver.releaseActions()
    await wait(700)
  }
  const tap = () =>
    touch([
      { type: 'pointerMove', duration: 0, ...center },
      { type: 'pointerDown', button: 0 },
      { type: 'pause', duration: 80 },
      { type: 'pointerUp', button: 0 },
    ])
  const drag = () =>
    touch([
      { type: 'pointerMove', duration: 0, ...center },
      { type: 'pointerDown', button: 0 },
      { type: 'pointerMove', duration: 400, x: center.x, y: center.y - 250 },
      { type: 'pointerUp', button: 0 },
    ])
  const hold = () =>
    touch([
      { type: 'pointerMove', duration: 0, ...center },
      { type: 'pointerDown', button: 0 },
      { type: 'pause', duration: 900 },
      { type: 'pointerUp', button: 0 },
    ])
  // 外付けのキーボード：HID の Keyboard/Keypad の頁（0x07）。a は 4、z は 29
  const hid = async (letters) => {
    await native()
    for (const letter of letters) {
      const usage = 4 + letter.charCodeAt(0) - 'a'.charCodeAt(0)
      await driver.execute('mobile: performIoHidEvent', { page: 0x07, usage, durationSeconds: 0.05 })
      await wait(60)
    }
    await wait(700)
  }
  // 画面のキーボード：画面に出たキーボードの鍵を、指で押す
  const soft = async (letters) => {
    await native()
    for (const letter of letters) {
      await driver.$(`-ios class chain:**/XCUIElementTypeKeyboard/**/XCUIElementTypeKey[\`name == "${letter}"\`]`).click()
    }
    await wait(700)
  }
  // 打った字が本文に入ったか。前の回の字が残っていてもよいよう、数が増えたかで見る。キーの処理が遅れるので4秒まで待つ
  // iOS は外付けのキーボードの字も、文の始めで大文字にするので、大文字と小文字を分けずに数える
  const count = (text, letters) => text.toLowerCase().split(letters).length - 1
  const text = async () => {
    await web()
    return driver.execute(() => window.fuminel.text() ?? '')
  }
  const typeAndRecord = async (send, letters, step) => {
    const before = count(await text(), letters)
    await send(letters)
    let typed = false
    for (let end = Date.now() + 4000; !typed && Date.now() < end; await wait(200)) {
      typed = count(await text(), letters) > before
    }
    return record(step, { typed })
  }
  // 準備の押し：本文にフォーカスが入るまで押し直す（シミュレーターでは、始めの押しが pointercancel になることがある）
  const tapUntilFocused = async (step) => {
    let row
    for (let i = 1; i <= 3; i++) {
      await tap()
      row = await record(i === 1 ? step : `${step}（${i}回目）`)
      if (row.active === 'TEXTAREA') break
    }
    return row
  }
  // 画面のキーボードを閉じる：Safari の入力の帯の「完了」を押す。無ければ Appium の閉じ方
  const closeKeyboard = async () => {
    await native()
    const done = await driver.$('-ios predicate string:type == "XCUIElementTypeButton" AND (name == "Done" OR label == "Done" OR name == "完了")')
    if (await done.isExisting()) await done.click()
    else await driver.hideKeyboard().catch((error) => console.error(`閉じられない：${error.message}`))
    await wait(700)
  }

  if (mode === 'ipad') {
    // A：帯が無いとき。開いた直後は、ページが入力欄にフォーカスを入れているが、指で押していないので
    // 外付けのキーボードの帯（見えている高さを減らすもの）が出ていない。この状態で打つ、なぞる、打つ
    const opened = await record('開いた（押していない）')
    const noBarFirst = await typeAndRecord(hid, 'pq', 'A：押さずに打った（pq）')
    await drag()
    const noBarDrag = await record('A：なぞった')
    const noBarAfter = await typeAndRecord(hid, 'rs', 'A：なぞったあと打った（rs）')
    // B：帯があるとき。本文を押すと帯が出る
    const focused = await tapUntilFocused('B：本文を押した')
    const first = await typeAndRecord(hid, 'ab', 'B：打った（ab）')
    // 外付けのキーボードとして扱われたかを確かめる：キーの出来事が入力欄に届き、見えている高さが画面のキーボードの分
    // （iPad Air 13 で 877/1280）まで減っていない。XCUITest の isKeyboardShown は、帯が出ていないとき、何も出ていなくても
    // 真になることがあるので使わない（#151）
    const hardware = first.viewport > first.inner * 0.8 && first.events.some((e) => e.type === 'keydown' && e.key === 'a')
    await drag()
    const barDrag = await record('B：なぞった')
    const afterDrag = await typeAndRecord(hid, 'cd', 'B：なぞったあと打った（cd）')
    await hold()
    await record('B：長押しした')
    const afterHold = await typeAndRecord(hid, 'ef', 'B：長押ししたあと打った（ef）')
    await tap()
    const afterTap = await typeAndRecord(hid, 'gh', 'B：押し直して打った（gh）')
    const summary = {
      ...versions,
      hardwareKeyboard: hardware,
      noBar: {
        viewport: `${opened.viewport}/${opened.inner}`,
        typedBeforeDrag: noBarFirst.typed,
        blurredByDrag: noBarDrag.events.some((e) => e.type === 'focusout'),
        activeAfterDrag: noBarDrag.active,
        typedAfterDrag: noBarAfter.typed,
      },
      bar: {
        viewport: `${first.viewport}/${first.inner}`,
        strip: first.viewport < first.inner ? '外付けのキーボードの帯あり' : '帯なし',
        focusedByTap: focused.active,
        typedAfterTap: first.typed,
        blurredByDrag: barDrag.events.some((e) => e.type === 'focusout'),
        typedAfterDrag: afterDrag.typed,
        typedAfterHold: afterHold.typed,
        typedAfterRetap: afterTap.typed,
      },
    }
    rows.push({ summary })
    console.log(JSON.stringify(summary))
    // 外付けのキーボードとして扱われていないときは、確かめたいことが確かめられていない
    const wrong = [
      [!hardware, '外付けのキーボードとして扱われていない（画面のキーボードが出たか、キーが入力欄に届いていない）'],
      [!first.typed, 'B：押したあと、打った字が入らない'],
      [!afterDrag.typed, 'B：なぞったあと、打った字が入らない（#151）'],
      [!afterHold.typed, 'B：長押ししたあと、打った字が入らない（#151）'],
      [!afterTap.typed, 'B：押し直したあと、打った字が入らない'],
    ].filter(([bad]) => bad)
    for (const [, what] of wrong) console.error(what)
    if (wrong.length) failed = true
  } else {
    await record('開いた')
    const rounds = []
    for (let round = 1; round <= 3; round++) {
      const shown = await tapUntilFocused(`${round}回目：本文を押した`)
      const letter = String.fromCharCode(96 + round)
      const wrote = await typeAndRecord(soft, letter, `${round}回目：打った（${letter}）`)
      await closeKeyboard()
      const hidden = await record(`${round}回目：キーボードを閉じた`)
      rounds.push({ shown: shown.keyboard, typed: wrote.typed, hidden: !hidden.keyboard })
    }
    await tapUntilFocused('もう一度押した')
    await drag()
    const dragged = await record('キーボードを出したままなぞった')
    const afterDrag = await typeAndRecord(soft, 'xy', 'なぞったあと打った（xy）')
    // 閉じたあとになぞっても、画面のキーボードが出てこない。そのあと押せば出る（#144）
    await closeKeyboard()
    const closed = await record('キーボードを閉じた')
    await drag()
    const closedDrag = await record('閉じたままなぞった')
    await tap()
    const reopened = await record('なぞったあと押した')
    const afterReopen = reopened.keyboard ? await typeAndRecord(soft, 'z', '押したあと打った（z）') : { typed: false }
    const summary = {
      ...versions,
      rounds,
      keyboardAfterDrag: dragged.keyboard,
      typedAfterDrag: afterDrag.typed,
      closed: !closed.keyboard,
      keyboardAfterClosedDrag: closedDrag.keyboard,
      keyboardAfterTapAgain: reopened.keyboard,
      typedAfterTapAgain: afterReopen.typed,
    }
    rows.push({ summary })
    console.log(JSON.stringify(summary))
    const wrong = [
      ...rounds.flatMap((round, i) => [
        [!round.shown, `${i + 1}回目：押しても画面のキーボードが出ない`],
        [!round.typed, `${i + 1}回目：打った字が入らない`],
        [!round.hidden, `${i + 1}回目：「完了」で閉じない`],
      ]),
      [!summary.keyboardAfterDrag, '出したままなぞると、画面のキーボードが消えた'],
      [!summary.typedAfterDrag, '出したままなぞったあと、打った字が入らない'],
      [!summary.closed, '「完了」で閉じない'],
      [summary.keyboardAfterClosedDrag, '閉じたままなぞると、画面のキーボードが出た（#144）'],
      [!summary.keyboardAfterTapAgain, 'なぞったあと押しても、画面のキーボードが出ない（#144）'],
      [!summary.typedAfterTapAgain, 'なぞったあと押したあと、打った字が入らない'],
    ].filter(([bad]) => bad)
    for (const [, what] of wrong) console.error(what)
    if (wrong.length) failed = true
  }
} catch (error) {
  console.error(error)
  failed = true
  await driver.saveScreenshot(join(out, `failed-${label}.png`)).catch(() => {})
} finally {
  await writeFile(join(out, `${label}.json`), JSON.stringify(rows, null, 2))
  // 描画を失った所（init：起動の時点、open：窓を開いたあと一度も描く前、draw：描いたあと）。無ければ「なし」
  const lost = await driver.execute(() => window.simGraphicsLost ?? null).catch(() => null)
  console.log(`graphics-lost: ${lost ?? 'なし'}`)
  // 描画を失っても、panic しないこと（#357）
  const panics = await driver.execute(() => (window.simLog ?? []).filter((line) => /panicked/.test(line))).catch(() => [])
  if (panics.length) {
    failed = true
    console.error(`panic した：${JSON.stringify(panics.slice(0, 3))}`)
  }
  if (process.env.GITHUB_STEP_SUMMARY) {
    const lines = [`### ${label}（${device.name}・iOS ${device.platformVersion}）`, '', `版：${Object.entries(versions).map(([key, value]) => `${key} ${value}`).join(' ／ ')}`, '', `graphics-lost: ${lost ?? 'なし'}`, '', '| 手順 | 本文の末尾 | 入力先 | 画面のキーボード | 見えている高さ | 出来事 |', '|---|---|---|---|---|---|']
    for (const row of rows.filter((row) => row.step)) {
      const events = row.events.map((e) => `${e.type}:${e.key ?? e.pointer ?? e.target}`).join(' ')
      lines.push(`| ${row.step}${row.typed === undefined ? '' : row.typed ? '：入った' : '：入らない'} | ${JSON.stringify(row.text.slice(-12))} | ${row.active} | ${row.keyboard ? '出ている' : '出ていない'} | ${row.viewport}/${row.inner} | ${events} |`)
    }
    const summary = rows.find((row) => row.summary)?.summary
    if (summary) lines.push('', '```json', JSON.stringify(summary, null, 2), '```')
    await appendFile(process.env.GITHUB_STEP_SUMMARY, `${lines.join('\n')}\n\n`)
  }
  await driver.deleteSession().catch(() => {})
  server.close()
}
process.exit(failed ? 1 : 0)
