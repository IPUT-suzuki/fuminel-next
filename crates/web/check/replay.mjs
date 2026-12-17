// `?record` で取った記録（crates/web/www/record.js）を、開いた画面に流す（#162）。
//
// 指は `Screen.touch` で、見えている範囲は `fakeKeyboard` の値で、文字は同じ数の「あ」で、記録の時刻の順に流す。
// 記録に入っているのは、字数だけで、本文の文字は無い。流す画面には、取ったときと同じ本文を入れておく。
// 画面は、`fakeKeyboard` を入れて開いたもの（`window.keyboard` がある）。
import { setTimeout as wait } from 'node:timers/promises'

/** 取った記録の中で、流すときに押し直す名前のあるキー。Enter・Backspace・Delete は、入力の出来事から押し直す。 */
const KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown', 'Escape', 'Tab'])
const LETTER = 'あ'

/** 出来事の種類ごとの、流すものの数。流さないもの（結果として起きるもの）は数えない。 */
const REPLAYED = new Set([
  'pointerdown', 'pointermove', 'pointerup', 'pointercancel', 'compositionupdate', 'compositionend', 'input', 'beforeinput',
  'keydown', 'keyup', 'vv-resize', 'vv-scroll', 'resize',
])

/** 記録（文字列でも、読んだものでもよい）を、時刻の順に並べて返す。 */
export const parse = (record) => {
  const parsed = typeof record === 'string' ? JSON.parse(record) : record
  const events = parsed.events.map((entry, order) => [entry, order]).sort((a, b) => a[0][0] - b[0][0] || a[1] - b[1]).map(([entry]) => entry)
  return { ...parsed, events }
}

/** 記録に残った「キーボードを頼んだ」回数（`inputmode` を `text` にした回数）。 */
export const asked = (record) => parse(record).events.filter(([, name, value]) => name === 'inputmode' && value === 'text').length

/** この `pointerdown`（`index`）から、次の `pointerdown` までの間に、クリップボードへの書き込みがあるか。道具のボタンを押した印。 */
const pressesTool = (events, index) => {
  for (let next = index + 1; next < events.length && events[next][1] !== 'pointerdown'; next++) {
    if (events[next][1] === 'clipboard') return true
  }
  return false
}

/** この `pointerup`（`index`）が、長押しの終わりで、次の押しが道具のボタンか。長押しは、動かさずに 500ms 以上押したもの。 */
const holdsForTool = (events, index) => {
  const [time, , id] = events[index]
  const down = events.slice(0, index).findLast(([, name, own]) => name === 'pointerdown' && own === id)
  if (!down || time - down[0] < 500) return false
  if (events.slice(events.indexOf(down), index).some(([, name, own]) => name === 'pointermove' && own === id)) return false
  const next = events.findIndex(([, name], at) => at > index && name === 'pointerdown')
  return next >= 0 && pressesTool(events, next)
}

/** 記録の終わりの、見えている範囲と canvas の位置。 */
export const lastView = (record) => {
  const entry = parse(record).events.findLast(([, name]) => name === 'vv-resize' || name === 'vv-scroll' || name === 'resize')
  return entry ? entry.slice(1) : null
}

/**
 * `record` を `screen` に流す。`speed` が 2 なら、2倍の速さで流す。
 * 流しながら、1コマごとの `probe` を集めて返す。`played` は、流した出来事の数。
 */
