// dist/ を Chromium で開き、書く画面を確かめる。
// 使い方：../build.sh && pnpm install && pnpm run check [試験の名前の一部]
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { launch, Screen, serve } from './browser.mjs'

const server = await serve()
const { port } = server.address()
const url = `http://127.0.0.1:${port}`

const SAMPLE = `　吾輩は猫である。名前はまだ無い。
　どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。

「え、12月25日!?　それは本当ですか」
　彼は Rust と gpui で書かれたエディタを、ゆっくりと開いた。「速い……」——そう呟いた。`

const results = []
const only = process.argv[2]
/** 試験ごとに、何も保存していないブラウザで開く。 */
const check = async (name, run, options) => {
  if (only && !name.includes(only)) return
  const { context, close } = await launch(options)
  const open = (init, at = url) => Screen.open(context, at, init)
  try {
    const note = await run({ context, open })
    results.push([true, name, note])
  } catch (error) {
    results.push([false, name, error.stack.split('\n').slice(0, 14).join('\n')])
  }
  console.log(`${results.at(-1)[0] ? '成功' : '失敗'}　${name}${results.at(-1)[2] ? `\n　　${results.at(-1)[2]}` : ''}`)
  await close()
}
const wait = (time) => new Promise((done) => setTimeout(done, time))

/** 見本の文を入れ、先頭から `steps` 文字目にカーソルを置く。 */
const sample = async (screen, steps = 0) => {
  await screen.paste(SAMPLE)
  assert.equal(await screen.text(), SAMPLE)
  await go(screen, steps)
}
const go = async (screen, steps) => {
  await screen.press('Control+Home', ...Array(steps).fill('ArrowDown'))
}
const horizontal = () => localStorage.setItem('fuminel-direction', 'horizontal')

await check('変換の途中と確定で文字が消えず、カーソルが飛ばず、途中の文字は数えない', async ({ open }) => {
  const screen = await open()
  await sample(screen, 10)
  const { count } = await screen.probe()
  const [head, tail] = [SAMPLE.slice(0, 10), SAMPLE.slice(10)]
  for (const text of ['k', 'か', 'かn', 'かんj', 'かんじ', '漢字', '感じ']) {
    await screen.compose(text)
    const now = await screen.probe()
    assert.equal(await screen.text(), head + text + tail)
    assert.deepEqual([now.head, now.marked, now.count], [10 + text.length, 1, count])
  }
  await screen.commit('漢字')
  const after = await screen.probe()
  assert.equal(await screen.text(), `${head}漢字${tail}`)
  assert.deepEqual([after.head, after.marked, after.count], [12, 0, count + 2])
  // 取り消すと元に戻る
  await screen.compose('けす')
  await screen.compose('')
  assert.equal(await screen.text(), `${head}漢字${tail}`)
  // 選んだ範囲を変換で置き換える
  await screen.press('Shift+ArrowUp', 'Shift+ArrowUp')
  await screen.compose('もじ')
  await screen.commit('文字')
  assert.equal(await screen.text(), `${head}文字${tail}`)
  assert.deepEqual(screen.errors, [])
})

// 変換を受ける入力欄の中で、count 文字ぶん前の文字が画面のどこにあるか。ブラウザはこの位置を OS に伝える
const imeText = (page, count) =>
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

for (const [name, init] of [['縦書き'], ['横書き', horizontal]]) {
  await check(`${name}：変換の候補を出す位置が、画面の文字に重なったまま動かない`, async ({ open }) => {
    const screen = await open(init)
    await sample(screen)
    for (const steps of [3, 40, 110]) {
      await screen.press('Control+Home', ...Array(steps).fill(init ? 'ArrowRight' : 'ArrowDown'))
      for (const text of ['へ', 'へん', 'へんか', 'へんかの', 'へんかのま', 'へんかのまど']) {
        await screen.compose(text)
        await screen.settle()
        const now = await screen.probe()
        const { scroll, ...first } = await imeText(screen.page, text.length)
        assert.deepEqual(scroll, [0, 0], `${text}：入力欄の中が動いた`)
        // 文字の枠はフォントの余白のぶん行より太いので、行の太さの向きは中心で比べる
        const [along, across] = now.vertical
          ? [first.y - now.markedY, first.x + first.width / 2 - now.markedX]
          : [first.x - now.markedX, first.y + first.height / 2 - now.markedY]
        assert.ok(Math.abs(along) < 1.5 && Math.abs(across) < 1.5, `${text}：${along} ${across}`)
      }
      await screen.compose('')
    }
  })
}

