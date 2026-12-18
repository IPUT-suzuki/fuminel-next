// dist/ を Chromium で開き、書く画面を確かめる。
// 使い方：../build.sh && pnpm install && pnpm run check [試験の名前の一部]
import assert from 'node:assert/strict'
import { can } from '../../../scripts/browser/env/index.mjs'
import * as suite from '../../../scripts/browser/suite.mjs'
import { borrow, channel, eventually, fakeKeyboard, faulty, healthy, keyboard, killable, launchScaled, Screen, serve, tell, trackTimers } from './browser.mjs'
import { checkFingerTools } from './finger-tools.mjs'
import { inked as inkOf } from './picture.mjs'
import { checkFling } from './fling.mjs'
import { checkFonts } from './fonts.mjs'
import { checkGraphics } from './graphics.mjs'
import { checkLooks } from './looks.mjs'
import { checkMisuse } from './misuse.mjs'
import { checkPlaces } from './places.mjs'
import { checkShelf } from './shelf.mjs'
import { checkExport } from './export.mjs'
import { checkImport } from './import.mjs'
import { checkSettings } from './settings.mjs'
import { checkShelfDisplay } from './shelf-display.mjs'
import { checkShelfTrash } from './shelf-trash.mjs'
import { checkToc } from './toc.mjs'
import { checkRandom } from './random.mjs'
import { checkRecord } from './record.mjs'
import { checkRescue } from './rescue.mjs'
import { checkVersion } from './version.mjs'

const { slack, speed } = suite

/** 速さの上限。CI では判定しない（#288）。`CHECK_SPEED=1`（`pnpm run bench`）のときだけ、上限を超えたら落とす。 */
const fast = (ok, note) => {
  if (speed === '1') assert.ok(ok, note)
}

const server = await serve()
const { port, url } = server

const SAMPLE = `　吾輩は猫である。名前はまだ無い。
　どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。

「え、12月25日!?　それは本当ですか」
　彼は Rust と gpui で書かれたエディタを、ゆっくりと開いた。「速い……」——そう呟いた。`

/** 候補の位置が、Safari で 1px 以上ずれる（#280）。落ち方まで同じときだけ、既知の失敗として数える。 */
const SHIFT = { safari: { issue: '#280', like: /・[^：\n]+：-?[\d.]+ -?[\d.]+/ } }

/**
 * 試験ごとに、何も保存していないブラウザで開く。`start` に `launch` を渡すと、閉じて開き直せる。
 *
 * 環境が持たない機能を使う試験は、`options.needs` に書く（scripts/browser/env/index.mjs の `OUT`）。
 * スマホの画面のまね、拡大率は、渡した値から決める。`needs` は、ブラウザの `options` には渡さない。
 * `CHECK_SPEED` を付けて動かすとき（bench）は、`alone` の試験（`checkSpeed`）だけを動かす。
 */
const check = (name, run, given, start = borrow, alone = false) => {
  if (speed && !alone) return
  const { needs: written = [], known, ...rest } = given && typeof given === 'object' ? given : {}
  const options = given && typeof given === 'object' ? rest : given
  const needs = [...written]
  if (options?.hasTouch || options?.isMobile) needs.push('phone')
  if (start === launchScaled) needs.push('scale')
  return suite.check(name, async () => {
    server.reset()
    const browser = await start(options)
    let { context } = browser
    const { zoom } = browser
    const restart = async () => (context = await browser.restart())
    // スマホは、端末に書き方が無ければ縦書きで開く。試験の多くは横書きから始めるので、
    // 渡した値が無いときと文字列のときは、まだ書き方が無ければ横書きにして開く。`null` なら、何もしない
    const phone = options?.hasTouch && Math.min(options.viewport.width, options.viewport.height) < 600
    const open = (init, at = url) =>
      Screen.open(context, at, phone && init !== null ? `${horizontalFirst};\n${source(init)}` : init, '')
    try {
      return await run({ context, open, restart, zoom })
    } finally {
      await browser.close()
    }
  }, { alone: alone && Boolean(speed), needs, known })
}
/** 速さを測る試験。CI では上限で判定せず、固まらず最後まで動くことだけを見る。上限は `fast()`（bench のときだけ判定する）。 */
const checkSpeed = (name, run, options) => check(name, run, options, borrow, true)
const wait = (time) => new Promise((done) => setTimeout(done, time))

/** 「開き直す」を押すと、確認を挟まずに読み直されるのを見る。 */
const reopens = async (screen, act) => {
  const asked = []
  screen.page.on('dialog', (dialog) => {
    asked.push(dialog.type())
    return dialog.accept()
  })
  await screen.page.evaluate(() => (window.before = true))
  await act()
  await screen.page.waitForFunction(() => !window.before && window.fuminel, undefined, { timeout: 5000 * slack })
  await screen.ready()
  assert.deepEqual(asked, [], '離れる前の確認が出た')
}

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
const horizontalFirst = `if (localStorage.getItem('fuminel-direction') === null) (${horizontal})()`
const source = (init) => (typeof init === 'function' ? `(${init})()` : (init ?? ''))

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
    // まとめた指定の font は、字詰めを切ってあると空になるので、1つずつ写す
    const font = ['fontFamily', 'fontSize', 'fontWeight', 'lineHeight', 'letterSpacing', 'fontKerning']
    const trims = ['fontVariantLigatures', 'textSpacingTrim', 'textAutospace']
    for (const name of ['left', 'top', 'width', 'height', 'writingMode', 'whiteSpace', ...font, ...trims])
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

/** 変換の文字を伸ばしながら、候補を出す位置と画面の文字のずれを見る。 */
const follow = async (screen, words, place) => {
  let most = 0
  for (const text of words) {
    await screen.compose(text)
    await screen.settle()
    const now = await screen.probe()
    const { scroll, ...first } = await imeText(screen.page, text.length)
    assert.deepEqual(scroll, [0, 0], `${place}・${text}：入力欄の中が動いた`)
    // 文字の枠はフォントの余白のぶん行より太いので、行の太さの向きは中心で比べる
    const [along, across] = now.vertical
      ? [first.y - now.markedY, first.x + first.width / 2 - now.markedX]
      : [first.x - now.markedX, first.y + first.height / 2 - now.markedY]
    assert.ok(Math.abs(along) < 1 && Math.abs(across) < 1.5, `${place}・${text}：${along} ${across}`)
    most = Math.max(most, Math.abs(along))
  }
  await screen.compose('')
  return most
}

for (const [name, init] of [['縦書き'], ['横書き', horizontal]]) {
  await check(`${name}：変換の候補を出す位置が、画面の文字に重なったまま動かない`, async ({ open }) => {
    const screen = await open(init)
    await sample(screen)
    for (const steps of [3, 40, 110]) {
      await screen.press('Control+Home', ...Array(steps).fill(init ? 'ArrowRight' : 'ArrowDown'))
      await screen.settle()
      await follow(screen, ['へ', 'へん', 'へんか', 'へんかの', 'へんかのま', 'へんかのまど'], steps)
    }
  }, { known: SHIFT })

  // 入力欄の中で字詰めが効くと、直前の字と変換の1文字目の組み合わせで位置がずれる
  await check(`${name}：変換の候補を出す位置が、直前の字との字詰めでずれない`, async ({ open }) => {
    const screen = await open(init)
    let most = 0
    for (const before of ['え', 'と', 'く', 'ト', '」', '、', '（', 'Rust', 'To', 'fi', '12']) {
      await screen.press('Control+a')
      await screen.commit(`吾輩は${before}`)
      await eventually(
        () => screen.page.evaluate(() => document.querySelector('textarea').value),
        (value) => value.endsWith(before),
        '入力欄に本文が写らない',
      )
      for (const words of [['へ', 'へん'], ['く', 'くつ'], ['「', '「あ'], ['Ａ'], ['A', 'AV']])
        most = Math.max(most, await follow(screen, words, before))
    }
    return `書く向きのずれは最大 ${most.toFixed(2)}px`
  }, { known: SHIFT })
}

// 両端の1倍と2倍だけ。途中の倍率は、同じ計算の値違い（#287）
for (const scale of [1, 2]) {
  await check(`画面の拡大率 ${scale}倍：行の長さが画面の高さに合い、途中で拡大率を変えても崩れない`, async ({ open, zoom }) => {
    const screen = await open()
    await screen.commit('あ'.repeat(200))
    const lines = []
    const look = async (rate) => {
      const now = () =>
        screen.page.evaluate(() => {
          const { width, height } = document.querySelector('canvas')
          return { wide: innerWidth, high: innerHeight, dpr: devicePixelRatio, width, height }
        })
      let size = await now()
      for (let i = 0; i < 100 && Math.abs(size.dpr - scale * rate) > 0.01; i++) {
        await wait(20)
        size = await now()
      }
      assert.ok(Math.abs(size.dpr - scale * rate) < 0.01, `拡大率が ${size.dpr} のまま`)
      await screen.settle() // 組み直す前に行末へ動かすと、前の長さの行末になる
      await screen.press('Control+Home', 'End')
      const { head, caretX, caretY } = await screen.probe()
      size = await now()
      const place = `${scale}×${rate}：${JSON.stringify({ ...size, head, caretX, caretY })}`
      // 窓の端数は切り捨てられるので、1px ずれることがある
      assert.ok(Math.abs(size.width - size.wide * size.dpr) <= size.dpr, place)
      assert.ok(Math.abs(size.height - size.high * size.dpr) <= size.dpr, place)
      // 帯48px と、行頭・行末の余白を除いた高さに入るだけの字が、1行に並ぶ
      const room = size.height / size.dpr - 48
      const margins = (size.wide > 620 ? [36, 30] : [24, 24]).map((side) => Math.min(side, room / 12))
      const fits = Math.floor((room - margins[0] - margins[1]) / 18 + 0.001)
      assert.equal(head, fits, place)
      assert.ok(Math.abs(caretY - (48 + margins[0] + fits * 18)) < 1, place)
      // 指した所の字にカーソルが置かれる
      await screen.page.mouse.click(caretX - 36, 48 + margins[0] + 5 * 18 + 2)
      assert.equal((await screen.probe()).head, fits + 5, place)
      lines.push(`${size.dpr.toFixed(2)}倍 ${fits}字`)
    }
    await look(1)
    for (const rate of [1.25, 2, 0.8, 1.5, 1]) {
      await zoom(rate)
      await look(rate)
    }
    assert.deepEqual(screen.errors, [])
    return lines.join('、')
  }, scale, launchScaled)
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

for (const [name, init] of [['縦書き'], ['横書き', horizontal]]) {
  await check(`${name}：タブの多い文を貼り付けても、文字がすべて画面に出る`, async ({ open }) => {
    const screen = await open(init)
    const paragraphs = ['\t'.repeat(20) + '字下げ', 'あいうえお\t'.repeat(12)]
    await screen.paste(paragraphs.join('\n'))
    const { glyphs, count } = await screen.probe()
    assert.ok(glyphs >= count, `${count}字のうち ${glyphs}字しか出ない`)
    assert.deepEqual(screen.errors, [])
  })

  await check(`${name}：制御文字の入った文を貼り付けると、除かれ、行区切りの所で段落が分かれる`, async ({ open }) => {
    const screen = await open(init)
    await screen.paste('前\0後\u0001終わり\u000B次\u2028その次\u007F\u0085末\uFEFF尾')
    assert.equal(await screen.text(), '前後終わり\n次\nその次\n末尾')
    const { glyphs, count } = await screen.probe()
    assert.ok(glyphs >= count, `${count}字のうち ${glyphs}字しか出ない`)
    assert.deepEqual(screen.errors, [])
  })
}

/** 押したキーが済んで、本文が `expected` になるまで待つ。混んだ機械では、キーを送り終えても、画面の処理は少し遅れる。 */
const textBecomes = async (screen, expected) => {
  const end = Date.now() + 5000 * slack
  while ((await screen.text()) !== expected && Date.now() < end) await wait(20)
  assert.equal(await screen.text(), expected)
}

await check('文字・改行・削除・切り取り・貼り付け・元に戻す・やり直す', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  await screen.page.keyboard.type('abc')
  await screen.press('Enter')
  await textBecomes(screen, `abc\n${SAMPLE}`)
  await screen.press('Backspace', 'Shift+ArrowUp', 'Control+x')
  await textBecomes(screen, `ab${SAMPLE}`)
  await screen.press('Control+v')
  await textBecomes(screen, `abc${SAMPLE}`)
  await screen.press('Control+z')
  await textBecomes(screen, `ab${SAMPLE}`)
  for (let i = 0; i < 8; i++) await screen.press('Control+z')
  await textBecomes(screen, '')
  assert.equal((await screen.probe()).count, 0)
  for (let i = 0; i < 9; i++) await screen.press('Control+y')
  await textBecomes(screen, `abc${SAMPLE}`)
  assert.equal((await screen.probe()).count, `abc${SAMPLE}`.replace(/\s/g, '').length)
  assert.deepEqual(screen.errors, [])
})

// 300回の比べ方は `tategaki` の tests/plain_text.rs。画面は、打つ・変換が本文に届くことを短い回で見る（#287）
await check('でたらめな入力と変換を40回しても、素の文字列と同じになる', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  let text = SAMPLE
  let head = 0
  let seed = 7
  const random = (n) => (seed = (seed * 1103515245 + 12345) % 2147483648) % n
  const words = ['猫', '吾輩は', '、', '「あ」', '𠮷野家', 'abc', '12']
  for (let step = 0; step < 40; step++) {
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
  // 端の外に置いている間、選びが続きを送るのを待つ
  await screen.until((now) => now.end > inside.end + 200, 15000 * slack)
  await mouse.up()
  const far = await screen.probe()
  assert.ok(far.end > inside.end + 200, `${inside.end} → ${far.end}`)
  // 離したあとは、送りが止まる（描くのが止まるまで待ってから、選びが動かなかったかを見る）
  await screen.quiet(200)
  assert.equal((await screen.probe()).end, far.end, '離したあとも動いた')
  const { length } = far
  await screen.press('Backspace')
  assert.equal((await screen.probe()).length, length - (far.end - far.start))
}, { needs: ['outside'] })

/** 本文の中の word の最初の文字を count 回押し、選ばれた文字を返す。 */
const press = async (screen, word, count) => {
  await wait(450) // 残す：前の押しと続けて数えられないようにする。押しの間が、2回押しと見なされる長さより空いていること自体が試験の前提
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

/** 本文の (x, y) を右クリックして、メニューを開く。 */
const rightClick = async (screen, x, y) => {
  await screen.page.mouse.click(x, y, { button: 'right' })
  const now = await screen.probe()
  assert.deepEqual([now.menuX, now.menuY], [x, y], 'メニューが開かない')
  return now
}
/** 開いているメニューの index 番目（切り取り・コピー・貼り付け・すべて選択）を押す。 */
const choose = async (screen, index) => {
  const { menuX, menuY } = await screen.probe()
  // 端では、画面に収まる所まで寄る
  const left = Math.min(menuX, screen.page.viewportSize().width - 8 - 176)
  await screen.page.mouse.click(left + 60, menuY + 22 + index * 32)
  await screen.settle()
}
const clipboard = (screen) => screen.page.evaluate(() => navigator.clipboard.readText())
/** クリップボードとのやりとりは画面の状態に出ないので、中身が `expected` になるのを待つ。 */
const clipboardBecomes = async (screen, expected) => {
  await eventually(() => clipboard(screen), (now) => now === expected, 'クリップボードの中身が違う')
  assert.equal(await clipboard(screen), expected)
}

await check('右クリックのメニューから、切り取り・コピー・貼り付け・すべて選択ができる', async ({ open }) => {
  const screen = await open()
  await sample(screen, 1)
  await screen.press('Shift+ArrowDown', 'Shift+ArrowDown')
  const { caretX, caretY, toolsX } = await screen.probe()
  assert.equal(caretX, undefined)
  assert.ok(toolsX > 0)
  // 選んだ文字の上なら、選択はそのまま。1行目の2〜3文字目
  const [x, y] = [834, 48 + 36 + 18 * 2]
  const opened = await rightClick(screen, x, y)
  assert.deepEqual([opened.start, opened.end, opened.toolsX], [1, 3, undefined])
  await choose(screen, 1)
  await clipboardBecomes(screen, '吾輩')
  assert.equal((await screen.probe()).menuX, undefined)
  await rightClick(screen, x, y)
  await choose(screen, 0)
  const cut = SAMPLE.replace('吾輩', '')
  await textBecomes(screen, cut)
  // 選んだ文字の外なら、カーソルがそこへ移る
  const moved = await rightClick(screen, x, y + 18 * 3)
  assert.deepEqual([moved.start, moved.end], [5, 5])
  assert.ok(moved.caretY > 0, '貼り付ける所が見えない')
  await choose(screen, 0) // 選んでいないので、切り取りは押せない
  assert.equal(await screen.text(), cut)
  assert.equal((await screen.probe()).menuX, x)
  await choose(screen, 2)
  const pasted = `${cut.slice(0, 5)}吾輩${cut.slice(5)}`
  await textBecomes(screen, pasted)
  await screen.page.keyboard.type('a')
  assert.equal(await screen.text(), `${cut.slice(0, 5)}吾輩a${cut.slice(5)}`, '続けて打てない')
  await screen.press('Control+z')
  assert.equal(await screen.text(), pasted)
  await screen.press('Control+z')
  assert.equal(await screen.text(), cut)
  await rightClick(screen, x, y)
  await choose(screen, 3)
  const all = await screen.probe()
  assert.deepEqual([all.start, all.end], [0, all.length])
  // キーでも選べる。Esc と、外を押すと閉じる
  await rightClick(screen, x, y)
  await screen.press('ArrowDown', 'ArrowDown', 'Enter')
  await clipboardBecomes(screen, cut)
  await rightClick(screen, x, y)
  await screen.press('Escape')
  assert.equal((await screen.probe()).menuX, undefined)
  await rightClick(screen, x, y)
  await screen.page.mouse.click(300, 300)
  assert.equal((await screen.probe()).menuX, undefined)
  await screen.press('Control+End')
  await screen.page.keyboard.type('z')
  assert.equal(await screen.text(), `${cut}z`)
  assert.deepEqual(screen.errors, [])
})

await check('クリップボードを読めなければ、本文を変えずに知らせる', async ({ open }) => {
  const screen = await open(() => {
    navigator.clipboard.read = () => window.answer()
  })
  await sample(screen, 3)
  const paste = async (answer) => {
    await screen.page.evaluate(answer)
    await rightClick(screen, 834, 200)
    await choose(screen, 2)
    const { toast } = await screen.until((now) => now.toast)
    assert.equal(await screen.text(), SAMPLE)
    return toast
  }
  const no = await paste(() => (window.answer = () => Promise.reject(new DOMException('denied', 'NotAllowedError'))))
  assert.equal(no, '貼り付けできませんでした。Ctrl+V なら貼り付けられます。')
  assert.equal(await paste(() => (window.answer = async () => [])), '貼り付けられる文字がありません。')
  await screen.page.keyboard.type('a')
  assert.equal((await screen.text()).length, SAMPLE.length + 1)
})

/** ブラウザ自身のメニューも出ようとしたら、止められたかを `menus` に残す。 */
const watchMenus = () => {
  window.menus = []
  addEventListener('contextmenu', (event) => window.menus.push(event.defaultPrevented))
}
for (const [name, key] of [['メニューキー', 'ContextMenu'], ['Shift+F10', 'Shift+F10']]) {
  await check(`${name}で本文のメニューが開き、矢印と Enter で選べる（縦書き・横書き）`, async ({ open }) => {
    for (const direction of ['vertical', 'horizontal']) {
      const screen = await open(`localStorage.setItem('fuminel-direction', '${direction}'); (${watchMenus})()`)
      // 前の向きのタブの鍵が残っていると、読むだけで開き、打鍵が本文に入らない（#353）
      const opening = await screen.probe()
      assert.equal(opening.mode, 'Writable', `書けるタブで開かない：${direction}、${JSON.stringify(opening)}`)
      await screen.press('Control+a', 'Delete')
      // 何も書いていない作品でも開く。押せるのは貼り付けと、すべて選択
      await screen.press(key)
      assert.ok((await screen.probe()).menuX, '空の作品で開かない')
      await screen.press('Escape')
      await sample(screen, 2)
      const { caretX, caretY } = await screen.probe()
      // 押し続けても、続けて押しても、1つだけ開いたまま
      await screen.press(key, key, key)
      const opened = await screen.probe()
      assert.ok(Math.abs(opened.menuX - caretX) < 40 && Math.abs(opened.menuY - caretY) < 40, `カーソルの所に出ない：${JSON.stringify([caretX, caretY, opened.menuX, opened.menuY])}`)
      // 選んでいないので、初めに指しているのは貼り付け。下へ1つで、すべて選択
      await screen.press('ArrowDown', 'Enter')
      const all = await screen.probe()
      assert.deepEqual([all.menuX, all.start, all.end], [undefined, 0, all.length])
      // 選んであれば、初めは切り取り。Enter だけで選べる
      await screen.press(key, 'Enter')
      await clipboardBecomes(screen, SAMPLE)
      await textBecomes(screen, '')
      // 貼り付けて、そのまま続けて打てる
      await screen.press(key, 'Enter')
      await textBecomes(screen, SAMPLE)
      await screen.page.keyboard.type('z')
      assert.equal(await screen.text(), `${SAMPLE}z`)
      // 変換の途中は、変換のもの。本文のメニューは開かない
      await screen.compose('か')
      await screen.press(key)
      const composing = await screen.probe()
      assert.deepEqual([composing.menuX, composing.marked], [undefined, 1])
      await screen.commit('か')
      assert.equal(await screen.text(), `${SAMPLE}zか`)
      const menus = await screen.page.evaluate(() => {
        document.activeElement.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }))
        return window.menus
      })
      assert.ok(menus.length > 0 && menus.every(Boolean), 'ブラウザのメニューが出る')
      assert.deepEqual(screen.errors, [])
      await screen.page.close()
    }
  })
}

