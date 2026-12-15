// dist/ を Chromium で開き、変換・操作・長い文章の速さを確かめる。
// 使い方：./build.sh && pnpm run check [写真を置くフォルダ]
// CHECK_URL を渡すと、dist/ の代わりにそのアドレスを開く（配信の設定ごと確かめるとき）
// CHECK_DIST を渡すと、別のフォルダを配る（直す前の版と比べるとき）
import assert from 'node:assert/strict'
import { createReadStream } from 'node:fs'
import { createServer } from 'node:http'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'

const dist = process.env.CHECK_DIST ?? fileURLToPath(new URL('../../dist', import.meta.url))
const shots = process.argv[2]
const types = {
  '.html': 'text/html',
  '.css': 'text/css',
  '.js': 'text/javascript',
  '.wasm': 'application/wasm',
}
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
  args: [
    '--use-angle=swiftshader',
    '--enable-unsafe-swiftshader',
    '--disable-features=WebGPU',
    // https でも localhost でもないアドレス。名前を手元のサーバーに向けるだけで、外へは開かない
    '--host-resolver-rules=MAP insecure.test 127.0.0.1',
  ],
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
await page.goto(process.env.CHECK_URL ?? `http://127.0.0.1:${server.address().port}/`)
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
// 変換を受ける入力欄の中で、count 文字ぶん前の文字が画面のどこにあるか。ブラウザはこの位置を OS に伝える
const imeText = (count) =>
  page.evaluate((count) => {
    const field = document.querySelector('textarea')
    const style = getComputedStyle(field)
    const copy = document.createElement('div')
    for (const name of ['left', 'top', 'width', 'height', 'font', 'writingMode', 'whiteSpace'])
      copy.style[name] = style[name]
    copy.style.position = 'fixed'
    copy.textContent = field.value
    document.body.append(copy)
    const at = field.selectionEnd - count
    const range = document.createRange()
    range.setStart(copy.firstChild, at)
    range.setEnd(copy.firstChild, at + 1)
    const { x, y, width, height } = range.getBoundingClientRect()
    copy.remove()
    return { x, y, width, height, scroll: [field.scrollLeft, field.scrollTop] }
  }, count)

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

// 候補の窓は、入力欄の中の変換の始まりに出る。打つたびに動いたり、画面の文字からずれたりしないこと
const checkImePosition = async (points) => {
  const notes = []
  for (const [x, y] of points) {
    await page.mouse.click(x, y)
    for (const text of ['へ', 'へん', 'へんか', 'へんかの', 'へんかのま', 'へんかのまど']) {
      await compose(text)
      await settle()
      const now = await probe()
      const { scroll, ...first } = await imeText(text.length)
      assert.deepEqual(scroll, [0, 0], `${text}：入力欄の中が動いた`)
      const seen = `${text}：画面(${now.composingX},${now.composingY}) 入力欄(${first.x},${first.y} ${first.width}x${first.height})`
      // 文字の枠はフォントの余白のぶん行より太いので、行の太さの向きは中心で比べる
      const [along, across] = now.vertical
        ? [first.y - now.composingY, first.x + first.width / 2 - now.composingX]
        : [first.x - now.composingX, first.y + first.height / 2 - now.composingY]
      assert.ok(Math.abs(along) < 1.5 && Math.abs(across) < 1.5, seen)
      if (text.length === 6) notes.push(seen)
    }
    await compose('')
  }
  return notes.join(' / ')
}

await check('縦書き：変換を受ける文字が、打っても画面の文字に重なったまま動かない', () =>
  checkImePosition([
    [1049, 200],
    [929, 200],
    [769, 150],
  ]),
)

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

await check('横書きでも入力でき、変換を受ける文字が動かない', async () => {
  await page.mouse.click(60, 25)
  const before = await probe()
  assert.equal(before.vertical, false)
  await commit('横')
  assert.equal((await probe()).length, before.length + 1)
  await shot('horizontal')
  const note = await checkImePosition([
    [300, 110],
    [400, 160],
  ])
  await page.mouse.click(60, 25)
  assert.equal((await probe()).vertical, true)
  return note
})

