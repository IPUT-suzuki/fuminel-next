// 本物の Safari で、試験の道具が頼りにすることを調べて書き出す（#248）。試験ではなく、落とさない。
// 使い方：node scripts/browser/env/diag-safari.mjs（macOS で、`sudo safaridriver --enable` のあと）。GitHub では仕事の要約に出る。
//
// 調べること
// - キーの送り方：Shift と特別なキーを送ったとき、ページが受ける `keydown` の `key`・`code`・`keyCode`（safaridriver の不具合の確かめ、#248）
// - クリップボード：WebDriver から送ったキーで、本物のクリップボードに入るか（試験用のクリップボードに替えた理由）
// - 窓の大きさの下限、マウスを窓の外へ動かせるか、ホイール
// - 本物の日本語入力を出せるか（System Events で字を打つ）
import { execFileSync, spawn } from 'node:child_process'
import { appendFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { createServer as net } from 'node:net'
import { Driver } from './driver.mjs'

const out = []
const say = (title, value) => {
  const text = typeof value === 'string' ? value : JSON.stringify(value)
  console.log(`${title}\t${text}`)
  out.push(`| ${title} | ${text.replaceAll('|', '\\|')} |`)
}
const sh = (command, args) => {
  try {
    return execFileSync(command, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], timeout: 20_000 }).trim()
  } catch (error) {
    return `失敗：${String(error.stderr || error.message).trim().split('\n')[0]}`
  }
}
const wait = (ms) => new Promise((done) => setTimeout(done, ms))

say('macOS', sh('sw_vers', ['-productVersion']))
say('Safari', sh('defaults', ['read', '/Applications/Safari.app/Contents/Info', 'CFBundleShortVersionString']))

const page = createServer((request, response) => {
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
    ['ArrowDown'], ['Shift', 'Down'], ['Shift', 'Up'], ['Shift', 'Left'], ['Shift', 'Right'], ['Shift', 'Home'], ['Shift', 'End'],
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

  // --- 本物の日本語入力 ---
  say('入力ソース', sh('defaults', ['read', 'com.apple.HIToolbox', 'AppleEnabledInputSources']).replace(/\s+/g, ' ').slice(0, 300))
  say('System Events で字を打つ', sh('osascript', ['-e', 'tell application "System Events" to keystroke "a"']) || '打てた')
} finally {
  await driver?.end()
  child.kill()
  page.close()
  if (process.env.GITHUB_STEP_SUMMARY) {
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, `### Safari の調べもの\n\n| 項目 | 結果 |\n|---|---|\n${out.join('\n')}\n\n`)
  }
}
process.exit(0)