// Mac の OS は、Ctrl を押しながらのクリックを右クリックにする。Windows のふるまいは、Mac の上では確かめられない
for (const mac of [true, false]) {
  await check(
    mac ? 'Mac では、Ctrl を押しながらのクリックで本文のメニューが開く' : 'Windows では、Ctrl を押しながらのクリックは、ふつうのクリック',
    async ({ open }) => {
      const screen = await open(`Object.defineProperty(navigator, 'platform', { get: () => '${mac ? 'MacIntel' : 'Win32'}' })`)
      await screen.press('Control+a', 'Delete')
      await sample(screen, 1)
      const { page } = screen
      const [x, y] = [834, 200]
      await page.keyboard.down('Control')
      await page.mouse.move(x, y)
      await page.mouse.down()
      // ボタンより先に Ctrl を離しても、選び始めたり、閉じたりしない
      await page.keyboard.up('Control')
      await page.mouse.up()
      await page.mouse.move(x, y + 100)
      await screen.settle()
      const now = await screen.probe()
      assert.deepEqual([now.menuX, now.start === now.end], [mac ? x : undefined, true])
      if (mac) {
        await choose(screen, 3)
        const all = await screen.probe()
        assert.deepEqual([all.start, all.end], [0, all.length])
      }
      await wait(500) // 残す：続けて押すと、2回押しになる。押しの間を空けること自体が試験の前提
      await page.mouse.click(x, y)
      await page.keyboard.type('z')
      assert.equal((await screen.text()).length, SAMPLE.length + 1)
      assert.deepEqual(screen.errors, [])
      await page.close()
    },
    mac ? {} : { needs: ['plainCtrlClick'] },
  )
}

await check('読むだけのときは、右クリックのメニューから切り取りと貼り付けを選べない', async ({ open }) => {
  const first = await open()
  await sample(first)
  await first.saved()
  const second = await open()
  await second.page.evaluate(() => navigator.clipboard.writeText('前の中身'))
  await second.press('Control+a')
  await rightClick(second, 834, 160 + 48)
  for (const index of [0, 2]) {
    await choose(second, index)
    assert.ok((await second.probe()).menuX, '押せないはずのものを押すと、メニューが閉じた')
  }
  assert.equal(await clipboard(second), '前の中身')
  await choose(second, 1)
  await clipboardBecomes(second, SAMPLE)
  assert.equal(await second.text(), SAMPLE)
  await second.press('Escape')
  await rightClick(second, 834, 160 + 48)
  await choose(second, 3)
  const now = await second.probe()
  assert.deepEqual([now.start, now.end], [0, now.length])
  assert.deepEqual(second.errors, [])
})

/** 道具の帯の index 番目（0から）を押す。帯は、縦書きでは縦に並ぶ。 */
const tool = async (screen, index) => {
  const { toolsX, toolsY } = await screen.probe()
  await screen.page.mouse.click(toolsX + 30, toolsY + 20 + index * 34)
  return screen.probe()
}

await check('選んだ文を、同じ字で始まる文に置き換えても、頭の字が消えない', async ({ open }) => {
  const screen = await open()
  await screen.paste('わがはい')
  const put = async (keys, selected, text) => {
    await screen.press(...keys)
    // 見えない入力欄にも選択が写ってから入れる。写る前だと、この不具合は出ない
    await screen.page.waitForFunction((selected) => {
      const { value, selectionStart, selectionEnd } = document.querySelector('textarea')
      return value.slice(selectionStart, selectionEnd) === selected
    }, selected)
    await screen.commit(text)
    return screen.text()
  }
  assert.equal(await put(['Control+Home', 'ArrowDown', 'Shift+ArrowDown', 'Shift+ArrowDown'], 'がは', 'がき'), 'わがきい')
  assert.equal(await put(['Control+a'], 'わがきい', 'われ'), 'われ')
  assert.deepEqual(screen.errors, [])
})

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
  // 帯が入れ替わって0.4秒は、押しを受けない（#182）。明けるのを画面に聞く
  await screen.until((now) => !now.swapBusy)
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

await check('段落をまたいで選ぶと、ルビをまとめて外せて、1回で元に戻る。ルビが無ければ押せない', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  const [first] = SAMPLE.split('\n')
  const spell = async (at, reading) => {
    await go(screen, at)
    await screen.press('Shift+ArrowDown', 'Shift+ArrowDown')
    await tool(screen, 0)
    await screen.commit(reading)
    await screen.press('Enter')
  }
  await spell(1, 'わがはい')
  await spell(first.length + 2, 'なに')
  const both = (await screen.probe()).marks
  assert.equal(both, '吾輩《わがはい》、どこ《なに》')
  // 1つ目のルビの途中から、2つ目のルビの途中まで
  await go(screen, 2)
  await screen.press(...Array(first.length + 1).fill('Shift+ArrowDown'))
  const { start, end } = await screen.probe()
  const off = await tool(screen, 0)
  assert.equal(off.marks, '')
  assert.deepEqual([off.start, off.end], [start, end], '選択が変わった')
  assert.equal(await screen.text(), SAMPLE)
  // もうルビが無いので、押しても何も起きない
  await tool(screen, 0)
  await screen.press('Control+z')
  assert.equal((await screen.probe()).marks, both)
  await screen.press('Control+y')
  assert.equal((await screen.probe()).marks, '')
  // 帯の先頭は押せない「ルビ」に戻り、読みの欄も開かない
  await tool(screen, 0)
  await screen.page.keyboard.type('a')
  assert.equal(await screen.text(), SAMPLE.slice(0, start) + 'a' + SAMPLE.slice(end))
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
  for (const key of ['view:direction:0', 'view:size:21', 'view:theme:1']) {
    const now = await screen.until((now) => now.viewSpots?.[key])
    await mouse.click(now.viewSpots[key].x, now.viewSpots[key].y)
  }
  const chosen = await screen.until((now) => now.dark && now.size === 21 && !now.vertical)
  assert.deepEqual([chosen.vertical, chosen.size, chosen.dark, chosen.theme], [false, 21, true, 'dark'])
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
  // 作品の題名は、目次の上の「…」の「題名を変える」の窓で直す（#468）
  await screen.openWorkTitle()
  await screen.page.keyboard.type('abc')
  await screen.compose('とうだい')
  await screen.commit('灯台守の鱻')
  await screen.press('Control+z', 'Control+z', 'Control+z', 'Control+z', 'Control+z')
  assert.equal(await screen.text(), SAMPLE, '題名の欄で戻すと、本文が変わった')
  await screen.press('Control+a')
  await screen.commit('灯台守の鱻')
  await screen.press('Enter')
  await screen.until((now) => !now.workRename)
  assert.equal((await screen.probe()).title, '灯台守の鱻')
  assert.equal(await screen.text(), SAMPLE, '題名の確定で、本文が変わった')
  await screen.commit('続き')
  assert.equal(await screen.text(), `続き${SAMPLE}`)
  await screen.press('Control+z', 'Control+z')
  assert.equal((await screen.probe()).title, '灯台守の鱻')
  // Esc で取りやめると、前の題名のまま
  await screen.openWorkTitle()
  await screen.page.keyboard.type('x')
  await screen.press('Escape')
  await screen.until((now) => !now.workRename)
  assert.equal((await screen.probe()).title, '灯台守の鱻')
  // 空にして確かめると、題名が空になる
  await screen.openWorkTitle()
  await screen.press('Backspace')
  await screen.press('Enter')
  await screen.until((now) => !now.workRename && now.title === '')
  await screen.openWorkTitle()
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
  await screen.page.keyboard.type('a')
  await screen.until((now) => now.status === '保存しています')
  // 状態は、ページの中で1コマごとに集める。試験からの往復を挟むと、混んだ機械で打つ間が 400 ミリ秒を超え、「済み」に戻ってしまう
  await screen.page.evaluate(() => {
    window.statuses = new Set()
    const look = () => {
      window.statuses.add(JSON.parse(window.fuminel.probe()).status)
      window.looking = requestAnimationFrame(look)
    }
    look()
  })
  // 返事を待たずに送る。画面が止まっても、打鍵は順に溜まって続けて届く
  const sent = []
  for (let i = 1; i < 50; i++) {
    sent.push(screen.page.keyboard.type('a'))
    await wait(60) // 残す：打つ間隔。保存を「済み」に戻す 400 ミリ秒より短く打ち続けること自体が試験の前提
  }
  await Promise.all(sent)
  const seen = await screen.page.evaluate(() => {
    cancelAnimationFrame(window.looking)
    return [...window.statuses]
  })
  assert.deepEqual(seen, ['保存しています'])
  await screen.until((now) => now.status === '保存済み')
})

/** ページを離れようとしたときに、確認を出すか。 */
const asks = (screen) =>
  screen.page.evaluate(() => {
    const event = new Event('beforeunload', { cancelable: true })
    window.dispatchEvent(event)
    return event.defaultPrevented
  })

await check('保存できていない間だけ、閉じる前に確かめる', async ({ open }) => {
  const screen = await open()
  await screen.commit('あ')
  assert.equal(await asks(screen), true)
  await screen.saved()
  assert.equal(await asks(screen), false)
})

await check('データを消さないようブラウザに頼むのは、書いて保存が済んでから1度だけ', async ({ open }) => {
  const count = () => {
    window.persisted = 0
    // Safari は、`navigator.storage` に代入しても効かない（取るたびに別のものが返る）。持ち主の側を替える
    StorageManager.prototype.persist = async () => ++window.persisted > 0
  }
  const screen = await open(`(${trackTimers})(); (${count})()`)
  const times = () => screen.page.evaluate(() => window.persisted)
  await screen.saved()
  // 何も書かないうちは頼まない。時間を置いて起きることが、もう残っていないところで確かめる
  await screen.idle('何も書かないうちに、時間を置いて起きることが残っている')
  assert.equal(await times(), 0, '何も書かないうちに頼んだ')
  await screen.commit('あ')
  await screen.saved()
  await screen.until((now) => now.status === '保存済み')
  const seen = await screen.page.evaluate(() => [String(navigator.storage.persist).slice(0, 50), window.persisted, location.href])
  assert.equal(await times(), 1, `頼んでいない：${JSON.stringify(seen)}`)
  await screen.commit('い')
  await screen.saved()
  assert.equal(await times(), 1)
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

// 読むだけのタブの見え方は、書き方で変わらない。縦書きだけ（#287）
for (const [name, init] of [['縦書き']]) {
  await check(`読むだけのタブにも保存した文が出て、見ている位置は動かない・${name}`, async ({ open }) => {
    const first = await open(init)
    const second = await open()
    await second.until((now) => now.mode === 'ReadOnly')
    const same = async () => {
      const text = await first.text()
      await second.page.waitForFunction((text) => window.fuminel.text() === text, text)
      return second.probe()
    }
    // まだ何も保存していない作品を開いていても届く
    const lines = Array.from({ length: 60 }, (_, i) => `${i}番の段落。${SAMPLE.split('\n')[1]}`)
    await first.paste(lines.join('\n'))
    assert.ok((await same()).count > 1000, '字数が変わらない')
    await first.openWorkTitle()
    await first.commit('新しい題名')
    await first.press('Enter')
    await second.until((now) => now.title === '新しい題名')

    // 途中まで送り、文字を選んでおく
    await second.page.mouse.move(400, 300)
    await second.page.mouse.wheel(0, 3003)
    await second.settle()
    await second.page.mouse.click(400, 300)
    await second.press(...Array(2).fill(init ? 'Shift+ArrowRight' : 'Shift+ArrowDown'))
    const chosen = async () => {
      const now = await second.probe()
      const text = await second.text()
      return [text.slice(now.start, now.end), text.slice(now.start - 20, now.start), now.toolsX, now.toolsY]
    }
    const before = await chosen()
    assert.equal(before[0].length, 2)
    await first.press('Control+Home')
    await first.page.keyboard.type('はじめに足す文。'.repeat(20))
    await first.press('Enter', 'Enter')
    await same()
    assert.deepEqual(await chosen(), before, '前に足したら動いた')
    await first.press('Control+End')
    await first.commit('おわりに足す文。')
    await same()
    assert.deepEqual(await chosen(), before, '後ろに足したら動いた')
    await first.saved()
    // もう一方に写り終えて、描くのが止まるまで待つ。止まらなければ、何もしていないのに描いている
    await second.quiet(1500)

    // バーをつかんでいる間に届いても、つかんだまま続けられる
    const { mouse } = second.page
    const { barX, barY } = await second.probe()
    const move = (along) => (init ? mouse.move(barX, barY + along) : mouse.move(barX - along, barY))
    await move(0)
    await mouse.down()
    await move(20)
    await first.commit('もう1度足す。')
    await same()
    await move(60)
    const held = await second.probe()
    const moved = init ? held.barY - barY : barX - held.barX
    assert.ok(Math.abs(moved - 60) < 1, `バーが指から離れた：${moved}`)
    await mouse.up()
    assert.deepEqual([...first.errors, ...second.errors], [])
  })
}

// 書き込みを遅らせて、編集を渡す途中を長くする。`fail` なら書けなかったことにするので、渡すのを断る
const slow = `${channel}
  let slow = { time: 0 }
  channel.onmessage = (event) => (slow = event.data)
  const { write } = FileSystemSyncAccessHandle.prototype
  FileSystemSyncAccessHandle.prototype.write = function (...rest) {
    const end = Date.now() + slow.time
    while (Date.now() < end);
    if (slow.fail) throw new DOMException('試験', 'QuotaExceededError')
    return write.apply(this, rest)
  }`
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
    const trail = []
    for (let i = 0; i < 25; i++) {
      await first.page.keyboard.type('a')
      if (i === 12) await first.press('Enter')
      const now = JSON.parse(await first.page.evaluate(() => window.fuminel.probe()))
      modes.add(now.mode)
      trail.push(now.mode[0] + (await first.page.evaluate(() => (document.querySelector('textarea')?.readOnly ? 'r' : '-'))))
    }
    await closing
    await first.until((now) => now.mode === 'Writable')
    text = `${'a'.repeat(13)}\n${'a'.repeat(12)}${text}`
    const where = await first.page.evaluate(() => ({ focus: document.hasFocus(), active: document.activeElement?.tagName, visible: document.visibilityState }))
    assert.equal(await first.text(), text, `${round + 1}回目：${JSON.stringify({ ...where, modes: [...modes], trail: trail.join(' ') })}`)
    await first.press('Control+Home')
  }
  assert.deepEqual(first.errors, [])
  return `途中の状態：${[...modes].join('、')}`
}, { needs: ['fastClose'] })

const TAKE = [820, 72]

/** 渡す途中から、どうやって書けるように戻るか。 */
const returns = {
  相手が拒まれる: { time: 900, fail: true },
  相手がすぐ閉じる: { time: 900, closes: true },
  '10秒で諦める': { time: 11500 },
}
// 次のコマを待つと、そのあいだに渡す途中が終わることがある
const waiting = (screen) =>
  screen.page.waitForFunction(() => JSON.parse(window.fuminel.probe()).mode === 'Waiting', undefined, { polling: 5 })
