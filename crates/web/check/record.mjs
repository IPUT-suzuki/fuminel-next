// `?record`（crates/web/www/record.js）が、iPhone で起きたことを書き留めて取り出せること、本文の文字を入れないこと、
// 取った記録を流せることを確かめる（#162）。check.mjs から呼ぶ。
//
// 操作と端末の表（スマホは指と変換だけで動かす。足りない出来事は、理由を書いたうえで別の方法で出す）
//
// | 操作                           | パソコン・縦書き | パソコン・横書き | スマホ・縦書き | スマホ・横書き |
// | 押す・長押し・なぞる・打つ・変換・キーボード・コピー・貼り付け | 打てるだけ（下） | 対象外：指と変換の記録なので | 種類の表 | 種類の表 |
// | 本文・題名・クリップボードの文字が入らない | 対象外：同じ処理 | 対象外：同じ処理 | 目印 | 目印（題名はここだけ） |
// | 記録をコピー・窓                  | 対象外：同じ処理 | 対象外：同じ処理 | ボタンと窓 | ボタンと窓 |
// | 取った記録を流す                  | 対象外：指の記録なので | 対象外：指の記録なので | 流す | 流す |
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { setTimeout as wait } from 'node:timers/promises'
import { eventually, fakeKeyboard, keyboard, Screen, TITLE_AT } from './browser.mjs'
import { asked, lastView, parse, replay } from './replay.mjs'

const KEYBOARD = 300
// 記録の道具は、書き方で動きが変わらない。縦書きだけ（#287）
const LAYOUTS = [['縦書き', true]]
/** 本文・題名・クリップボード・エラーに入れる、記録に出てはいけない目印。 */
const MARKS = { body: '秘密の本文Xq7', composing: 'ひみつへんかん', title: '秘密の題名Zk3', board: '秘密の貼り付けWm5', message: '秘密のエラーVn9', key: 'Himitsu' }
const SECRET_PARTS = ['秘密', 'Xq7', 'ひみつ', 'Zk3', 'Wm5', 'Vn9', 'Himitsu']

/**
 * クリップボードを、`window.gate.deny`（'read'・'write'・'both'）で断らせられるようにする。
 * 記録より先に入れるので、記録は、断られた答えを見る。
 */
const gate = () => {
  window.gate = { deny: '' }
  const clipboard = navigator.clipboard
  for (const [method, kind] of [['read', 'read'], ['readText', 'read'], ['write', 'write'], ['writeText', 'write']]) {
    const original = clipboard[method].bind(clipboard)
    clipboard[method] = async (...args) => {
      if (window.gate.deny === 'both' || window.gate.deny === kind) throw new DOMException('断った', 'NotAllowedError')
      return original(...args)
    }
  }
}
const init = (vertical) =>
  `localStorage.setItem('fuminel-direction', '${vertical ? 'vertical' : 'horizontal'}');(${fakeKeyboard})();(${gate})()`

const dump = async (screen) => JSON.parse(await screen.page.evaluate(() => window.fuminelRecord()))
const names = (record) => new Set(record.events.map(([, name]) => name))
const touching = (screen) => (type, ...points) => screen.touch(type, points)
const tap = async (screen, [x, y]) => {
  const touch = touching(screen)
  await Promise.all([touch('touchStart', [x, y]), touch('touchEnd')])
  await screen.settle()
}
const hold = async (screen, [x, y], time = 800) => {
  const touch = touching(screen)
  await touch('touchStart', [x, y])
  await wait(time) // 残す：押している長さそのものが入力
  await touch('touchEnd')
  await screen.settle()
}
/** 指で、間を空けて動かす。`pointermove` は 100 ミリ秒に1件なので、動きの間を空ける。 */
const slide = async (screen, [x, y], [dx, dy]) => {
  const touch = touching(screen)
  await touch('touchStart', [x, y])
  for (let i = 1; i <= 6; i++) {
    await touch('touchMove', [x + (dx * i) / 6, y + (dy * i) / 6])
    await wait(130) // 残す：動きの間隔。`pointermove` は 100 ミリ秒に1件しか記録されないので、それより空けること自体が入力
  }
  await touch('touchEnd')
  await screen.settle()
}
/** 1字分の大きさ。カーソルを1字動かして測る。 */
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
/** 長押しで単語を選び、帯が出るまで待つ。 */
const select = async (screen, pitch) => {
  const now = await screen.probe()
  await hold(screen, after(now, pitch, 1))
  return screen.until((now) => now.end > now.start && now.toolCount > 0)
}
/** 選んだときの帯の `index` 番目（2:コピー 3:切り取り 4:貼り付け）を押す。 */
const useTool = async (screen, now, index) => {
  assert.ok(now[`tool${index}X`] > 0, `帯の ${index} 番目が無い：${JSON.stringify(now)}`)
  await tap(screen, [now[`tool${index}X`], now[`tool${index}Y`]])
  await screen.quiet(300)
}
const button = (screen) =>
  screen.page.evaluate(() => {
    const element = document.getElementById('record-copy')
    const { left, top, right, bottom, width, height } = element.getBoundingClientRect()
    return { left, top, right, bottom, width, height, text: element.textContent, x: left + width / 2, y: top + height / 2 }
  })
