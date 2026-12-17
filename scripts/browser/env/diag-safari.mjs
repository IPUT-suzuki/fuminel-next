// 本物の Safari で、試験の道具が頼りにすることを調べて書き出す（#248）。試験ではなく、落とさない。
// 使い方：node scripts/browser/env/diag-safari.mjs（macOS で、`sudo safaridriver --enable` のあと）。GitHub では仕事の要約に出る。
//
// 調べること
// - キーの送り方：Shift と特別なキーを送ったとき、ページが受ける `keydown` の `key`・`code`・`keyCode`（safaridriver の不具合の確かめ、#248）
// - クリップボード：WebDriver から送ったキーで、本物のクリップボードに入るか（試験用のクリップボードに替えた理由）
// - 窓の大きさの下限、マウスを窓の外へ動かせるか、ホイール
// - 本物の日本語入力を出せるか（System Events で字を打つ）
import { execFileSync, spawn } from 'node:child_process'
import { appendFileSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createServer } from 'node:http'
import { createServer as net } from 'node:net'
import { Driver } from './driver.mjs'
import { decode } from './png.mjs'

const out = []
const say = (title, value) => {
  const text = typeof value === 'string' ? value : JSON.stringify(value)
  console.log(`${title}\t${text}`)
  out.push(`| ${title} | ${text.replaceAll('|', '\\|')} |`)
}
const sh = (command, args) => {
  try {
    return execFileSync(command, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], timeout: 120_000 }).trim()
  } catch (error) {
    return `失敗：${String(error.stderr || error.message).trim().split('\n')[0]}`
  }
}
const wait = (ms) => new Promise((done) => setTimeout(done, ms))

say('macOS', sh('sw_vers', ['-productVersion']))
say('Safari', sh('defaults', ['read', '/Applications/Safari.app/Contents/Info', 'CFBundleShortVersionString']))

const beacons = []
const page = createServer((request, response) => {
  if (request.url.startsWith('/beacon')) {
    beacons.push(request.url)
    return response.writeHead(204).end()
  }
  response.writeHead(200, { 'content-type': 'text/html' })
  response.end('<!doctype html><meta charset="utf-8"><textarea id="t" rows="6" cols="40">あいうえお\nかきくけこ\nさしすせそ</textarea><div style="height:3000px"></div>')
}).listen(0, '127.0.0.1')
await new Promise((done) => page.on('listening', done))
const url = `http://127.0.0.1:${page.address().port}/`