await check('矢印は書く向きに合わせて動く', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  const start = await screen.probe()
  await screen.press('ArrowDown')
  const down = await screen.probe()
  assert.equal(down.head, 1)
  assert.ok(down.caretY > start.caretY)
  await screen.press('ArrowLeft')
  const left = await screen.probe()
  assert.ok(left.caretX < down.caretX)
  await screen.press('ArrowRight')
  assert.equal((await screen.probe()).head, 1)
})

await check('文字・改行・削除・切り取り・貼り付け・元に戻す・やり直す', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  await screen.page.keyboard.type('abc')
  await screen.press('Enter')
  assert.equal(await screen.text(), `abc\n${SAMPLE}`)
  await screen.press('Backspace', 'Shift+ArrowUp', 'Control+x')
  await wait(200) // クリップボードへの書き込みは、画面の状態に出ない
  assert.equal(await screen.text(), `ab${SAMPLE}`)
  await screen.press('Control+v')
  await wait(200)
  assert.equal(await screen.text(), `abc${SAMPLE}`)
  await screen.press('Control+z')
  assert.equal(await screen.text(), `ab${SAMPLE}`)
  for (let i = 0; i < 8; i++) await screen.press('Control+z')
  assert.equal(await screen.text(), '')
  assert.equal((await screen.probe()).count, 0)
  for (let i = 0; i < 9; i++) await screen.press('Control+y')
  assert.equal(await screen.text(), `abc${SAMPLE}`)
  assert.equal((await screen.probe()).count, `abc${SAMPLE}`.replace(/\s/g, '').length)
  assert.deepEqual(screen.errors, [])
})

await check('でたらめな入力と変換を300回しても、素の文字列と同じになる', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  let text = SAMPLE
  let head = 0
  let seed = 7
  const random = (n) => (seed = (seed * 1103515245 + 12345) % 2147483648) % n
  const words = ['猫', '吾輩は', '、', '「あ」', '𠮷野家', 'abc', '12']
  for (let step = 0; step < 300; step++) {
    const kind = random(5)
    if (kind < 2) {
      const word = words[random(words.length)]
      await screen.compose('よみ')
      if (random(4) === 0) await screen.compose('')
      else {
        await screen.commit(word)
        text = text.slice(0, head) + word + text.slice(head)
        head += word.length
      }
    } else if (kind === 2 && head > 0) {
      await screen.press('Backspace')
      const size = [...text.slice(0, head)].at(-1).length
      text = text.slice(0, head - size) + text.slice(head)
      head -= size
    } else {
      const count = random(6)
      for (let i = 0; i < count && head < text.length; i++) {
        await screen.press('ArrowDown')
        head += [...text.slice(head)][0].length
      }
    }
    assert.equal(await screen.text(), text, `${step}回目`)
    assert.equal((await screen.probe()).head, head, `${step}回目のカーソル`)
  }
  await screen.saved()
  await screen.page.reload()
  await screen.ready()
  assert.equal(await screen.text(), text)
})

await check('ドラッグで選び、端の外まで動かすと続きを送る', async ({ open }) => {
  const screen = await open()
  await screen.paste(Array(12).fill(SAMPLE).join('\n'))
  await screen.press('Control+Home')
  const { caretX, caretY } = await screen.probe()
  const { mouse } = screen.page
  await mouse.move(caretX, caretY + 40)
  await mouse.down()
  await mouse.move(caretX - 72, caretY + 100, { steps: 5 })
  const inside = await screen.probe()
  assert.ok(inside.end > inside.start)
  assert.equal(inside.toolsX, undefined, 'ドラッグの途中では道具を出さない')
  await mouse.move(-60, 300, { steps: 5 })
  await wait(700)
  await mouse.up()
  const far = await screen.probe()
  assert.ok(far.end > inside.end + 200, `${inside.end} → ${far.end}`)
  await wait(200)
  assert.equal((await screen.probe()).end, far.end, '離したあとも動いた')
  const { length } = far
  await screen.press('Backspace')
  assert.equal((await screen.probe()).length, length - (far.end - far.start))
})