const handing = async (context, open, how, prepare) => {
  await faulty(context, slow)
  const first = await open()
  await first.commit('前')
  await first.saved()
  const second = await open()
  await prepare(first)
  await tell(first, { time: how.time, fail: how.fail })
  await second.page.mouse.click(...TAKE)
  await waiting(first)
  const back = async () => {
    if (how.closes) await second.page.close()
    await first.until((now) => now.mode === 'Writable')
    await tell(first, { time: 0 })
  }
  return { first, second, back }
}

for (const [name, how] of Object.entries(returns)) {
  await check(`編集を渡す途中で戻っても、変換の続きが重ならない：${name}`, async ({ context, open }) => {
    const { first, back } = await handing(context, open, how, (first) => first.compose('あ'))
    await first.compose('あい')
    assert.equal(await first.text(), '前あい')
    await back()
    assert.equal(await first.text(), '前あい')
    await first.compose('あいう')
    assert.equal(await first.text(), '前あいう')
    await first.commit('愛う')
    assert.equal(await first.text(), '前愛う')
    await first.saved()
    await first.page.reload()
    await first.ready()
    assert.equal(await first.text(), '前愛う')
    assert.deepEqual(first.errors, [])
  })
}

await check('編集を渡す途中で変換を終えても、取り消しても、文字が重ならない', async ({ context, open }) => {
  const { first, second, back } = await handing(context, open, { time: 900, fail: true }, (first) => first.compose('あ'))
  await first.compose('あい')
  await first.commit('愛')
  await first.commit('を')
  await back()
  assert.equal(await first.text(), '前愛を')
  const again = async () => {
    await first.until((now) => now.saved)
    await first.compose('け')
    await tell(first, { time: 900, fail: true })
    await second.until((now) => now.access === 'ReadOnly')
    await second.page.mouse.click(...TAKE)
    await waiting(first)
  }
  await again()
  await first.compose('けす')
  await first.compose('')
  await back()
  assert.equal(await first.text(), '前愛を')
  // 続きが届かないまま終えたら、入れた文字のまま
  await again()
  await back()
  await first.commit('け')
  assert.equal(await first.text(), '前愛をけ')
  await first.commit('た')
  assert.equal(await first.text(), '前愛をけた')
  assert.deepEqual(first.errors, [])
}, { needs: ['realIme'] })

// 渡す途中に変換を終え、そのあと読むだけになっても、見えない入力欄が本文とそろう（#339）。
// 渡す途中に確定した字を読むだけで捨てる動きは今のまま（本文は「前あ」。#349）
const PHONE_TAKE = [320, 76]
const PHONE_SCREEN = { viewport: { width: 390, height: 720 }, hasTouch: true, isMobile: true }
for (const phone of [false, true]) {
  for (const vertical of [true, false]) {
    const name = `${phone ? 'スマホ' : 'パソコン'}・${vertical ? '縦書き' : '横書き'}`
    await check(`編集を渡す途中で変換を終え、読むだけになっても、入力欄が本文とそろう：${name}`, async ({ context, open }) => {
      await faulty(context, slow)
      // スマホは、書き方が無ければ縦書きで開く。`null` はそのまま、`undefined` は横書きにする
      const init = phone ? (vertical ? null : undefined) : vertical ? undefined : horizontal
      const first = await open(init)
      await first.commit('前')
      await first.saved()
      const second = await open(init)
      await first.compose('あ')
      await tell(first, { time: 900 })
      await second.until((now) => now.access === 'ReadOnly')
      await second.page.mouse.click(...(phone ? PHONE_TAKE : TAKE))
      await waiting(first)
      await first.compose('あい')
      await first.commit('愛')
      const field = () => first.page.evaluate(() => document.querySelector('textarea').value)
      // 前提：確定の直後は、まだ渡す途中で、本文も入力欄も「前愛」
      assert.equal(await first.page.evaluate(() => JSON.parse(window.fuminel.probe()).mode), 'Waiting', '確定のとき、もう渡す途中ではない')
      assert.equal(await first.text(), '前愛')
      assert.equal(await field(), '前愛')
      await first.until((now) => now.mode === 'ReadOnly')
      await tell(first, { time: 0 })
      assert.equal(await first.text(), '前あ')
      await eventually(field, (value) => value === '前あ', '入力欄が本文（前あ）にそろわない')
      assert.deepEqual(first.errors, [])
    }, { ...(phone ? PHONE_SCREEN : {}), needs: ['realIme'] })
  }
}

await check('編集を渡す途中で打った文字が、打った順に入る', async ({ context, open }) => {
  const { first, back } = await handing(context, open, { time: 1200, fail: true }, (first) => first.commit('の'))
  const remove = () => first.page.evaluate(() => document.execCommand('delete'))
  await first.commit('a')
  await first.commit('b')
  await first.commit('c')
  await remove()
  await first.commit('d')
  await first.press('Enter')
  await first.commit('e')
  await back()
  assert.equal(await first.text(), '前のabd\ne')
  assert.deepEqual(first.errors, [])
})

await check('頼んだのに20秒答えが無ければ、移せなかったと知らせ、もう一度頼める', async ({ context, open }) => {
  const first = await open()
  await first.commit('先の文')
  await first.saved()
  // 移せなかったという答えも、届かないようにする
  await faulty(
    context,
    `${channel}
    let deaf = true
    channel.onmessage = () => (deaf = false)
    const post = self.postMessage.bind(self)
    self.postMessage = (message, transfer) => {
      if (!deaf || message[0] !== 'take-over-failed') post(message, transfer)
    }
    const talk = BroadcastChannel.prototype.postMessage
    BroadcastChannel.prototype.postMessage = function (message) {
      if (!deaf) talk.call(this, message)
    }`,
  )
  const second = await open()
  const start = Date.now()
  await second.page.mouse.click(...TAKE)
  await second.until((now) => now.access === 'TakingOver')
  const failed = await second.until((now) => now.access === 'ReadOnly', 25000)
  assert.ok(Date.now() - start > 15000, '裏の処理の答えで戻った')
  assert.equal(
    failed.notice,
    'もう一方のタブから返事がないので、移せませんでした。そのタブを閉じてから、もう一度試してください。',
  )
  await tell(first, 'hear')
  await second.page.mouse.click(...TAKE)
  await second.until((now) => now.mode === 'Writable')
  await second.commit('続き')
  assert.match(await second.text(), /続き/)
  assert.deepEqual([...first.errors, ...second.errors], [])
})

/** 目次の「題名を変える」の窓を開き、全部を選ぶ。 */
const editTitle = (screen) => screen.openWorkTitle()

await check('題名を直している途中で編集を移しても、題名が消えない', async ({ open }) => {
  const first = await open()
  await first.saved()
  const second = await open()
  await editTitle(first)
  await first.commit('灯台')
  await first.compose('もり')
  await second.page.mouse.click(...TAKE)
  await second.until((now) => now.mode === 'Writable')
  assert.equal((await second.probe()).title, '灯台もり')
  const after = await first.until((now) => now.mode === 'ReadOnly')
  assert.equal(after.workField, undefined, '同じ題名なら、欄は閉じる')
  assert.deepEqual([...first.errors, ...second.errors], [])
})

await check('編集を渡す途中で打った題名は、欄に残して知らせ、書けるようになったら入れる', async ({ context, open }) => {
  const { first, second } = await handing(context, open, { time: 900 }, async (first) => {
    await editTitle(first)
    await first.commit('灯台')
  })
  await first.commit('守')
  await first.press('Enter')
  const kept = await first.until((now) => now.mode === 'ReadOnly')
  await tell(first, { time: 0 })
  assert.deepEqual([kept.title, kept.workField], ['灯台', '灯台守'], JSON.stringify(kept))
  assert.match(kept.notice, /題名を保存できていません/)
  assert.equal(await asks(first), true)
  await second.until((now) => now.mode === 'Writable')
  // 窓は画面に覆いかぶさるので、閉じてから取り戻す。書けずに決めた題名は、窓を閉じても残る
  await first.press('Escape')
  await first.until((now) => !now.workRename)
  assert.equal((await first.probe()).workField, '灯台守', '窓を閉じて、決めた題名が消えた')
  await first.page.mouse.click(...TAKE)
  const back = await first.until((now) => now.mode === 'Writable')
  assert.deepEqual([back.title, back.workField], ['灯台守', undefined])
  await first.commit('x')
  assert.match(await first.text(), /x/, '題名の欄を閉じたら、本文を書ける')
  assert.deepEqual([...first.errors, ...second.errors], [])
})

await check('編集を移せずに戻っても、題名の続きを打てる', async ({ context, open }) => {
  const { first, back } = await handing(context, open, { time: 900, fail: true }, async (first) => {
    await editTitle(first)
    await first.commit('灯台')
  })
  await first.commit('守')
  await back()
  const field = await first.probe()
  assert.equal(field.workField, '灯台守', JSON.stringify(field))
  await first.commit('の娘')
  await first.press('Enter')
  const now = await first.probe()
  assert.deepEqual([now.title, now.workField], ['灯台守の娘', undefined])
  assert.equal(await first.text(), '前')
})

await check('題名を直している途中で、隠しても閉じても題名が残る。取りやめると前の題名に戻る', async ({ context, open }) => {
  const screen = await open()
  await editTitle(screen)
  await screen.commit('前の題名')
  await screen.press('Enter')
  await screen.saved()
  assert.equal(await asks(screen), false)
  await editTitle(screen)
  await screen.commit('直した題名')
  const hide = () =>
    screen.page.evaluate(() => {
      Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' })
      document.dispatchEvent(new Event('visibilitychange'))
      delete document.visibilityState
    })
  await hide()
  await screen.saved()
  const hidden = await screen.probe()
  assert.equal(hidden.title, '直した題名')
  // 隠れたあと、戻らずに捨てられる。隠れてすぐ保存することは、platform-web の試験で見る
  await editTitle(screen)
  await screen.commit('途中')
  await screen.compose('のだい')
  await hide()
  await screen.saved()
  await screen.page.close()
  const again = await open()
  assert.equal((await again.probe()).title, '途中のだい')
  // 閉じるときは確かめたうえで、題名も保存する。やめて戻ったら続きを直せて、取りやめもできる
  await editTitle(again)
  await again.commit('やめる')
  assert.equal(await asks(again), true)
  const stayed = await again.probe()
  assert.deepEqual([stayed.title, stayed.workField], ['やめる', 'やめる'])
  await again.press('Escape')
  assert.equal((await again.probe()).title, '途中のだい')
  await editTitle(again)
  await again.commit('閉じる前')
  assert.equal(await asks(again), true)
  await again.saved()
  await again.page.close()
  assert.equal((await (await open()).probe()).title, '閉じる前')
  assert.deepEqual([...screen.errors, ...again.errors], [])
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
      await wait(40) // 残す：打つ間隔。3.5秒のあいだ打ち続けているところで、強制終了を起こすこと自体が試験の前提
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
    assert.ok(lost <= 2000 + 300 * slack, `${lost}ms ぶん失った`)
    notes.push(`${typed.length}字のうち${typed.length - left}字`)
    kept = text
    await screen.press('Control+End')
  }
  return `失った分：${notes.join('、')}`
})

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
  await clipboardBecomes(screen, '保存した文まだの文')
  await reopens(screen, () => screen.press('Tab', 'Enter'))
  assert.equal(await screen.text(), '保存した文')
})

await check('保存の処理が止まっても、文が残っていれば、ふつうの「開き直す」を出す', async ({ context, open }) => {
  await faulty(context, killable)
  const screen = await open()
  await screen.commit('保存した文')
  await screen.saved()
  await tell(screen, 'die')
  assert.equal((await screen.until((now) => now.dialog)).dialog, '画面が止まりました')
  await reopens(screen, () => screen.press('Tab', 'Enter'))
  assert.equal(await screen.text(), '保存した文')
})

/** 端末にある作品のフォルダの名前。 */
const folders = (page) =>
  page.evaluate(async () => {
    const names = []
    try {
      const works = await (await navigator.storage.getDirectory()).getDirectoryHandle('works')
      for await (const name of works.keys()) names.push(name)
    } catch (error) {
      if (error.name !== 'NotFoundError') throw error
    }
    return names.sort()
  })

/** 本棚の記録のファイルの中身。 */
const shelfBytes = (page) =>
  page.evaluate(async () => {
    const bytes = []
    try {
      const shelf = await (await navigator.storage.getDirectory()).getDirectoryHandle('shelf')
      for (const name of ['a', 'b']) {
        const file = await (await shelf.getFileHandle(name)).getFile()
        bytes.push(...new Uint8Array(await file.arrayBuffer()))
      }
    } catch (error) {
      if (error.name !== 'NotFoundError') throw error
    }
    return bytes
  })

await check('アドレスの ?work= で開く作品を選べる。無いか、使えない名前なら本棚を開く', async ({ context }) => {
  const named = await Screen.open(context, url, undefined, '&work=abc123')
  await named.commit('名前のある作品')
  await named.saved()
  await named.page.close()
  // 前の版で書いた作品は `work` という名前。今は、名前を指して開く
  const old = await Screen.open(context, url, undefined, '&work=work')
  assert.equal(await old.text(), '', '別の作品の文が出た')
  await old.commit('前の版の作品')
  await old.saved()
  await old.page.close()
  // 英小文字と数字だけの64字まで。ほかは、パスに使えないので無いものとして、本棚を開く
  const bad = ['ABC', 'a-b', '..%2Fx', '%E3%81%82', 'a'.repeat(65), '']
  for (const name of [...bad, null]) {
    const screen = await Screen.openShelf(context, url, undefined, name === null ? '' : `&work=${name}`)
    const now = await screen.until((now) => now.place === 'shelf' && now.usable && now.rows.length === 2)
    assert.deepEqual(now.rows.map((row) => row.name).sort(), ['abc123', 'work'], String(name))
    await screen.page.close()
  }
  const longest = 'z'.repeat(64)
  const edge = await Screen.open(context, url, undefined, `&work=${longest}`)
  assert.equal(await edge.text(), '')
  await edge.commit('64字の名前')
  await edge.saved()
  await edge.page.close()
  const again = await Screen.open(context, url, undefined, '&work=abc123')
  assert.equal(await again.text(), '名前のある作品')
  assert.deepEqual(await folders(again.page), ['abc123', longest, 'work'].sort())
})

await check('開いた作品の名前と題名が、本棚に写る', async ({ context }) => {
  const screen = await Screen.open(context, url, undefined, '&work=abc123')
  await screen.commit('本文')
  await screen.saved()
  await screen.openWorkTitle()
  await screen.commit('霧笛')
  await screen.press('Enter')
  await screen.saved()
  const shows = (words) =>
    eventually(
      async () => Buffer.from(await shelfBytes(screen.page)),
      (bytes) => words.every((word) => bytes.includes(word)),
      `本棚に ${words} が無い`,
      10000 * slack,
    )
  await shows(['abc123', '霧笛'])
  // 作品の側は、本棚に関係なく開き直せる
  await screen.page.reload()
  await screen.ready()
  assert.equal(await screen.text(), '本文')
  assert.deepEqual(screen.errors, [])
})

await check('本棚は、書けるようになってから開く。開いてすぐ題名を変えて閉じても、次に開くと写る', async ({ context }) => {
  // 裏の処理を始めたときに、まだ読み込み中の画面が出ていたか
  const watch = () => {
    window.started = []
    window.Worker = class extends Worker {
      constructor(url, options) {
        super(url, options)
        window.started.push([options.name, !!document.getElementById('loading')])
      }
    }
  }
  const screen = await Screen.open(context, url, watch, '&work=abc123')
  await screen.page.waitForFunction(() => window.started.length === 2)
  assert.deepEqual(await screen.page.evaluate(() => window.started), [['work:abc123', true], ['shelf', false]])
  await screen.page.close()

  // 本棚を開けないまま題名を変えて閉じる
  const broken = () => {
    window.Worker = class extends Worker {
      constructor(url, options) {
        if (options.name === 'shelf') throw new Error('試験のために開かせない')
        super(url, options)
      }
    }
  }
  const first = await Screen.open(context, url, broken, '&work=abc123')
  await first.openWorkTitle()
  await first.commit('霧笛')
  await first.press('Enter')
  await first.saved()
  await first.page.close()
  const next = await Screen.open(context, url, undefined, '&work=abc123')
  await eventually(
    async () => Buffer.from(await shelfBytes(next.page)).includes('霧笛'),
    Boolean,
    '題名が本棚に写らない',
    10000 * slack,
  )
  assert.deepEqual([...first.errors, ...next.errors], [])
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
  await reopens(broken, () => broken.press('Tab', 'Enter'))
  assert.equal((await broken.probe()).dialog, '文章を読めませんでした')
  await broken.page.close()
  await healthy(context)
  assert.equal(await (await open()).text(), '大事な文')
})

await check('端末に保存できないブラウザでは、そう知らせる', async ({ open }) => {
  const screen = await open(undefined, `http://insecure.test:${port}`)
  assert.equal((await screen.probe()).dialog, 'このブラウザでは開けません')
  await reopens(screen, () => screen.press('Tab', 'Enter'))
  assert.equal((await screen.probe()).dialog, 'このブラウザでは開けません')
})

const PHONE = { viewport: { width: 390, height: 720 }, hasTouch: true, isMobile: true }
/** パソコンの狭い窓。指ではないので、スマホにはならない。 */
const NARROW = { viewport: PHONE.viewport }
const touching = (screen) => (type, ...points) => screen.touch(type, points)
/**
 * 指で速くなぞって離す。指の速さは、動きに付いた時刻（`timeStamp`）で決まる。
 * 混んだ機械では動きの間が空き、ゆっくりなぞったことになって勢いが付かないので、
 * なぞる間はページの時計（`performance.now`）を止め、指が動くたびに 24 ミリ秒ずつ進めて、動きの時刻もそれに替える。離したら、続きから普通に進む。
 * `hold` を渡すと、離したあとも時計を止めておく。`window.clock.pass(ms)` で進め、`window.clock.run()` で動かす。
 */