// 別の画面を開く。クリップボードの試験は、画面ごとに設定が違う
const openAnother = async (url, init) => {
  const other = await browser.newContext({ viewport: { width: 1100, height: 720 } })
  if (init) await other.addInitScript(init)
  const tab = await other.newPage()
  const errors = []
  tab.on('pageerror', (error) => errors.push(String(error)))
  tab.on('console', (message) => {
    if (message.type() === 'error' && !message.text().includes('404')) errors.push(message.text())
  })
  await tab.goto(url)
  await tab.waitForFunction(() => window.tategaki?.probe())
  const read = async () => {
    await tab.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))),
    )
    return JSON.parse(await tab.evaluate(() => window.tategaki.probe()))
  }
  return { other, tab, errors, read }
}

// コピーと切り取りがクリップボードに断られても、画面が止まらず、切り取りで本文が消えず、入力が続けられる
const keepsEditing = async ({ tab, errors, read }) => {
  await tab.mouse.click(1049, 300)
  const first = await read()
  for (let i = 0; i < 2; i++) await tab.keyboard.press('Shift+ArrowDown')
  await tab.keyboard.press('Control+c')
  await tab.waitForTimeout(150)
  assert.equal((await read()).text, first.text, 'コピーで本文が変わった')
  await tab.keyboard.type('a') // 選んだ2文字を置き換える
  const typed = await read()
  assert.equal(typed.length, first.length - 1, 'コピーのあとに入力できない')
  await tab.keyboard.press('Shift+ArrowUp')
  await tab.keyboard.press('Control+x')
  await tab.waitForTimeout(150)
  const cut = await read()
  assert.equal(cut.text, typed.text, 'コピーできなかった切り取りで本文が消えた')
  await tab.keyboard.press('ArrowDown')
  await tab.keyboard.type('c')
  assert.equal((await read()).length, typed.length + 1, '切り取りのあとに入力できない')
  assert.deepEqual(errors, [])
}

await check('http:// の localhost 以外：クリップボードが無くても、コピー・切り取りのあとに入力でき、本文が残る', async () => {
  const handle = await openAnother(`http://insecure.test:${server.address().port}/`)
  const state = await handle.tab.evaluate(() => [window.isSecureContext, navigator.clipboard === undefined])
  assert.deepEqual(state, [false, true], 'この試験は、クリップボードの無い画面で開く必要がある')
  try {
    await keepsEditing(handle)
  } finally {
    await handle.other.close()
  }
})

await check('ブラウザがクリップボードへの書き込みを断っても、切り取りで本文が残り、入力できる', async () => {
  const handle = await openAnother(`http://127.0.0.1:${server.address().port}/`, () => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: () => Promise.reject(new DOMException('denied', 'NotAllowedError')) },
    })
  })
  try {
    await keepsEditing(handle)
  } finally {
    await handle.other.close()
  }
})

// 本文の中の word の最初の文字を2回押し、選ばれた文字を返す
const doubleClick = async ({ tab, read }, word) => {
  await tab.mouse.click(1049, 300)
  await tab.keyboard.press('Control+Home')
  const { text } = await read()
  const steps = [...text.slice(0, text.indexOf(word))].length
  for (let i = 0; i < steps; i++) await tab.keyboard.press('ArrowDown')
  const { caretX, caretY } = await read()
  await tab.mouse.dblclick(caretX, caretY + 6)
  return (await read()).selected
}

await check('2回押すと単語を選ぶ：ブラウザの単語区切り（Intl.Segmenter）', async () => {
  const handle = await openAnother(`http://127.0.0.1:${server.address().port}/`)
  try {
    for (const word of ['吾輩', 'は', '猫', '名前']) assert.equal(await doubleClick(handle, word), word)
    const words = await handle.tab.evaluate(() => window.tategaki.browser_words('吾輩は猫である。𠮷野家で、Rust を3.5杯。'))
    assert.deepEqual(handle.errors, [])
    return words
  } finally {
    await handle.other.close()
  }
})

await check('2回押すと単語を選ぶ：Intl.Segmenter が無いブラウザ', async () => {
  const handle = await openAnother(`http://127.0.0.1:${server.address().port}/`, () => {
    delete Intl.Segmenter
  })
  try {
    assert.equal(await handle.tab.evaluate(() => window.tategaki.browser_words('吾輩')), undefined)
    for (const word of ['吾輩', 'は', '猫', '名前']) assert.equal(await doubleClick(handle, word), word)
    const rest = await doubleClick(handle, 'である')
    assert.deepEqual(handle.errors, [])
    return `「である」を押すと「${rest}」`
  } finally {
    await handle.other.close()
  }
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