const sizes = (screen, selector) =>
  screen.page.evaluate(
    (selector) => [...document.querySelectorAll(`${selector}, ${selector} *`)].map((element) => parseFloat(getComputedStyle(element).fontSize)),
    selector,
  )
/** アプリより後に付ける聞き手で、画面に届いた指の出来事を数える。ボタンと窓の上のものは、届かないはず。 */
const watchApp = (screen) =>
  screen.page.evaluate(() => {
    window.reached = []
    for (const type of ['pointerdown', 'pointerup', 'touchstart', 'touchend', 'mousedown', 'mouseup', 'click', 'focusin']) {
      for (const target of [window, document]) target.addEventListener(type, () => window.reached.push(type), true)
    }
  })
const reached = (screen) => screen.page.evaluate(() => window.reached.splice(0))
const board = (screen) => screen.page.evaluate(() => navigator.clipboard.readText())

/** 打った名前が、名前のあるキーか「字」だけ。 */
const assertKeys = (record) => {
  for (const [, name, value] of record.events.filter(([, name]) => name === 'keydown' || name === 'keyup')) {
    assert.ok(value === '字' || /^[A-Z][A-Za-z0-9]+$/.test(value), `${name} に名前以外が入っている：${value}`)
  }
}
const assertNoSecrets = (text, where) => {
  for (const part of SECRET_PARTS) assert.ok(!text.includes(part), `${where}に「${part}」が入っている`)
}

/**
 * 取る操作。押す・長押し・なぞる・キーボードの出し入れ・変換・コピーを、指と変換だけで流す。
 * 本文は `SAMPLE` を入れて開き直したもの。`pitch` は 1字の大きさ。
 */
// 操作の間は、記録に残る時刻の間隔になる。画面が描くのを止めている長さ（以上）で空ける。混んだ機械では、画面が追いつくまで延びる
export const play = async (screen, { vertical, pitch }) => {
  const first = await screen.probe()
  await tap(screen, after(first, pitch, 8))
  await screen.quiet(700)
  await keyboard(screen, KEYBOARD)
  if (vertical) await screen.until((now) => now.split === 1)
  await screen.commit('あ')
  await screen.quiet(200)
  await screen.compose('かな')
  await screen.quiet(200)
  await screen.commit('かな')
  await screen.quiet(300)
  const chosen = await select(screen, pitch)
  await useTool(screen, chosen, 2)
  await screen.quiet(300)
  await tap(screen, after(first, pitch, 14))
  await screen.quiet(600)
  await slide(screen, vertical ? [150, 300] : [200, 500], vertical ? [100, 0] : [0, -120])
  await screen.quiet(400)
  await keyboard(screen, 0)
  await screen.quiet(300)
}

/** 本文を入れて保存し、閉じてから、`?record` を付けて開き直す。始めた時の字数が、入れた本文の字数になる。 */
export const reopen = async (context, url, vertical, text) => {
  const plain = await Screen.open(context, url, init(vertical), '')
  await plain.paste(text)
  await plain.saved()
  await plain.page.close()
  const screen = await Screen.open(context, url, init(vertical), '&record')
  await screen.until((now) => now.mode === 'Writable')
  return screen
}