const flick = async (screen, [x, y], [dx, dy], hold = false) => {
  await screen.page.evaluate((hold) => {
    window.clock?.run()
    const real = window.clock?.real ?? performance.now.bind(performance)
    let now = performance.now()
    performance.now = () => now
    const pass = (ms) => (now += ms)
    let stopped = true
    const run = () => {
      if (!stopped) return
      stopped = false
      const ahead = now - real()
      performance.now = () => real() + ahead
      stop()
    }
    const stamp = (event) => {
      Object.defineProperty(event, 'timeStamp', { value: now })
      event.getCoalescedEvents = () => []
    }
    const moved = (event) => {
      pass(24)
      stamp(event)
    }
    const left = (event) => {
      stamp(event)
      stop()
      if (!hold) setTimeout(run)
    }
    const stop = () => {
      removeEventListener('pointermove', moved, true)
      removeEventListener('pointerup', left, true)
    }
    addEventListener('pointermove', moved, true)
    addEventListener('pointerup', left, true)
    window.clock = { real, pass, run }
  }, hold)
  const touch = touching(screen)
  const down = touch('touchStart', [x, y])
  for (let i = 1; i <= 5; i++) await touch('touchMove', [x + (dx * i) / 5, y + (dy * i) / 5])
  await down
  await touch('touchEnd')
}
/**
 * 指で軽く押す。置いた返事を待たずに離す。
 * 待つと、混んだ機械では 0.5 秒を超えて、長押しになることがある。`drag` と `flick` の最初の動きも同じ。
 */
const tap = async (screen, x, y) => {
  const touch = touching(screen)
  await Promise.all([touch('touchStart', [x, y]), touch('touchEnd')])
  await screen.settle()
}
await check('スマホ：押して書く所を決め、長押しで単語を選び、なぞって送る（横書き）', async ({ open }) => {
  const screen = await open()
  assert.deepEqual(await screen.probe().then((now) => [now.phone, now.vertical]), [true, false])
  await screen.paste(Array(6).fill(SAMPLE).join('\n'))
  await screen.press('Control+Home')
  const touch = touching(screen)
  const { caretX, caretY } = await screen.probe()
  await touch('touchStart', [caretX + 40, caretY + 8])
  await touch('touchEnd')
  assert.equal((await screen.probe()).head, 2)
  await touch('touchStart', [caretX + 30, caretY + 8])
  // 長押しで単語が選ばれるのを待ってから離す
  await screen.until((now) => now.end > now.start)
  await touch('touchEnd')
  const chosen = await screen.probe()
  assert.equal(SAMPLE.slice(chosen.start, chosen.end), '吾輩')
  assert.ok(chosen.toolsX > 0)
  await screen.press('Escape')
  const before = await screen.probe()
  await touch('touchStart', [200, 500])
  for (let y = 500; y >= 380; y -= 10) await touch('touchMove', [200, y])
  await wait(150) // 残す：指を止めてから離す。止めた間があると勢いが付かず、ゆっくり動かした扱いになること自体が試験の前提
  await touch('touchEnd')
  const after = await screen.probe()
  assert.ok((after.caretY ?? -999) < before.caretY - 60, `${before.caretY} → ${after.caretY}`)
  assert.deepEqual(screen.errors, [])
}, PHONE)

/** 見えない入力欄が、キーボードを出す状態で選ばれているか。 */
const asksKeyboard = (screen) =>
  screen.page.evaluate(() => {
    const field = document.activeElement
    return field.tagName === 'TEXTAREA' && field.inputMode === 'text'
  })

await check('スマホ：本文を押すと、いつもキーボードを出す', async ({ open }) => {
  const screen = await open()
  await screen.paste(SAMPLE)
  await screen.press('Control+Home')
  const { caretX, caretY } = await screen.probe()
  const places = { 字の上: [caretX, caretY + 60], 行の後ろの余白: [caretX, 690], 本文の後ろの余白: [30, 400] }
  for (const [name, [x, y]] of Object.entries(places)) {
    // 押す前の状態に戻す。キーボードを閉じると、次に指を置いたときに止まる
    await touching(screen)('touchStart', [200, 400])
    assert.equal(await asksKeyboard(screen), false, `${name}：指を置いただけで出た`)
    await touching(screen)('touchCancel')
    await tap(screen, x, y)
    assert.ok(await asksKeyboard(screen), `${name}：出ない`)
  }
  for (let i = 0; i < 4; i++) {
    await tap(screen, caretX, caretY + 60)
    assert.ok(await asksKeyboard(screen), `続けて${i + 1}回押した：出ない`)
  }
  await screen.commit('字')
  assert.ok((await screen.text()).includes('字'))
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ：なぞって送ったときと、読むだけのときは、キーボードを出さない', async ({ open }) => {
  const first = await open()
  // 勢いで末尾まで届かない長さ
  await first.paste(Array(200).fill(SAMPLE).join('\n'))
  await first.press('Control+Home')
  const { caretY } = await first.probe()
  await flick(first, [200, 600], [0, -300])
  const sent = (await first.probe()).caretY
  assert.ok(sent === undefined || sent < caretY - 60, `送られていない：${caretY} → ${sent}`)
  assert.equal(await asksKeyboard(first), false, '送ったら出た')
  // 勢いで送られている途中に指を置いて、止める。時計を止めておくので、押す前に勢いが終わらない
  await first.press('Control+Home')
  await flick(first, [200, 600], [0, -300], true)
  const { position } = await first.probe()
  await first.page.evaluate(() => window.clock.pass(60))
  await first.until((now) => now.position > position + 10)
  await tap(first, 200, 400)
  await first.page.evaluate(() => window.clock.run())
  assert.equal(await asksKeyboard(first), false, '止めたら出た')
  assert.equal((await first.probe()).head, 0)
  await first.saved()

  const second = await open()
  await second.until((now) => now.mode === 'ReadOnly')
  await tap(second, 200, 400)
  assert.equal(await asksKeyboard(second), false, '読むだけなのに出た')
  assert.deepEqual([...first.errors, ...second.errors], [])
}, PHONE)

// スマホは横書きだけ。縦書きは、指で押さない狭い窓で確かめる
for (const vertical of [true, false]) {
  const name = vertical ? '狭い窓・縦書き' : 'スマホ・横書き'
  await check(`${name}：書いている所がキーボードに隠れず、閉じると元に戻る`, async ({ open }) => {
    const screen = await open(`(${fakeKeyboard})(); ${vertical ? '' : `(${horizontal})()`}`)
    await screen.paste(`${'あ'.repeat(120)}\n${Array(4).fill(SAMPLE).join('\n')}`)
    const fits = async () => {
      await screen.press('Control+Home', 'End')
      return (await screen.probe()).head
    }
    const whole = await fits()
    await screen.press('Control+End')
    const visible = (now, top, bottom, when) => {
      const inside = now.caretX > 0 && now.caretX < 390 && now.caretY > top && now.caretY < bottom
      assert.ok(inside, `${when}：カーソルが (${now.caretX}, ${now.caretY})`)
    }
    // iPhone では、見えている範囲が下へずれることもある
    for (const top of [0, 120]) {
      await keyboard(screen, 360, top)
      visible(await screen.probe(), top + 48, top + 360, '出した直後')
      for (let i = 1; i <= 45; i++) {
        await screen.commit('かな漢字'[i % 4])
        visible(await screen.probe(), top + 48, top + 360, `${i}字目`)
      }
    }
    const short = await fits()
    assert.ok(vertical ? short < whole / 2 : short === whole, `1行が ${whole}字から${short}字になった`)

    // 途中を見ているときに出し入れしても、同じ所が見える
    await screen.press('Control+End')
    await keyboard(screen, 0)
    const before = await screen.probe()
    visible(before, 48, 720, '閉じた後')
    await keyboard(screen, 360)
    visible(await screen.probe(), 48, 360, 'もう1度出した後')
    await keyboard(screen, 0)
    const after = await screen.probe()
    visible(after, 48, 720, 'もう1度閉じた後')
    if (vertical) assert.deepEqual([after.caretX, after.caretY], [before.caretX, before.caretY])
    assert.equal(await fits(), whole)
    assert.deepEqual(screen.errors, [])
  }, vertical ? NARROW : PHONE)
}

await check('スマホ：横向きでキーボードを出しても、書いている所と道具が見える', async ({ open }) => {
  const screen = await open(`(${fakeKeyboard})()`)
  await screen.paste(SAMPLE)
  await screen.settle()
  await keyboard(screen, 190)
  for (let i = 0; i < 20; i++) {
    await screen.commit('字')
    const { caretX, caretY } = await screen.probe()
    assert.ok(caretX > 0 && caretX < 780 && caretY > 48 && caretY < 170, `${i + 1}字目：(${caretX}, ${caretY})`)
  }
  assert.deepEqual(screen.errors, [])
}, { ...PHONE, viewport: { width: 780, height: 360 } })

await check('スマホ：スクロールバーを指でつかんで動かせる', async ({ open }) => {
  const screen = await open()
  await screen.paste(Array(60).fill(SAMPLE).join('\n'))
  await screen.press('Control+Home')
  const touch = touching(screen)
  const { barX, barY } = await screen.probe()
  assert.ok(barX > 340 && barY < 100, `${barX} ${barY}`)
  await touch('touchStart', [barX, barY])
  for (let y = barY; y <= 384; y += 5) {
    await touch('touchMove', [barX, y])
    const now = await screen.probe()
    if (y > barY + 20) assert.ok(Math.abs(now.barY - y) < 1, `バーが指から離れた：${now.barY} と ${y}`)
  }
  await touch('touchEnd')
  await touch('touchStart', [200, 100])
  await touch('touchEnd')
  const { head, length } = await screen.probe()
  assert.ok(head / length > 0.4 && head / length < 0.6, `${head / length}`)
  assert.deepEqual(screen.errors, [])
}, PHONE)

const summary = (values) => {
  const sorted = [...values].sort((a, b) => a - b)
  const at = (rate) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * rate))]
  return { middle: at(0.5), high: at(0.95), text: `中央 ${at(0.5).toFixed(1)} / 95% ${at(0.95).toFixed(1)} / 最大 ${at(1).toFixed(1)} ミリ秒` }
}

await check('何もしていないときに描かない', async ({ open }) => {
  const screen = await open()
  await sample(screen)
  await screen.until((now) => now.status === '保存済み')
  // 描き終えて止まるまで待ち、そのまま 3 秒、描かない
  await screen.quiet(3000)
})

/** 段落ごとに違う文にして、欠けや入れ替わりに気づけるようにした、20万字の文章。 */
const longText = () => {
  const lines = SAMPLE.split('\n')
  let long = ''
  for (let i = 0; long.length < 200_000; i++) long += `${lines[i % lines.length]}${i}\n`
  return long
}

for (const [name, init] of [['縦書き'], ['横書き', horizontal]]) {
  await checkSpeed(`20万字・${name}：スクロールバーをつかんで、先頭・中ほど・末尾へ動ける`, async ({ open }) => {
    const screen = await open(init)
    await screen.until((now) => now.status === '保存済み')
    assert.equal((await screen.probe()).barX, undefined, '収まる文章で、バーが出た')
    await screen.paste(longText())
    await screen.saved()
    await screen.press('Control+Home')
    const { mouse } = screen.page
    const bar = async () => {
      const now = await screen.probe()
      return init ? { ...now, along: now.barY - 48, whole: 640 - 48 } : { ...now, along: 900 - now.barX, whole: 900 - now.railW }
    }
    const go = (along) => (init ? mouse.move(892, 48 + along) : mouse.move(900 - along, 632))
    // 見えている所のはじめの行を押し、そこが全体のどこかを返す
    const shown = async () => {
      await (init ? mouse.click(200, 48 + 36 + 20) : mouse.click(834, 200))
      const now = await screen.probe()
      return now.head / now.length
    }
    const start = await bar()
    assert.ok(start.along < 40, `先頭なのに、バーが端に無い：${start.along}`)

    const hold = 5 // つまみの真ん中から外れた所をつかむ
    await go(start.along + hold)
    await mouse.down()
    const held = await bar()
    assert.ok(Math.abs(held.along - start.along) < 0.5, 'つかんだだけで動いた')
    const costs = []
    const drag = async (from, to, steps) => {
      for (let i = 1; i <= steps; i++) {
        const along = from + ((to - from) * i) / steps
        await go(along + hold)
        const now = await bar()
        assert.ok(Math.abs(now.along - along) < 1, `バーが指から離れた：${now.along} と ${along}`)
        costs.push(now.scrollMs + now.paintMs)
      }
    }
    const { whole } = start
    await drag(start.along, whole / 2, 60)
    await mouse.up()
    const released = await bar()
    assert.ok(Math.abs(released.along - whole / 2) < whole * 0.03, `離したらバーが動いた：${released.along}`)
    const middle = await shown()
    assert.ok(middle > 0.45 && middle < 0.55, `中ほどに居ない：${middle}`)

    // 端の外まで動かしても、末尾で止まる
    const again = await bar()
    await go(again.along + hold)
    await mouse.down()
    await drag(again.along, whole - start.along, 60)
    // 窓の外まで動かす所は、WebDriver（Safari など）が範囲の外の座標を断るので、動かせる環境だけで見る（#367）。
    // 動かせない環境でも、すぐ上の動かしで末尾まで運んでいるので、末尾で止まることは見える
    if (can('outside')) await go(whole + 200)
    const pushed = await bar()
    assert.ok(Math.abs(pushed.along - (whole - start.along)) < 1, `${pushed.along}`)
    await mouse.up()
    const last = await bar()
    assert.ok(Math.abs(last.along - (whole - start.along)) < 1, '末尾なのに、バーが端に無い')
    assert.ok((await shown()) > 0.99)
    await (init ? mouse.click(700, 640 - 36 - 18) : mouse.click((await screen.probe()).railW + 48 + 18, 600))
    const end = await screen.probe()
    assert.equal(end.head, end.length, '末尾の行が、面のおわりに無い')

    // つまみの外を押すと、そこへ動く
    await go(start.along)
    await mouse.down()
    await mouse.up()
    assert.ok((await shown()) < 0.02)
    await go(whole / 4)
    await mouse.down()
    await mouse.up()
    const quarter = await shown()
    assert.ok(quarter > 0.2 && quarter < 0.3, `${quarter}`)
    // 動かしている間も、文字はそのまま打てる
    const { length } = await screen.probe()
    await screen.page.keyboard.type('a')
    assert.equal((await screen.probe()).length, length + 1)

    await mouse.move(400, 300)
    await mouse.wheel(0, 300)
    await screen.until((now) => now.status === '保存済み')
    // 動かし終えたら、描くのが止まる
    await screen.quiet(2000)
    const cost = summary(costs)
    // 1回動かすたびに、まだ組んでいない画面を丸ごと組む。1コマ（16.7ms）に収まればよい
    fast(cost.middle <= 8 * slack && cost.high <= 16 * slack, cost.text)
    assert.deepEqual(screen.errors, [])
    return `つかんで動かす1コマ ${cost.text}`
  })
}

for (const vertical of [true, false]) {
  const name = vertical ? '狭い窓・縦書き' : 'スマホ・横書き'
  await checkSpeed(`20万字・${name}：キーボードの出し入れが重くならない`, async ({ open }) => {
    const screen = await open(`(${fakeKeyboard})()`)
    await screen.until((now) => now.mode === 'Writable')
    await screen.paste(longText())
    await screen.saved()
    await screen.press('Control+End')
    const costs = []
    for (let i = 0; i < 20; i++) {
      await keyboard(screen, i % 2 ? 0 : 360)
      const now = await screen.probe()
      costs.push(now.fitMs + now.paintMs)
    }
    const cost = summary(costs)
    fast(cost.middle <= 8 * slack && cost.high <= 16 * slack, cost.text)

    // 少しずつせり上がる間は、組み直しを間引き、最後の高さには必ず合わせる
    await screen.page.evaluate(async () => {
      for (let hidden = 0; hidden <= 360; hidden += 24) {
        window.keyboard(hidden)
        await new Promise((done) => requestAnimationFrame(done))
      }
    })
    // 最後の高さに合わせ終えて、描くのが止まるまで待つ（止まらなければ、出し終えたあとも描いている）
    const { caretX, caretY } = await screen.quiet(700)
    assert.ok(caretX > 0 && caretX < 390 && caretY > 48 && caretY < 360, `(${caretX}, ${caretY})`)
    assert.deepEqual(screen.errors, [])
    return `出し入れの1回 ${cost.text}`
  }, vertical ? NARROW : PHONE)
}

/** 画面の `box` の中で、地の色と違う点の数。写真は Node で読む（picture.mjs）。 */
const inked = async (screen, box) => inkOf(await screen.page.screenshot({ clip: box }))

for (const vertical of [true, false]) {
  const name = vertical ? '狭い窓・縦書き' : 'スマホ・横書き'
  await check(`${name}：行の終わりの句点が枠の外にぶら下がり、字もカーソルも画面の中にある`, async ({ context, open }) => {
    const notes = []
    for (const size of [16, 18, 21]) {
      const init = `localStorage.setItem('fuminel-size', '${size}'); ${vertical ? '' : `(${horizontal})()`}`
      const screen = await open(init)
      const rewrite = async (text) => {
        await screen.press('Control+a')
        await screen.paste(text)
        await screen.press('Control+Home', 'End')
        return screen.probe()
      }
      // 1行に入る字数
      const columns = (await rewrite('あ'.repeat(80))).head
      assert.ok(columns > 8 && columns < 40, `1行が ${columns}字`)
      // 字数ちょうどで、次の字は次の行。行の終わりの次の1文字分は、何も描かれていない
      const edge = await rewrite(`${'あ'.repeat(columns)}いう`)
      assert.equal(edge.head, columns)
      const { width, height } = PHONE.viewport
      const box = vertical
        ? { x: edge.caretX - size, y: edge.caretY + 2, width: size * 2, height: size - 4 }
        : { x: edge.caretX + 2, y: edge.caretY - size, width: size - 4, height: size * 2 }
      assert.ok(box.x >= 0 && box.y >= 0 && box.x + box.width <= width && box.y + box.height <= height, `${size}px：余白が画面の外 ${JSON.stringify(box)}`)
      const blank = await inked(screen, box)
      assert.equal(blank, 0, `${size}px：行の外に何かある ${blank}`)
      // 字数ちょうどの次の句点は、同じ行に残り、次の行の頭に来ない
      const hung = await rewrite(`${'あ'.repeat(columns)}。いう`)
      assert.equal(hung.head, columns + 1, `${size}px：句点が次の行へ送られた`)
      // 句点の字形が、行の外の余白に描かれ、その後ろのカーソルも画面の中にある
      const ink = await inked(screen, box)
      assert.ok(ink > 4, `${size}px：ぶら下げた句点の点が ${ink}`)
      assert.ok(hung.caretX > size && hung.caretX < width - 2, `${size}px：カーソルの x が ${hung.caretX}`)
      assert.ok(hung.caretY > size && hung.caretY < height - 2, `${size}px：カーソルの y が ${hung.caretY}`)
      // 打つと、ぶら下がった句点の後ろに入る
      await screen.commit('ん')
      assert.equal(await screen.text(), `${'あ'.repeat(columns)}。んいう`)
      assert.deepEqual(screen.errors, [])
      notes.push(`${size}px ${columns}字`)
      await screen.page.close()
    }
    return notes.join('、')
  }, vertical ? NARROW : PHONE)
}

