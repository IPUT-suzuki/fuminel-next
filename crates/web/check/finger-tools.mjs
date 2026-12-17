// スマホで、指だけでコピー・切り取り・貼り付け・すべて選択をする試験（#163）。check.mjs から呼ぶ。
//
// 帯のボタンは、`probe()` の `tool0X`・`tool0Y`…（中心）を指で押す。
// 選んでいるときの帯は 0:ルビ 1:傍点 2:コピー 3:切り取り 4:貼り付け、
// 選んでいないときの帯は 0:貼り付け 1:すべて選択（空の作品は 0:貼り付けだけ）、読むだけのときはそれぞれ「コピー」「すべて選択」だけ。
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { slack } from '../../../scripts/browser/suite.mjs'
import { eventually, fakeKeyboard, keyboard } from './browser.mjs'

const KEYBOARD = 300
const PASTED = '貼る文です。'

/**
 * クリップボードとのやりとりを数え、答えを遅らせたり、断ったりできるようにする。
 * `window.spy.readDelay`・`writeDelay` はミリ秒、`answer` は 'denied'（断る）か 'empty'（空）。`refuse` は書き込みを断る。
 * `hangReads`・`hangWrites` は、次のその回数の頼みに、`release()` するまで答えない。読みは、頼んだ時の中身で答える。
 */
const spy = () => {
  const spy = { reads: 0, writes: 0, done: 0, readDelay: 0, writeDelay: 0, answer: undefined, refuse: false, hangReads: 0, hangWrites: 0, held: [] }
  // `release()` で、答えの来ないままにしていた頼みに、その時の中身で答える
  spy.release = () => spy.held.splice(0).forEach((answer) => answer())
  window.spy = spy
  const clipboard = navigator.clipboard
  const read = clipboard.read.bind(clipboard)
  const write = clipboard.write.bind(clipboard)
  const writeText = clipboard.writeText.bind(clipboard)
  // 遅い答えをまねる。試験が待つ間ではなく、クリップボードの答えを遅らせる側の時間
  const sleep = (time) => new Promise((done) => setTimeout(done, time))
  clipboard.read = async () => {
    spy.reads++
    if (spy.hangReads > 0) {
      spy.hangReads--
      const items = await read()
      await new Promise((answer) => spy.held.push(answer))
      return items
    }
    await sleep(spy.readDelay)
    if (spy.answer === 'denied') throw new DOMException('denied', 'NotAllowedError')
    if (spy.answer === 'empty') return []
    return read()
  }
  clipboard.write = async (items) => {
    spy.writes++
    if (spy.hangWrites > 0) {
      spy.hangWrites--
      await new Promise((answer) => spy.held.push(answer))
    }
    await sleep(spy.writeDelay)
    try {
      if (spy.refuse) throw new DOMException('denied', 'NotAllowedError')
      return await write(items)
    } finally {
      spy.done++
    }
  }
  clipboard.writeText = async (text) => {
    spy.writes++
    if (spy.hangWrites > 0) {
      spy.hangWrites--
      await new Promise((answer) => spy.held.push(answer))
    }
    await sleep(spy.writeDelay)
    try {
      if (spy.refuse) throw new DOMException('denied', 'NotAllowedError')
      return await writeText(text)
    } finally {
      spy.done++
    }
  }
}

