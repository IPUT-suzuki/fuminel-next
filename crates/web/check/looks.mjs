// 5つの見た目の部品（見本ページ ?parts）を確かめる（#217）。check.mjs から呼ぶ。
//
// 見た目と明暗は、端末に残した値で選んで開く。切り替えは、ページ上部の切り替えを押して行う。
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { slack } from '../../../scripts/browser/suite.mjs'
import { eventually, Screen, trackTimers } from './browser.mjs'

const LOOKS = ['machine', 'morph', 'cursor', 'margin', 'dot']
const PC = { viewport: { width: 900, height: 640 } }
const PHONE = { viewport: { width: 390, height: 720 }, hasTouch: true }

/** 残しておく値。見た目・明暗・調整（調整は、壊れた値を試すときに渡す）。 */
const stored = ([look, theme, tuning]) => {
  localStorage.setItem('fuminel-look', look)
  localStorage.setItem('fuminel-theme', theme)
  if (tuning !== null) localStorage.setItem('fuminel-tuning', tuning)
}

/** 見本ページを開く。出た誤りは `errors` に入る。 */
const openParts = async (context, init) => {
  const page = await context.newPage()
  const errors = []
  page.on('pageerror', (error) => errors.push(String(error)))
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text())
  })
  await page.addInitScript(trackTimers)
  await page.addInitScript(stored, init)
  // `SLOW=16` で、16分の1の速さの端末をまねる（手元の道具。Chromium だけ）
  if (process.env.SLOW && context.newCDPSession) {
    await (await context.newCDPSession(page)).send('Emulation.setCPUThrottlingRate', { rate: Number(process.env.SLOW) })
  }
  return { page, errors }
}

const ready = async (page, server) => {
  await page.goto(`${server.url}/?parts&check`)
  await page.waitForSelector('#loading', { state: 'detached', timeout: 30000 * slack })
  await page.waitForFunction(() => window.fuminel?.parts_state?.() !== '', undefined, { timeout: 10000 * slack })
}

const state = (page) => page.evaluate(() => window.fuminel.parts_state())
/** 画面を描いた回数 */
const frames = (page) => page.evaluate(() => window.fuminel.parts_paints())
/** 動きの目標が替わった回数。「動いて着く」と「すぐ着く」。描く速さに左右されない。 */
const motions = async (page) => (await page.evaluate(() => window.fuminel.parts_motions())).split(' ').map(Number)

/** 上の切り替え（見た目）の `index` 番目を押す。幅は、ページの左右20pxを除いた分を5つに分ける。 */
const pickLook = async (page, index) => {
  const { width } = page.viewportSize()
  await page.mouse.click(20 + ((width - 40) / 5) * (index + 0.5), 70)
}

/**
 * 描き直しが止まるまで待つ。決まった時間は待たない。次の3つが揃ったら止まったと見なす。
 * - 書体など、返していない頼みが無い（届くと描き直す）
 * - ページの中で読んでいる見た目の書体が無い（返したあと、読み終えて登録するまでに時間がかかり、届くと描き直す）
 * - 時間を置いて起きること（`setTimeout`）が残っていない
 * - 描いた回数が、`quiet` コマ続けて増えない。動きの途中は1コマごとに描いて増え続けるので、着くまで待つことになる。
 */
const calm = async (page, server, quiet = 2) => {
  // 書体が届くと描き直す。届くのを待ってから、描くのが止まるのを見る
  await eventually(() => server.open, (count) => count === 0, '頼んだものがまだ届かない（返していない頼みの数）')
  await eventually(() => page.evaluate(() => window.fuminel.look_fonts_loading()), (count) => count === 0, '見た目の書体を、まだ読んでいる（読んでいる数）')
  // 時間を置いて描き直す続き（動きの待ち、読み直しの待ち）が残っているうちは、止まったと見なさない
  await eventually(() => page.evaluate(() => window.timers()), (count) => count === 0, '時間を置いて起きることが、まだ残っている（頼んだ時間の数）')
  return page.evaluate(
    ([limit, quiet]) =>
      new Promise((done, fail) => {
        const end = performance.now() + limit
        let last = window.fuminel.parts_paints()
        let still = 0
        const look = () => {
          const now = window.fuminel.parts_paints()
          still = now === last ? still + 1 : 0
          last = now
          if (still >= quiet) return done(now)
          if (performance.now() > end) return fail(new Error(`描き直しが止まらない（描いた回数 ${now}）`))
          requestAnimationFrame(look)
        }
        requestAnimationFrame(look)
      }),
    [20000 * slack, quiet],
  )
}