// --- スマホの書き方（#143） ---

/** 「表示」→「書き方」の「縦書き」か「横書き」を選んで、メニューを閉じる。 */
const chooseWriting = async (screen, vertical) => {
  await screen.page.mouse.click(350, 24)
  const key = `view:direction:${vertical ? 1 : 0}`
  const menu = await screen.until((now) => now.viewSpots?.[key])
  await screen.page.mouse.click(menu.viewSpots[key].x, menu.viewSpots[key].y)
  await screen.page.mouse.click(350, 24)
  await screen.settle()
  return screen.until((now) => now.vertical === vertical)
}

await check('スマホ：メニューの項目、道具、窓を長めに押しても、下の本文は選ばれない', async ({ context, open }) => {
  await faulty(context, killable)
  const screen = await open()
  await screen.paste(Array(60).fill(SAMPLE).join('\n'))
  await screen.press('Control+Home')
  const touch = touching(screen)
  const hold = async (x, y) => {
    await touch('touchStart', [x, y])
    await wait(700) // 残す：長押しと見なされる長さ。窓や道具の上では、長く押しても下の本文を選ばないこと自体が試験の対象
    await touch('touchEnd')
    await screen.settle()
    return screen.probe()
  }
  await tap(screen, 350, 24)
  const { size, start } = await screen.probe()
  assert.equal(size, 18)
  // 「文字の大きさ」の「大」
  const held = await hold(325, 192)
  assert.deepEqual([held.start, held.end], [start, start], '下の本文が選ばれた')
  assert.equal(held.size, 21, '押した項目が選ばれない')
  await tap(screen, 350, 24)

  // メニューが無ければ、同じ所の長押しで選べる。そのあと道具を長めに押しても、選んだ所は変わらない
  const chosen = await hold(200, 300)
  assert.ok(chosen.end > chosen.start && chosen.toolsX > 0, '本文の長押しで選べない')
  const pressed = await hold(chosen.toolsX + 30, chosen.toolsY + 20)
  assert.deepEqual([pressed.start, pressed.end], [chosen.start, chosen.end], '道具を押したら、選んだ所が変わった')

  // 窓の後ろの幕
  await screen.saved()
  await tell(screen, 'die')
  await screen.until((now) => now.dialog)
  const behind = await hold(200, 640)
  assert.deepEqual([behind.start, behind.end], [chosen.start, chosen.end], '窓の後ろの本文が選ばれた')
  assert.deepEqual(screen.errors, [])
}, PHONE)

const TABLET = { viewport: { width: 820, height: 1180 }, hasTouch: true, isMobile: true }
const DIRECTION = `localStorage.setItem('fuminel-direction', 'vertical')`
const stored = (screen) => screen.page.evaluate(() => localStorage.getItem('fuminel-direction'))

await check('スマホ：はじめは縦書き。横書きにして開き直すと横書きのまま、縦書きに戻すと縦書きに戻る', async ({ open }) => {
  const screen = await open(null)
  const first = await screen.probe()
  assert.deepEqual([first.phone, first.vertical], [true, true])
  await screen.commit('あ')
  assert.equal(await screen.text(), 'あ', '縦書きで書けない')
  assert.equal((await chooseWriting(screen, false)).vertical, false)
  assert.equal(await stored(screen), 'horizontal')
  await screen.saved()
  await reopens(screen, () => screen.page.reload())
  assert.equal((await screen.probe()).vertical, false, '開き直したら横書きでない')
  await chooseWriting(screen, true)
  assert.equal(await stored(screen), 'vertical')
  await screen.saved()
  await reopens(screen, () => screen.page.reload())
  assert.equal((await screen.probe()).vertical, true, '開き直したら縦書きでない')
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ：端末に書き方が残っていれば、それで開く。メニューの選択肢は2つで、画面からはみ出さない', async ({ open }) => {
  const screen = await open(`localStorage.setItem('fuminel-direction', 'horizontal')`)
  assert.equal((await screen.probe()).vertical, false)
  await screen.page.mouse.click(350, 24)
  await screen.settle()
  // 「縦書き」「横書き」の2つが、左から横1列に並ぶ。右の「横書き」まで、画面の中で押せる
  await screen.page.mouse.click(199, 109)
  assert.equal((await screen.until((now) => now.vertical)).vertical, true, '左が縦書きでない')
  await screen.page.mouse.click(307, 109)
  assert.equal((await screen.until((now) => !now.vertical)).vertical, false, '右が横書きでない')
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ：縦書きで書くと決めて横長にしても、端末に残す書き方は縦書きのまま', async ({ open }) => {
  const screen = await open(null)
  await screen.page.setViewportSize({ width: 780, height: 360 })
  assert.equal((await screen.until((now) => !now.vertical)).vertical, false, '横長なのに縦書きのまま')
  await screen.commit('あ')
  assert.equal(await stored(screen), null, '横長にしただけで書き方を残した')
  await screen.saved()
  await reopens(screen, () => screen.page.reload())
  assert.equal(await stored(screen), null)
  await screen.page.setViewportSize({ width: 390, height: 720 })
  assert.equal((await screen.until((now) => now.vertical)).vertical, true)
  assert.deepEqual(screen.errors, [])
}, PHONE)

for (const [name, options] of [
  ['パソコンの広い窓', undefined],
  ['パソコンの狭い窓（指ではない）', NARROW],
  ['タブレット', TABLET],
]) {
  await check(`${name}：今までどおり縦書きで書ける`, async ({ open }) => {
    const screen = await open()
    const now = await screen.probe()
    assert.deepEqual([now.phone, now.vertical], [false, true])
    await screen.commit('あ')
    assert.equal(await screen.text(), 'あ')
    assert.deepEqual(screen.errors, [])
  }, options)
}