const port = await new Promise((resolve) => {
  const server = net().listen(0, '127.0.0.1', () => {
    const { port } = server.address()
    server.close(() => resolve(port))
  })
})
const child = spawn('safaridriver', ['-p', String(port)], { stdio: 'ignore' })
let driver
for (let tries = 0; tries < 100 && !driver; tries++) {
  try {
    await fetch(`http://127.0.0.1:${port}/status`)
    driver = new Driver(`http://127.0.0.1:${port}`)
  } catch {
    await wait(100)
  }
}
let swift
try {
  await driver.start({ browserName: 'safari' })
  const run = (script, ...args) => driver.session('POST', '/execute/sync', { script, args })
  const actions = (...list) => driver.session('POST', '/actions', { actions: list })
  const keys = (...list) => actions({ type: 'key', id: 'keyboard', actions: list })
  const down = (value) => ({ type: 'keyDown', value })
  const up = (value) => ({ type: 'keyUp', value })
  await driver.session('POST', '/url', { url })
  await run(`
    window.seen = []
    for (const type of ['keydown']) {
      addEventListener(type, (e) => window.seen.push([e.key, e.code, e.keyCode, e.shiftKey, e.ctrlKey, e.metaKey].join(' ')), true)
    }
    document.getElementById('t').focus()
  `)

  // --- キー ---
  const K = { Shift: '\uE008', Control: '\uE009', Meta: '\uE03D', Down: '\uE015', Up: '\uE013', Left: '\uE012', Right: '\uE014', Home: '\uE011', End: '\uE010', PageUp: '\uE00E', PageDown: '\uE00F', F10: '\uE03A', Backspace: '\uE003', Enter: '\uE007', Tab: '\uE004', a: 'a', x: 'x', z: 'z' }
  const combos = [
    ['Down'], ['Shift', 'Down'], ['Shift', 'Up'], ['Shift', 'Left'], ['Shift', 'Right'], ['Shift', 'Home'], ['Shift', 'End'],
    ['Shift', 'PageUp'], ['Shift', 'PageDown'], ['Control', 'Home'], ['Control', 'Shift', 'Home'], ['Control', 'Shift', 'End'],
    ['Control', 'a'], ['Meta', 'a'], ['Shift', 'F10'], ['Shift', 'Enter'], ['Shift', 'Backspace'], ['Shift', 'Tab'],
  ]
  for (const combo of combos) {
    const names = combo.map((name) => K[name] ?? name)
    await run('window.seen.length = 0; document.getElementById("t").focus()')
    try {
      await keys(...names.map(down), ...[...names].reverse().map(up))
      await wait(100)
      const seen = await run('return window.seen')
      say(`keydown ${combo.join('+')}`, seen.map((line) => line.replace(/[\u0000-\u001f\uF700-\uF8FF]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`)).join(' / '))
    } catch (error) {
      say(`keydown ${combo.join('+')}`, `失敗：${error.message.split('\n')[0]}`)
    }
  }

  // --- クリップボード ---
  const board = async (modifier) => {
    await run('const t = document.getElementById("t"); t.value = "あいうえお"; t.focus(); t.setSelectionRange(0, 0)')
    sh('pbcopy', [])
    await keys(down(K[modifier]), down('a'), up('a'), down('x'), up('x'), up(K[modifier]))
    await wait(300)
    const field = await run('return document.getElementById("t").value')
    const real = sh('pbpaste', [])
    const api = await driver.session('POST', '/execute/async', {
      script: 'const done = arguments[arguments.length - 1]; navigator.clipboard.readText().then((t) => done("読めた：" + t), (e) => done("拒まれた：" + e.name))',
      args: [],
    })
    say(`クリップボード ${modifier}+a, ${modifier}+x`, `欄の中：${JSON.stringify(field)}、OS のクリップボード：${JSON.stringify(real)}、navigator.clipboard.readText：${api}`)
  }
  await board('Control')
  await board('Meta')

  // --- 窓の大きさ ---
  for (const width of [900, 500, 390, 300]) {
    try {
      await driver.session('POST', '/window/rect', { width, height: 700 })
      await wait(300)
      say(`窓の幅 ${width} を頼んだとき`, await run('return [innerWidth, innerHeight, devicePixelRatio]'))
    } catch (error) {
      say(`窓の幅 ${width} を頼んだとき`, `失敗：${error.message.split('\n')[0]}`)
    }
  }
  await driver.session('POST', '/window/rect', { width: 1000, height: 800 })

  // --- マウスとホイール ---
  for (const [x, y] of [[-60, 300], [5000, 300], [300, 5000]]) {
    try {
      await actions({ type: 'pointer', id: 'mouse', parameters: { pointerType: 'mouse' }, actions: [{ type: 'pointerMove', x, y, origin: 'viewport', duration: 0 }] })
      say(`マウスを (${x}, ${y}) へ`, '動いた')
    } catch (error) {
      say(`マウスを (${x}, ${y}) へ`, `失敗：${error.message.split('\n')[0]}`)
    }
  }
  try {
    await run('window.scrollTo(0, 0)')
    await actions({ type: 'wheel', id: 'wheel', actions: [{ type: 'scroll', x: 300, y: 300, deltaX: 0, deltaY: 300, origin: 'viewport', duration: 0 }] })
    await wait(300)
    say('ホイールを 300 回す', `scrollY ${await run('return scrollY')}`)
  } catch (error) {
    say('ホイールを 300 回す', `失敗：${error.message.split('\n')[0]}`)
  }

  // --- 画面の写真：キャンバスの中身が写るか ---
  // アプリは canvas に描く。2D と WebGL と WebGPU の絵が、WebDriver の写真に写るかを、色の数で見る
  try {
    await run(`
      document.body.insertAdjacentHTML('beforeend', '<canvas id="c2" width="100" height="40" style="position:fixed;left:0;top:0"></canvas><canvas id="cg" width="100" height="40" style="position:fixed;left:120px;top:0"></canvas>')
      const two = document.getElementById('c2').getContext('2d')
      two.fillStyle = '#d00'; two.fillRect(0, 0, 100, 40)
      const gl = document.getElementById('cg').getContext('webgl2')
      if (gl) { gl.clearColor(0, 0.6, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT) }
      window.hasGl = !!gl
    `)
    await wait(300)
    const png = Buffer.from(await driver.session('GET', '/screenshot'), 'base64')
    const { width, height, data } = decode(png)
    const at = (x, y) => [...data.subarray((y * width + x) * 4, (y * width + x) * 4 + 3)].join(',')
    const scale = width / (await run('return innerWidth'))
    say('写真に canvas が写るか', `写真 ${width}x${height}（画面の ${scale} 倍）、2D の中 ${at(Math.round(20 * scale), Math.round(20 * scale))}、WebGL の中 ${at(Math.round(140 * scale), Math.round(20 * scale))}（WebGL ${await run('return window.hasGl')}）、WebGPU ${await run('return typeof navigator.gpu')}`)
  } catch (error) {
    say('写真に canvas が写るか', `失敗：${error.message}`)
  }

  // --- 窓をまたぐ止まり方 ---
  // 1つの窓の処理を止めている間、同じ所を開いた別の窓の命令が通るか（別々の処理で動いているか）
  try {
    const first = await driver.session('GET', '/window')
    const { handle: second } = await driver.session('POST', '/window/new', { type: 'window' })
    await driver.session('POST', '/window', { handle: second })
    await driver.session('POST', '/url', { url })
    await driver.session('POST', '/window', { handle: first })
    await run('setTimeout(() => { const end = performance.now() + 4000; while (performance.now() < end); }, 0); return 1')
    await driver.session('POST', '/window', { handle: second })
    const start = Date.now()
    await run('return performance.now()')
    say('止めた窓のほかの窓へ命令が通るまで', `${Date.now() - start}ms（4000ms 近くなら、同じ処理で動いている）`)
    await driver.session('DELETE', '/window')
    await driver.session('POST', '/window', { handle: first })
  } catch (error) {
    say('止めた窓のほかの窓へ命令が通るまで', `失敗：${error.message}`)
  }

  // --- 窓を閉じるとき、ページを離れる処理と、裏の処理が動くか ---
  // 「打った直後に閉じても残る」の確かめが、Safari で落ちる。閉じるときに、裏の処理（Worker）へ送った頼みが届くかを見る
  try {
    const first = await driver.session('GET', '/window')
    const { handle: closing } = await driver.session('POST', '/window/new', { type: 'window' })
    await driver.session('POST', '/window', { handle: closing })
    await driver.session('POST', '/url', { url })
    await run(`
      const source = "onmessage = (event) => fetch('/beacon?worker-' + event.data)"
      const worker = new Worker(URL.createObjectURL(new Blob([source])))
      window.worker = worker
      addEventListener('pagehide', () => { worker.postMessage('pagehide'); navigator.sendBeacon('/beacon?main-pagehide') })
      document.addEventListener('visibilitychange', () => worker.postMessage('visibility-' + document.visibilityState))
      worker.postMessage('before')
    `)
    await wait(500)
    beacons.length = 0
    await run('window.worker.postMessage("just-before-close"); return 1')
    await driver.session('DELETE', '/window')
    await driver.session('POST', '/window', { handle: first })
    await wait(2000)
    say('窓を閉じる直前に Worker へ送った頼みと、ページを離れる処理', beacons.length ? beacons.join(' ') : '何も届かなかった')
  } catch (error) {
    say('窓を閉じる直前に Worker へ送った頼みと、ページを離れる処理', `失敗：${error.message}`)
  }

  // 調べものが返らないときに、仕事全体を止めないよう、命令の上限を短くする
  await driver.session('POST', '/timeouts', { script: 30_000 })
  say('OS の「動きを減らす」', await run("return matchMedia('(prefers-reduced-motion: reduce)').matches ? '減らす' : '減らさない'"))
  // --- ホイールを続けて回す ---
  try {
    await run('document.body.style.height = "20000px"; window.scrollTo(0, 0); return 1')
    const wheel = (y) => actions({ type: 'wheel', id: 'wheel', actions: [{ type: 'scroll', x: 300, y: 300, deltaX: 0, deltaY: y, origin: 'viewport', duration: 0 }] })
    const seen = []
    for (let i = 0; i < 4; i++) {
      await wheel(600)
      seen.push(await run('return scrollY'))
    }
    await wait(500)
    seen.push(await run('return scrollY'))
    say('ホイールを600ずつ4回回したあとの scrollY（回すたび、最後は0.5秒後）', seen.join(' '))
    await run('window.scrollTo(0, 0); return 1')
    const released = []
    for (let i = 0; i < 4; i++) {
      await wheel(600)
      await driver.session('DELETE', '/actions')
      released.push(await run('return scrollY'))
    }
    say('同じことを、回すたびに操作を放して', released.join(' '))
  } catch (error) {
    say('ホイールを続けて回す', `失敗：${error.message.split('\n')[0]}`)
  }
  // --- 別の窓にいる間、タイマーが動くか。ページを離れたあと、同期の書き口がいつ放されるか ---
  // 「前のタブが答えなければ」の試験は、別の窓のページを busy loop で止める。タイマーが遅れれば止まらない。
  // 「壊れたファイル」の試験は、ページを離れたあと、前の Worker が置き場を放すのを待つ
  try {
    const start = await driver.session('GET', '/window')
    const { handle: back } = await driver.session('POST', '/window/new', { type: 'window' })
    await driver.session('POST', '/window', { handle: back })
    await driver.session('POST', '/url', { url })
    await run('window.t0 = Date.now(); window.late = -1; setTimeout(() => { window.late = Date.now() - window.t0 }, 0); return 1')
    await driver.session('POST', '/window', { handle: start })
    await wait(2000)
    await driver.session('POST', '/window', { handle: back })
    const late = await run('return window.late')
    say('別の窓にいる間の setTimeout 0 の遅れ（ミリ秒、-1 は2秒たっても動かない）', String(late))
    await driver.session('POST', '/window', { handle: start })
    await driver.session('POST', '/window', { handle: back })
    const hold = `
      const done = arguments[arguments.length - 1]
      const source = "onmessage = async () => { try { const root = await navigator.storage.getDirectory(); const file = await root.getFileHandle('diag-lock', { create: true }); const handle = await file.createSyncAccessHandle(); postMessage('held') } catch (error) { postMessage('error ' + error.name + ' ' + error.message) } }"
      const worker = new Worker(URL.createObjectURL(new Blob([source])))
      worker.onmessage = (event) => done(event.data)
      worker.onerror = (event) => done('error ' + event.message)
      worker.postMessage(1)`
    say('同期の書き口を持った Worker', await driver.session('POST', '/execute/async', { script: hold, args: [] }))
    await driver.session('POST', '/url', { url: `${url}?next` })
    const probe = `
      const done = arguments[arguments.length - 1]
      const began = Date.now()
      const source = "onmessage = async () => { try { const root = await navigator.storage.getDirectory(); const file = await root.getFileHandle('diag-lock'); const handle = await file.createSyncAccessHandle(); handle.close(); postMessage('ok') } catch (error) { postMessage(error.name) } }"
      const tries = []
      const attempt = () => {
        const worker = new Worker(URL.createObjectURL(new Blob([source])))
        worker.onmessage = (event) => {
          worker.terminate()
          tries.push(event.data)
          if (event.data === 'ok' || Date.now() - began > 20000) done((Date.now() - began) + 'ms ' + tries.slice(-1) + ' 試み' + tries.length + '回 ' + tries[0])
          else setTimeout(attempt, 100)
        }
        worker.postMessage(1)
      }
      attempt()`
    say('ページを離れたあと、同期の書き口を取れるまで', await driver.session('POST', '/execute/async', { script: probe, args: [] }))
    // 窓を閉じたあとは、放されるか
    await driver.session('POST', '/window', { handle: back })
    await driver.session('POST', '/url', { url })
    await run('return 1')
    say('同期の書き口を持った Worker（窓を閉じる側）', await driver.session('POST', '/execute/async', { script: hold, args: [] }))
    await driver.session('DELETE', '/window')
    await driver.session('POST', '/window', { handle: start })
    await driver.session('POST', '/url', { url: `${url}?after-close` })
    say('窓を閉じたあと、同期の書き口を取れるまで', await driver.session('POST', '/execute/async', { script: probe, args: [] }))
  } catch (error) {
    say('別の窓のタイマーと、同期の書き口の放し方', `失敗：${error.message}`)
  }

  // --- ページを止める3つの方法：止めている間に、別の窓から、止めたページの印の古さを見る ---
  try {
    const start = await driver.session('GET', '/window')
    const { handle: target } = await driver.session('POST', '/window/new', { type: 'window' })
    const freezers = {
      setTimeout: 'setTimeout(() => { const end = Date.now() + 3000; while (Date.now() < end); }, 0); return 1',
      MessageChannel:
        'const { port1, port2 } = new MessageChannel(); port1.onmessage = () => { const end = Date.now() + 3000; while (Date.now() < end); }; port2.postMessage(0); return 1',
      '返したあとに止める':
        'const done = arguments[arguments.length - 1]; done(1); const end = Date.now() + 3000; while (Date.now() < end);',
    }
    for (const [name, code] of Object.entries(freezers)) {
      await driver.session('POST', '/window', { handle: target })
      await driver.session('POST', '/url', { url: `${url}?freeze-${encodeURIComponent(name)}` })
      await run('setInterval(() => localStorage.setItem("diag-beat", String(Date.now())), 20); return 1')
      await wait(300)
      await driver.session('POST', '/window', { handle: target })
      if (name === '返したあとに止める') await driver.session('POST', '/execute/async', { script: code, args: [] })
      else await run(code)
      await driver.session('POST', '/window', { handle: start })
      await wait(1200)
      const age = await run('return Date.now() - Number(localStorage.getItem("diag-beat"))')
      say(`止める方法「${name}」で、1.2秒後の印の古さ（ミリ秒。1000前後以上なら止まっている）`, String(age))
      await wait(2500)
    }
    await driver.session('POST', '/window', { handle: target })
    await driver.session('DELETE', '/window')
    await driver.session('POST', '/window', { handle: start })
  } catch (error) {
    say('ページを止める方法', `失敗：${error.message}`)
  }

  // --- Web Locks：別の窓が持つ鍵を、止まっている間・窓を閉じたあとも持ち続けるか ---
  try {
    await driver.session('POST', '/timeouts', { script: 30_000 })
    const start = await driver.session('GET', '/window')
    const { handle: owner } = await driver.session('POST', '/window/new', { type: 'window' })
    await driver.session('POST', '/window', { handle: owner })
    await driver.session('POST', '/url', { url: `${url}?locks` })
    const grab = `
      const done = arguments[arguments.length - 1]
      navigator.locks.request('diag-writer', { mode: 'exclusive' }, () => new Promise(() => {}))
      setTimeout(() => done('持った'), 300)`
    say('別の窓が鍵を持つ', await driver.session('POST', '/execute/async', { script: grab, args: [] }))
    await driver.session('POST', '/window', { handle: start })
    const ask = `
      const done = arguments[arguments.length - 1]
      navigator.locks.request('diag-writer', { ifAvailable: true }, (lock) => done(lock ? '取れた' : '取れない'))`
    say('もう1つの窓から、鍵を頼む', await driver.session('POST', '/execute/async', { script: ask, args: [] }))
    await driver.session('POST', '/window', { handle: owner })
    await run('window.stop2 = false; setTimeout(() => { const end = Date.now() + 4000; while (Date.now() < end); }, 0); return 1')
    await driver.session('POST', '/window', { handle: start })
    await wait(1500)
    say('鍵を持つ窓が止まっている間に、もう1つの窓から頼む', await driver.session('POST', '/execute/async', { script: ask, args: [] }))
    await wait(3000)
    await driver.session('POST', '/window', { handle: owner })
    await driver.session('DELETE', '/window')
    await driver.session('POST', '/window', { handle: start })
    const wait2 = `
      const done = arguments[arguments.length - 1]
      const began = Date.now()
      navigator.locks.request('diag-writer', () => done((Date.now() - began) + 'ms'))
      setTimeout(() => done('10秒たっても取れない'), 10000)`
    say('鍵を持つ窓を閉じてから、取れるまで', await driver.session('POST', '/execute/async', { script: wait2, args: [] }))
  } catch (error) {
    say('Web Locks', `失敗：${error.message}`)
  }

  // --- 本物の日本語入力 ---
  // 入力ソース（日本語のローマ字入力）を有効にして選び、System Events で字を打ち、ページが受ける出来事の順を記録する。
  say('入力ソース（初め）', sh('defaults', ['read', 'com.apple.HIToolbox', 'AppleEnabledInputSources']).replace(/\s+/g, ' ').slice(0, 300))
  swift = join(mkdtempSync(join(tmpdir(), 'fuminel-ime-')), 'source.swift')
  writeFileSync(
    swift,
    `import Carbon
import Foundation
func prop(_ s: TISInputSource, _ k: CFString) -> String {
  guard let p = TISGetInputSourceProperty(s, k) else { return "" }
  return Unmanaged<CFString>.fromOpaque(p).takeUnretainedValue() as String
}
let all = TISCreateInputSourceList(nil, true).takeRetainedValue() as! [TISInputSource]
var names: [String] = []
for s in all { let id = prop(s, kTISPropertyInputSourceID); if id.contains("Kotoeri") || id.contains("Japanese") { names.append(id) } }
print("日本語の入力ソース：" + names.joined(separator: ", "))
// 引数の入力ソースを、前から順に有効にし、少し待って、最後のものを選ぶ（親の入力方法を先に有効にする）
let wants = Array(CommandLine.arguments.dropFirst())
for want in wants {
  for s in all where prop(s, kTISPropertyInputSourceID) == want {
    print("有効にする \\(want)：\\(TISEnableInputSource(s))、選択できるか：\\(TISGetInputSourceProperty(s, kTISPropertyInputSourceIsSelectCapable) != nil)")
  }
}
Thread.sleep(forTimeInterval: 2)
if let last = wants.last {
  for s in all where prop(s, kTISPropertyInputSourceID) == last { print("選ぶ：\\(TISSelectInputSource(s))") }
}
print("今の入力ソース：" + prop(TISCopyCurrentKeyboardInputSource().takeRetainedValue(), kTISPropertyInputSourceID))
`,
  )
  say('入力ソースの一覧', sh('swift', [swift]))
  say('日本語（ローマ字）を選ぶ', sh('swift', [swift, 'com.apple.inputmethod.Kotoeri.RomajiTyping', 'com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese']))
  await run(`
    const field = document.getElementById('t')
    field.value = ''
    window.log = []
    for (const type of ['keydown', 'compositionstart', 'compositionupdate', 'compositionend', 'beforeinput', 'input']) {
      field.addEventListener(type, (e) => window.log.push([type, e.key ?? e.inputType ?? '', e.keyCode ?? '', e.data ?? '', e.isComposing, field.value].join(' ')), true)
    }
    field.focus()
  `)
  sh('osascript', ['-e', 'tell application "Safari" to activate'])
  await wait(1500)
  say('System Events で字を打つ（nihon）', sh('osascript', ['-e', 'tell application "System Events" to keystroke "nihon"']) || '打てた')
  await wait(500)
  sh('osascript', ['-e', 'tell application "System Events" to key code 49'])
  await wait(500)
  sh('osascript', ['-e', 'tell application "System Events" to key code 36'])
  await wait(700)
  const log = await Promise.race([run('return window.log'), wait(20_000).then(() => ['（読み出しが20秒返らなかった）'])])
  say('IME の記録（本物のキーボード入力）', log.length ? log.join(' ／ ') : '何も届かなかった')
  say('IME のあとの欄', await Promise.race([run('return document.getElementById("t").value'), wait(20_000).then(() => '（20秒返らなかった）')]))
} finally {
  // 日本語の入力ソースを選んだままにすると、あとの試験のキーが日本語入力に取られる。必ず戻す
  if (swift) say('入力ソースを戻す', sh('swift', [swift, 'com.apple.keylayout.US']).split('\n').slice(-2).join(' ／ '))
  await Promise.race([driver?.end(), wait(10_000)])
  child.kill()
  page.close()
  if (process.env.GITHUB_STEP_SUMMARY) {
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, `### Safari の調べもの\n\n| 項目 | 結果 |\n|---|---|\n${out.join('\n')}\n\n`)
  }
}
process.exit(0)