export const replay = async (screen, record, { speed = 1 } = {}) => {
  const { events, screen: size } = parse(record)
  const { page } = screen
  const current = page.viewportSize()
  if (current.width !== size[0] || current.height !== size[1]) await page.setViewportSize({ width: size[0], height: size[1] })
  if (!(await page.evaluate(() => typeof window.keyboard === 'function'))) throw new Error('fakeKeyboard を入れて開いた画面が要る')

  // 指の出来事の時刻は、記録の時刻どおりに決めて渡す。混んだ機械で流すのが遅れても、出来事の間は取ったときと同じになる
  let at = Date.now()
  const touch = (type, fingers) =>
    screen.touch(
      type,
      [...fingers.values()].map(({ id, x, y }) => ({ id, x, y })),
      { timestamp: at / 1000 },
    )
  const fingers = new Map()
  // Safari の pointerId は、CDP が受ける範囲を超える大きな負の数なので、指ごとに 0 から振り直す
  const numbers = new Map()
  const number = (id) => {
    if (!numbers.has(id)) numbers.set(id, numbers.size)
    return numbers.get(id)
  }
  let composing = false

  const act = async ([, name, ...values]) => {
    switch (name) {
      case 'pointerdown':
      case 'pointermove':
      case 'pointerup':
      case 'pointercancel': {
        const [raw, type, x, y] = values
        const id = type === 'touch' ? number(raw) : raw
        if (type === 'touch') {
          if (name === 'pointerdown') {
            fingers.set(id, { id, x, y })
            await touch('touchStart', fingers)
          } else if (name === 'pointermove') {
            if (fingers.has(id)) {
              fingers.set(id, { id, x, y })
              await touch('touchMove', fingers)
            }
          } else if (fingers.delete(id)) {
            await touch(name === 'pointerup' ? 'touchEnd' : 'touchCancel', fingers)
          }
        } else if (type === 'mouse') {
          await page.mouse.move(x, y)
          if (name === 'pointerdown') await page.mouse.down()
          if (name === 'pointerup') await page.mouse.up()
        }
        return
      }
      case 'compositionupdate':
        composing = true
        await screen.compose(LETTER.repeat(values[1]))
        return
      case 'compositionend':
        composing = false
        // 確定した字数。0 なら、取り消し
        await (values[1] > 0 ? screen.commit(LETTER.repeat(values[1])) : screen.compose(''))
        return
      case 'input': {
        const [type, length] = values
        if (composing) return
        if (type === 'insertText' || type === 'insertReplacementText') {
          if (length > 0) await screen.commit(LETTER.repeat(length))
        } else if (type === 'deleteContentBackward') await page.keyboard.press('Backspace')
        else if (type === 'deleteContentForward') await page.keyboard.press('Delete')
        return
      }
      case 'beforeinput':
        // 改行は、アプリが取り消して自分で入れるので、あとの `input` が来ない（Safari の記録）。取る前の出来事から押し直す
        if (!composing && (values[0] === 'insertParagraph' || values[0] === 'insertLineBreak')) await page.keyboard.press('Enter')
        return
      case 'keydown':
        if (KEYS.has(values[0])) await page.keyboard.down(values[0])
        return
      case 'keyup':
        if (KEYS.has(values[0])) await page.keyboard.up(values[0])
        return
      case 'vv-resize':
      case 'vv-scroll': {
        const [top, height, scale, inner] = values
        await page.evaluate(
          ([type, top, height, scale, inner]) => {
            const seen = window.visualViewport
            seen.scale = scale || 1
            seen.hidden = Math.max(0, Math.round(inner - height * seen.scale))
            seen.top = top ?? 0
            seen.dispatchEvent(new Event(type))
          },
          [name === 'vv-resize' ? 'resize' : 'scroll', top, height, scale, inner],
        )
        return
      }
      case 'resize': {
        const height = Math.round(values[3])
        if (height > 0 && height !== page.viewportSize().height) await page.setViewportSize({ width: page.viewportSize().width, height })
        return
      }
    }
  }

  const probes = []
  let running = true
  const collecting = (async () => {
    while (running) probes.push(await screen.probe())
  })()
  let played = 0
  try {
    const began = performance.now()
    const wall = Date.now()
    const first = events.find(([, name]) => REPLAYED.has(name))?.[0] ?? 0
    for (const [index, entry] of events.entries()) {
      if (!REPLAYED.has(entry[1])) continue
      at = wall + (entry[0] - first) / speed
      const left = began + (entry[0] - first) / speed - performance.now()
      if (left > 1) await wait(left) // 残す：記録の時刻どおりに流すこと自体が目的
      // 長押しで選んだ文の道具を、そのあと押している記録は、選ぶのが済むまで指を離さず、道具が描かれるまで次を押さない。
      // 遅い機械では、長押しの時間が来る前に指を離したことになって選べず、次の押しが道具でなく本文に当たり、
      // キーボードを頼む回数が増える（#216）
      if (entry[1] === 'pointerup' && holdsForTool(events, index)) await screen.until((now) => now.start !== now.end || now.toolsX !== undefined)
      if (entry[1] === 'pointerdown' && pressesTool(events, index)) await screen.until((now) => now.toolsX !== undefined)
      await act(entry)
      played++
    }
    await screen.quiet(300) // 流し終えた効果が描かれて、止まるまで待つ
  } finally {
    running = false
    await collecting
  }
  return { probes, played }
}