/** 本文の中の word の最初の文字を count 回押し、選ばれた文字を返す。 */
const press = async (screen, word, count) => {
  await wait(450) // 前の押しと続けて数えられないようにする
  await go(screen, [...SAMPLE.slice(0, SAMPLE.indexOf(word))].length)
  const { caretX, caretY } = await screen.probe()
  await screen.page.mouse.click(caretX, caretY + 6, { clickCount: count })
  const { start, end } = await screen.probe()
  return SAMPLE.slice(start, end)
}

await check('2回押すと単語を、3回押すと段落を選ぶ', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  for (const word of ['吾輩', 'は', '猫', '名前']) assert.equal(await press(screen, word, 2), word)
  assert.equal(await press(screen, '名前', 3), SAMPLE.split('\n')[0])
  assert.deepEqual(screen.errors, [])
})

await check('2回押すと単語を選ぶ：Intl.Segmenter が無いブラウザ', async ({ open }) => {
  const screen = await open(() => delete Intl.Segmenter)
  await sample(screen)
  for (const word of ['吾輩', 'は', '猫', '名前']) assert.equal(await press(screen, word, 2), word)
  assert.deepEqual(screen.errors, [])
})

const denied = () => {
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText: () => Promise.reject(new DOMException('denied', 'NotAllowedError')) },
  })
}

await check('コピーと切り取りに失敗したら知らせ、本文を消さず、続けて書ける', async ({ open }) => {
  const screen = await open(denied)
  await sample(screen)
  await screen.press('Shift+ArrowDown', 'Shift+ArrowDown', 'Control+x')
  await screen.until((now) => now.toast)
  assert.equal(await screen.text(), SAMPLE)
  await screen.page.keyboard.type('a')
  assert.equal(await screen.text(), `a${SAMPLE.slice(2)}`)
  await screen.until((now) => !now.toast, 9000)
  assert.deepEqual(screen.errors, [])
})

/** 道具の帯の index 番目（0から）を押す。帯は、縦書きでは縦に並ぶ。 */
const tool = async (screen, index) => {
  const { toolsX, toolsY } = await screen.probe()
  await screen.page.mouse.click(toolsX + 30, toolsY + 20 + index * 34)
  return screen.probe()
}

await check('ルビと傍点を付け、直し、外せる。元に戻せて、開き直しても残る', async ({ open }) => {
  const screen = await open()
  await sample(screen, 1)
  await screen.press('Shift+ArrowDown', 'Shift+ArrowDown')
  await tool(screen, 0)
  await screen.compose('わがはい')
  await screen.page.evaluate(() => {
    // 変換の途中の Enter では付かない（Mac のブラウザ）
    const event = new KeyboardEvent('keydown', { key: 'Enter', isComposing: true, keyCode: 229, bubbles: true, cancelable: true })
    document.querySelector('textarea').dispatchEvent(event)
  })
  await screen.commit('わがはい')
  assert.equal((await screen.probe()).marks, '')
  await screen.press('Enter')
  assert.equal((await screen.probe()).marks, '吾輩《わがはい》')
  assert.equal(await screen.text(), SAMPLE)
  assert.equal((await tool(screen, 1)).marks, '吾輩《わがはい》、《《吾輩》》')
  assert.equal((await tool(screen, 1)).marks, '吾輩《わがはい》')
  // 読みを直す。Esc では変わらない
  await tool(screen, 0)
  await screen.commit('x')
  await screen.press('Escape')
  assert.equal((await screen.probe()).marks, '吾輩《わがはい》')
  await tool(screen, 0)
  await screen.press('Control+a')
  await screen.commit('われ')
  let { toolsX, toolsY } = await screen.probe()
  await screen.page.mouse.click(toolsX + 4 + 150 + 20, toolsY + 20)
  assert.equal((await screen.probe()).marks, '吾輩《われ》')
  // 外す
  await tool(screen, 0)
  ;({ toolsX, toolsY } = await screen.probe())
  await screen.page.mouse.click(toolsX + 4 + 150 + 59 + 20, toolsY + 20)
  assert.equal((await screen.probe()).marks, '')
  await screen.press('Control+z')
  assert.equal((await screen.probe()).marks, '吾輩《われ》')
  await screen.press('Control+z', 'Control+z', 'Control+z')
  assert.equal((await screen.probe()).marks, '吾輩《わがはい》')
  await screen.press('Control+z')
  assert.equal((await screen.probe()).marks, '')
  await screen.press('Control+y')
  assert.equal(await screen.text(), SAMPLE)
  await screen.saved()
  await screen.page.reload()
  await screen.ready()
  assert.equal((await screen.probe()).marks, '吾輩《わがはい》')
  assert.deepEqual(screen.errors, [])
})