export const checkRecord = async ({ check, server, PHONE, SAMPLE, asksKeyboard }) => {
  const url = () => server.url
  const open = (context, vertical, query = '&record') => Screen.open(context, url(), init(vertical), query)

  for (const [direction, vertical] of LAYOUTS) {
    const name = `記録・スマホ・${direction}`

    await check(`${name}：押す・長押し・なぞる・打つ・変換・キーボード・コピー・貼り付けをすると、表の種類がすべて記録にある`, async ({ context }) => {
      const screen = await open(context, vertical)
      await screen.paste(SAMPLE)
      const pitch = await pitchOf(screen, vertical)
      // 押す。キーボードを頼み、入力欄の焦点が動く
      await tap(screen, after(await screen.probe(), pitch, 8))
      assert.ok(await asksKeyboard(screen))
      await keyboard(screen, KEYBOARD)
      if (vertical) await screen.until((now) => now.split === 1)
      await screen.quiet(700)
      // 打つ・変換
      await screen.commit('あ')
      await screen.compose('かな')
      await screen.commit('かな')
      await screen.press('Enter')
      // 長押しで選び、コピーして、貼り付ける
      const chosen = await select(screen, pitch)
      await useTool(screen, chosen, 2)
      // 写せたあとは「コピーしました」に替わって消える。選んだ所を押すと、帯がまた出る
      const gone = await screen.until((now) => now.copied === 0 && now.toolCount === 0)
      await screen.quiet(500) // 前の押しと続けて数えない
      await tap(screen, [gone.bandX, gone.bandY])
      await useTool(screen, await screen.until((now) => now.toolCount > 0), 4)
      // なぞる。動きは 100 ミリ秒に1件なので、間を空けて動かす
      await slide(screen, vertical ? [150, 300] : [200, 500], vertical ? [100, 0] : [0, -120])
      // 指がシステムに取り消される
      const touch = touching(screen)
      await touch('touchStart', [200, 400])
      await touch('touchCancel')
      // アプリは指の `click` を出させないので、マウスで出す
      await screen.page.mouse.click(100, 30)
      // 見えている範囲の動き
      await screen.page.evaluate(() => window.glitch(12, 60))
      await screen.quiet(150)
      await screen.page.setViewportSize({ width: 390, height: 700 })
      await screen.page.setViewportSize({ width: 390, height: 720 })
      await screen.page.evaluate(() => window.dispatchEvent(new Event('orientationchange')))
      await keyboard(screen, 0)
      // 呼び出しと答え。アプリが使わない種類は、ページから直に呼ぶ
      await screen.page.evaluate(async () => {
        await navigator.clipboard.writeText('ひとこと')
        await navigator.clipboard.readText()
        await navigator.clipboard.read()
        await navigator.clipboard.write([new ClipboardItem({ 'text/plain': new Blob(['ひとこと'], { type: 'text/plain' }) })])
        document.querySelector('textarea').blur()
        document.dispatchEvent(new Event('visibilitychange'))
        window.dispatchEvent(new PageTransitionEvent('pagehide'))
        window.dispatchEvent(new ErrorEvent('error', { error: new TypeError('x') }))
        window.dispatchEvent(new PromiseRejectionEvent('unhandledrejection', { promise: Promise.resolve(), reason: new TypeError('y') }))
      })
      const record = await dump(screen)
      const seen = names(record)
      for (const wanted of [
        'pointerdown', 'pointermove', 'pointerup', 'pointercancel', 'touchstart', 'touchend', 'touchcancel', 'click',
        'keydown', 'keyup', 'beforeinput', 'input', 'compositionstart', 'compositionupdate', 'compositionend',
        'focusin', 'focusout', 'inputmode', 'focus()', 'blur()', 'vv-resize', 'vv-scroll', 'resize', 'orientation',
        'clipboard', 'page', 'error', 'rejection',
      ]) {
        assert.ok(seen.has(wanted), `「${wanted}」が記録に無い：${[...seen].join(' ')}`)
      }
      const methods = new Set(record.events.filter(([, name]) => name === 'clipboard').map(([, , method]) => method))
      assert.deepEqual([...methods].sort(), ['read', 'readText', 'write', 'writeText'])
      // 頭の情報と、全部が [ミリ秒, 種類, 値…] の形
      assert.equal(record.version, 1)
      assert.deepEqual(record.screen, [390, 720])
      assert.equal(record.dpr, 1)
      assert.equal(record.direction, vertical ? 'vertical' : 'horizontal')
      assert.ok(record.browser.startsWith('Chrome'), record.browser)
      assert.equal(record.startChars, 0)
      assert.equal(record.endChars, (await screen.text()).length)
      let before = 0
      for (const entry of record.events) {
        assert.ok(Number.isInteger(entry[0]) && typeof entry[1] === 'string', JSON.stringify(entry))
        assert.ok(entry[0] >= before, `時刻が戻っている：${JSON.stringify(entry)}`)
        before = entry[0]
      }
      // 呼び出しが、どの出来事の処理の中だったかと、ユーザー操作の有無、かかった時間、成功
      const pasted = record.events.find(([, name, method]) => name === 'clipboard' && method === 'read')
      assert.deepEqual(pasted.slice(6, 8).map((value) => typeof value), ['number', 'string'])
      assert.equal(pasted[7], 'ok')
      assertKeys(record)
      // 動いている間の指の位置が、間引かれて残る
      const moves = record.events.filter(([, name]) => name === 'pointermove')
      assert.ok(moves.length >= 3 && moves.length <= 12, `なぞった動きが ${moves.length} 件`)
      assert.deepEqual(screen.errors, [])
    }, PHONE)

    await check(`${name}：本文・題名・クリップボード・エラーの文に目印を入れて操作しても、取り出した記録に目印が1つも無い`, async ({ context }) => {
      const screen = await open(context, vertical)
      await screen.paste(SAMPLE)
      const pitch = await pitchOf(screen, vertical)
      const first = await screen.probe()
      // 題名（横書きだけ。縦書きは題名の場所が違う）
      if (!vertical) {
        await screen.page.mouse.click(...TITLE_AT)
        await screen.settle()
        await screen.press('Control+a')
        assert.notEqual((await screen.probe()).titleField, undefined, '題名の欄が開かない')
        await screen.commit(MARKS.title)
        await screen.compose('へんかん')
        await screen.press('Enter')
        await screen.settle()
      }
      await tap(screen, after(first, pitch, 8))
      await keyboard(screen, KEYBOARD)
      // 本文：打つ・変換・1字ずつのキー
      await screen.commit(MARKS.body)
      await screen.compose(MARKS.composing)
      await screen.commit(MARKS.composing)
      for (const key of ['Q', 'z', '7', 'X', 'q']) await screen.press(key)
      // 打った単語が、キーの名前にそのまま入るキーボード
      await screen.page.evaluate((key) => document.body.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true })), MARKS.key)
      // クリップボード：貼り付けの中身と、直に読み書きしたもの
      await screen.page.evaluate((text) => navigator.clipboard.writeText(text), MARKS.board)
      const chosen = await select(screen, pitch)
      await useTool(screen, chosen, 4)
      assert.ok((await screen.text()).includes(MARKS.board), '目印を貼り付けられていない')
      await screen.page.evaluate(() => navigator.clipboard.readText())
      // エラーの文
      await screen.page.evaluate((message) => {
        window.dispatchEvent(new ErrorEvent('error', { message, error: new TypeError(message) }))
        window.dispatchEvent(new PromiseRejectionEvent('unhandledrejection', { promise: Promise.resolve(), reason: new Error(message) }))
      }, MARKS.message)
      const direct = await dump(screen)
      assertNoSecrets(JSON.stringify(direct), '記録')
      assert.ok(!JSON.stringify(direct).includes('吾輩'), '本文が入っている')
      assertKeys(direct)
      assert.ok(direct.events.filter(([, name]) => name === 'keydown').some(([, , value]) => value === '字'), '1字のキーが「字」にならない')
      // 「記録をコピー」で取り出したものにも無い
      const { x, y } = await button(screen)
      await tap(screen, [x, y])
      await eventually(async () => (await button(screen)).text, (text) => text === 'コピーしました', '記録をコピーしても、「コピーしました」に替わらない')
      const copied = await board(screen)
      assertNoSecrets(copied, 'コピーした記録')
      assert.ok(!copied.includes('吾輩'))
      assert.deepEqual(screen.errors, [])
    }, PHONE)

    await check(`${name}：クリップボードを断られると、断られた名前（NotAllowedError）と、頼んだ状況が記録に残る`, async ({ context }) => {
      const screen = await open(context, vertical)
      await screen.paste(SAMPLE)
      const pitch = await pitchOf(screen, vertical)
      await screen.page.evaluate(() => (window.gate.deny = 'both'))
      const chosen = await select(screen, pitch)
      await useTool(screen, chosen, 2)
      await useTool(screen, await screen.probe(), 4)
      const record = await dump(screen)
      const denied = record.events.filter(([, name, , , , , , result]) => name === 'clipboard' && result === 'NotAllowedError')
      const methods = new Set(denied.map(([, , method]) => method))
      assert.ok([...methods].some((method) => method.startsWith('read')), `読みの断りが無い：${JSON.stringify(denied)}`)
      assert.ok([...methods].some((method) => method.startsWith('write')), `書きの断りが無い：${JSON.stringify(denied)}`)
      for (const [, , , count, context, active, ms] of denied) {
        assert.equal(typeof context, 'string')
        assert.ok([0, 1].includes(active))
        assert.ok(Number.isInteger(ms) && ms >= 0)
        assert.ok(Number.isInteger(count))
      }
      // 断られても、続けて書ける
      await screen.page.evaluate(() => (window.gate.deny = ''))
      await screen.commit('あ')
      assert.ok((await screen.text()).includes('あ'))
      assert.deepEqual(screen.errors, [])
    }, PHONE)

    await check(`${name}：「記録をコピー」を押しても、本文のカーソルは動かず、記録にその操作は無く、コピーした中身は押す前までの記録になる`, async ({ context }) => {
      const screen = await open(context, vertical)
      await screen.paste(SAMPLE)
      const pitch = await pitchOf(screen, vertical)
      await tap(screen, after(await screen.probe(), pitch, 8))
      await keyboard(screen, KEYBOARD)
      if (vertical) await screen.until((now) => now.split === 1)
      await screen.quiet(700)
      assert.ok(await asksKeyboard(screen))
      const before = await dump(screen)
      const head = (await screen.probe()).head
      await watchApp(screen)
      // 位置・大きさ・字の大きさ。キーボードに隠れない、見えている範囲の左下
      const box = await button(screen)
      assert.equal(box.left, 0)
      assert.ok(Math.abs(box.bottom - (720 - KEYBOARD)) < 1, `左下にない ${box.bottom}`)
      assert.ok(box.width >= 44 && box.height >= 44, `小さい ${box.width}×${box.height}`)
      assert.ok((await sizes(screen, '#record-copy')).every((size) => size >= 12))
      assert.equal(box.text, '記録をコピー')
      // 指を置いて、外へずらして離すと、何も起きない
      const touch = touching(screen)
      await touch('touchStart', [box.x, box.y])
      await touch('touchMove', [box.x + 120, box.y - 120])
      await touch('touchEnd')
      await wait(300) // 残す：何も起きないことを、時間をおいて見る間
      assert.equal((await button(screen)).text, '記録をコピー', 'ずらして離したのに効いた')
      // 押す
      await tap(screen, [box.x, box.y])
      await eventually(async () => (await button(screen)).text, (text) => text === 'コピーしました', '押しても、「コピーしました」に替わらない')
      assert.deepEqual(await reached(screen), [], 'ボタンの上の操作が、画面に届いた')
      assert.equal((await screen.probe()).head, head, 'カーソルが動いた')
      assert.ok(await asksKeyboard(screen), 'キーボードを頼むのをやめた')
      // 試験自身が読むクリップボードも記録に入るので、先に記録を取る
      const afterPress = await dump(screen)
      assert.deepEqual(afterPress.events, before.events, '記録に、ボタンを押した操作が入っている')
      const copied = JSON.parse(await board(screen))
      assert.deepEqual(copied.events, before.events, 'コピーした記録が、押す前までのものと違う')
      // 2秒で戻る
      await eventually(async () => (await button(screen)).text, (text) => text === '記録をコピー', '2秒たっても、「記録をコピー」に戻らない')
      // 10回続けて押す
      for (let i = 0; i < 10; i++) await tap(screen, [box.x, box.y])
      await eventually(async () => (await button(screen)).text, (text) => text === 'コピーしました', '10回押しても、「コピーしました」に替わらない')
      assert.equal(await screen.page.evaluate(() => document.querySelectorAll('#record-window').length), 0)
      // 試験が読んだクリップボード（readText）は、記録に入るので除く。ボタンが書いたものは、入らない
      const mine = (record) => record.events.filter(([, name, method]) => name !== 'clipboard' || method !== 'readText')
      assert.deepEqual(mine(await dump(screen)), mine(before), '10回押して、記録が増えた')
      assert.deepEqual(await reached(screen), [], '10回の操作が、画面に届いた')
      // 聞き手が働いていることも確かめる。ボタンの外を押せば届く
      await tap(screen, after(await screen.probe(), pitch, 12))
      assert.ok((await reached(screen)).includes('touchstart'), '聞き手が働いていない')
      await screen.commit('あ')
      assert.ok((await screen.text()).includes('あ'), '押したあと、書けない')
      assert.deepEqual(screen.errors, [])
    }, PHONE)

    await check(`${name}：コピーを断られると、記録を全部選んだ窓が出て、閉じるで消え、押している間も本文は動かない`, async ({ context }) => {
      const screen = await open(context, vertical)
      await screen.paste(SAMPLE)
      const pitch = await pitchOf(screen, vertical)
      await tap(screen, after(await screen.probe(), pitch, 8))
      await keyboard(screen, KEYBOARD)
      await screen.quiet(700)
      const head = (await screen.probe()).head
      await screen.page.evaluate(() => (window.gate.deny = 'write'))
      await watchApp(screen)
      const { x, y } = await button(screen)
      // 続けて押しても、窓は1つ
      for (let i = 0; i < 3; i++) await tap(screen, [x, y])
      await screen.page.waitForSelector('#record-window')
      await screen.quiet(200)
      const shown = await screen.page.evaluate(() => {
        const field = document.getElementById('record-text')
        const { left, top, right, bottom } = document.getElementById('record-window').getBoundingClientRect()
        const visible = window.visualViewport
        return {
          windows: document.querySelectorAll('#record-window').length,
          value: field.value,
          start: field.selectionStart,
          end: field.selectionEnd,
          active: document.activeElement === field,
          box: { left, top, right, bottom },
          seen: [visible.offsetTop, visible.height],
          close: document.getElementById('record-close').getBoundingClientRect().height,
        }
      })
      assert.equal(shown.windows, 1)
      assert.deepEqual([shown.start, shown.end], [0, shown.value.length], '全部が選ばれていない')
      assert.ok(shown.active, '選んだ欄に焦点が無い')
      assert.equal(JSON.parse(shown.value).version, 1)
      assert.ok(shown.box.left >= 0 && shown.box.right <= 390 && shown.box.top >= shown.seen[0] && shown.box.bottom <= shown.seen[0] + shown.seen[1], `見えている所に収まらない ${JSON.stringify(shown)}`)
      assert.ok(shown.close >= 44, `「閉じる」が小さい ${shown.close}`)
      assert.ok((await sizes(screen, '#record-window')).every((size) => size >= 12))
      assertNoSecrets(shown.value, '窓の記録')
      assert.ok(!shown.value.includes('吾輩'))
      assert.ok(!(await button(screen)).text.includes('コピーしました'), '断られたのに「コピーしました」と出た')
      // 閉じる
      const close = await screen.page.evaluate(() => {
        const { left, top, width, height } = document.getElementById('record-close').getBoundingClientRect()
        return [left + width / 2, top + height / 2]
      })
      await tap(screen, close)
      await screen.page.waitForSelector('#record-window', { state: 'detached' })
      assert.equal(await screen.page.$('#record-window'), null)
      assert.deepEqual((await reached(screen)).filter((type) => type !== 'focusin'), [], 'ボタンと窓の上の操作が、画面に届いた')
      // 本文のカーソルは動かず、押した操作は記録に無い
      await screen.page.evaluate(() => (window.gate.deny = ''))
      assert.equal((await screen.probe()).head, head, 'カーソルが動いた')
      const record = await dump(screen)
      const touches = record.events.filter(([, name, , , px, py]) => name.startsWith('touch') && Math.abs(px - x) < 5 && Math.abs(py - y) < 5)
      assert.deepEqual(touches, [], '記録に、ボタンの上の指が入っている')
      // 窓を出すと、本文の入力欄から焦点が移る。押し直して、書ける状態に戻す
      await tap(screen, after(await screen.probe(), pitch, 8))
      await screen.commit('あ')
      assert.ok((await screen.text()).includes('あ'))
      assert.deepEqual(screen.errors, [])
    }, PHONE)
  }

  await check('記録・スマホ・縦書き：出来事を1万回起こしても、残るのは3,000件以内で、新しいほうが残る。記録の間も、書ける', async ({ context }) => {
    const screen = await open(context, true)
    await screen.paste(SAMPLE)
    await screen.page.evaluate(() => {
      for (let i = 0; i < 10000; i++) window.dispatchEvent(new PointerEvent('click', { pointerId: i }))
    })
    const record = await dump(screen)
    assert.ok(record.events.length <= 3000 && record.events.length >= 2990, `${record.events.length}件`)
    const ids = record.events.filter(([, name]) => name === 'click').map(([, , id]) => id)
    assert.equal(ids.at(-1), 9999, '新しいほうが残っていない')
    assert.ok(ids[0] >= 7000, `古いものが残っている：${ids[0]}`)
    assert.ok(record.dropped >= 7000, `捨てた数 ${record.dropped}`)
    const pitch = await pitchOf(screen, true)
    await tap(screen, after(await screen.probe(), pitch, 8))
    await screen.commit('い')
    assert.ok((await screen.text()).includes('い'))
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check('記録・スマホ：記録をしている間も、10回続けて押して字が入り、変換の途中で記録を取り出しても、変換が続く', async ({ context }) => {
    const screen = await open(context, true)
    await screen.paste(SAMPLE)
    const pitch = await pitchOf(screen, true)
    await screen.press('Control+End')
    const length = (await screen.text()).length
    for (let i = 0; i < 10; i++) {
      await tap(screen, after(await screen.probe(), pitch, 8))
      await screen.commit('あ')
    }
    assert.equal((await screen.text()).length, length + 10, '連打で字が欠けた')
    // 変換の途中で、記録を取り出す
    await screen.compose('かな')
    const { x, y } = await button(screen)
    await tap(screen, [x, y])
    await eventually(async () => (await button(screen)).text, (text) => text === 'コピーしました', '変換の途中で押しても、「コピーしました」に替わらない')
    assert.ok(await asksKeyboard(screen), '変換の途中で、入力欄から焦点が外れた')
    await screen.commit('かな')
    const text = await screen.text()
    assert.equal(text.length, length + 12)
    assert.ok(text.includes('かな'))
    assert.ok(!text.includes('コピー'))
    assert.deepEqual(screen.errors, [])
  }, PHONE)

  await check('記録・パソコン・縦書き：?record を付けても、打った字が入り、キーの名前が記録に残る', async ({ context }) => {
    const screen = await open(context, true)
    await screen.paste(SAMPLE)
    await screen.page.mouse.click(300, 300)
    await screen.press('Control+End')
    const length = (await screen.text()).length
    await screen.page.keyboard.type('abc')
    await screen.press('Enter', 'Backspace')
    assert.equal((await screen.text()).length, length + 3)
    const record = await dump(screen)
    const keys = record.events.filter(([, name]) => name === 'keydown').map(([, , key]) => key)
    for (const wanted of ['字', 'Enter', 'Backspace']) assert.ok(keys.includes(wanted), `${wanted} が無い：${keys}`)
    assertKeys(record)
    assert.ok(!JSON.stringify(record).includes('"a"'))
    assert.deepEqual(screen.errors, [])
  })

  await check('記録：?record を付けないと、record.js を読まず、ボタンも出さず、読むファイルは付けるときから record.js を引いたもの', async ({ context }) => {
    // 1度開いて、フォントを端末に控えさせる。控えがあるときの頼みで比べる
    const warm = await Screen.open(context, url(), init(true), '')
    server.reset()
    const plain = await Screen.open(context, url(), init(true), '')
    assert.equal(await plain.page.$('#record-copy'), null)
    assert.ok(!server.asked.includes('record.js'), 'record.js を読んでいる')
    assert.equal(await plain.page.evaluate(() => typeof window.fuminelRecord), 'undefined')
    const without = server.asked.filter((name) => name !== 'favicon.ico')
    server.reset()
    const recording = await Screen.open(context, url(), init(true), '&record')
    assert.ok(server.asked.includes('record.js'))
    assert.deepEqual(server.asked.filter((name) => name !== 'record.js' && name !== 'favicon.ico'), without)
    assert.deepEqual([...warm.errors, ...plain.errors, ...recording.errors], [])
  }, PHONE)

  // 取った記録を流す。記録は、同じ本文を入れて開き直した画面に流す（Chromium で取った横書きの記録は、書き方で変わらないので流さない）
  for (const [direction, vertical] of LAYOUTS) {
    await check(`記録・流す・スマホ・${direction}：Chromium で取った記録を流すと、終わりの画面の位置・字数・キーボードを頼んだ回数が、取ったときと同じ`, async ({ context }) => {
      const taken = parse(await readFile(new URL(`./records/162-${vertical ? 'vertical' : 'horizontal'}.json`, import.meta.url), 'utf8'))
      assert.equal(taken.direction, vertical ? 'vertical' : 'horizontal')
      const screen = await reopen(context, url(), vertical, SAMPLE)
      const { probes, played } = await replay(screen, taken)
      assert.ok(played >= 20, `流した出来事が ${played} 件`)
      assert.ok(probes.length >= 20, `1コマごとの値が ${probes.length} 件`)
      const again = await dump(screen)
      assert.equal(again.startChars, taken.startChars)
      assert.equal(again.endChars, taken.endChars, '字数が違う')
      assert.deepEqual(lastView(again), lastView(taken), '終わりの画面の位置が違う')
      assert.equal(asked(again), asked(taken), 'キーボードを頼んだ回数が違う')
      // 途中の画面は、はみ出さない
      for (const now of probes) assert.ok(now.caretX === undefined || (now.caretX >= -1 && now.caretX <= 391), `カーソルが横にはみ出した ${now.caretX}`)
      assert.deepEqual(screen.errors, [])
    }, PHONE)
  }

  // オーナーの iPhone（Safari 27.2・縦書き）で取った記録。取ったときの画面の大きさ（390×699）で開く：開いたあとに高さを変えても canvas の高さが付いてこないため。本文の文字は入っていない（字数と、キーの名前だけ）。取ったときの始めの字数と同じ長さの本文を入れて流す
  await check('記録・流す・スマホ・縦書き：iPhone（Safari）で取った記録を流すと、字数・終わりの画面の位置・キーボードを頼んだ回数が、取ったときと同じ', async ({ context }) => {
    const text = await readFile(new URL('./records/162-iphone-safari-vertical.json', import.meta.url), 'utf8')
    const taken = parse(text)
    assert.equal(taken.direction, 'vertical')
    assert.match(taken.browser, /^Safari/)
    // 本文の文字が、記録に入っていない。入っているのは、決まった名前と、伏せた字だけ
    const words = new Set()
    const walk = (value) => (typeof value === 'string' ? words.add(value) : Array.isArray(value) && value.forEach(walk))
    walk(taken.events)
    for (const word of words) assert.ok(/^[A-Za-z()-]*$/.test(word) || word === '字', `本文らしい文字が入っている：${word}`)
    const screen = await reopen(context, url(), true, 'あ'.repeat(taken.startChars))
    const { probes, played } = await replay(screen, taken)
    assert.ok(played >= 20, `流した出来事が ${played} 件`)
    assert.ok(probes.length >= 20, `1コマごとの値が ${probes.length} 件`)
    const again = await dump(screen)
    assert.equal(again.startChars, taken.startChars)
    assert.equal(again.endChars, taken.endChars, '字数が違う')
    assert.deepEqual(lastView(again), lastView(taken), '終わりの画面の位置が違う')
    assert.equal(asked(again), asked(taken), 'キーボードを頼んだ回数が違う')
    assert.deepEqual(screen.errors, [])
  }, { ...PHONE, viewport: { width: 390, height: 699 } })
}