await check('スマホ・縦書き：長押しで選んだ文をコピーでき、勢いを止めてもキーボードは出ない', async ({ open }) => {
  const screen = await open(DIRECTION)
  // 勢いで末尾まで届かない長さ
  await screen.paste(Array(200).fill(SAMPLE).join('\n'))
  await screen.press('Control+Home')
  const touch = touching(screen)
  // 長押しで単語を選ぶ。先頭の行のはじめ
  await touch('touchStart', [350, 100])
  // 長押しで単語が選ばれるのを待ってから離す
  await screen.until((now) => now.end > now.start)
  await touch('touchEnd')
  const chosen = await screen.probe()
  assert.ok(chosen.end > chosen.start, '長押しで選べない')
  const word = (await screen.text()).slice(chosen.start, chosen.end)
  // スマホにはキーが無いので、帯の「コピー」（左から3つ目）を指で押す
  await tap(screen, chosen.tool2X, chosen.tool2Y)
  await clipboardBecomes(screen, word)
  // 勢いで動いている所を指で止めても、キーボードは出ない
  await screen.press('Control+Home')
  await screen.page.evaluate(() => document.activeElement?.blur())
  await flick(screen, [100, 400], [200, 0], true)
  const { position } = await screen.probe()
  await screen.page.evaluate(() => window.clock.pass(60))
  await screen.until((now) => now.position > position + 10)
  await tap(screen, 200, 400)
  await screen.page.evaluate(() => window.clock.run())
  assert.equal(await asksKeyboard(screen), false, '勢いを止めたらキーボードを頼んだ')
  assert.equal(await screen.text(), Array(200).fill(SAMPLE).join('\n'))
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('20万字・スマホ・縦書き：中ほどを見ているときにメニューを開け閉めしても、書き方を替えても、見ていた所が残る', async ({ open }) => {
  const screen = await open(DIRECTION)
  await screen.paste(longText())
  await screen.saved()
  // カーソルは先頭のまま、バーで画面だけ中ほどへ送る
  await screen.press('Control+Home')
  const touch = touching(screen)
  const { barX, barY } = await screen.probe()
  assert.ok(barY > 300, `縦書きのバーが ${barX}, ${barY}`)
  await touch('touchStart', [barX, barY])
  for (let x = barX; x >= 195; x -= 5) await touch('touchMove', [x, barY])
  await touch('touchEnd')
  await screen.settle()
  const seen = await screen.probe()
  assert.equal(seen.caretX, undefined, '先頭のカーソルが見えている')
  assert.ok(seen.position > 0, '中ほどへ送れていない')
  for (const round of [1, 2]) {
    await screen.page.mouse.click(350, 24)
    await screen.settle()
    await screen.page.mouse.click(350, 24)
    await screen.settle()
    const now = await screen.probe()
    assert.equal(now.position, seen.position, `${round}回目：見ていた所が動いた`)
    assert.equal(now.caretX, undefined, `${round}回目：カーソルへ戻った`)
  }
  // 書き方を替えても、先頭に見えていた文が画面に残る
  for (const vertical of [false, true, false]) {
    const now = await chooseWriting(screen, vertical)
    assert.equal(now.caretX, undefined, '書き方を替えたら、カーソルへ戻った')
  }
  await tap(screen, 200, 400)
  const { head, length } = await screen.probe()
  assert.ok(head / length > 0.3 && head / length < 0.7, `書き方を替えたら、見ていた所が外れた：${head / length}`)
  assert.deepEqual(screen.errors, [])
}, PHONE)

await checkSpeed('20万字：打鍵とスクロールが速く、開き直しても残る', async ({ open }) => {
  const screen = await open()
  const long = longText()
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
    const now = await screen.probe()
    scrolls.push(now.scrollMs + now.paintMs)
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
  fast(edit.middle <= 4 * slack && edit.high <= 8 * slack && scroll.high <= 8 * slack, note)
  assert.deepEqual(screen.errors, [])
  return note
})

/** 改行の無い20万字。文の並びが毎回ずれるようにして、行の切れ目が元に戻らないようにする。 */
const oneParagraph = () => {
  const sentences = SAMPLE.replace(/\n/g, '').split(/(?<=。)/).filter(Boolean)
  let seed = 7
  let long = ''
  while (long.length < 200_000) {
    seed = (seed * 1103515245 + 12345) % 2147483648
    long += sentences[seed % sentences.length]
  }
  return long
}

await checkSpeed('20万字・改行なし：中ほどで打つ計算が速く、打つのをやめると描くのが止まる', async ({ open }) => {
  const screen = await open()
  const long = oneParagraph()
  assert.ok(!long.includes('\n'))
  await screen.paste(long)
  assert.equal(await screen.text(), long)
  await screen.saved()
  // スクロールバーをつかんで中ほどまで動かし、見えている所の真ん中を押す
  await screen.press('Control+Home')
  const { mouse } = screen.page
  const bar = await screen.probe()
  assert.ok(bar.barX !== undefined, 'バーが出ない')
  await mouse.move(bar.barX, bar.barY)
  await mouse.down()
  await mouse.move(450, bar.barY, { steps: 3 })
  await mouse.up()
  await screen.settle()
  await mouse.click(450, 300)
  const before = await screen.probe()
  assert.ok(before.head > long.length * 0.3 && before.head < long.length * 0.7, `中ほどに居ない：${before.head}`)

  const edits = []
  for (let i = 0; i < 100; i++) {
    await screen.commit('あ')
    const now = await screen.probe()
    edits.push(now.handleMs + now.paintMs)
  }
  const typed = (await screen.probe()).head
  assert.equal(typed, before.head + 100)
  assert.equal(await screen.text(), long.slice(0, before.head) + 'あ'.repeat(100) + long.slice(before.head))
  const edit = summary(edits)
  fast(edit.middle <= 4 * slack && edit.high <= 8 * slack, `打鍵の計算 ${edit.text} ${edits.slice(0, 12).map((x) => x.toFixed(1))}`)

  // 変換中の1文字も同じ
  const composing = []
  for (const text of ['き', 'きょ', 'きょう', '今日']) {
    await screen.compose(text)
    const now = await screen.probe()
    composing.push(now.handleMs + now.paintMs)
  }
  await screen.commit('今日')
  const compose = summary(composing)
  fast(compose.high <= 8 * slack, `変換中の計算 ${compose.text}`)

  // 打つのをやめると、組み残りを組み終えて、描くのが止まる
  await screen.quiet(2500, 60_000 * slack)
  assert.deepEqual(screen.errors, [])
  return `打鍵の計算 ${edit.text}　変換中 ${compose.text}`
})


// --- スマホの縦書きを、左の引きと右の拡大に分けて書く（#127） ---

const SPLIT = `(${fakeKeyboard})()`
const KEYBOARD = 300
/** 縦書きで書くにして、キーボードを出す。 */
const splitUp = async (screen, hidden = KEYBOARD) => {
  await chooseWriting(screen, true)
  // キーボードは、入力欄が頼んだときにだけ出る。指で押して、頼む
  await tap(screen, 300, 200)
  await keyboard(screen, hidden)
  await screen.until((now) => now.split === 1)
  // メニューを閉じると、焦点が本文から外れている。押して、書ける状態にする
  await screen.page.mouse.click(300, 200)
  return screen.probe()
}
/** 位置が決まったあと、前の所から寄せる動き（約 120 ミリ秒）が終わるのを待つ。 */
const landed = (screen) => screen.until((now) => !now.gliding)
const boxes = (now) => ({
  hold: { x: now.holdX, y: now.holdY, w: now.holdW, h: now.holdH },
  pull: { x: now.pullX, y: now.pullY, w: now.pullW, h: now.pullH },
  clip: { x: now.clipX, y: now.clipY, w: now.clipW, h: now.clipH },
})
const within = (x, y, box, slack = 0) =>
  x >= box.x - slack && x <= box.x + box.w + slack && y >= box.y - slack && y <= box.y + box.h + slack
/** 指でゆっくりなぞって、勢いを付けずに離す。 */
const drag = async (screen, [x, y], [dx, dy]) => {
  const touch = touching(screen)
  const down = touch('touchStart', [x, y])
  // 最初に半分まで動かす。少しずつだと、混んだ機械では動いたと見なされる前に 0.5 秒たち、長押しになる
  for (let i = 6; i <= 12; i++) {
    await touch('touchMove', [x + (dx * i) / 12, y + (dy * i) / 12])
    await wait(16) // 残す：指の動きの間隔。1コマごとに動かす、ゆっくりした指のなぞり
  }
  await down
  await wait(200) // 残す：止めてから離す。勢いを付けずに離すこと自体が試験の前提
  await touch('touchEnd')
  await screen.settle()
}

await check('スマホ・縦書き：全面の縦書きで書け、押すとキーボードを頼む。縦書きは端末に残る', async ({ open }) => {
  const screen = await open(`${DIRECTION}; (${fakeKeyboard})()`)
  await screen.paste(Array(6).fill(SAMPLE).join('\n'))
  const first = await screen.probe()
  assert.deepEqual([first.vertical, first.split], [true, 0])
  // キーボードが無ければ、全面の縦書きが出る
  await tap(screen, 200, 300)
  assert.ok(await asksKeyboard(screen), '縦書き：押してもキーボードを頼まない')
  assert.ok((await screen.probe()).barX > 0, '全面の縦書きにスクロールバーが出ない')
  await chooseWriting(screen, false)
  assert.equal((await screen.probe()).split, 0)
  assert.equal(await stored(screen), 'horizontal')
  await chooseWriting(screen, true)
  assert.equal(await stored(screen), 'vertical')
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：キーボードを出すと分かれ、閉じると全面に戻る。1行の折り返しは動かない', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(`${'あ'.repeat(120)}\n${Array(4).fill(SAMPLE).join('\n')}`)
  const columns = async () => {
    await screen.press('Control+Home', 'End')
    return (await screen.probe()).head
  }
  await chooseWriting(screen, true)
  await screen.page.mouse.click(200, 400)
  const whole = await columns()
  assert.ok(whole >= 20 && whole <= 40, `1行が ${whole}字`)
  // 出ている間に高さが細かく揺れても、行は同じ
  for (const hidden of [KEYBOARD, KEYBOARD + 14, KEYBOARD - 22, 0, KEYBOARD]) {
    await keyboard(screen, hidden)
    const now = await screen.probe()
    assert.equal(now.split, hidden ? 1 : 0, `${hidden}：分かれ方が違う`)
    assert.equal(await columns(), whole, `${hidden}：1行が変わった`)
    if (hidden) {
      const { hold, pull } = boxes(now)
      assert.ok(Math.abs(hold.w + pull.w + 1 - 390) < 1.5, `幅 ${pull.w} ${hold.w}`)
      assert.ok(now.barX === undefined, '分けている間にスクロールバーが出た')
      assert.ok(now.pullScale > 0.4 && now.pullScale < 0.7, `左の縮尺 ${now.pullScale}`)
    }
  }
  // 止まっているときは描かない
  await screen.quiet(900)
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：60字打つ間、カーソルがいつも右の面にあり、右が動くのは行の数の2倍ほどまで', async ({ open }) => {
  const screen = await open(SPLIT)
  await splitUp(screen)
  await tap(screen, 300, 200)
  const before = await screen.probe()
  for (let i = 1; i <= 60; i++) {
    await screen.commit('かな漢字'[i % 4])
    const now = await landed(screen)
    const { hold, pull, clip } = boxes(now)
    assert.equal(now.head, i)
    assert.ok(within(now.caretX, now.caretY, { ...clip, y: clip.y - 1 }, 2), `${i}字目：右のカーソル (${now.caretX}, ${now.caretY})`)
    assert.ok(within(now.caretX, now.caretY, hold), `${i}字目：右の面の外`)
    assert.ok(within(now.pulledCaretX, now.pulledCaretY, pull), `${i}字目：左のカーソル (${now.pulledCaretX}, ${now.pulledCaretY})`)
  }
  const typed = await screen.probe()
  await screen.press('Control+Home', 'End')
  const columns = (await screen.probe()).head
  const lines = Math.ceil(60 / columns)
  // 行の真ん中から終わりの近くまでは、1字打つたびに1字ずつ動く。始めと終わりの近くでは動かない
  const moved = typed.shifts - before.shifts
  assert.ok(moved > 0 && moved < 60 - lines * 4, `右が ${moved} 回動いた（${lines}行）`)
  assert.deepEqual(screen.errors, [])
}, PHONE)

/** 右の面の、カーソルを置く所。縦は真ん中、横は右の端から約 55%。 */
const place = (now) => {
  const { hold, clip } = boxes(now)
  return { x: hold.x + hold.w * (1 - 0.55), y: clip.y + clip.h / 2 }
}
const SIZE = 18

await check('スマホ・縦書きで書く：2行打つ間、書いている字が右の面の決まった所にあり、行の始めと終わりの近くだけ縦に動く', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(`${'あ'.repeat(120)}\n${Array(8).fill(SAMPLE).join('\n')}\n`)
  await chooseWriting(screen, true)
  await screen.page.mouse.click(200, 400)
  await screen.press('Control+Home', 'End')
  const columns = (await screen.probe()).head
  await keyboard(screen, KEYBOARD)
  await screen.until((now) => now.split === 1)
  await screen.page.mouse.click(300, 200)
  await screen.press('Control+End')
  let ever = false
  const samples = []
  for (let i = 1; i <= columns * 2 + 3; i++) {
    await screen.commit('かな漢字'[i % 4])
    ever ||= (await screen.probe()).gliding
    const now = await landed(screen)
    samples.push({ ...now, i })
  }
  const { x, y } = place(samples[0])
  const lines = [samples.slice(0, columns), samples.slice(columns, columns * 2), samples.slice(columns * 2)]
  for (const now of samples) {
    assert.ok(Math.abs(now.caretX - x) <= SIZE * 2, `${now.i}字目：横が決まった所から離れた ${now.caretX}（${x}）`)
    assert.ok(within(now.pulledCaretX, now.pulledCaretY, boxes(now).pull), `${now.i}字目：左のカーソルがない`)
    assert.equal(now.shift % SIZE, 0, `${now.i}字目：字の大きさの倍数でない ${now.shift}`)
  }
  for (const line of lines.slice(0, 2)) {
    const last = Math.max(...line.map((now) => now.shift))
    assert.ok(last > 0, '行の途中で面が動かない')
    for (const now of line) {
      const gap = now.caretY - y
      if (now.shift === 0) assert.ok(gap <= SIZE, `${now.i}字目：行の始めで、真ん中より下 ${gap}`)
      else if (now.shift === last) assert.ok(gap >= -SIZE, `${now.i}字目：行の終わりで、真ん中より上 ${gap}`)
      else assert.ok(Math.abs(gap) <= SIZE, `${now.i}字目：縦が真ん中から離れた ${gap}`)
    }
    // 面が動くのは1字ずつ
    const shifts = line.map((now) => now.shift)
    assert.ok(shifts.every((shift, at) => at === 0 || shift - shifts[at - 1] <= SIZE), `面が1字より多く動いた ${shifts}`)
  }
  // 次の行に移ると、行の始めが見える
  const next = lines[1][0]
  assert.equal(next.shift, 0, '次の行で、行の始めが見えない')
  assert.ok(next.caretY < y, `次の行の始めが上に来ない ${next.caretY}`)
  assert.ok(ever, '位置が変わったのに、寄せる動きがない')
  // 打ち終えて 0.5 秒後には、描くのが止まっている
  await screen.saved()
  await screen.quiet(1000)
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：右を押しても面は動かず、続けて打っても6字までの後戻りなら動かない。左を押すと右の決まった所に写る', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(Array(12).fill(SAMPLE.repeat(3)).join('\n'))
  await splitUp(screen)
  await screen.press('Control+End')
  // 行の真ん中まで打っておく
  for (let i = 0; i < 12; i++) await screen.commit('あ')
  const typed = await landed(screen)
  const { x, y } = place(typed)
  // 右を押す：見えている字なら、面は動かない
  for (const [dx, dy] of [[0, -36], [0, -72], [0, -108]]) {
    await tap(screen, typed.caretX + dx, typed.caretY + dy)
    const now = await landed(screen)
    assert.equal(now.shift, typed.shift, '右を押したら、行に沿って動いた')
    assert.equal(now.position, typed.position, '右を押したら、行の進む向きに動いた')
    assert.ok(Math.abs(now.caretX - (typed.caretX + dx)) <= SIZE && Math.abs(now.caretY - (typed.caretY + dy)) <= SIZE, `押した所 (${typed.caretX + dx}, ${typed.caretY + dy}) → (${now.caretX}, ${now.caretY})`)
    await tap(screen, typed.caretX, typed.caretY)
    await landed(screen)
  }
  // 真ん中から4字手前を押して打っても、面は動かない（6字までの後戻りは動かさない）
  await tap(screen, typed.caretX, typed.caretY - 72)
  const tapped = await landed(screen)
  await screen.commit('い')
  const after = await landed(screen)
  assert.equal(after.shift, tapped.shift, '4字手前を押して打ったら、面が動いた')
  assert.ok(Math.abs(after.caretX - x) <= SIZE * 2, `打ったあとの横 ${after.caretX}（${x}）`)
  assert.ok(Math.abs(after.caretY - (y - 72 + SIZE)) <= SIZE, `打ったあとの縦 ${after.caretY}（${y - 72 + SIZE}）`)
  // 左を押す：右の決まった所に写る
  await screen.press('Control+End')
  const end = await landed(screen)
  const x0 = end.regionX + end.regionW / 2
  const y0 = end.regionY + end.regionH / 2
  await tap(screen, end.pullX + 20, y0 - 20)
  const left = await landed(screen)
  assert.ok(left.head < end.head, `左を押してもカーソルが動かない ${left.head}`)
  assert.ok(Math.abs(left.caretX - x) <= SIZE * 2, `左を押したあとの横 ${left.caretX}（${x}）`)
  assert.ok(within(left.caretX, left.caretY, boxes(left).hold), '左を押したら、右に写らない')
  assert.ok(x0 > 0)
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：作品の始め・終わり・空の行で、字が欠けず、左右がずれない', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(Array(20).fill(SAMPLE).join('\n'))
  await splitUp(screen)
  await screen.press('Control+Home')
  const first = await landed(screen)
  // 始めの行は、右の端に着く
  assert.ok(first.holdX + first.holdW - first.caretX < SIZE * 3, `始めの行が右の端にない ${first.caretX}`)
  assert.ok(first.shift === 0)
  await screen.press('Control+End', 'Enter')
  const empty = await landed(screen)
  const { x } = place(empty)
  assert.ok(Math.abs(empty.caretX - x) <= SIZE * 2, `空の行 ${empty.caretX}（${x}）`)
  assert.equal(empty.shift, 0)
  assert.ok(empty.notdef === 0 && empty.glyphs > 0)
  // 左右のカーソルが、同じ字を指す
  const alongLeft = (empty.pulledCaretY - empty.pullY - 8) / empty.pullScale
  const alongRight = empty.caretY - empty.holdY - 8 + empty.shift
  assert.ok(Math.abs(alongLeft - alongRight) < 6, `左右が違う字：${alongLeft} ${alongRight}`)
  // 矢印キーで動かしても、決まった所に置く
  await screen.press('ArrowUp', 'ArrowUp', 'ArrowUp')
  const up = await landed(screen)
  assert.ok(Math.abs(up.caretX - x) <= SIZE * 2, `矢印のあとの横 ${up.caretX}（${x}）`)
  assert.ok(within(up.pulledCaretX, up.pulledCaretY, boxes(up).pull))
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：変換中の文字が右の面にあり、候補を選び直しても行ったり来たりしない', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(Array(8).fill(SAMPLE.repeat(2)).join('\n'))
  await splitUp(screen)
  await screen.press('Control+End')
  const seen = []
  for (const text of ['へ', 'へん', 'へんかん', 'へんか', 'へんかんこうほ', 'へんかん']) {
    await screen.compose(text)
    const now = await landed(screen)
    assert.equal(now.marked, 1)
    assert.ok(within(now.markedX, now.markedY, boxes(now).hold), `${text}：変換の位置が右にない (${now.markedX}, ${now.markedY})`)
    assert.ok(within(now.lineX, now.lineY, boxes(now).hold), `${text}：変換中の線が右にない`)
    seen.push(now.shift)
  }
  // 字の数に合わせて1字ずつ動く：増えたり減ったりしたぶんだけ
  const lengths = [1, 2, 4, 3, 7, 4]
  for (let i = 1; i < seen.length; i++) {
    assert.ok(Math.abs(seen[i] - seen[i - 1]) <= SIZE * Math.abs(lengths[i] - lengths[i - 1]), `面が行ったり来たりした ${seen}`)
  }
  assert.deepEqual(screen.errors, [])
}, PHONE)

/** かな1つぶんの、ローマ字の打ち方。変換中の文字は、ここまでの文を足したものを渡す。 */
const ROMAJI = { し: ['s', 'sh'], きょ: ['k', 'ky'], っと: ['t', 'tt'], わ: ['w'], た: ['t'], こ: ['k'], ん: ['n'] }
/**
 * 変換を確定せずに、かなを1つずつ打つ。s → sh → し と、かなになる前のローマ字も、1つずつ渡す。
 * 打つたびの状態を返す。`moved` は、直前の状態から面（行に沿う位置と行の送り）が動いたか。
 */
const typeKana = async (screen, kana, phrase = '') => {
  const steps = []
  let before = await landed(screen)
  for (const [index, one] of kana.entries()) {
    for (const text of [...ROMAJI[one], one]) {
      const marked = phrase + (text === one ? one : text)
      await screen.compose(marked)
      const now = await landed(screen)
      const moved = now.shift !== before.shift || now.position !== before.position
      steps.push({ ...now, text, kana: one, index, moved, back: now.position < before.position || (now.shift < before.shift && now.position <= before.position) })
      before = now
    }
    phrase += one
  }
  return { steps, phrase }
}
/** 行の字数を測り、空の行に戻る。 */
const measure = async (screen) => {
  await screen.paste(`${'あ'.repeat(120)}\n`)
  await screen.press('Control+Home', 'End')
  const columns = (await screen.probe()).head
  await screen.press('Control+End')
  return columns
}
const assertQuiet = (steps, name) => {
  for (const step of steps) assert.ok(!step.back, `${name}：${step.text} で面が後ろへ戻った（shift ${step.shift}、位置 ${step.position}）`)
  // かな1つにつき、動くのは多くて1回
  for (const [index, group] of Object.entries(Object.groupBy(steps, (step) => step.index))) {
    const moves = group.filter((step) => step.moved).length
    assert.ok(moves <= 1, `${name}：${index}つ目の ${group[0].kana} を打つ間に ${moves} 回動いた ${group.map((step) => `${step.text}:${step.shift}/${step.position}`)}`)
  }
}
const LONG = ['し', 'きょ', 'っと', 'わ', 'た', 'し', 'こ', 'ん', 'し', 'きょ', 'っと', 'わ', 'た', 'し']

await check('スマホ・縦書きで書く：ローマ字を打つ間、面が後ろへ戻らず、かな1つにつき動くのは多くて1回', async ({ open }) => {
  const screen = await open(SPLIT)
  await splitUp(screen)
  await screen.press('Control+End')
  const columns = await measure(screen)
  await tap(screen, 300, 200)
  await screen.press('Control+End')
  // 1行半を打つ
  const kana = Array.from({ length: Math.ceil(columns * 1.5) }, (_, at) => LONG[at % LONG.length])
  const { steps } = await typeKana(screen, kana)
  assertQuiet(steps, '1行半')
  const first = steps[0]
  const last = steps.at(-1)
  assert.ok(last.position > first.position, '次の行へ進まない')
  assert.ok(steps.some((step) => step.shift > 0), '行の途中で面が動かない')
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：行の終わりの近くでローマ字だけが次の行へ出ても、行を行き来しない', async ({ open }) => {
  const screen = await open(SPLIT)
  await splitUp(screen)
  await screen.press('Control+End')
  const columns = await measure(screen)
  await tap(screen, 300, 200)
  await screen.press('Control+End')
  // 行に1字だけ入る所。「sh」は入らず次の行へ出て、「し」になると戻る
  await screen.commit('あ'.repeat(columns - 1))
  const { steps } = await typeKana(screen, ['し', 'きょ', 'っと', 'わ'])
  assertQuiet(steps, '行の終わり')
  // ローマ字だけが次の行へ出ている間も、行の送りは動かない
  const shy = steps.find((step) => step.text === 'sh')
  assert.equal(shy.position, steps[0].position, 'ローマ字が次の行へ出たら、行を送った')
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：「わたし」→「私」と変換しても、面は動かない。英語を4字以上打つと追いかける', async ({ open }) => {
  const screen = await open(SPLIT)
  await splitUp(screen)
  await screen.press('Control+End')
  const columns = await measure(screen)
  await tap(screen, 300, 200)
  await screen.press('Control+End')
  await screen.commit('あ'.repeat(Math.floor(columns / 2) - 2))
  await screen.compose('わたし')
  const before = await landed(screen)
  assert.ok(before.shift > 0, '行の途中で面が動かない')
  await screen.compose('私')
  const after = await landed(screen)
  assert.equal(after.shift, before.shift, '変換で面が動いた')
  assert.equal(after.position, before.position)
  // 英語：3字までは除くが、4字からはカーソルに合わせる
  await screen.compose('')
  const { x, y } = place(after)
  let word = ''
  for (const letter of 'typing code') {
    word += letter
    await screen.compose(word)
    const now = await landed(screen)
    if ([...word].length >= 4 && letter !== ' ') {
      assert.ok(within(now.caretX, now.caretY, boxes(now).hold), `${word}：カーソルが右にない (${now.caretX}, ${now.caretY})`)
      assert.ok(Math.abs(now.caretY - y) <= SIZE * 7, `${word}：カーソルが追い付かない ${now.caretY}（${y}）`)
    }
  }
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：「動きを減らす」設定では、動きを付けずにすぐ着く', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(`${Array(4).fill(SAMPLE).join('\n')}\n`)
  await splitUp(screen)
  await screen.press('Control+End')
  for (let i = 0; i < 70; i++) {
    await screen.commit('あ')
    const now = await screen.probe()
    assert.ok(!now.gliding, `${i + 1}字目：寄せている`)
  }
  assert.deepEqual(screen.errors, [])
}, { ...PHONE, reducedMotion: 'reduce' })

await check('スマホ・縦書きで書く：左を押すとその字にカーソルが来て右が写し、右を押した位置も合う。キーボードは開いたまま', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(Array(12).fill(SAMPLE).join('\n'))
  await splitUp(screen)
  await screen.press('Control+Home')
  // 右：押した字にカーソルが来る
  for (const [x, y] of [[360, 100], [330, 200], [296, 300]]) {
    await tap(screen, x, y)
    const now = await screen.probe()
    assert.ok(Math.abs(now.caretX - x) <= 18 && Math.abs(now.caretY - y) <= 18, `右 (${x}, ${y}) → (${now.caretX}, ${now.caretY})`)
    assert.ok(await asksKeyboard(screen), '右を押してもキーボードを頼まない')
  }
  // 左：青い所の中を押すと、右は動かず、同じ字にカーソルが来る
  await screen.press('Control+Home')
  const shown = await screen.probe()
  const x = shown.regionX + shown.regionW / 2
  const y = shown.regionY + shown.regionH / 2
  await tap(screen, x, y)
  const left = await screen.probe()
  assert.ok(left.head > 0 && left.start === left.end, `カーソルが動かない ${left.head}`)
  assert.ok(Math.abs(left.pulledCaretX - x) <= 9 && Math.abs(left.pulledCaretY - y) <= 9, `左 (${x}, ${y}) → (${left.pulledCaretX}, ${left.pulledCaretY})`)
  assert.ok(within(left.caretX, left.caretY, boxes(left).hold), `右に写らない (${left.caretX}, ${left.caretY})`)
  // 左右のカーソルが、同じ字を指す（行に沿う位置が、縮尺の分だけ違う）
  const alongLeft = (left.pulledCaretY - left.pullY - 8) / left.pullScale
  const alongRight = left.caretY - left.holdY - 8 + left.shift
  assert.ok(Math.abs(alongLeft - alongRight) < 4, `左右が違う字：${alongLeft} ${alongRight}`)
  assert.ok(await asksKeyboard(screen), '左を押したらキーボードを頼まなくなった')
  assert.equal(left.split, 1)
  // 青い所の外（右の面に写っていない所）を押すと、右がそこへ動いて写す
  await screen.press('Control+Home')
  await tap(screen, 40, 150)
  const far = await screen.probe()
  assert.ok(far.head > left.head, `遠くの字に動かない ${far.head}`)
  assert.ok(within(far.caretX, far.caretY, boxes(far).hold), `右に写らない (${far.caretX}, ${far.caretY})`)
  assert.equal(far.split, 1)
  // 左を長押ししても、何もしない
  const touch = touching(screen)
  await touch('touchStart', [40, 300])
  await wait(800) // 残す：長押しと見なされる長さ。左を長押ししても何も起きないこと自体が試験の対象
  await touch('touchEnd')
  const held = await screen.probe()
  assert.equal(held.start, held.end, '左の長押しで選んだ')
  assert.equal(held.head, far.head)
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：右は行を送り縦にも動かし、左は縮めた分だけ送る。指を置いた側の動きになる', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(Array(60).fill(SAMPLE).join('\n'))
  await splitUp(screen)
  await screen.press('Control+Home')
  const start = await screen.probe()
  const k = start.pullScale
  // 中ほどまで送っておく
  for (let i = 0; i < 3; i++) await drag(screen, [300, 250], [90, 0])
  const moved = async (from, by) => {
    const before = (await screen.probe()).position
    await drag(screen, from, by)
    return (await screen.probe()).position - before
  }
  // 右：指と同じだけ動く（指を右へ動かすと、後ろの行が来る）
  assert.ok(Math.abs((await moved([300, 250], [36, 0])) - 36) < 3, '右の送り')
  assert.ok(Math.abs((await moved([300, 250], [-36, 0])) + 36) < 3, '右の戻し')
  // 左：縮尺の逆数だけ、多く送る
  const left = await moved([60, 250], [30, 0])
  assert.ok(Math.abs(left - 30 / k) < 4, `左の送り ${left}（期待 ${30 / k}）`)
  assert.ok(Math.abs((await moved([60, 250], [-30, 0])) + 30 / k) < 4, '左の戻し')
  // 左から始めて右の面へ動かしても左の動きのまま。右から始めて左へ動かしても右の動き
  const crossed = await moved([120, 250], [80, 0])
  assert.ok(Math.abs(crossed - 80 / k) < 5, `左から右へ ${crossed}`)
  const back = await moved([360, 250], [-90, 0])
  assert.ok(Math.abs(back + 90) < 4, `右から左へ ${back}`)
  // 右は縦にも動き、字の大きさずつ。送ったあと、次にカーソルが動くまでそのまま
  await screen.press('Control+Home')
  await drag(screen, [300, 300], [0, -58])
  const slid = await screen.probe()
  assert.equal(slid.shift, 54, `縦の送り ${slid.shift}`)
  assert.equal(slid.head, 0)
  await drag(screen, [300, 300], [0, 40])
  assert.equal((await screen.probe()).shift, 18)
  await screen.commit('あ')
  assert.equal((await screen.probe()).shift, 0, '打ったのにカーソルの所へ戻らない')
  // 勢いのあるなぞりも、右の面でも左の面でも、勢いが付いて送られる
  for (const x of [300, 60]) {
    const before = (await screen.probe()).position
    await flick(screen, [x, 250], [120, 0])
    await screen.until((now) => now.position - before > (x > 200 ? 120 : 120 / k) + 20)
  }
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：変換中の線と選択の帯が左右に出て、道具が画面に収まる', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(Array(6).fill(SAMPLE).join('\n'))
  await splitUp(screen)
  await screen.press('Control+Home')
  await tap(screen, 330, 200)
  await screen.compose('へんかん')
  const composing = await screen.probe()
  const { hold, pull } = boxes(composing)
  assert.equal(composing.marked, 1)
  assert.ok(within(composing.lineX, composing.lineY, hold), `右の線 (${composing.lineX}, ${composing.lineY})`)
  assert.ok(within(composing.pulledLineX, composing.pulledLineY, pull), `左の線 (${composing.pulledLineX}, ${composing.pulledLineY})`)
  // 候補を出す位置は右の面
  assert.ok(within(composing.markedX, composing.markedY, hold), `候補の位置 (${composing.markedX}, ${composing.markedY})`)
  await screen.commit('変換')
  await screen.press('Shift+ArrowDown', 'Shift+ArrowDown', 'Shift+ArrowDown')
  const chosen = await screen.probe()
  assert.notEqual(chosen.start, chosen.end)
  assert.ok(within(chosen.bandX, chosen.bandY, hold), `右の帯 (${chosen.bandX}, ${chosen.bandY})`)
  assert.ok(within(chosen.pulledBandX, chosen.pulledBandY, pull), `左の帯 (${chosen.pulledBandX}, ${chosen.pulledBandY})`)
  assert.equal(chosen.caretX, undefined, '選んでいるのにカーソルが出ている')
  // 道具は、右の面の幅に縛られず、画面の全体に収まる
  assert.ok(chosen.toolsX >= 0 && chosen.toolsX <= 390 - 60, `道具の左 ${chosen.toolsX}`)
  assert.ok(chosen.toolsY >= 48 && chosen.toolsY <= 48 + 372 - 60, `道具の上 ${chosen.toolsY}`)
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：作品の始めは始めの行が左の右端に着き、行を送ると青い所が左で動く', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(Array(40).fill(SAMPLE).join('\n'))
  await splitUp(screen)
  await screen.press('Control+Home')
  const first = await screen.probe()
  // 始めの行の右端（カーソル）は、左の面の右端に着いている
  const near = first.pullX + first.pullW - first.pulledCaretX
  assert.ok(near > 0 && near < 24, `始めの行が右端にない：${near}`)
  assert.ok(first.regionX + first.regionW <= first.pullX + first.pullW + 1)
  // 青い所の右端は、左の面の右端に近い。右の面の字が、青い所の外に出ない
  assert.ok(first.regionW > 40 && first.regionH > 100, `青い所 ${first.regionW}×${first.regionH}`)
  await screen.press('Control+End')
  const last = await screen.probe()
  assert.ok(within(last.caretX, last.caretY, boxes(last).hold), `終わりのカーソルが右にない (${last.caretX}, ${last.caretY})`)
  assert.ok(within(last.pulledCaretX, last.pulledCaretY, boxes(last).pull), `終わりのカーソルが左にない`)
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：横長の間は横書きで書き、縦長に戻すと縦書きに戻る', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(SAMPLE)
  await chooseWriting(screen, true)
  assert.equal((await screen.probe()).vertical, true)
  await screen.page.setViewportSize({ width: 780, height: 360 })
  const flat = await screen.until((now) => !now.vertical)
  assert.equal(await stored(screen), 'vertical', '横長で、残す書き方まで変わった')
  await keyboard(screen, 190)
  await screen.page.mouse.click(300, 100)
  await screen.commit('字')
  const typed = await screen.probe()
  assert.equal(typed.split, 0, '横書きなのに分けた')
  assert.ok(typed.caretX > 0 && typed.caretX < 780 && typed.caretY > 48 && typed.caretY < 170, `(${typed.caretX}, ${typed.caretY})`)
  await keyboard(screen, 0)
  await screen.page.setViewportSize({ width: 390, height: 720 })
  const upright = await screen.until((now) => now.vertical)
  assert.equal(await stored(screen), 'vertical')
  await keyboard(screen, KEYBOARD)
  assert.equal((await screen.until((now) => now.split === 1)).vertical, true)
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：別のタブが書いている間は分けず、読むだけ', async ({ open }) => {
  const first = await open(SPLIT)
  await first.paste(SAMPLE)
  await first.saved()
  const second = await open(SPLIT)
  await second.until((now) => now.mode === 'ReadOnly')
  await chooseWriting(second, true)
  await keyboard(second, KEYBOARD)
  assert.equal((await second.probe()).split, 0)
  assert.deepEqual([...first.errors, ...second.errors], [])
}, PHONE)