await check('見えない所の飾りを元に戻すと、そこを見せる', async ({ open }) => {
  const screen = await open()
  await screen.paste(Array(20).fill(SAMPLE).join('\n'))
  await screen.press('Control+Home', 'ArrowDown', 'Shift+ArrowDown')
  const near = await tool(screen, 1)
  await screen.press('Control+End')
  assert.equal((await screen.probe()).toolsX, undefined)
  await screen.press('Control+z')
  assert.equal((await screen.probe()).marks, '')
  // カーソルは動かさないので、先頭が見えていることは、押した所の位置で確かめる
  await screen.page.mouse.click(near.toolsX + 100, near.toolsY + 4)
  assert.ok((await screen.probe()).head < 200, `${(await screen.probe()).head}`)
})

await check('変換の途中の Enter や Backspace は、本文の操作にしない（Mac のブラウザ）', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  await screen.compose('かんじ')
  await screen.settle()
  for (const key of ['Enter', 'Backspace', 'ArrowDown', 'Escape']) {
    await screen.page.evaluate((key) => {
      const event = new KeyboardEvent('keydown', { key, isComposing: true, keyCode: 229, bubbles: true, cancelable: true })
      document.querySelector('textarea').dispatchEvent(event)
    }, key)
    assert.equal(await screen.text(), `かんじ${SAMPLE}`, key)
  }
  await screen.commit('漢字')
  await screen.press('Enter')
  assert.equal(await screen.text(), `漢字\n${SAMPLE}`)
})

await check('設定が、開き直しても残る', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  const { mouse } = screen.page
  await mouse.click(860, 24)
  await screen.settle()
  await mouse.click(820, 102) // 横書き
  await mouse.click(830, 174) // 大
  await mouse.click(820, 247) // 暗い
  const chosen = await screen.probe()
  assert.deepEqual([chosen.vertical, chosen.size, chosen.dark], [false, 21, true])
  await screen.press('Escape')
  await screen.press('Control+End')
  await screen.page.keyboard.type('z')
  assert.equal(await screen.text(), `${SAMPLE}z`, '閉じたら、すぐに続きを書ける')
  await screen.page.reload()
  assert.equal(await screen.page.evaluate(() => document.documentElement.dataset.theme), 'dark')
  await screen.ready()
  const again = await screen.probe()
  assert.deepEqual([again.vertical, again.size, again.dark], [false, 21, true])
})

await check('はじめの明るさは OS に合わせる', async ({ open }) => {
  assert.equal((await (await open()).probe()).dark, true)
}, { colorScheme: 'dark' })

await check('題名を直せて、残る。元に戻す操作は本文と混ざらない', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  await screen.page.mouse.click(40, 24)
  await screen.settle()
  await screen.page.keyboard.type('abc')
  await screen.compose('とうだい')
  await screen.commit('灯台守の鱻')
  await screen.press('Control+z', 'Control+z', 'Control+z', 'Control+z', 'Control+z')
  assert.equal(await screen.text(), SAMPLE, '題名の欄で戻すと、本文が変わった')
  await screen.press('Control+a')
  await screen.commit('灯台守の鱻')
  await screen.press('Enter')
  assert.equal((await screen.probe()).title, '灯台守の鱻')
  assert.equal(await screen.text(), SAMPLE, '題名の確定で、本文が変わった')
  await screen.commit('続き')
  assert.equal(await screen.text(), `続き${SAMPLE}`)
  await screen.press('Control+z', 'Control+z')
  assert.equal((await screen.probe()).title, '灯台守の鱻')
  // Esc で取りやめ、欄の外を押すと確定
  await screen.page.mouse.click(40, 24)
  await screen.settle()
  await screen.page.keyboard.type('x')
  await screen.press('Escape')
  assert.equal((await screen.probe()).title, '灯台守の鱻')
  await screen.page.mouse.click(40, 24)
  await screen.settle()
  await screen.press('Control+a', 'Backspace')
  await screen.page.mouse.click(400, 400)
  assert.equal((await screen.probe()).title, '')
  await screen.page.mouse.click(40, 24)
  await screen.settle()
  await screen.commit('霧笛')
  await screen.press('Enter')
  await screen.saved()
  await screen.page.reload()
  await screen.ready()
  assert.equal((await screen.probe()).title, '霧笛')
  assert.deepEqual(screen.errors, [])
})