export const checkFingerTools = async ({ check, PHONE, SAMPLE, DIRECTION, touching, tap, flick, asksKeyboard }) => {
  const clipboard = (screen) => screen.page.evaluate(() => navigator.clipboard.readText())
  const counts = (screen) => screen.page.evaluate(() => ({ reads: window.spy.reads, writes: window.spy.writes, done: window.spy.done }))
  /** 本文が `expected` になるのを待つ。クリップボードの答えや指の出来事は、画面を描いたあとに本文へ届く。 */
  const textIs = async (screen, expected, message) => {
    await eventually(() => screen.text(), (now) => now === expected, message ?? '本文が違う', 10000 * slack)
    assert.equal(await screen.text(), expected, message)
  }
  /** クリップボードの中身が `expected` になるのを待つ。 */
  const clipboardIs = async (screen, expected, message) => {
    await eventually(() => clipboard(screen), (now) => now === expected, message ?? 'クリップボードの中身が違う', 10000 * slack)
    assert.equal(await clipboard(screen), expected, message)
  }
  /** `key`（reads・writes・done）が `expected` 以上になるのを待ち、ちょうどであることを確かめる。 */
  const countIs = async (screen, key, expected, message) => {
    await eventually(() => counts(screen), (now) => now[key] >= expected, message ?? `${key} の数が足りない`, 10000 * slack)
    assert.equal((await counts(screen))[key], expected, message)
  }
  /** クリップボードへの書き込みの答えが、`count` 回ぶん届くのを待つ。 */
  const answered = (screen, count, message) =>
    eventually(() => counts(screen), (now) => now.done >= count, message, 10000 * slack)
  /** 前の押しと続けて数えられないよう、押しの間を空ける。続けて押すと、単語を選ぶ2回押しになる。 */
  // 残す：2回押しと見なされる間より空けること自体が、これらの試験の前提。画面は、400ミリ秒より近い押しを続けて数える
  // （gpui_platform_web の `register_click`）。待つ時間は決めた長さより短くならないので、少し余裕を足した 450 にする
  const apart = (time = 450) => wait(time)
  /** 試験のための中身を、クリップボードに入れる。数には入れない。 */
  const fill = async (screen, text) => {
    await screen.page.evaluate((text) => navigator.clipboard.writeText(text), text)
    await screen.page.evaluate(() => (window.spy.writes = 0))
  }
  const setSpy = (screen, values) => screen.page.evaluate((values) => Object.assign(window.spy, values), values)

  /**
   * 長く置いて、離す。長押しは 0.5 秒から。`ready` が関数なら、画面がそれを満たす（長押しとして受けた）のを待ってから離す。
   * 数なら、その時間だけ置く。長押しの長さそのものが試験の対象のときだけ使う。
   */
  const hold = async (screen, [x, y], ready = (now) => now.end > now.start) => {
    const touch = touching(screen)
    await touch('touchStart', [x, y])
    if (typeof ready === 'number') await wait(ready) // 残す：置いている長さそのものが試験の対象
    else await screen.until(ready)
    await touch('touchEnd')
    await screen.settle()
  }
  /** 帯の `index` 番目を、指で軽く押す。 */
  const press = async (screen, now, index) => {
    const [x, y] = [now[`tool${index}X`], now[`tool${index}Y`]]
    assert.ok(x > 0 && y > 0, `帯の ${index} 番目が無い：${JSON.stringify(now)}`)
    await tap(screen, x, y)
    await screen.settle()
  }

  /** 1字分の大きさ。カーソルを1字動かして測る。キーボードで分けると、拡大して見せるので、字の大きさが変わる。 */
  const pitchOf = async (screen, vertical) => {
    await screen.press('Control+Home')
    const from = await screen.probe()
    await screen.press(vertical ? 'ArrowDown' : 'ArrowRight')
    const to = await screen.probe()
    await screen.press('Control+Home')
    return vertical ? to.caretY - from.caretY : to.caretX - from.caretX
  }
  /** カーソルから `chars` 字うしろの、字の中心。 */
  const after = (now, pitch, chars) =>
    now.vertical ? [now.caretX, now.caretY + pitch * (chars + 0.5)] : [now.caretX + pitch * (chars + 0.5), now.caretY]
  /** 押すと、カーソルのある所を指す点。カーソルの次の字の、カーソル側の4分の1。 */
  const onCaret = (now, pitch) =>
    now.vertical ? [now.caretX, now.caretY + pitch * 0.25] : [now.caretX + pitch * 0.25, now.caretY]

  /**
   * 画面を開いて文を入れ、先頭にカーソルを置く。`up` なら、キーボードを出した形にする。
   * 向きは、書き方を縦書きにするか、横書きにするか。
   */
  const begin = async (open, { vertical, up = false, text = SAMPLE, extra = '' }) => {
    const init = `${vertical ? `${DIRECTION};` : ''}(${fakeKeyboard})();(${spy})();${extra}`
    const screen = await open(init)
    if (text) await screen.paste(text)
    if (up) {
      // キーボードは、入力欄が頼んだときにだけ出る。指で押して、頼む
      await tap(screen, 300, 200)
      await keyboard(screen, KEYBOARD)
      if (vertical) await screen.until((now) => now.split === 1)
    }
    await screen.press('Control+Home')
    const now = await screen.probe()
    assert.equal(now.vertical, vertical)
    const pitch = text ? await pitchOf(screen, vertical) : 0
    return { screen, pitch }
  }

  /** 長押しで単語を選び、帯が出るまで待つ。選んだ字を返す。 */
  const select = async (screen, pitch) => {
    const now = await screen.probe()
    await hold(screen, after(now, pitch, 1))
    const chosen = await screen.until((now) => now.end > now.start && now.toolCount > 0)
    return { chosen, word: (await screen.text()).slice(chosen.start, chosen.end) }
  }
  /** 「コピーしました」が出て、消えるまで待つ。 */
  const copiedThenGone = async (screen) => {
    // 替わったことは、描き直しより先に `copied` に出る。道具が消えるのは描いたあと
    await screen.until((now) => now.copied === 1 && now.toolCount === 0)
    return screen.until((now) => now.copied === 0 && now.toolCount === 0)
  }
  /** コピーのあと消えた帯を、選んだ所を押して出す。 */
  const showAgain = async (screen) => {
    const now = await copiedThenGone(screen)
    await apart(500)
    await tap(screen, now.bandX, now.bandY)
    return screen.until((now) => now.toolCount > 0)
  }
  /**
   * 選んでいないときの帯を、カーソルの所を押して出す。1回で出なければ、もう1回押す。
   * 新しい作品の先頭など、指で置いたカーソルでない所は、1回目では出ない。
   */
  const showBare = async (screen, pitch) => {
    await apart()
    const now = await screen.probe()
    await tap(screen, ...onCaret(now, pitch))
    if ((await screen.probe()).toolCount === 0) {
      await apart()
      await tap(screen, ...onCaret(await screen.probe(), pitch))
    }
    return screen.until((now) => now.toolCount > 0 && now.start === now.end)
  }
  /** 帯が出るまで、同じ所を2回押す。1回目はカーソルを動かすだけ。 */
  const place = async (screen, pitch, chars) => {
    const now = await screen.probe()
    await tap(screen, ...after(now, pitch, chars))
    const placed = await screen.probe()
    assert.equal(placed.toolCount, 0, '1回押しただけで帯が出た')
    await apart()
    return showBare(screen, pitch)
  }

  const LAYOUTS = [
    ['縦書き', true],
    ['横書き', false],
  ]
  // コピー・切り取り・貼り付けは、書き方で動きが変わらない（変わるのは帯を出す位置で、別の試験が見る）。縦書きだけ（#287）
  const COPYING = LAYOUTS.slice(0, 1)
  const KEYBOARDS = [
    ['キーボードなし', false],
    ['キーボードあり', true],
  ]

  for (const [direction, vertical] of COPYING) {
    for (const [keys, up] of KEYBOARDS) {
      const name = `指だけ・スマホ・${direction}・${keys}`

      await check(`${name}：選んでコピー・切り取り・貼り付けでき、カーソルの所で貼り付け・すべて選択もできる`, async ({ open }) => {
        const { screen, pitch } = await begin(open, { vertical, up })
        // 選んで、コピー
        const { chosen, word } = await select(screen, pitch)
        assert.equal(chosen.toolCount, 5, 'ルビ・傍点・コピー・切り取り・貼り付け')
        await press(screen, chosen, 2)
        await clipboardIs(screen, word)
        const copied = await showAgain(screen)
        assert.deepEqual([copied.start, copied.end, copied.toolCount], [chosen.start, chosen.end, 5], 'コピーしても、選んだままで、押すと帯が出る')
        await textIs(screen, SAMPLE)
        // 切り取り
        await press(screen, copied, 3)
        const cut = SAMPLE.replace(word, '')
        await textIs(screen, cut)
        await clipboardIs(screen, word)
        assert.equal((await screen.probe()).toolCount, 0, '切り取ったあとも帯が残った')
        // カーソルの所に貼り付ける。1回目はカーソルを動かすだけで、2回目で帯が出る
        const bare = await place(screen, pitch, 3)
        assert.equal(bare.toolCount, 2, '貼り付け・すべて選択')
        assert.ok(await asksKeyboard(screen), '帯を出すときも、キーボードを頼む')
        const head = bare.head
        await press(screen, bare, 0)
        const pasted = `${cut.slice(0, head)}${word}${cut.slice(head)}`
        await textIs(screen, pasted)
        assert.equal((await screen.probe()).toolCount, 0)
        // 1回の「元に戻す」で、貼り付ける前に戻る
        await screen.press('Control+z')
        await textIs(screen, cut)
        // すべて選択。そのあと、コピーすると全部入る
        await showBare(screen, pitch)
        const all = await screen.probe()
        await press(screen, all, 1)
        const selected = await screen.probe()
        assert.deepEqual([selected.start, selected.end], [0, selected.length])
        assert.equal(selected.toolCount, 5)
        await press(screen, selected, 2)
        await clipboardIs(screen, cut)
        // 選んだ文を、貼り付けで置き換える
        await fill(screen, PASTED)
        await press(screen, await showAgain(screen), 4)
        await textIs(screen, PASTED)
        await screen.commit('あ')
        await textIs(screen, `${PASTED}あ`, '続けて書けない')
        assert.deepEqual(screen.errors, [])
      }, PHONE)

      await check(`${name}：空の作品に貼り付けられる`, async ({ open }) => {
        const { screen } = await begin(open, { vertical, up, text: '' })
        await fill(screen, PASTED)
        const now = await screen.probe()
        // 字の無い所を長押しする。選べる単語が無い
        await hold(screen, [now.caretX, now.caretY], (now) => now.toolCount > 0)
        const bare = await screen.until((now) => now.toolCount > 0)
        assert.deepEqual([bare.start, bare.end, bare.toolCount], [0, 0, 1], '空の作品の帯は、貼り付けだけ')
        await press(screen, bare, 0)
        await textIs(screen, PASTED)
        assert.equal((await screen.probe()).toolCount, 0)
        await screen.press('Control+z')
        await textIs(screen, '')
        assert.deepEqual(screen.errors, [])
      }, PHONE)
    }

    const name = `指だけ・スマホ・${direction}`

    await check(`${name}：帯を出す操作と、帯が消える操作`, async ({ open }) => {
      const { screen, pitch } = await begin(open, { vertical, text: Array(40).fill(SAMPLE).join('\n') })
      const bare = await place(screen, pitch, 3)
      assert.equal(bare.toolCount, 2)
      const withinScreen = async () => {
        const now = await screen.probe()
        const { width, height } = screen.page.viewportSize()
        assert.ok(now.toolsX >= 0 && now.toolsX + now.toolsW <= width, `横にはみ出した ${JSON.stringify(now)}`)
        assert.ok(now.toolsY >= 0 && now.toolsY + now.toolsH <= height, `縦にはみ出した ${JSON.stringify(now)}`)
      }
      await withinScreen()
      // ほかを押すと消え、カーソルがそこへ動く
      const moved = await screen.probe()
      await tap(screen, ...after(moved, pitch, 8))
      const elsewhere = await screen.probe()
      assert.equal(elsewhere.toolCount, 0)
      assert.notEqual(elsewhere.head, moved.head)
      const gone = async (what, act) => {
        await showBare(screen, pitch)
        await act()
        const now = await screen.probe()
        assert.equal(now.toolCount, 0, `${what}ても帯が残った`)
      }
      await gone('打っ', () => screen.commit('あ'))
      await gone('消し', () => screen.press('Backspace'))
      await gone('変換を始め', () => screen.compose('か'))
      await screen.commit('か')
      await gone('カーソルが動い', () => screen.press('ArrowRight'))
      await gone('送っ', async () => {
        if (vertical) await flick(screen, [100, 400], [200, 0])
        else await flick(screen, [200, 500], [0, -150])
        await screen.quiet(300)
      })
      // 勢いが止まってから、先頭へ戻る
      for (let before = -1, now = (await screen.probe()).position; before !== now; ) {
        await wait(150) // 状態を見直す間隔
        ;[before, now] = [now, (await screen.probe()).position]
      }
      await screen.press('Control+Home')
      await screen.quiet(300)
      const top = await screen.probe()
      await hold(screen, after(top, pitch, 1))
      const word = await screen.until((now) => now.end > now.start)
      assert.ok(word.toolCount > 0, '選んだ文の帯が出ない')
      assert.deepEqual(screen.errors, [])
    }, PHONE)

    await check(`${name}：開いてすぐの先頭を1回押しても帯は出ず、2回目で出る。キーボードが出ていれば、1回目から出る`, async ({ open }) => {
      const { screen, pitch } = await begin(open, { vertical })
      // 本文のある作品を開いてすぐ。カーソルは先頭にあるが、指で置いたものではない
      await screen.press('Control+Home')
      const top = await screen.probe()
      assert.equal(top.head, 0)
      await tap(screen, ...onCaret(top, pitch))
      assert.equal((await screen.probe()).toolCount, 0, '開いてすぐの先頭を1回押しただけで帯が出た')
      assert.ok(await asksKeyboard(screen), '押したのに、キーボードを頼まない')
      await apart()
      await tap(screen, ...onCaret(await screen.probe(), pitch))
      const second = await screen.until((now) => now.toolCount > 0)
      assert.equal(second.toolCount, 2, '2回目で出ない')
      // 3回目で消え、4回目でまた出る
      for (const [times, count] of [['3', 0], ['4', 2]]) {
        await apart()
        await tap(screen, ...onCaret(await screen.probe(), pitch))
        assert.equal((await screen.probe()).toolCount, count, `${times}回目`)
      }
      // カーソルを置き直すと、また1回目は出ない
      await apart()
      await tap(screen, ...after(await screen.probe(), pitch, 8))
      assert.equal((await screen.probe()).toolCount, 0)
      // キーボードが出ている間は、カーソルの所を押せば、すぐ出る
      await keyboard(screen, KEYBOARD)
      if (vertical) await screen.until((now) => now.split === 1)
      await screen.press('Control+Home')
      await tap(screen, ...onCaret(await screen.probe(), pitch))
      assert.equal((await screen.probe()).toolCount, 2, 'キーボードが出ているのに、1回目で出ない')
      // キーボードを閉じたら消え、あとは2回押す形に戻る
      await keyboard(screen, 0)
      assert.equal((await screen.probe()).toolCount, 0)
      await screen.press('Control+Home')
      await apart()
      await tap(screen, ...onCaret(await screen.probe(), pitch))
      assert.equal((await screen.probe()).toolCount, 0, '閉じたあと、1回目で出た')
      assert.deepEqual(screen.errors, [])
    }, PHONE)

    await check(`${name}：空の作品を1回押しても帯は出ず、2回目で出る`, async ({ open }) => {
      const { screen } = await begin(open, { vertical, text: '' })
      await fill(screen, PASTED)
      const now = await screen.probe()
      await tap(screen, now.caretX, now.caretY)
      assert.equal((await screen.probe()).toolCount, 0, '空の作品を1回押しただけで帯が出た')
      await apart()
      await tap(screen, now.caretX, now.caretY)
      assert.equal((await screen.until((now) => now.toolCount > 0)).toolCount, 1)
      // 空の作品では、離れた所もカーソルの所になる。押せば消える
      await apart()
      await tap(screen, 200, 600)
      assert.equal((await screen.probe()).toolCount, 0, '離れた所を押しても、帯が残る')
      await apart()
      await tap(screen, now.caretX, now.caretY)
      const bare = await screen.until((now) => now.toolCount > 0)
      await press(screen, bare, 0)
      await textIs(screen, PASTED)
      assert.deepEqual(screen.errors, [])
    }, PHONE)

    await check(`${name}：段落が空のところを長押しすると、貼り付けとすべて選択が出る`, async ({ open }) => {
      const { screen } = await begin(open, { vertical, text: '　吾輩は猫である。\n\n　名前はまだ無い。' })
      await screen.press(vertical ? 'ArrowLeft' : 'ArrowDown')
      const now = await screen.probe()
      assert.ok(now.caretX > 0)
      await hold(screen, [now.caretX, now.caretY], (now) => now.toolCount > 0)
      const bare = await screen.until((now) => now.toolCount > 0)
      assert.deepEqual([bare.start === bare.end, bare.toolCount], [true, 2])
      assert.deepEqual(screen.errors, [])
    }, PHONE)

    await check(`${name}：読むだけのときは、選んでいなければ「すべて選択」だけ、選べば「コピー」だけ出る`, async ({ open }) => {
      const { screen, pitch } = await begin(open, { vertical })
      const ready = await screen.probe()
      await screen.press('Control+a')
      const wholeHere = await screen.probe()
      await screen.press('Control+Home')
      await screen.saved()
      const second = await open(`${vertical ? `${DIRECTION};` : ''}(${spy})()`)
      await textIs(second, SAMPLE)
      assert.equal((await second.probe()).access, 'ReadOnly')
      // 読むだけの画面は、上に知らせが出て、本文が下へずれる。カーソルも描かないので、選んだ帯で測る
      await second.press('Control+a')
      const wholeThere = await second.probe()
      await second.press('Control+Home')
      const down = wholeThere.bandY - wholeHere.bandY
      assert.ok(down > 0, `本文のずれ ${down}`)
      const there = ([x, y]) => [x, y + down]
      await tap(second, ...there(onCaret(ready, pitch)))
      assert.equal((await second.probe()).toolCount, 0, '開いてすぐの先頭を1回押しただけで帯が出た')
      await apart()
      await tap(second, ...there(onCaret(ready, pitch)))
      const bare = await second.until((now) => now.toolCount > 0)
      assert.equal(bare.toolCount, 1, 'すべて選択だけ')
      await press(second, bare, 0)
      const all = await second.probe()
      assert.deepEqual([all.start, all.end, all.toolCount], [0, all.length, 1], 'コピーだけ')
      await press(second, all, 0)
      await clipboardIs(second, SAMPLE)
      await textIs(second, SAMPLE)
      assert.equal((await second.probe()).access, 'ReadOnly')
      // 長押しで選んでも、コピーだけ
      await apart()
      await tap(second, ...there(after(ready, pitch, 6)))
      await hold(second, there(after(ready, pitch, 1)))
      const chosen = await second.until((now) => now.end > now.start && now.toolCount > 0)
      assert.equal(chosen.toolCount, 1)
      assert.deepEqual(second.errors, [])
    }, PHONE)
  }

  // --- 変な使い方（スマホの縦書き。処理は横書きと同じ） ---
  const MISUSE = `指だけ・スマホ・縦書き・変な使い方`

  for (const [direction, vertical] of COPYING) {
    for (const [keys, up] of KEYBOARDS) {
      const name = `指だけ・スマホ・${direction}・${keys}`
      await check(`${name}：「コピー」のあと「コピーしました」が出て消え、30回連打しても文も選んだ所も変わらない`, async ({ open }) => {
        const { screen, pitch } = await begin(open, { vertical, up })
        const { chosen, word } = await select(screen, pitch)
        await press(screen, chosen, 2)
        const gone = await copiedThenGone(screen)
        assert.deepEqual([gone.start, gone.end], [chosen.start, chosen.end], '選んだ所が変わった')
        await clipboardIs(screen, word)
        // また出し、連打する。「切り取り」や、下の本文を押したことにならない
        await apart(500)
        await tap(screen, gone.bandX, gone.bandY)
        const again = await screen.until((now) => now.toolCount === 5)
        // 知らせの出ている間（1.2秒）よりも長く続ける
        for (let i = 0; i < 30; i++) {
          await tap(screen, again.tool2X, again.tool2Y)
          await wait(60) // 残す：連打の間隔。30回で、知らせの出ている 1.2 秒より長く続けること自体が試験の前提
        }
        await screen.quiet(300)
        const now = await screen.probe()
        assert.deepEqual([now.start, now.end], [chosen.start, chosen.end], '連打で、選んだ所が変わった')
        await textIs(screen, SAMPLE)
        await clipboardIs(screen, word)
        // 帯を出し直して、切り取れる
        await press(screen, await showAgain(screen), 3)
        await textIs(screen, SAMPLE.replace(word, ''))
        await screen.commit('あ')
        assert.equal((await screen.text()).length, SAMPLE.length - word.length + 1, '続けて書けない')
        assert.deepEqual(screen.errors, [])
      }, PHONE)
    }

    await check(`指だけ・スマホ・${direction}：写せなかったときは「コピーしました」を出さず、帯を残す。遅れて写せても、選び直した帯を隠さない`, async ({ open }) => {
      const { screen, pitch } = await begin(open, { vertical })
      const { chosen } = await select(screen, pitch)
      await setSpy(screen, { refuse: true })
      await press(screen, chosen, 2)
      // 断られた答えが届き、画面がそれを受けるまで待つ
      await answered(screen, 1, '写せなかった答えが届かない')
      await screen.quiet(300)
      const now = await screen.probe()
      assert.deepEqual([now.copied, now.toolCount], [0, 5])
      // 書き込みの答えを待つ間に、別の所を選ぶ
      await setSpy(screen, { refuse: false, writeDelay: 1500 })
      await tap(screen, now.tool2X, now.tool2Y)
      await screen.press('Control+Home')
      await hold(screen, after(await screen.probe(), pitch, 6))
      const other = await screen.until((now) => now.toolCount === 5 && now.start !== chosen.start)
      // 遅れた書き込みの答えが届き、画面がそれを受けるまで待つ
      await answered(screen, 2, '遅れた書き込みの答えが届かない')
      await screen.quiet(300)
      const late = await screen.probe()
      assert.deepEqual([late.copied, late.toolCount, late.start], [0, 5, other.start])
      assert.deepEqual(screen.errors, [])
    }, PHONE)

    await check(`パソコン・${direction}：道具の「コピー」のあと「コピーしました」が出て消え、選び直すと道具が出る`, async ({ open }) => {
      const screen = await open(`localStorage.setItem('fuminel-direction', '${vertical ? 'vertical' : 'horizontal'}');(${spy})()`)
      await screen.paste(SAMPLE)
      await screen.press('Control+Home', ...Array(3).fill(vertical ? 'Shift+ArrowDown' : 'Shift+ArrowRight'))
      const chosen = await screen.until((now) => now.end > now.start && now.toolCount === 4)
      await screen.page.mouse.click(chosen.tool2X, chosen.tool2Y)
      const gone = await copiedThenGone(screen)
      assert.deepEqual([gone.start, gone.end], [chosen.start, chosen.end])
      await clipboardIs(screen, SAMPLE.slice(chosen.start, chosen.end))
      await screen.press('Shift+ArrowLeft')
      await screen.until((now) => now.toolCount === 4)
      // キーでのコピーは、道具を隠さない
      const written = (await counts(screen)).done
      await screen.press('Control+c')
      await answered(screen, written + 1, 'キーでのコピーが書かれない')
      await screen.quiet(300)
      assert.equal((await screen.probe()).toolCount, 4)
      // 書き込みの答えを待つ間に、同じ所を選び直す。前の答えが来ても、出し直した道具は隠れない
      const again = async () => {
        await screen.press('Control+Home', ...Array(3).fill(vertical ? 'Shift+ArrowDown' : 'Shift+ArrowRight'))
        return screen.until((now) => now.end === chosen.end && now.toolCount === 4)
      }
      const same = await again()
      await setSpy(screen, { writeDelay: 1000 })
      const written2 = (await counts(screen)).done
      await screen.page.mouse.click(same.tool2X, same.tool2Y)
      await again()
      // 遅れた書き込みの答えが届き、画面がそれを受けるまで待つ
      await answered(screen, written2 + 1, '遅れた書き込みの答えが届かない')
      await screen.quiet(300)
      const late = await screen.probe()
      assert.deepEqual([late.copied, late.toolCount], [0, 4], '前のコピーの答えで、選び直した道具が隠れた')
      await textIs(screen, SAMPLE)
      assert.deepEqual(screen.errors, [])
    })
  }

  for (const [direction, vertical] of COPYING) {
    await check(`指だけ・スマホ・${direction}：短い文の同じ所を続けて押しても、出てきた「切り取り」「貼り付け」を押したことにならない`, async ({ open }) => {
      // 帯が出る →「すべて選択」→「切り取り」が、どれも押している指の下に来る（#209）
      const { screen } = await begin(open, { vertical, text: '' })
      // 長押しで選んで帯が出た直後も、同じ所の押しは受けない
      let text = 'はじめの犬。'
      await screen.commit(text)
      // 「貼り付け」に当たったときも、文が変わって分かるようにする
      await fill(screen, PASTED)
      for (const [x, y] of [[202, 136], [60, 110], [300, 110], [350, 200]]) {
        // 前の回の帯が残っていると、出たのを長押しが済んだと取り違えるので、消してから押す
        await screen.press('Escape')
        await screen.until((now) => now.toolCount === 0)
        await hold(screen, [x, y], (now) => now.toolCount > 0)
        for (let i = 0; i < 3; i++) await tap(screen, x, y)
        await screen.quiet(600)
        await textIs(screen, text, `(${x}, ${y}) の長押しのあとすぐ押したら、文が変わった`)
      }
      await screen.press('Control+End')
      let turn = 0
      for (const [x, y] of [[202, 136], [60, 110], [300, 110], [350, 200]]) {
        for (const gap of [0, 150]) {
          // 同じ文を続けて入れると、入らないことがある（#203）
          const line = `${++turn}番目の猫。`
          await screen.commit(line)
          text += line
          await apart(500) // 前の連打と、続けて押したと数えさせない
          await textIs(screen, text)
          for (let i = 0; i < 9; i++) {
            await tap(screen, x, y)
            await wait(gap) // 残す：連打の間隔。何ミリ秒おきに押すかが試験の入力
          }
          await screen.quiet(300)
          await textIs(screen, text, `(${x}, ${y}) を ${gap} ミリ秒おきに押したら、文が変わった`)
          await screen.quiet(400)
          // 終わりを押して、選んだ所と帯を消す
          await screen.press('Control+End')
        }
      }
      assert.deepEqual(screen.errors, [])
    }, PHONE)
  }

  await check(`${MISUSE}：「切り取り」「貼り付け」を10回連打しても、1回だけ効き、続けて書ける`, async ({ open }) => {
    const { screen, pitch } = await begin(open, { vertical: true })
    // 切り取り
    await setSpy(screen, { writeDelay: 1500 })
    const { chosen, word } = await select(screen, pitch)
    await screen.page.evaluate(() => (window.spy.writes = 0))
    for (let i = 0; i < 10; i++) await tap(screen, chosen.tool3X, chosen.tool3Y)
    await screen.until((now) => now.length === SAMPLE.length - word.length, 15000)
    await countIs(screen, 'writes', 1, '切り取りで、クリップボードへ2回以上書いた')
    await textIs(screen, SAMPLE.replace(word, ''))
    await screen.press('Control+z')
    await textIs(screen, SAMPLE, '1回の元に戻すで戻らない')
    await setSpy(screen, { writeDelay: 0 })
    // 貼り付け。答えを待つ間に押し続ける
    await setSpy(screen, { readDelay: 1500, reads: 0 })
    const again = await select(screen, pitch)
    await fill(screen, PASTED)
    for (let i = 0; i < 10; i++) await tap(screen, again.chosen.tool4X, again.chosen.tool4Y)
    await screen.until((now) => now.length === SAMPLE.length - again.word.length + PASTED.length, 15000)
    await countIs(screen, 'reads', 1, '貼り付けで、クリップボードを2回以上読んだ')
    await textIs(screen, SAMPLE.replace(again.word, PASTED))
    await setSpy(screen, { readDelay: 0 })
    await screen.commit('あ')
    assert.ok((await screen.text()).includes(`${PASTED}あ`), '続けて書けない')
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check(`${MISUSE}：道具を押したまま外へずらして離すと何も起きず、0.7秒押して離すと1回だけ効く`, async ({ open }) => {
    const { screen, pitch } = await begin(open, { vertical: true })
    const { chosen, word } = await select(screen, pitch)
    await fill(screen, '前の中身')
    const touch = touching(screen)
    for (const index of [3, 4]) {
      // 指がなぞったと見なされて、画面が動くこともある。帯の位置は、そのたびに測り直す
      const here = await screen.probe()
      const [x, y] = [here[`tool${index}X`], here[`tool${index}Y`]]
      await touch('touchStart', [x, y])
      for (let i = 1; i <= 6; i++) {
        await touch('touchMove', [x - i * 25, y + i * 10])
        await wait(16) // 残す：指の動きの間隔
      }
      // 止めてから離す。勢いを付けると、次に押したのが、押したのではなく勢いを止めたことになる
      await wait(250) // 残す：止めてから離すこと自体が試験の前提
      await touch('touchEnd')
      await screen.quiet(300)
      await textIs(screen, SAMPLE, `${index}番目：ずらして離したのに効いた`)
      await clipboardIs(screen, '前の中身')
    }
    const now = await screen.probe()
    assert.deepEqual([now.start, now.end], [chosen.start, chosen.end], 'ずらしたら選んだ所が変わった')
    // 0.7秒押して離す
    await screen.page.evaluate(() => (window.spy.writes = 0))
    await hold(screen, [now.tool3X, now.tool3Y], 700)

    await textIs(screen, SAMPLE.replace(word, ''))
    await countIs(screen, 'writes', 1)
    await clipboardIs(screen, word)
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check(`${MISUSE}：貼り付けの答えを待つ間に打つと、打った字が残る`, async ({ open }) => {
    const { screen, pitch } = await begin(open, { vertical: true })
    await fill(screen, PASTED)
    await setSpy(screen, { readDelay: 1000 })
    const { chosen, word } = await select(screen, pitch)
    await press(screen, chosen, 4)
    await screen.commit('Ｘ')
    await screen.until((now) => now.length === SAMPLE.length - word.length + 1 + PASTED.length, 15000)
    await textIs(screen, SAMPLE.replace(word, `Ｘ${PASTED}`), '打った字が消えたか、貼る場所が違う')
    await screen.commit('あ')
    assert.ok((await screen.text()).includes(`${PASTED}あ`))
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check(`${MISUSE}：貼り付けの答えが来なくても、3秒たてば押し直せ、前の答えはあとから来ても捨てる`, async ({ open }) => {
    const { screen, pitch } = await begin(open, { vertical: true })
    await fill(screen, '前の中身')
    await setSpy(screen, { hangReads: 1 })
    const { chosen, word } = await select(screen, pitch)
    await press(screen, chosen, 4)
    // 答えが来ない間に押し直しても、頼みは1回のまま
    for (let i = 0; i < 3; i++) await tap(screen, chosen.tool4X, chosen.tool4Y)
    await countIs(screen, 'reads', 1)
    await textIs(screen, SAMPLE)
    // 3秒を過ぎて押し直すと貼れる。そのとき、クリップボードの中身は替わっている
    await wait(3200) // 残す：頼みの期限（3秒）を過ぎること自体が試験の前提
    await fill(screen, PASTED)
    await tap(screen, chosen.tool4X, chosen.tool4Y)
    await screen.until((now) => now.length === SAMPLE.length - word.length + PASTED.length, 15000)
    await countIs(screen, 'reads', 2)
    const pasted = SAMPLE.replace(word, PASTED)
    await textIs(screen, pasted)
    // 前の答えが、いまごろ届いても、本文は変わらない
    await screen.page.evaluate(() => window.spy.release())
    await screen.quiet(500)
    await textIs(screen, pasted, '捨てるはずの前の答えが貼られた')
    await screen.commit('あ')
    assert.ok((await screen.text()).includes(`${PASTED}あ`))
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check(`${MISUSE}：5秒かかって届いた貼り付けの答えも、押し直していなければ貼られる`, async ({ open }) => {
    const { screen, pitch } = await begin(open, { vertical: true })
    await fill(screen, PASTED)
    await setSpy(screen, { readDelay: 5000 })
    const { chosen, word } = await select(screen, pitch)
    await press(screen, chosen, 4)
    await screen.until((now) => now.length === SAMPLE.length - word.length + PASTED.length, 20000 * slack)
    await countIs(screen, 'reads', 1)
    await textIs(screen, SAMPLE.replace(word, PASTED))
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check(`${MISUSE}：切り取りの書き込みの答えが来なくても、3秒たてば押し直せ、前の答えは捨てる`, async ({ open }) => {
    const { screen, pitch } = await begin(open, { vertical: true })
    await setSpy(screen, { hangWrites: 1 })
    const { chosen, word } = await select(screen, pitch)
    await screen.page.evaluate(() => (window.spy.writes = 0))
    for (let i = 0; i < 3; i++) await tap(screen, chosen.tool3X, chosen.tool3Y)
    await countIs(screen, 'writes', 1)
    await textIs(screen, SAMPLE, '答えが来ないのに消えた')
    await wait(3200) // 残す：頼みの期限（3秒）を過ぎること自体が試験の前提
    await tap(screen, chosen.tool3X, chosen.tool3Y)
    const cut = SAMPLE.replace(word, '')
    await screen.until((now) => now.length === cut.length, 15000)
    await countIs(screen, 'writes', 2)
    await clipboardIs(screen, word)
    // 戻して、選び直した所へ、前の答えが届いても、また消さない
    await screen.press('Control+z')
    await textIs(screen, SAMPLE)
    await screen.page.evaluate(() => window.spy.release())
    await screen.quiet(500)
    await textIs(screen, SAMPLE, '捨てるはずの前の答えで、また消えた')
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check(`${MISUSE}：変換の途中でカーソルの所を押すと、変換を確定し、帯は出さない`, async ({ open }) => {
    const { screen, pitch } = await begin(open, { vertical: true })
    await tap(screen, ...after(await screen.probe(), pitch, 3))
    await apart()
    await screen.compose('か')
    const composing = await screen.probe()
    assert.equal(composing.marked, 1)
    await tap(screen, ...onCaret(composing, pitch))
    const now = await screen.probe()
    assert.deepEqual([now.marked, now.toolCount], [0, 0], '変換が残ったか、帯が出た')
    assert.ok((await screen.text()).includes('か'), '変換の文字が消えた')
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check(`${MISUSE}：空のクリップボードと、読めないときの貼り付けは、知らせが出て本文が変わらない`, async ({ open }) => {
    const { screen, pitch } = await begin(open, { vertical: true })
    const notice = async (answer) => {
      await setSpy(screen, { answer })
      const bare = await place(screen, pitch, 3)
      await press(screen, bare, 0)
      const { toast } = await screen.until((now) => now.toast)
      await textIs(screen, SAMPLE)
      return toast
    }
    assert.equal(await notice('empty'), '貼り付けられる文字がありません。')
    await screen.until((now) => !now.toast, 10000)
    assert.equal(
      await notice('denied'),
      '貼り付けできませんでした。ブラウザの確認で「ペースト」か「許可」を押してください。',
    )
    // 選んだ文を置き換えるときも、断られたら本文は変わらない
    await screen.until((now) => !now.toast, 10000)
    const { chosen } = await select(screen, pitch)
    await press(screen, chosen, 4)
    await screen.until((now) => now.toast)
    await textIs(screen, SAMPLE)
    await setSpy(screen, { answer: undefined })
    await screen.commit('あ')
    assert.equal((await screen.text()).length, SAMPLE.length - (chosen.end - chosen.start) + 1, '続けて書けない')
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check(`${MISUSE}：21万字を貼り付けても固まらず、続けて書ける`, async ({ open }) => {
    const { screen, pitch } = await begin(open, { vertical: true })
    const big = 'あ'.repeat(210_000)
    await fill(screen, big)
    const bare = await place(screen, pitch, 3)
    await press(screen, bare, 0)
    await screen.until((now) => now.length === SAMPLE.length + big.length, 60000 * slack)
    await screen.commit('い')
    assert.equal((await screen.probe()).length, SAMPLE.length + big.length + 1)
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check(`${MISUSE}：帯を出したまま、キーボードを出し入れし、画面を横にしても、帯が画面の外に残らない`, async ({ open }) => {
    const { screen, pitch } = await begin(open, { vertical: true })
    const inside = async (what) => {
      const now = await screen.probe()
      assert.ok(now.toolCount > 0, `${what}：帯が消えた`)
      const { width, height } = screen.page.viewportSize()
      // キーボードに隠れていない範囲の中
      const [top, bottom] = [now.roomTop ?? 0, (now.roomTop ?? 0) + (now.roomHeight ?? height)]
      assert.ok(now.toolsX >= 0 && now.toolsX + now.toolsW <= width, `${what}：横にはみ出した ${JSON.stringify(now)}`)
      assert.ok(now.toolsY >= top && now.toolsY + now.toolsH <= bottom, `${what}：縦にはみ出した ${JSON.stringify(now)}`)
    }
    // 選んだ文の帯
    await select(screen, pitch)
    for (let i = 0; i < 3; i++) {
      await keyboard(screen, KEYBOARD)
      await inside(`選んでいる・キーボードを出した ${i}`)
      await keyboard(screen, 0)
      await inside(`選んでいる・キーボードを閉じた ${i}`)
    }
    await screen.repainted(() => screen.page.setViewportSize({ width: 720, height: 390 }))
    await inside('選んでいる・横にした')
    await screen.repainted(() => screen.page.setViewportSize({ width: 390, height: 720 }))
    await inside('選んでいる・縦に戻した')
    // 選んでいないときの帯。キーボードを閉じると消える。出す間は残る
    await tap(screen, 100, 300)
    await keyboard(screen, KEYBOARD)
    await screen.until((now) => now.split === 1)
    await showBare(screen, await pitchOf(screen, true))
    await keyboard(screen, KEYBOARD + 40)
    await inside('選んでいない・キーボードの高さが変わった')
    await keyboard(screen, 0)
    assert.equal((await screen.probe()).toolCount, 0, 'キーボードを閉じても、選んでいないときの帯が残った')
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  for (const [direction, vertical] of LAYOUTS) {
    await check(`指だけ・スマホ（幅320）・${direction}：選んだ文の帯が、画面からはみ出さない`, async ({ open }) => {
      const { screen, pitch } = await begin(open, { vertical })
      const { chosen } = await select(screen, pitch)
      const { width, height } = screen.page.viewportSize()
      assert.equal(width, 320)
      assert.ok(chosen.toolsX >= 0 && chosen.toolsX + chosen.toolsW <= width, JSON.stringify(chosen))
      assert.ok(chosen.toolsY >= 0 && chosen.toolsY + chosen.toolsH <= height, JSON.stringify(chosen))
      assert.equal(chosen.toolCount, 5)
      assert.deepEqual(screen.errors, [])
    }, { ...PHONE, viewport: { width: 320, height: 640 } })
  }

  await check('指だけ・タッチの付いた広い画面（iPad）：画面の幅ではなく、指で押したかで貼り付けを出す', async ({ open }) => {
    const screen = await open(`(${spy})()`)
    await screen.paste(SAMPLE)
    await screen.press('Control+Home')
    const pitch = await pitchOf(screen, (await screen.probe()).vertical)
    const { chosen } = await select(screen, pitch)
    assert.equal(chosen.toolCount, 5, '指で選んだのに、貼り付けが出ない')
    // 同じ画面でマウスを使うと、貼り付けは出さない（右クリックのメニューがある）
    await screen.press('Escape')
    await screen.page.mouse.click(...onCaret(await screen.probe(), pitch))
    await screen.press('Control+a')
    const mouse = await screen.probe()
    assert.equal(mouse.toolCount, 4, 'マウスで選んだのに、貼り付けが出た')
    assert.deepEqual(screen.errors, [])
  }, { viewport: { width: 820, height: 1180 }, hasTouch: true, isMobile: true })

  await check('指だけ・パソコン：マウスでは貼り付けを出さず、カーソルをもう一度押しても帯は出ない', async ({ open }) => {
    const screen = await open()
    await screen.paste(SAMPLE)
    await screen.press('Control+Home', 'Shift+ArrowDown', 'Shift+ArrowDown')
    const selected = await screen.probe()
    assert.equal(selected.toolCount, 4, 'ルビ・傍点・コピー・切り取り')
    await screen.press('Escape')
    const now = await screen.probe()
    await screen.page.mouse.click(now.caretX, now.caretY + 4)
    await apart()
    await screen.page.mouse.click(now.caretX, now.caretY + 4)
    assert.equal((await screen.probe()).toolCount, 0)
    assert.deepEqual(screen.errors, [])
  })
}