// --- iPhone で、画面の全体が下へずれたままになる（#130） ---

const ALL_SEEN = 720
/**
 * 変換を受ける入力欄の中で、カーソルのある字の位置と、入力欄の箱。
 * 入力欄の中が動いている（`scroll`）ぶんも、同じ大きさの箱に写して含める。
 */
const imeCaret = (page) =>
  page.evaluate(() => {
    const field = document.querySelector('textarea')
    const style = getComputedStyle(field)
    const copy = document.createElement('div')
    const names = ['left', 'top', 'width', 'height', 'writingMode', 'whiteSpace', 'fontFamily', 'fontSize']
    const more = ['fontWeight', 'lineHeight', 'letterSpacing', 'fontKerning', 'fontVariantLigatures']
    for (const name of [...names, ...more, 'textSpacingTrim', 'textAutospace']) copy.style[name] = style[name]
    copy.style.position = 'fixed'
    copy.style.overflow = 'hidden'
    copy.textContent = field.value
    document.body.append(copy)
    copy.scrollLeft = field.scrollLeft
    copy.scrollTop = field.scrollTop
    const at = Math.min(field.selectionEnd, field.value.length - 1)
    let rect = null
    if (at >= 0) {
      const range = document.createRange()
      range.setStart(copy.firstChild, at)
      range.setEnd(copy.firstChild, at + 1)
      const { x, y, width, height } = range.getBoundingClientRect()
      rect = { x: x + width / 2, y: y + height / 2 }
    }
    copy.remove()
    const { left, top, right, bottom } = field.getBoundingClientRect()
    return { rect, box: { left, top, right, bottom }, wide: innerWidth, tall: innerHeight }
  })
/** 入力欄のカーソルが、キーボードに隠れていない所と、入力欄の箱の中にある。箱も、見えている所からはみ出さない。 */
const caretSeen = async (screen, hidden, place) => {
  const { rect: found, box, wide, tall } = await imeCaret(screen.page)
  const seen = tall - hidden
  // 題名が空のときは、入力欄の始めがカーソル
  const rect = found ?? { x: box.left, y: box.top }
  const text = JSON.stringify({ rect, box })
  assert.ok(rect.x >= 0 && rect.x <= wide && rect.y >= 0 && rect.y <= seen, `${place}：カーソルが見えている所の外 ${text}`)
  assert.ok(rect.x >= box.left - 1 && rect.x <= box.right + 1, `${place}：カーソルが箱の外 ${text}`)
  assert.ok(rect.y >= box.top - 1 && rect.y <= box.bottom + 1, `${place}：カーソルが箱の外 ${text}`)
  assert.ok(box.left >= -1 && box.top >= -1 && box.right <= wide + 1 && box.bottom <= seen + 1, `${place}：箱がはみ出す ${text}`)
}
const scrolled = (screen) => screen.page.evaluate(() => window.scrolled)

await check('スマホ・縦書きで書く：知らせのときだけ offsetTop が 190 に見え、戻った知らせが来なくても、1秒以内に帯が上に戻る', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(Array(4).fill(SAMPLE).join('\n'))
  const before = await splitUp(screen)
  assert.deepEqual([before.roomTop, before.split], [0, 1])
  for (const round of [1, 2, 3]) {
    // 250ミリ秒の間だけ 190 に見える。知らせは最初の1回だけで、元に戻ったときは来ない
    await screen.page.evaluate(() => window.glitch(190, 250))
    const back = await screen.until((now) => now.roomTop === 0 && now.split === 1, 1000 * slack)
    assert.equal(back.roomHeight, ALL_SEEN - KEYBOARD, `${round}回目：高さ`)
  }
  // 落ち着いたら、描かない
  await screen.quiet(1500)
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ・縦書きで書く：キーボードを閉じてフォーカスが外れたのに、offsetTop 190・height が小さいまま残っても、1秒以内に全面に戻る', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(Array(4).fill(SAMPLE).join('\n'))
  await splitUp(screen)
  // iOS 26 では、閉じても値が戻らないことがある。値はそのままで、入力欄のフォーカスだけ外れる
  await keyboard(screen, KEYBOARD, 190)
  await screen.page.evaluate(() => document.activeElement.blur())
  const closed = await screen.until((now) => now.split === 0 && now.roomTop === undefined, 1000 * slack)
  assert.equal(closed.vertical, true)
  assert.ok(closed.barX > 0 || closed.barY > 0, '全面の画面に戻っていない')
  // もう1度出して、書ける
  await screen.page.evaluate(() => window.keyboard(300, 0))
  await screen.page.mouse.click(300, 200)
  assert.equal((await screen.until((now) => now.split === 1)).roomTop, 0)
  await screen.quiet(1500)
  assert.deepEqual(screen.errors, [])
}, PHONE)

await check('スマホ：キーボードが出ているのに offsetTop が残るときは、scrollTo を1度だけ頼む。指で触っている間は頼まない', async ({ open }) => {
  const screen = await open(`${SPLIT}; (${trackTimers})()`)
  await screen.paste(Array(4).fill(SAMPLE).join('\n'))
  await splitUp(screen)
  // scrollTo で戻る端末：頼んで、戻る
  await screen.page.evaluate(() => {
    window.heals = true
    window.keyboard(300, 190)
  })
  await screen.until((now) => now.roomTop === 0, 1000 * slack)
  assert.equal(await scrolled(screen), 1)
  // 戻らない端末：頼むのは1度だけ。指を置いている間は頼まない
  await screen.page.evaluate(() => {
    window.heals = false
    window.keyboard(300, 0)
  })
  await screen.quiet(300)
  const touch = touching(screen)
  await touch('touchStart', [300, 300])
  await screen.page.evaluate(() => window.keyboard(300, 190))
  // 画面の大きさの知らせに続く読み直しが、すべて済むまで待つ（指を置いたまま）。決まった時間でなく、続きが無くなるまで
  await screen.idle('指を置いている間の読み直しが終わらない')
  assert.equal(await scrolled(screen), 1, '指で触っている間に頼んだ')
  await touch('touchEnd')
  // 離すと、あと1度だけ頼む
  await eventually(() => scrolled(screen), (count) => count >= 2, '離しても頼まない')
  assert.equal(await scrolled(screen), 2, '離しても頼まない')
  await screen.idle('離したあとの読み直しが終わらない')
  assert.equal(await scrolled(screen), 2, '何度も頼んでいる')
  // 指を離すたびに、あと1度ずつ頼める。触っていない間は増えない
  for (const total of [3, 4]) {
    await touch('touchStart', [300, 300])
    await touch('touchEnd')
    await eventually(() => scrolled(screen), (count) => count >= total, `${total - 2}回目に離しても頼まない`)
    assert.equal(await scrolled(screen), total, `${total - 2}回目に離しても頼まない`)
  }
  await screen.idle('触っていない間の読み直しが終わらない')
  assert.equal(await scrolled(screen), 4, '触っていないのに頼んでいる')
  assert.deepEqual(screen.errors, [])
}, PHONE)

for (const [name, init, side] of [['縦書き', SPLIT, true], ['横書き', SPLIT, false]]) {
  await check(`スマホ・${name}で書く：上端と下端を交互に押して送るのを繰り返しても、入力欄のカーソルがいつも見えている所にある`, async ({ open }) => {
    const screen = await open(init)
    await screen.paste(Array(12).fill(SAMPLE).join('\n'))
    if (side) await splitUp(screen)
    else {
      await keyboard(screen, KEYBOARD)
      await screen.page.mouse.click(200, 200)
    }
    await caretSeen(screen, KEYBOARD, '始め')
    for (let i = 0; i < 6; i++) {
      await tap(screen, 300, 70)
      await caretSeen(screen, KEYBOARD, `${i + 1}回目・上を押した`)
      await tap(screen, 300, 400)
      await caretSeen(screen, KEYBOARD, `${i + 1}回目・下を押した`)
      await flick(screen, [side ? 330 : 200, 300], side ? [-100, 0] : [0, -120])
      await screen.quiet(300)
      await caretSeen(screen, KEYBOARD, `${i + 1}回目・送った`)
      for (const text of ['あ', 'い']) {
        await screen.commit(text)
        await caretSeen(screen, KEYBOARD, `${i + 1}回目・打った`)
      }
    }
    await screen.press('Control+End')
    await caretSeen(screen, KEYBOARD, '終わり')
    assert.deepEqual(screen.errors, [])
  }, PHONE)
}

await check('スマホ・横書きで書く：題名とルビの入力欄でも、カーソルがいつも見えている所にある', async ({ open }) => {
  const screen = await open(SPLIT)
  await screen.paste(SAMPLE)
  await screen.press('Control+Home')
  await keyboard(screen, KEYBOARD)
  await screen.openWorkTitle(true)
  assert.equal((await screen.probe()).workRename, true, '題名の窓が開かない')
  await caretSeen(screen, KEYBOARD, '題名')
  for (const text of ['灯', '台', '守']) {
    await screen.commit(text)
    await caretSeen(screen, KEYBOARD, `題名・${text}`)
  }
  await screen.press('Enter')
  await screen.until((now) => !now.workRename)
  await screen.closeSide(true)
  await screen.page.mouse.click(200, 200)
  await screen.press('Control+Home', 'Shift+ArrowRight', 'Shift+ArrowRight')
  await tool(screen, 0)
  await screen.compose('わがはい')
  await caretSeen(screen, KEYBOARD, 'ルビ・変換中')
  await screen.commit('わがはい')
  await caretSeen(screen, KEYBOARD, 'ルビ')
  assert.deepEqual(screen.errors, [])
}, PHONE)

// --- iPhone で、押せば必ずキーボードが出て、画面が下へずれない（#144） ---

const IPHONE = {
  ...PHONE,
  userAgent:
    'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1',
}
/** iPad は画面が大きいので `TABLET` を土台にする。幅は縦・横どちらでも 600 を超え、書き方は端末の向きに決められない。 */
const IPAD = {
  ...TABLET,
  userAgent:
    'Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1',
}
const ANDROID = {
  ...PHONE,
  userAgent:
    'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36',
}
/** 指の出入りと、入力欄の `inputmode`・`focus`・`blur` が起きた順を、`window.trail` に残す。 */
const TRAIL = `(${() => {
  window.trail = []
  const log = (what) => window.trail.push(what)
  for (const name of ['pointerdown', 'pointerup', 'pointercancel']) addEventListener(name, () => log(name), true)
  const set = Element.prototype.setAttribute
  Element.prototype.setAttribute = function (name, value) {
    if (this.tagName === 'TEXTAREA' && name === 'inputmode') log(`inputmode=${value}`)
    return set.call(this, name, value)
  }
  for (const name of ['focus', 'blur']) {
    const original = HTMLElement.prototype[name]
    HTMLElement.prototype[name] = function (...args) {
      if (this.tagName === 'TEXTAREA') log(name)
      return original.apply(this, args)
    }
  }
}})()`
const trailed = async (screen, act) => {
  await screen.page.evaluate(() => (window.trail.length = 0))
  await act()
  await screen.settle()
  return screen.page.evaluate(() => window.trail.join(' '))
}
const focusedField = (screen) => screen.page.evaluate(() => document.activeElement.tagName === 'TEXTAREA')