await check('打ち続けている間は「保存しています」のまま、止めると「保存済み」になる', async ({ open }) => {
  const screen = await open()
  await screen.until((now) => now.status === '保存済み')
  const seen = []
  for (let i = 0; i < 50; i++) {
    await screen.page.keyboard.type('a')
    seen.push((await screen.probe()).status)
    await wait(60)
  }
  assert.deepEqual([...new Set(seen)], ['保存しています'])
  await screen.until((now) => now.status === '保存済み')
})

await check('保存できていない間だけ、閉じる前に確かめる', async ({ open }) => {
  const screen = await open()
  const asks = () =>
    screen.page.evaluate(() => {
      const event = new Event('beforeunload', { cancelable: true })
      window.dispatchEvent(event)
      return event.defaultPrevented
    })
  await screen.commit('あ')
  assert.equal(await asks(), true)
  await screen.saved()
  assert.equal(await asks(), false)
})

await check('2つ目のタブは読むだけで、「このタブで書く」で移る。変換の途中の文字も残る', async ({ open }) => {
  const first = await open()
  await sample(first)
  await first.saved()
  const second = await open()
  const reading = await second.probe()
  assert.deepEqual([reading.mode, reading.status], ['ReadOnly', '読むだけ'])
  assert.match(reading.notice, /別のタブで開いている/)
  assert.equal(await second.text(), SAMPLE)
  await second.page.mouse.click(400, 400)
  await second.page.keyboard.type('x')
  await second.press('Enter', 'Backspace', 'Control+z')
  await second.paste('貼る')
  assert.equal(await second.text(), SAMPLE, '読むだけのタブで書けた')

  await first.commit('保存前')
  await first.compose('へんかん')
  await second.page.mouse.click(820, 72)
  await second.until((now) => now.mode === 'Writable')
  assert.equal(await second.text(), `保存前へんかん${SAMPLE}`)
  assert.equal((await second.probe()).notice, undefined)
  assert.equal((await first.until((now) => now.mode === 'ReadOnly')).status, '読むだけ')
  await second.page.keyboard.type('b')
  assert.equal((await second.probe()).length, SAMPLE.length + 8, '移したあと、すぐに打てない')
  // 戻す
  await first.page.mouse.click(820, 72)
  await first.until((now) => now.mode === 'Writable')
  assert.equal(await first.text(), await second.text())
  assert.deepEqual([...first.errors, ...second.errors], [])
})

await check('編集を頼んだタブがすぐ閉じても、その間に打った文字を捨てない', async ({ open }) => {
  const first = await open()
  await sample(first)
  await first.saved()
  let text = SAMPLE
  const modes = new Set()
  for (let round = 0; round < 4; round++) {
    const second = await open()
    await second.page.mouse.click(820, 72)
    const closing = second.page.close()
    for (let i = 0; i < 25; i++) {
      await first.page.keyboard.type('a')
      if (i === 12) await first.press('Enter')
      modes.add(JSON.parse(await first.page.evaluate(() => window.fuminel.probe())).mode)
    }
    await closing
    await first.until((now) => now.mode === 'Writable')
    text = `${'a'.repeat(13)}\n${'a'.repeat(12)}${text}`
    assert.equal(await first.text(), text, `${round + 1}回目`)
    await first.press('Control+Home')
  }
  assert.deepEqual(first.errors, [])
  return `途中の状態：${[...modes].join('、')}`
})

await check('内部のエラーで止まっても「開き直す」で続けられ、失うのは最後の2秒ぶんまで', async ({ open }) => {
  const notes = []
  const screen = await open()
  let kept = ''
  for (let round = 0; round < 3; round++) {
    const typed = []
    const start = Date.now()
    while (Date.now() - start < 3500 + round * 400) {
      await screen.page.keyboard.type('a')
      typed.push(Date.now())
      await wait(40)
    }
    await screen.page.evaluate(() => setTimeout(() => window.fuminel.crash()))
    const crashed = Date.now()
    await screen.page.waitForSelector('#stopped:not([hidden])')
    assert.equal(await screen.page.evaluate(() => document.activeElement.id), 'reopen')
    await screen.press('Enter')
    await screen.page.waitForSelector('#loading')
    await screen.ready()
    const text = await screen.text()
    assert.ok(text.startsWith(kept))
    const left = text.length - kept.length
    const lost = crashed - (typed[left] ?? crashed)
    assert.ok(lost <= 2300, `${lost}ms ぶん失った`)
    notes.push(`${typed.length}字のうち${typed.length - left}字`)
    kept = text
    await screen.press('Control+End')
  }
  return `失った分：${notes.join('、')}`
})