export const checkLooks = async ({ check, server }) => {
  for (const look of LOOKS) {
    await check(`見た目の部品：「${look}」を明暗・パソコン・スマホで開く`, async ({ context }) => {
      for (const theme of ['light', 'dark']) {
        const { page, errors } = await openParts(context, [look, theme, null])
        await ready(page, server)
        assert.equal((await state(page)).split(' ').slice(0, 2).join(' '), `${look} ${theme}`)
        await calm(page, server)
        assert.deepEqual(errors, [], '誤りが出た')
        await page.close()
      }
    }, PC)
    await check(`見た目の部品：「${look}」をスマホで開き、見本が横にはみ出さない`, async ({ context }) => {
      const { page, errors } = await openParts(context, [look, 'dark', null])
      await ready(page, server)
      await calm(page, server)
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), true)
      assert.deepEqual(errors, [])
    }, PHONE)
  }
  await check('見た目の部品：見た目の切り替えを10回続けて押すと、最後に押したものになり、止まったあとは描き直さない', async ({ context }) => {
    const { page, errors } = await openParts(context, ['cursor', 'light', null])
    await ready(page, server)
    await calm(page, server)
    const order = [0, 1, 2, 3, 4, 3, 1, 0, 4, 1]
    for (const index of order) await pickLook(page, index)
    await calm(page, server)
    assert.equal((await state(page)).split(' ')[0], LOOKS[order.at(-1)])
    // 止まったあとに、遅れて描き直さないこと。増えないままの30コマ（60Hz で0.5秒）を見る。描いたら、止まるまで待ち直すので、描いた回数で見分ける
    const before = await frames(page)
    await calm(page, server, 30)
    assert.equal((await frames(page)) - before, 0, '止まったあとにも描いた')
    // 見た目の書体を、重ねてサーバーへ頼まない（2度目からは端末の保存から出る）
    const asked = server.fonts().filter((name) => /^fonts\/(machine|morph|dot)-/.test(name))
    assert.deepEqual(asked, [...new Set(asked)], `見た目の書体を重ねて頼んだ：${asked}`)
    assert.deepEqual(errors, [])
  }, PC)
  await check('見た目の部品：「動きを減らす」では、見た目を替えても動かず、すぐ着く。減らさないときは、動いて着く', async ({ context }) => {
    // 描いたコマを数えると、遅い機械では、動きの途中のコマが1つも描かれず、違いが出ない。動きが始まった回数を、画面から読む
    const change = async (reduced) => {
      const { page } = await openParts(context, ['machine', 'light', null])
      if (reduced) await page.emulateMedia({ reducedMotion: 'reduce' })
      await ready(page, server)
      await calm(page, server)
      const [moved, jumped] = await motions(page)
      await pickLook(page, 2)
      await page.waitForFunction(() => window.fuminel.parts_state().startsWith('cursor'), undefined, { timeout: 15000 * slack })
      await calm(page, server)
      const [movedNow, jumpedNow] = await motions(page)
      await page.close()
      return { moved: movedNow - moved, jumped: jumpedNow - jumped }
    }
    const moving = await change(false)
    const still = await change(true)
    assert.equal(still.moved, 0, `動きを減らしても、${still.moved} か所が動いて着いた`)
    assert.ok(still.jumped > 0, '動きを減らしたとき、すぐ着いたものが無い（見た目が替わっていない）')
    assert.ok(moving.moved > 0, `動きを減らさないのに、動いて着いたものが無い（${JSON.stringify(moving)}）`)
  }, PC)
  await check('見た目の部品：部品ごとに差し替えた見た目の書体も読む（書く画面）', async ({ context }) => {
    // 全体は「cursor」、ボタンだけ「machine」。全体を選び直さなくても、「machine」の書体を頼む
    const init = `(${stored})(${JSON.stringify(['cursor', 'light', 'button=machine'])})`
    const screen = await Screen.open(context, server.url, init)
    await eventually(
      () => server.fonts().filter((name) => name.startsWith('fonts/machine-')),
      (names) => names.length > 0,
      '部品に差し替えた見た目（machine）の書体を頼んでいない',
    )
    // 届いたら登録し、読んでいる数が0に戻る
    await eventually(() => screen.page.evaluate(() => window.fuminel.look_fonts_loading()), (count) => count === 0, '見た目の書体を、まだ読んでいる')
    const asked = server.fonts().filter((name) => name.startsWith('fonts/machine-'))
    assert.deepEqual(asked, [...new Set(asked)], `書体を重ねて頼んだ：${asked}`)
    assert.deepEqual(screen.errors, [])
  }, PC)
  await check('見た目の部品：書体が届かないときも文言が読め、届いたら替わる', async ({ context }) => {
    server.answer = (name) => (name.startsWith('fonts/') && /^fonts\/(dot|machine)-/.test(name) ? 503 : undefined)
    const { page, errors } = await openParts(context, ['dot', 'light', null])
    await ready(page, server)
    assert.equal((await state(page)).split(' ')[0], 'dot')
    // 書体が届かない間は、読み直し続ける。2回以上頼むのを待つ
    const dotTries = () => server.fonts().filter((name) => name.startsWith('fonts/dot-')).length
    const tries = await eventually(dotTries, (count) => count >= 2, '読み直していない（頼んだ回数）')
    server.answer = () => undefined
    await page.waitForFunction(() => true)
    const deadline = Date.now() + 15000 * slack
    for (; ; await wait(500)) { // 状態を見直す間隔
      const names = server.fonts().filter((name) => name.startsWith('fonts/dot-'))
      if (new Set(names).size >= 2 && names.length > tries) break
      assert.ok(Date.now() < deadline, 'ドットの書体を読み直して取れなかった')
    }
    // 通信が通ったあとも、描き続けない
    await calm(page, server)
    assert.deepEqual(errors.filter((error) => !/503/.test(error)), [])
  }, PC)
  await check('見た目の部品：壊れた設定値で開いても始まる（見本ページと書く画面）', async ({ context }) => {
    const garbage = 'accent=zzzzzz,corner=???,motion=,size=large,rail=nothing,,=,x=y'
    const { page, errors } = await openParts(context, ['nonsense', 'light', garbage])
    await ready(page, server)
    assert.equal((await state(page)).split(' ')[0], 'margin', '壊れた見た目の名前が、はじめの見た目にならない')
    await page.close()
    const screen = await Screen.open(context, server.url, `(${stored})(${JSON.stringify(['nonsense', 'dark', garbage])})`)
    assert.equal(await screen.page.evaluate(() => document.documentElement.dataset.look), 'margin')
    assert.deepEqual([...errors, ...screen.errors], [])
  }, PC)
  // スマホ幅の帯：題名のボタンは、保存の札が長い間も、7字ぶんの幅と、指で押せる幅がある
  const TITLE = '夜の図書館の記録帳'
  const needed = 15 * 7 + 16
  for (const look of LOOKS) {
    // 幅は、いちばん狭い360だけ。390は同じ仕組みで、余裕が増えるだけ（#287）
    for (const width of [360]) {
      await check(`見た目の部品：書く画面・スマホ幅${width}・「${look}」：題名が7字ぶん見え、保存中でも指で押せば開く`, async ({ context }) => {
        const init = `(${stored})(${JSON.stringify([look, 'light', null])}); localStorage.setItem('fuminel-direction', 'horizontal')`
        const screen = await Screen.open(context, server.url, init, '&work=work')
        const titleWidth = async () => (await screen.probe()).titleW
        assert.ok((await titleWidth()) >= needed, `書く前の題名の幅が足りない（${await titleWidth()}）`)
        // 書いた直後は「保存しています」で、札がいちばん長い
        await screen.paste('本文のはじまり')
        const busy = await screen.probe()
        assert.ok(busy.titleW >= needed, `保存中の題名の幅が足りない（${busy.titleW}、${busy.status}）`)
        await screen.page.touchscreen.tap(busy.titleX + busy.titleW / 2, busy.titleY + busy.titleH / 2)
        await screen.until((now) => now.titleField !== undefined)
        assert.equal(await screen.text(), '本文のはじまり', '帯の名前を押したのに、本文が変わった')
        // 帯の名前は、今の場面（題名の無い話は話）の名前。押して直すと、その名前が替わる（作品の題名は目次から直す。#468）
        await screen.commit(TITLE)
        await screen.press('Enter')
        await screen.until((now) => now.barName === TITLE && now.status === '保存済み')
        const saved = await screen.probe()
        assert.ok(saved.titleW >= needed, `題名を付けたあとの幅が足りない（${saved.titleW}）`)
        assert.equal(await screen.text(), '本文のはじまり')
      }, { viewport: { width, height: 720 }, hasTouch: true })
    }
  }
}