await check('iPhone：キーボードが閉じてフォーカスが残っていても、押すと、置いた時に blur、離した処理の中で inputmode=text → focus の順に起きる。なぞったときはキーボードを頼まない', async ({ open }) => {
  const screen = await open(TRAIL)
  await screen.paste(SAMPLE)
  await screen.press('Control+Home')
  const { caretX, caretY } = await screen.probe()
  assert.ok(await focusedField(screen), '始めにフォーカスが無い')
  const press = [caretX, caretY + 60]
  // 押すたびに、閉じてフォーカスが残った状態から始める（Chrome の iOS が、閉じてもフォーカスを外さないのと同じ）。
  // 試験のキーは外付けのキーボードと区別できず、準備の `press` が「外付けのキーで打っている」と見なされるので、一度外して見なしを戻してから付ける（#151）
  const from = () =>
    screen.page.evaluate(() => {
      const field = document.querySelector('textarea')
      field.blur()
      field.focus()
    })
  const tapped = 'pointerdown inputmode=none blur pointerup inputmode=text focus'
  for (let i = 1; i <= 3; i++) {
    await from()
    assert.equal(await trailed(screen, () => tap(screen, ...press)), tapped, `${i}回目`)
    assert.ok(await asksKeyboard(screen), `${i}回目：出ない`)
  }
  // なぞる：置いた時に外れ、離しても頼まない。フォーカスは外れたまま。勢いが残ると、次に押したのが「勢いを止める」ことになるので、勢いを付けずになぞる
  await from()
  const panned = await trailed(screen, () => drag(screen, [200, 500], [0, -120]))
  assert.equal(panned.replace(/ pointermove/g, ''), 'pointerdown inputmode=none blur pointerup', 'なぞった')
  assert.equal(await focusedField(screen), false)
  // そのあとの、フォーカスが外れた状態から押しても、キーボードを頼み、書ける。なぞって動いたので、カーソルの位置を取り直す
  await screen.press('Control+Home')
  assert.equal(await trailed(screen, () => tap(screen, ...press)), 'pointerdown inputmode=none pointerup inputmode=text focus', '外れたまま押した')
  assert.ok(await asksKeyboard(screen))
  await screen.commit('あ')
  assert.ok((await screen.text()).includes('あ'), '打てない')
  // 長押し：置いた時に外れ、単語を選ぶ
  await from()
  const long = await trailed(screen, async () => {
    const touch = touching(screen)
    await touch('touchStart', press)
    // 長押しで単語が選ばれるのを待ってから離す
    await screen.until((now) => now.end > now.start)
    await touch('touchEnd')
  })
  assert.ok(long.startsWith('pointerdown inputmode=none blur'), long)
  // 途中で取り消す
  await from()
  const cancelled = await trailed(screen, async () => {
    const touch = touching(screen)
    await touch('touchStart', press)
    await touch('touchCancel')
  })
  assert.equal(cancelled, 'pointerdown inputmode=none blur pointercancel', '取り消した')
  assert.deepEqual(screen.errors, [])
}, IPHONE)

await check('iPhone：キーボードが出ている間は、押しても blur しない', async ({ open }) => {
  const screen = await open(`${TRAIL};${SPLIT}`)
  await screen.paste(SAMPLE)
  await screen.press('Control+Home')
  const { caretX, caretY } = await screen.probe()
  await tap(screen, caretX, caretY + 60)
  await keyboard(screen, KEYBOARD)
  const again = await trailed(screen, () => tap(screen, caretX, caretY + 60))
  assert.ok(!again.includes('blur'), again)
  assert.ok(await asksKeyboard(screen))
  assert.deepEqual(screen.errors, [])
}, IPHONE)

// --- iPad で、外付けのキーボードで打っているとき（#151） ---
// 試験のブラウザには画面のキーボードが無いので、`press` のキーは、外付けのキーボードのキーと同じ条件で届く。

for (const vertical of [true, false]) {
  const writing = vertical ? '縦書き' : '横書き'
  await check(`iPad・${writing}：外付けのキーで打ったあとは、なぞっても長押ししても取り消しても入力欄から外れず、続けて打てる`, async ({ open }) => {
    const screen = await open(`${TRAIL}; localStorage.setItem('fuminel-direction', '${writing === '縦書き' ? 'vertical' : 'horizontal'}')`)
    await screen.paste(SAMPLE)
    await screen.press('Control+Home')
    await screen.press('a')
    assert.ok(await focusedField(screen), '始めにフォーカスが無い')
    // 外付けのキーで打ったら、フォーカスを外さずに続けて打てる。入る字で、打てたことを見る
    const typed = async (key, what) => {
      await screen.press(key)
      await screen.until(async () => true)
      assert.ok((await screen.text()).includes(key), `${what}のあと、${key} が入らない`)
      assert.ok(await focusedField(screen), `${what}のあと、フォーカスが無い`)
    }
    // なぞる：置いた時に外れない。送る向きは書き方で決まる
    const panned = await trailed(screen, () => (vertical ? drag(screen, [600, 500], [-120, 0]) : drag(screen, [200, 500], [0, -120])))
    assert.equal(panned.replace(/ pointermove/g, ''), 'pointerdown pointerup', 'なぞった')
    await typed('b', 'なぞった')
    // 長押し：単語を選ぶ。外れない
    await screen.press('Control+Home')
    const { caretX, caretY } = await screen.probe()
    const long = await trailed(screen, async () => {
      const touch = touching(screen)
      await touch('touchStart', [caretX, caretY + 60])
      // 長押しで単語が選ばれるのを待ってから離す
      await screen.until((now) => now.end > now.start)
      await touch('touchEnd')
    })
    assert.ok(long.startsWith('pointerdown') && !long.includes('blur') && !long.includes('inputmode=none'), `長押し：${long}`)
    await typed('c', '長押し')
    // 途中で取り消す
    const cancelled = await trailed(screen, async () => {
      const touch = touching(screen)
      await touch('touchStart', [caretX, caretY + 60])
      await touch('touchCancel')
    })
    assert.equal(cancelled, 'pointerdown pointercancel', '取り消した')
    await typed('d', '取り消し')
    assert.deepEqual(screen.errors, [])
  }, IPAD)
}

await check('iPad：画面のキーボードで打ったときは、閉じたあと押すと今までどおり blur して focus し直す', async ({ open }) => {
  const screen = await open(`${TRAIL};${SPLIT}`)
  await screen.paste(SAMPLE)
  await screen.press('Control+Home')
  const { caretX, caretY } = await screen.probe()
  const press = [caretX, caretY + 60]
  await tap(screen, ...press)
  // 準備のキーを外付けと見なしていないように、いちど外してから付ける。そのあと、キーボードが出ている間に打つ
  await screen.page.evaluate(() => {
    const field = document.querySelector('textarea')
    field.blur()
    field.focus()
  })
  await keyboard(screen, KEYBOARD)
  await screen.press('a')
  await keyboard(screen, 0)
  assert.equal(await trailed(screen, () => tap(screen, ...press)), 'pointerdown inputmode=none blur pointerup inputmode=text focus')
  assert.ok(await asksKeyboard(screen))
  assert.deepEqual(screen.errors, [])
}, IPAD)

await check('iPad：外付けのキーで打ったあと入力欄から外れたら（「完了」）、見なしをやめて、今までどおり押すと blur する', async ({ open }) => {
  const screen = await open(TRAIL)
  await screen.paste(SAMPLE)
  await screen.press('Control+Home')
  await screen.press('a')
  await screen.page.evaluate(() => {
    const field = document.querySelector('textarea')
    field.blur()
    field.focus()
  })
  const panned = await trailed(screen, () => drag(screen, [200, 500], [0, -120]))
  assert.equal(panned.replace(/ pointermove/g, ''), 'pointerdown inputmode=none blur pointerup')
  assert.deepEqual(screen.errors, [])
}, IPAD)

await check('Android：押すと、今までどおり、離した処理の中で blur → focus。置いた時には blur しない', async ({ open }) => {
  const screen = await open(TRAIL)
  await screen.paste(SAMPLE)
  await screen.press('Control+Home')
  const { caretX, caretY } = await screen.probe()
  for (let i = 1; i <= 2; i++) {
    await screen.page.evaluate(() => document.querySelector('textarea').focus())
    assert.equal(
      await trailed(screen, () => tap(screen, caretX, caretY + 60)),
      'pointerdown inputmode=none pointerup inputmode=text blur focus',
      `${i}回目`,
    )
  }
  const panned = await trailed(screen, () => drag(screen, [200, 500], [0, -120]))
  assert.ok(!panned.includes('blur') && !panned.includes('focus'), panned)
  assert.deepEqual(screen.errors, [])
}, ANDROID)

/** 入力欄の style と送りへの書き込みを、`window.writes` に残す。 */
const WRITES = `(${() => {
  window.writes = []
  const set = CSSStyleDeclaration.prototype.setProperty
  CSSStyleDeclaration.prototype.setProperty = function (name, value, priority) {
    if (this === document.querySelector('textarea')?.style) window.writes.push(`${name}:${value}`)
    return set.call(this, name, value, priority)
  }
  for (const name of ['scrollLeft', 'scrollTop']) {
    const original = Object.getOwnPropertyDescriptor(Element.prototype, name)
    Object.defineProperty(Element.prototype, name, {
      ...original,
      set(value) {
        if (this.tagName === 'TEXTAREA') window.writes.push(`${name}=${value}`)
        original.set.call(this, value)
      },
    })
  }
}})()`

for (const [name, side] of [['縦書き', true], ['横書き', false]]) {
  await check(`スマホ・${name}で書く：下の方を押して面を寄せる間、入力欄を書き直さない。書くのは、選択が変わった1回ぶんだけで、カーソルはいつも箱の中にある`, async ({ open }) => {
    const screen = await open(`${WRITES};${SPLIT}`)
    await screen.paste(Array(12).fill(SAMPLE).join('\n'))
    if (side) await splitUp(screen)
    else {
      await keyboard(screen, KEYBOARD)
      await screen.page.mouse.click(200, 200)
    }
    await landed(screen)
    await screen.quiet(300)
    for (const [round, y] of [[1, 400], [2, 60], [3, 400]]) {
      await screen.page.evaluate(() => (window.writes.length = 0))
      const touch = touching(screen)
      await Promise.all([touch('touchStart', [300, y]), touch('touchEnd')])
      // 寄せている間、毎コマ見る
      for (let i = 0; i < 12; i++) await caretSeen(screen, KEYBOARD, `${round}回目・寄せる間 ${i}`)
      await landed(screen)
      await screen.quiet(300)
      const written = await screen.page.evaluate(() => window.writes.slice())
      // 選択が変わった1回の置き直しで、書く値は、箱と字の大きさの7つ、送りの2つまで
      assert.ok(written.filter((one) => one.includes(':')).length <= 7, `${round}回目：style を書き直している ${written}`)
      assert.ok(written.filter((one) => one.includes('=')).length <= 2, `${round}回目：送りを書き直している ${written}`)
      // 落ち着いたら、もう書かない
      await screen.page.evaluate(() => (window.writes.length = 0))
      await screen.quiet(500)
      assert.deepEqual(await screen.page.evaluate(() => window.writes.slice()), [], `${round}回目：落ち着いたあとも書いている`)
    }
    assert.deepEqual(screen.errors, [])
  }, PHONE)
}

// 調べる道具の ?viewport と ?times は、付けたときだけ出す表なので、1つの試験にまとめる（#287）
await check('?viewport を付ける・?times を付けると、値と時間の表が出る。どちらも押しても邪魔にならず、付けなければ何も読まず、何も出さない', async ({ context, open }) => {
  {
    const plain = await open(SPLIT)
    assert.equal(await plain.page.$('#viewport-debug'), null)
    const shown = await Screen.open(context, url, SPLIT, '&viewport')
    await shown.paste(SAMPLE)
    await keyboard(shown, KEYBOARD)
    // 値の表は 0.5 秒ごとに書き直す。キーボードの高さが写るのを待つ
    await eventually(
      () => shown.page.evaluate(() => document.getElementById('viewport-debug')?.textContent ?? ''),
      (text) => text.includes('height 420'),
      '値の表にキーボードの高さが写らない',
    )
    const panel = await shown.page.evaluate(() => {
      const element = document.getElementById('viewport-debug')
      const { left, bottom, width, height } = element.getBoundingClientRect()
      const style = getComputedStyle(element)
      return {
        text: element.textContent,
        left,
        bottom,
        width,
        height,
        events: style.pointerEvents,
        under: document.elementFromPoint(left + width / 2, bottom - height / 2)?.tagName,
      }
    })
    // キーボードに隠れないよう、見えている範囲の左下に出る
    assert.ok(panel.left === 0 && Math.abs(panel.bottom - (ALL_SEEN - KEYBOARD)) < 1, `左下にない (${panel.left}, ${panel.bottom})`)
    assert.equal(panel.events, 'none')
    assert.notEqual(panel.under, 'PRE', '押す邪魔になる')
    for (const word of ['offsetTop 0', 'height 420', 'scale 1', 'innerHeight 720', 'scrollY 0', 'canvas', 'フォーカス', 'inputmode', '画面 上端']) {
      assert.ok(panel.text.includes(word), `「${word}」が無い：${panel.text}`)
    }
    assert.ok(!panel.text.includes('吾輩'), '本文が出ている')
    // 書いている間も、値の読み書きは描きを増やさない
    await shown.quiet(2000)
    assert.deepEqual([...plain.errors, ...shown.errors], [])
    // 同じ作品を開いたままだと、次の ?times で書く権利が取れないので、閉じる
    await plain.page.close()
    await shown.page.close()
  }
  {
    server.reset()
    const plain = await open(SPLIT)
    assert.equal(await plain.page.$('#times'), null)
    assert.ok(!server.asked.includes('times.js'), 'times.js を読んでいる')
    const asked = server.asked.length
    // 同じ作品を開いたままだと書く権利が取れないので、先に閉じる
    await plain.page.close()
    const shown = await Screen.open(context, url, SPLIT, '&times')
    await shown.paste(SAMPLE)
    await shown.page.waitForSelector('#times')
    const table = await shown.page.evaluate(() => ({
      rows: [...document.querySelectorAll('#times tbody tr')].map((row) => [...row.children].map((cell) => cell.textContent)),
      text: document.getElementById('times').innerText,
      size: Math.min(...[...document.querySelectorAll('#times, #times *')].map((element) => parseFloat(getComputedStyle(element).fontSize))),
      box: document.getElementById('times').getBoundingClientRect().toJSON(),
    }))
    assert.equal(table.rows.length, 13)
    const times = table.rows.map(([, time]) => Number(time))
    assert.ok(times.every(Number.isInteger), `数でない行がある：${table.rows.join(' / ')}`)
    assert.deepEqual(times, [...times].sort((a, b) => a - b), `時刻が順に増えない：${times}`)
    assert.ok(table.rows.some(([label]) => label === '書けるようになった'))
    for (const label of ['入口（boot.js）を受け取った', '入口が動き始めた', '画面のプログラムが動き始めた', 'フォントを控えに見つけた']) {
      assert.ok(table.rows.some(([name]) => name === label), `「${label}」の行が無い`)
    }
    for (const word of ['書く権利：取れた', 'ブラウザ：', '画面：390×720', 'プログラム：', 'フォント：', '本文：', 'ブラウザを終わらせてから']) {
      assert.ok(table.text.includes(word), `「${word}」が無い：${table.text}`)
    }
    assert.ok(!table.text.includes('吾輩'), '本文が出ている')
    assert.ok(table.size >= 12, `文字が小さい ${table.size}px`)
    assert.ok(table.box.left >= 0 && table.box.right <= 390 && table.box.bottom <= 720, '画面からはみ出す')
    assert.ok(server.asked.slice(asked).includes('times.js'))
    // 別のタブで同じ作品を開いたままだと、書く権利が取れず、読むだけで開く
    const other = await Screen.open(context, url, SPLIT, '&times')
    await other.page.waitForSelector('#times')
    assert.ok((await other.page.innerText('#times')).includes('書く権利：取れなかった'), '読むだけで開いたのに、書く権利が取れたと出ている')
    await other.page.close()
    // 押すと消える
    await shown.page.click('#times')
    assert.equal(await shown.page.$('#times'), null)
    // 付けないときに頼むファイルは、付けるときから times.js を引いたもの
    server.reset()
    const again = await Screen.open(context, url, SPLIT, '')
    const without = server.asked.filter((name) => name !== 'favicon.ico')
    server.reset()
    const withTimes = await Screen.open(context, url, SPLIT, '&times')
    await withTimes.page.waitForSelector('#times')
    assert.deepEqual(server.asked.filter((name) => name !== 'times.js' && name !== 'favicon.ico'), without)
    assert.deepEqual([...plain.errors, ...shown.errors, ...again.errors, ...withTimes.errors], [])
  }
}, PHONE)

for (const [name, make] of [['改行あり', () => longText()], ['改行なし', () => oneParagraph()]]) {
  await checkSpeed(`20万字・スマホ縦書きで書く（${name}）：打鍵の計算と描画が速く、止まれば描かない`, async ({ open }) => {
    const screen = await open(SPLIT)
    const long = make()
    await screen.paste(long)
    await screen.saved()
    await chooseWriting(screen, true)
    // 全面の縦書きのバーで中ほどへ動かし、見えている所の真ん中を押す
    await screen.page.mouse.click(200, 400)
    await screen.press('Control+Home')
    const bar = await screen.probe()
    assert.ok(bar.barX !== undefined, 'バーが出ない')
    const touch = touching(screen)
    await touch('touchStart', [bar.barX, bar.barY])
    for (let x = bar.barX; x >= 195; x -= 6) await touch('touchMove', [x, bar.barY])
    await touch('touchEnd')
    await screen.settle()
    await screen.page.mouse.click(200, 300)
    const before = await screen.probe()
    assert.ok(before.head > long.length * 0.3 && before.head < long.length * 0.7, `中ほどに居ない：${before.head / long.length}`)
    await keyboard(screen, KEYBOARD)
    await screen.until((now) => now.split === 1)
    const edits = []
    for (let i = 0; i < 100; i++) {
      await screen.commit('あ')
      // 描く時間は、寄せ始めの絵で測る。位置は、寄せ終えてから調べる
      const first = await screen.probe()
      const now = await landed(screen)
      assert.ok(within(now.caretX, now.caretY, boxes(now).hold), `${i + 1}字目：カーソルが右にない`)
      edits.push(first.handleMs + first.paintMs)
    }
    const edit = summary(edits)
    fast(edit.middle <= 8 * slack && edit.high <= 16 * slack, `打鍵の計算と描画 ${edit.text}`)
    assert.equal((await screen.probe()).head, before.head + 100)
    // 打つのをやめると、組み残しを組み終えて、描くのが止まる
    await screen.quiet(1500, 60_000 * slack)
    assert.deepEqual(screen.errors, [])
    return `打鍵の計算と描画 ${edit.text}`
  }, PHONE)
}

await checkFonts({ check, server, reopens, asks })
await checkMisuse({ check, server })
await checkFling({ check })
await checkFingerTools({ check, PHONE, SAMPLE, DIRECTION, touching, tap, flick, asksKeyboard })
await checkRecord({ check, server, PHONE, SAMPLE, asksKeyboard })
await checkRandom({ check, server })
await checkVersion({ check, server, SAMPLE })
await checkRescue({ check, server })
await checkGraphics({ check })
await checkLooks({ check, server })
await checkPlaces({ check, server })
await checkShelf({ check, server })
await checkShelfTrash({ check, server })
await checkShelfDisplay({ check, server })
await checkToc({ check, checkSpeed, fast, server })
await checkSettings({ check, server })
await checkExport({ check, server })
await checkImport({ check, server })

suite.finish()