// 裏の処理を、壊れたまねをするものに替える
const faulty = async (context, code) => {
  const worker = await readFile(new URL('../../platform-web/web/worker.js', import.meta.url), 'utf8')
  await context.route('**/worker.js', (route) =>
    route.fulfill({ contentType: 'text/javascript', body: `${worker.replace('try {', `${code}\ntry {`)}` }),
  )
}
const channel = `const channel = new BroadcastChannel('faults')`
const tell = (screen, message) =>
  screen.page.evaluate((message) => {
    const channel = new BroadcastChannel('faults')
    channel.postMessage(message)
    channel.close()
  }, message)

await check('容量が足りないときに知らせ、空いたら自動で保存する', async ({ context, open }) => {
  await faulty(
    context,
    `${channel}
    let full = false
    channel.onmessage = (event) => (full = event.data)
    const { write } = FileSystemSyncAccessHandle.prototype
    FileSystemSyncAccessHandle.prototype.write = function (...rest) {
      if (full) throw new DOMException('試験', 'QuotaExceededError')
      return write.apply(this, rest)
    }`,
  )
  const screen = await open()
  await screen.saved()
  await tell(screen, true)
  await screen.commit('満杯')
  const bad = await screen.until((now) => now.notice)
  assert.match(bad.notice, /空き容量が足りない/)
  assert.equal(bad.status, '保存できていません')
  await screen.commit('でも書ける')
  await tell(screen, false)
  const good = await screen.until((now) => now.saved && !now.notice)
  assert.equal(good.status === '保存できていません', false)
  assert.equal(await screen.text(), '満杯でも書ける')
})

const killable = `${channel}
  channel.onmessage = () => { throw new Error('試験のために止める') }`

await check('保存の処理が止まったら、書いた文をコピーしてから開き直せる', async ({ context, open }) => {
  await faulty(context, killable)
  const screen = await open()
  await screen.commit('保存した文')
  await screen.saved()
  await screen.commit('まだの文')
  await tell(screen, 'die')
  const stopped = await screen.until((now) => now.dialog)
  assert.equal(stopped.dialog, '保存できなくなりました')
  // コピーする前に開き直そうとすると、確かめる
  await screen.press('Tab', 'Tab', 'Enter')
  assert.equal((await screen.probe()).dialog, 'コピーせずに開き直しますか')
  await screen.press('Enter') // 続けて押しても捨てない
  assert.equal((await screen.probe()).dialog, '保存できなくなりました')
  await screen.press('Shift+Tab', 'Enter')
  await wait(200)
  assert.equal(await screen.page.evaluate(() => navigator.clipboard.readText()), '保存した文まだの文')
  await screen.press('Tab', 'Enter')
  await wait(500)
  await screen.ready()
  assert.equal(await screen.text(), '保存した文')
})

await check('保存の処理が止まっても、文が残っていれば、ふつうの「開き直す」を出す', async ({ context, open }) => {
  await faulty(context, killable)
  const screen = await open()
  await screen.commit('保存した文')
  await screen.saved()
  await tell(screen, 'die')
  assert.equal((await screen.until((now) => now.dialog)).dialog, '画面が止まりました')
  await screen.press('Tab', 'Enter')
  await wait(500)
  await screen.ready()
  assert.equal(await screen.text(), '保存した文')
})

await check('保存した文章が壊れていたら、新しい作品として始めない', async ({ context, open }) => {
  const first = await open()
  await first.commit('大事な文')
  await first.saved()
  await first.page.close()
  await faulty(
    context,
    `const post = self.postMessage.bind(self)
    self.postMessage = (message, transfer) => {
      if (message[0] === 'opened' && message[2]) message[2][0] ^= 0xff
      post(message, transfer)
    }`,
  )
  const broken = await open()
  const now = await broken.probe()
  assert.deepEqual([now.access, now.dialog], ['Stopped', '文章を読めませんでした'])
  await broken.page.close()
  await context.unroute('**/worker.js')
  assert.equal(await (await open()).text(), '大事な文')
})

await check('端末に保存できないブラウザでは、そう知らせる', async ({ open }) => {
  const screen = await open(undefined, `http://insecure.test:${port}`)
  assert.equal((await screen.probe()).dialog, 'このブラウザでは開けません')
})

await check('スマホ：押して書く所を決め、長押しで単語を選び、なぞって送る', async ({ open }) => {
  const screen = await open()
  await screen.paste(Array(6).fill(SAMPLE).join('\n'))
  await screen.press('Control+Home')
  const touch = (type, ...points) =>
    screen.cdp.send('Input.dispatchTouchEvent', { type, touchPoints: points.map(([x, y]) => ({ x, y })) })
  const { caretX, caretY } = await screen.probe()
  await touch('touchStart', [caretX, caretY + 40])
  await touch('touchEnd')
  assert.equal((await screen.probe()).head, 2)
  await touch('touchStart', [caretX, caretY + 30])
  await wait(800)
  await touch('touchEnd')
  const chosen = await screen.probe()
  assert.equal(SAMPLE.slice(chosen.start, chosen.end), '吾輩')
  assert.ok(chosen.toolsX > 0)
  await screen.press('Escape')
  const before = await screen.probe()
  await touch('touchStart', [100, 400])
  for (let x = 100; x <= 220; x += 10) await touch('touchMove', [x, 400])
  await wait(150)
  await touch('touchEnd')
  const after = await screen.probe()
  assert.ok((after.caretX ?? 999) > before.caretX + 60, `${before.caretX} → ${after.caretX}`)
  assert.deepEqual(screen.errors, [])
}, { viewport: { width: 390, height: 720 }, hasTouch: true, isMobile: true })

const summary = (values) => {
  const sorted = [...values].sort((a, b) => a - b)
  const at = (rate) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * rate))]
  return { middle: at(0.5), high: at(0.95), text: `中央 ${at(0.5).toFixed(1)} / 95% ${at(0.95).toFixed(1)} / 最大 ${at(1).toFixed(1)} ミリ秒` }
}

