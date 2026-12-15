// dist/ を Chromium で開き、変換・操作・長い文章の速さを確かめる。
// 使い方：./build.sh && pnpm run check [写真を置くフォルダ]
import assert from 'node:assert/strict'
import { createReadStream } from 'node:fs'
import { createServer } from 'node:http'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'

const dist = fileURLToPath(new URL('../../dist', import.meta.url))
const shots = process.argv[2]
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm' }
const server = createServer((request, response) => {
  const name = request.url === '/' ? 'index.html' : request.url.slice(1)
  const type = types[extname(name)] ?? 'application/octet-stream'
  createReadStream(join(dist, name))
    .on('open', () => response.writeHead(200, { 'content-type': type }))
    .on('error', () => response.writeHead(404).end())
    .pipe(response)
})
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))

const browser = await chromium.launch({
  channel: 'chromium',
  args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--disable-features=WebGPU'],
})
const context = await browser.newContext({
  viewport: { width: 1100, height: 720 },
  permissions: ['clipboard-read', 'clipboard-write'],
})
const page = await context.newPage()
const problems = []
page.on('pageerror', (error) => problems.push(String(error)))
page.on('console', (message) => {
  if (message.type() === 'error' && !message.text().includes('404')) problems.push(message.text())
})
await page.goto(`http://127.0.0.1:${server.address().port}/`)
await page.waitForFunction(() => window.tategaki?.probe())
const cdp = await context.newCDPSession(page)

const settle = () =>
  page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))),
  )
const probe = async () => {
  await settle()
  return JSON.parse(await page.evaluate(() => window.tategaki.probe()))
}
const compose = (text) =>
  cdp.send('Input.imeSetComposition', {
    text,
    selectionStart: text.length,
    selectionEnd: text.length,
  })
const commit = (text) => cdp.send('Input.insertText', { text })
const shot = (name) => shots && page.screenshot({ path: join(shots, `${name}.png`) })
const imeBox = () =>
  page.evaluate(() => {
    const { x, y, width, height } = document.querySelector('textarea, input').getBoundingClientRect()
    return { x, y, width, height, active: document.activeElement.tagName }
  })

const results = []
const check = async (name, run) => {
  try {
    const note = await run()
    results.push([true, name, note])
  } catch (error) {
    results.push([false, name, error.message.split('\n').slice(0, 12).join('\n')])
  }
}

const initial = await probe()

await check('変換の途中と確定で文字が消えず、重ならず、カーソルが飛ばない', async () => {
  await page.mouse.click(1049, 300)
  const before = await probe()
  const at = before.head
  const head = before.text.slice(0, at)
  const tail = before.text.slice(at)
  for (const text of ['k', 'か', 'かn', 'かんj', 'かんじ', '漢字', '感じ']) {
    await compose(text)
    const now = await probe()
    assert.equal(now.text, head + text + tail)
    assert.equal(now.head, at + text.length)
    assert.equal(now.marked, true)
  }
  await shot('compose')
  await commit('漢字')
  const after = await probe()
  assert.equal(after.text, head + '漢字' + tail)
  assert.equal(after.head, at + 2)
  assert.equal(after.marked, false)
})

await check('変換を取り消すと元の本文に戻る', async () => {
  const before = await probe()
  await compose('けす')
  await compose('')
  const after = await probe()
  assert.equal(after.text, before.text)
  assert.equal(after.head, before.head)
})

await check('選んだ範囲を変換で置き換える', async () => {
  const before = await probe()
  await page.keyboard.press('Shift+ArrowUp')
  await page.keyboard.press('Shift+ArrowUp')
  await compose('もじ')
  await commit('文字')
  const after = await probe()
  const at = before.head
  assert.equal(after.text, before.text.slice(0, at - 2) + '文字' + before.text.slice(at))
})

await check('変換を受ける入力欄がカーソルの位置へ動く', async () => {
  const notes = []
  for (const [x, y] of [
    [1049, 200],
    [929, 400],
    [769, 300],
  ]) {
    await page.mouse.click(x, y)
    const start = await probe()
    for (const text of ['へ', 'へん', 'へんか']) await compose(text)
    const now = await probe()
    // 入力欄は次のコマで動く。変換中の文字の始まり（同じ行にある部分）に置く
    await page.waitForFunction(
      ({ x, y }) => {
        const box = document.querySelector('textarea, input').getBoundingClientRect()
        return Math.abs(box.x - x) < 1 && Math.abs(box.y - y) < 1
      },
      { x: start.caretX, y: start.caretY },
      { timeout: 2000 },
    )
    const box = await imeBox()
    notes.push(`変換の始まり(${start.caretX},${start.caretY}) カーソル(${now.caretX},${now.caretY}) 入力欄(${box.x},${box.y})`)
    await compose('')
  }
  return notes.join(' / ')
})

await check('矢印：下で次の文字、左で次の行', async () => {
  await page.keyboard.press('Control+Home')
  const start = await probe()
  await page.keyboard.press('ArrowDown')
  const down = await probe()
  assert.equal(down.head, start.head + 1)
  assert.ok(down.caretY > start.caretY)
  await page.keyboard.press('ArrowLeft')
  const left = await probe()
  assert.ok(left.caretX < down.caretX)
  await page.keyboard.press('ArrowRight')
  assert.equal((await probe()).head, down.head)
})