await check('何もしていないときに描かない', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  await screen.until((now) => now.status === '保存済み')
  await wait(300)
  const before = (await screen.probe()).paints
  await wait(3000)
  assert.equal((await screen.probe()).paints, before)
})

await check('20万字：打鍵とスクロールが速く、開き直しても残る', async ({ open }) => {
  const screen = await open()
  // 段落ごとに違う文にして、欠けや入れ替わりに気づけるようにする
  const lines = SAMPLE.split('\n')
  let long = ''
  for (let i = 0; long.length < 200_000; i++) long += `${lines[i % lines.length]}${i}\n`
  let start = Date.now()
  await screen.paste(long)
  const pasted = Date.now() - start
  assert.equal(await screen.text(), long)
  await screen.saved()
  await screen.press('Control+Home', 'PageDown', 'PageDown')
  const [edits, waits, scrolls] = [[], [], []]
  for (let i = 0; i < 100; i++) {
    await screen.commit('字')
    const now = await screen.probe()
    edits.push(now.handleMs + now.paintMs)
    waits.push(now.editMs)
  }
  await screen.page.mouse.move(400, 400)
  for (let i = 0; i < 150; i++) {
    await screen.page.mouse.wheel(0, 120)
    scrolls.push((await screen.probe()).paintMs)
  }
  await screen.press('Control+End')
  await screen.commit('終')
  const end = await screen.probe()
  const text = await screen.text()
  assert.equal(text.length, long.length + 101)
  await screen.saved()
  start = Date.now()
  await screen.page.reload()
  await screen.ready()
  const opened = Date.now() - start
  assert.equal(await screen.text(), text)
  const [edit, waited, scroll] = [edits, waits, scrolls].map(summary)
  const note = `貼り付け ${pasted}ms、開き直し ${opened}ms　打鍵の計算 ${edit.text}　次のコマを待つ時間も含めると ${waited.text}　スクロールの1コマ ${scroll.text}　末尾での打鍵 ${(end.handleMs + end.paintMs).toFixed(1)}ms`
  assert.ok(edit.middle <= 4 && edit.high <= 8 && scroll.high <= 8, note)
  assert.deepEqual(screen.errors, [])
  return note
})

server.close()
const failed = results.filter(([ok]) => !ok).length
console.log(`${results.length}件のうち、失敗 ${failed}件`)
process.exitCode = failed ? 1 : 0