await check('文字・改行・削除・コピー・貼り付け', async () => {
  await page.keyboard.press('Control+Home')
  const before = (await probe()).text
  await page.keyboard.type('abc')
  await page.keyboard.press('Enter')
  assert.equal((await probe()).text, `abc\n${before}`)
  await page.keyboard.press('Backspace')
  await page.keyboard.press('Shift+ArrowUp')
  await page.keyboard.press('Control+x')
  await page.waitForTimeout(100) // クリップボードへの書き込みは画面の状態に出ない
  assert.equal((await probe()).text, `ab${before}`)
  await page.keyboard.press('Control+v')
  await page.waitForTimeout(100)
  assert.equal((await probe()).text, `abc${before}`)
  for (let i = 0; i < 3; i++) await page.keyboard.press('Backspace')
  assert.equal((await probe()).text, before)
})

await check('でたらめな入力と変換を300回しても、素の文字列と同じになる', async () => {
  await page.keyboard.press('Control+Home')
  let { text, head } = await probe()
  let seed = 7
  const random = (n) => (seed = (seed * 1103515245 + 12345) % 2147483648) % n
  const words = ['猫', '吾輩は', '、', '「あ」', '𠮷野家', 'abc', '12']
  for (let step = 0; step < 300; step++) {
    const kind = random(5)
    if (kind < 2) {
      const word = words[random(words.length)]
      await compose('よみ')
      if (random(4) === 0) await compose('')
      else {
        await commit(word)
        text = text.slice(0, head) + word + text.slice(head)
        head += word.length
      }
    } else if (kind === 2 && head > 0) {
      await page.keyboard.press('Backspace')
      const size = [...text.slice(0, head)].at(-1).length
      text = text.slice(0, head - size) + text.slice(head)
      head -= size
    } else {
      const count = random(6)
      for (let i = 0; i < count && head < text.length; i++) {
        await page.keyboard.press('ArrowDown')
        head += [...text.slice(head)][0].length
      }
    }
    const now = await probe()
    assert.equal(now.text, text, `${step}回目`)
    assert.equal(now.head, head, `${step}回目のカーソル`)
  }
})

await check('ドラッグで選んで消す', async () => {
  const before = await probe()
  await page.mouse.move(1049, 200)
  await page.mouse.down()
  await page.mouse.move(1009, 300, { steps: 5 })
  await page.mouse.up()
  await settle()
  await shot('selection')
  await page.keyboard.press('Backspace')
  assert.ok((await probe()).length < before.length)
})

await check('横書きに切り替えても入力できる', async () => {
  await page.mouse.click(60, 25)
  const before = await probe()
  assert.equal(before.vertical, false)
  await commit('横')
  assert.equal((await probe()).length, before.length + 1)
  await shot('horizontal')
  await page.mouse.click(60, 25)
  assert.equal((await probe()).vertical, true)
})

const summary = (values) => {
  const sorted = [...values].sort((a, b) => a - b)
  const at = (rate) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * rate))].toFixed(1)
  return `中央 ${at(0.5)} / 95% ${at(0.95)} / 最大 ${at(1)} ミリ秒`
}

await check('20万字：打鍵・スクロール・末尾への移動', async () => {
  await page.mouse.click(200, 25)
  await page.waitForFunction(() => JSON.parse(window.tategaki.probe()).length >= 200_000)
  const opened = await probe()
  const edits = []
  const waits = []
  for (let i = 0; i < 60; i++) {
    await commit('字')
    const now = await probe()
    edits.push(now.handleMs + now.paintMs)
    waits.push(now.editMs)
  }
  const paints = []
  for (let i = 0; i < 120; i++) {
    await page.mouse.move(500, 400)
    await page.mouse.wheel(0, 120)
    paints.push((await probe()).paintMs)
  }
  await page.keyboard.press('Control+End')
  const end = await probe()
  assert.equal(end.head, end.length)
  await commit('終')
  const last = await probe()
  assert.equal(last.length, opened.length + 61)
  assert.ok(last.caretY > end.caretY && last.caretX === end.caretX, '打った文字の後ろにカーソルが出る')
  await shot('long')
  return `${opened.length}字　打鍵1回の計算 ${summary(edits)}　次のコマを待つ時間も含めると ${summary(waits)}　スクロールの1コマ ${summary(paints)}　末尾へ移動 ${end.paintMs.toFixed(1)} ミリ秒、末尾での打鍵の計算 ${(last.handleMs + last.paintMs).toFixed(1)} ミリ秒`
})

await check('画面にエラーが出ていない', () => assert.deepEqual(problems, []))

for (const [ok, name, note] of results) console.log(`${ok ? '成功' : '失敗'}　${name}${note ? `\n　　${note}` : ''}`)
console.log(`最初の文字数 ${initial.length}`)
await browser.close()
server.close()
process.exitCode = results.every(([ok]) => ok) ? 0 : 1
