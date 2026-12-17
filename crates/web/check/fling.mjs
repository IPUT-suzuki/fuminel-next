// スマホで、払って離したあとの、最初の1回の押しが効く試験（#174、#187、#189）。check.mjs から呼ぶ。
//
// 指をすばやく動かして離すと、送りに「勢い」が残る。送るものが無い所（ボタン、始めや終わりに着いた本文）では、
// 勢いだけが見えないまま残り、次の1回の押しが、その勢いを止めるだけで終わっていた。
// 本文が勢いで動いている間は、本文の外にある上の帯のボタンも、1回で効く（#189）。
// 勢いで動いている間に打つ・変換・消す・元に戻すと、カーソルが見え続け、送りが止まる（#212）。
// スマホだけを、指（touch）で動かす。パソコンには指の勢いが無い。
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { eventually, fakeKeyboard, keyboard } from './browser.mjs'
import { slack } from '../../../scripts/browser/suite.mjs'
import { BLANK, calm, choose, direction, ENVS, hand, menuOpen, ordinary, prepare, SAMPLE, toolSpot, touching } from './misuse.mjs'

/** 払って離してから、押すまでの時間。勢いはまだ1秒以上残っている。勢いが残っている間に押すこと自体が試験の前提なので、決まった間のまま残す。 */
const SOON = 120
/** 横書きで払った勢いが、本文の終わりに着いて尽きないだけの長さ（5回分だと、勢いが0.8秒で尽きる。10回分なら、勢いが自然に弱まるまで3秒ほど続く） */
const LONG = `${SAMPLE}\n`.repeat(10)

/** `from` から `to` へ、指を動かしながら離す。離すときの指は、止まっていない。 */
const fling = async (screen, [x, y], [tx, ty], steps = 8) => {
  // 混んだ機械では、送るのが遅れて、指の動きの間が開く。返事を待たずに送り、出来事の時刻も10ミリ秒おきに決めて渡す。
  // 画面が止まっても、出来事は順に溜まって続けて届く（返事を待つと、止まった間に間が開き、止めてから離したことになる）
  const began = Date.now() / 1000
  let index = 0
  const sent = []
  const touch = (type, ...points) =>
    sent.push(screen.touch(type, points, { timestamp: began + (index++ * 10) / 1000 }))
  touch('touchStart', [x, y])
  for (let i = 1; i <= steps; i++) {
    await wait(10) // 残す：指の動きの間隔。10ミリ秒おきの動きが、勢いの付く速さの入力
    touch('touchMove', [x + ((tx - x) * i) / steps, y + ((ty - y) * i) / steps])
  }
  touch('touchEnd')
  await Promise.all(sent)
}

/** 本文が、`ms` ミリ秒のあいだ動かなくなるまで待つ。 */
const still = async (screen, ms = 300) => {
  const limit = Date.now() + 30_000
  let last = (await screen.probe()).layout
  let since = Date.now()
  while (Date.now() - since < ms) {
    assert.ok(Date.now() < limit, '本文が動き続けている')
    await wait(50) // 状態を見直す間隔
    const now = (await screen.probe()).layout
    if (now !== last) [last, since] = [now, Date.now()]
  }
}

/** 押したあと、本文が止まっている。 */
const assertStopped = async (screen, what) => {
  await calm(screen)
  const stopped = (await screen.probe()).layout
  await wait(300) // 残す：止まったままであることを、時間をおいて見る間
  assert.equal((await screen.probe()).layout, stopped, `${what}：押しても、送りが止まらない`)
}

/** 指の動きを受ける処理を、`ms` ミリ秒かかるようにする。混んだ機械で、処理が出来事より遅れる様子を作る（混み具合に任せない） */
const slowMoves = (screen, ms) =>
  screen.page.evaluate((ms) => {
    window.__slowMove = () => {
      const end = performance.now() + ms
      while (performance.now() < end);
    }
    window.addEventListener('pointermove', window.__slowMove, true)
  }, ms)
const fastMoves = (screen) => screen.page.evaluate(() => window.removeEventListener('pointermove', window.__slowMove, true))

/**
 * 処理が遅れている間に、`from` から `to` へ指を動かし、`pause` ミリ秒止めてから離す。
 * 指の動きは、返事を待たずに4ミリ秒おきに送る。処理が遅れても、出来事の時刻の間は開かない。
 * 離したあとで処理の遅れをなくし、本文が流れているかを返す
 */
const flingWhileBusy = async (screen, [x, y], [ex, ey], pause = 0, steps = 8) => {
  const touch = touching(screen)
  // 遠くまで速く払うと、勢いが付く前に本文の端に着くので、ゆっくり目（秒速2000px ほど）に短く払う
  const [tx, ty] = [x + Math.sign(ex - x) * 8 * steps, y + Math.sign(ey - y) * 8 * steps]
  await still(screen)
  await slowMoves(screen, 60)
  const sent = [touch('touchStart', [x, y])]
  for (let i = 1; i <= steps; i++) {
    await wait(4) // 残す：指の動きの間隔。処理が遅れても、出来事の時刻の間は開けない
    sent.push(touch('touchMove', [x + ((tx - x) * i) / steps, y + ((ty - y) * i) / steps]))
  }
  await wait(pause) // 残す：指を止めている長さそのものが試験の入力
  sent.push(touch('touchEnd'))
  await Promise.all(sent)
  await fastMoves(screen)
  // 遅れていた分の処理は、出来事の返事が揃った時点で済んでいる。最後の送りが描かれるのを待つ
  await screen.settle()
  if (pause > 0) {
    // 止めてから離したので、流れないはず。最後の送りが描き終わり、描くのが止まるまで待ってから、そのあとも動かないかを、決まった間だけ見る
    await screen.quiet(300)
    const before = (await screen.probe()).layout
    for (const end = Date.now() + 600; Date.now() < end; await wait(20)) {
      if ((await screen.probe()).layout !== before) return true
    }
    return false
  }
  // 流れるはず。最後の1回の送りが遅れて描かれただけの動きと分けるため、3回以上動くのが見えるまで待つ
  let last = (await screen.probe()).layout
  let moves = 0
  return eventually(
    async () => {
      const now = (await screen.probe()).layout
      if (now !== last) [last, moves] = [now, moves + 1]
      return moves
    },
    (count) => count >= 3,
    '払って離したのに、本文が流れ続けない（動いた回数）',
    5000 * slack,
  ).then(
    () => true,
    () => false,
  )
}

/** 本文を、読み進める向きに払う線。縦書きは右へ、横書きは上へ。 */
const forward = (env) => (env.vertical ? [[60, 360], [330, 360]] : [[200, 620], [200, 160]])
/** 読み戻す向きに払う線。 */
const backward = (env) => forward(env).toReversed()
/** 本文の、字のある所。 */
const INSIDE = [200, 300]

/**
 * 本文を始めから払って、動いている最中にする。
 * 混んだ機械では、指の動きの間が40msを超え、「止めてから離した」と見なされて勢いが付かないことがある。
 * 付かなければ払い直し、動いているのを見てから返す
 */
const startFling = async (screen, env, ahead = 0, line = forward(env)) => {
  for (let round = 0; round < 8; round++) {
    await screen.press('Control+Home', ...Array(ahead).fill(env.vertical ? 'ArrowDown' : 'ArrowRight'))
    await still(screen)
    await fling(screen, ...line)
    await wait(SOON)
    // 勢いは1秒以上残る。混んだ機械で描くのが遅れても、動くのが見えるまで少し待つ（待つ間に、勢いは尽きない）
    const before = (await screen.probe()).layout
    for (const end = Date.now() + 600; Date.now() < end; await wait(20)) {
      if ((await screen.probe()).layout !== before) return
    }
  }
  assert.fail('何度払っても、本文が動き続けない')
}

export const checkFling = async ({ check }) => {
  for (const env of ENVS.filter((env) => env.phone)) {
    const init = () => direction(env)
    const touchTap = (screen) => hand(screen, env).tap

    await check(`勢い：上の帯のボタンから本文へ払って、すぐ1回押すと、そのボタンが効く・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      const tap = touchTap(screen)
      for (const step of ['一', '二', '三', '四']) {
        await screen.press('Control+End')
        await screen.commit(step)
        await screen.press('Control+Home')
      }
      await screen.saved()
      assert.equal(await screen.text(), '一二三四')
      // 本文の方へ払う。帯に沿って払う（横へ）ことも試す
      for (const [name, to] of [['本文へ', BLANK], ['帯に沿って', [env.undo[0] - 150, env.undo[1]]]]) {
        await fling(screen, env.undo, to)
        await wait(SOON)
        await tap(...env.undo)
        await calm(screen)
        assert.equal(await screen.text(), '一二三', `「元に戻す」から${name}払ったあとの1回目が、効かない`)
        await fling(screen, env.redo, name === '本文へ' ? BLANK : [env.redo[0] - 150, env.redo[1]])
        await wait(SOON)
        await tap(...env.redo)
        await calm(screen)
        assert.equal(await screen.text(), '一二三四', `「やり直す」から${name}払ったあとの1回目が、効かない`)
      }
      await menuOpen(screen, env, true)
      await fling(screen, env.view, BLANK)
      await wait(SOON)
      await tap(...env.view)
      assert.equal(await menuOpen(screen, env), true, '「表示」から払ったあとの1回目が、効かない')
      await tap(...BLANK)
      await calm(screen)
      await ordinary(screen, env)
    }, env.options)

    await check(`勢い：選んだ文の道具から外へ払って、すぐ別の道具を1回押すと、効く・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      await prepare(screen)
      const clipboard = () => screen.page.evaluate(() => navigator.clipboard.readText())
      await screen.page.evaluate(() => navigator.clipboard.writeText('さいしょの中身'))
      const now = await choose(screen, env)
      await fling(screen, toolSpot(now, env, 1), BLANK)
      await wait(SOON)
      const after = await screen.probe()
      assert.notEqual(after.toolsX, undefined, '払ったら、選んだ文の道具が消えた')
      await touchTap(screen)(...toolSpot(after, env, 2))
      await calm(screen)
      // クリップボードへの書き込みは、押したあとで遅れて済む
      await eventually(clipboard, (text) => text === '吾輩', '道具から払ったあとの1回目が、効かない。クリップボードの中身')
      assert.equal(await clipboard(), '吾輩', '道具から払ったあとの1回目が、効かない')
      assert.equal(await screen.text(), SAMPLE)
      await ordinary(screen, env)
    }, env.options)

    await check(`勢い：本文を始めか終わりまで払って、すぐ本文と「表示」を1回ずつ押すと、効く・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      const tap = touchTap(screen)
      await prepare(screen, LONG)
      // 組み残しを組み終えるまで、描き直しが続く。それが済んでから払う
      await still(screen, 600)
      await menuOpen(screen, env, true)
      // 始めから払って終わりへ、終わりから払って始めへ。カーソルは、着く所とは逆の端に置いておく
      for (const [name, key, line] of [['終わり', 'Control+Home', forward(env)], ['始め', 'Control+End', backward(env)]]) {
        await screen.press(key)
        await screen.settle()
        const caret = (await screen.probe()).start
        // 着くまで払う
        for (let i = 0; i < 20; i++) {
          const before = (await screen.probe()).layout
          await fling(screen, ...line)
          await still(screen)
          if ((await screen.probe()).layout === before) break
          assert.ok(i < 19, `${name}に着かない`)
        }
        // 着いたあとに、もう1回払って、止まって見えたらすぐ押す。勢いは、まだ残っている
        await fling(screen, ...line)
        await still(screen)
        await tap(...INSIDE)
        await calm(screen)
        assert.notEqual((await screen.probe()).start, caret, `${name}まで払ったあとの、本文の1回目の押しが効かない`)
        await fling(screen, ...line)
        await still(screen)
        await tap(...env.view)
        assert.equal(await menuOpen(screen, env), true, `${name}まで払ったあとの、「表示」の1回目の押しが効かない`)
        await tap(...BLANK)
        await calm(screen)
      }
      await ordinary(screen, env)
    }, env.options)

    await check(`勢い：処理が遅れている間に払って離すと、流れる・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      await prepare(screen, LONG)
      await still(screen, 600)
      for (const [key, line] of [['Control+Home', forward(env)], ['Control+End', backward(env)]]) {
        await screen.press(key)
        await still(screen)
        assert.equal(await flingWhileBusy(screen, ...line), true, '処理が遅れている間に払って離したら、流れない')
      }
      await ordinary(screen, env)
    }, env.options)

    await check(`勢い：処理が遅れていても、指を止めてから離すと、流れない・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      await prepare(screen, LONG)
      await still(screen, 600)
      await screen.press('Control+Home')
      await still(screen)
      assert.equal(await flingWhileBusy(screen, ...forward(env), 150), false, '指を止めてから離したのに、流れた')
      await ordinary(screen, env)
    }, env.options)

    await check(`勢い：本文が動いている間の押しは、送りを止めるだけで、カーソルは動かない・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      const tap = touchTap(screen)
      await prepare(screen, LONG)
      await still(screen, 600)
      await screen.press('Control+Home')
      const first = await screen.probe()
      await startFling(screen, env)
      await tap(...INSIDE)
      await calm(screen)
      const stopped = await screen.probe()
      await wait(300) // 残す：止まったままであることを、時間をおいて見る間
      const later = await screen.probe()
      assert.equal(later.layout, stopped.layout, '押しても、送りが止まらない')
      assert.equal(later.start, first.start, '動いている間の押しで、カーソルが動いた')
      assert.equal(later.end, first.end)
      // 止まったあとの押しは、ふつうに効く
      await tap(...INSIDE)
      await calm(screen)
      assert.notEqual((await screen.probe()).start, first.start, '止めたあとの押しが効かない')
      await ordinary(screen, env)
    }, env.options)

    // 本文に、5回分の「元に戻す」を用意して、長い本文を始めに置き、止まるまで待つ
    const arrange = async (open) => {
      const screen = await open(init())
      await prepare(screen, LONG)
      await still(screen, 600)
      const base = await screen.text()
      const typed = '一二三四五'
      for (const step of typed) {
        await screen.press('Control+End')
        await screen.commit(step)
        await screen.press('Control+Home')
      }
      await screen.saved()
      await still(screen, 600)
      assert.equal(await screen.text(), base + typed)
      return { screen, base, typed }
    }

    await check(`勢い：本文が動いている間に、「表示」「元に戻す」「やり直す」と題名を1回押すと、効いて、本文が止まる・${env.name}`, async ({ open }) => {
      const { screen, base, typed } = await arrange(open)
      const tap = touchTap(screen)
      await menuOpen(screen, env, true)
      await startFling(screen, env)
      await tap(...env.undo)
      await assertStopped(screen, '元に戻す')
      assert.equal(await screen.text(), base + typed.slice(0, -1), '動いている間の「元に戻す」の1回目が、効かない')
      await startFling(screen, env)
      await tap(...env.redo)
      await assertStopped(screen, 'やり直す')
      assert.equal(await screen.text(), base + typed, '動いている間の「やり直す」の1回目が、効かない')
      await startFling(screen, env)
      await tap(...env.view)
      await assertStopped(screen, '表示')
      assert.equal(await menuOpen(screen, env), true, '動いている間の「表示」の1回目が、効かない')
      await tap(...BLANK)
      await calm(screen)
      await startFling(screen, env)
      await tap(...env.title)
      await assertStopped(screen, '題名')
      assert.notEqual((await screen.probe()).titleField, undefined, '動いている間の題名の1回目の押しが、効かない')
      await tap(...BLANK)
      await calm(screen)
      assert.equal((await screen.probe()).titleField, undefined)
      await ordinary(screen, env, base + typed)
    }, env.options)

    await check(`勢い：本文が動いている間に「元に戻す」を続けて5回押すと、5回戻る・${env.name}`, async ({ open }) => {
      const { screen, base } = await arrange(open)
      const { mash } = hand(screen, env)
      await startFling(screen, env)
      await mash(env.undo, 5)
      await calm(screen)
      assert.equal(await screen.text(), base, '動いている間に5回押して、5回戻らない')
      await ordinary(screen, env, base)
    }, env.options)

    await check(`勢い：本文が動いている間に「元に戻す」を0.7秒押すと、1回だけ戻る・${env.name}`, async ({ open }) => {
      const { screen, base, typed } = await arrange(open)
      const { hold } = hand(screen, env)
      await startFling(screen, env)
      await hold(...env.undo, 700)
      await calm(screen)
      assert.equal(await screen.text(), base + typed.slice(0, -1), '動いている間の長押しで、1回だけ戻らない')
      await ordinary(screen, env)
    }, env.options)

    await check(`勢い：本文が動いている間に上の帯からなぞると、ボタンは効かず、そのあとの1回の押しが効く・${env.name}`, async ({ open }) => {
      const { screen, base, typed } = await arrange(open)
      const tap = touchTap(screen)
      const touch = touching(screen)
      await startFling(screen, env)
      const [x, y] = env.undo
      await touch('touchStart', [x, y])
      for (let i = 1; i <= 6; i++) {
        await wait(20) // 残す：指の動きの間隔
        await touch('touchMove', [x, y + ((BLANK[1] - y) * i) / 6])
      }
      // 離す前に止めて、新しい勢いを付けない
      await wait(150) // 残す：指を止めてから離す。止めた間があると勢いが付かないこと自体が試験の前提
      await touch('touchEnd')
      await assertStopped(screen, '帯からのなぞり')
      assert.equal(await screen.text(), base + typed, 'なぞっただけで、ボタンが効いた')
      await tap(...env.undo)
      await calm(screen)
      assert.equal(await screen.text(), base + typed.slice(0, -1), 'なぞったあとの1回の押しが、効かない')
      await ordinary(screen, env)
    }, env.options)

    // 縦書きは、キーボードを出して、左の引きと右の拡大に分けたときも見る
    for (const split of env.vertical ? [false, true] : [false]) {
      const where = split ? `${env.name}・キーボードで分けたとき` : env.name
      const open = async (open) => {
        const screen = await open(split ? `(${fakeKeyboard})();${init()}` : init())
        await prepare(screen, LONG)
        await still(screen, 600)
        if (split) await keyboard(screen, 300)
        return screen
      }
      /** 今のカーソルが、画面の中に描かれている。 */
      const seen = (now) => now.caretX >= 0 && now.caretX <= env.width && now.caretY >= 0 && now.caretY <= (split ? 420 : 720)
      /** `ms` ミリ秒、1コマごとに、本文の絵とカーソルの位置を集める。 */
      const frames = (screen, ms) =>
        screen.page.evaluate(
          (ms) =>
            new Promise((done) => {
              const list = []
              const end = performance.now() + ms
              // 混んだ機械では、描くのが遅れる。時間が来ても、コマが足りなければ（上限まで）集め続ける
              const limit = performance.now() + 10_000
              const tick = () => {
                const now = JSON.parse(window.fuminel.probe())
                list.push({ layout: now.layout, caretX: now.caretX, caretY: now.caretY })
                if (performance.now() < limit && (performance.now() < end || list.length <= 5)) requestAnimationFrame(tick)
                else done(list)
              }
              requestAnimationFrame(tick)
            }),
          ms,
        )
      /** 払って動いている最中に `act` をして、それが済んだあと、カーソルが見え続け、送りが続かない。 */
      const typeWhileMoving = async (open, what, ahead, act, done) => {
        const screen = await open()
        const line = split ? forward(env) : forward(env)
        await startFling(screen, env, ahead, line)
        await act(screen)
        await screen.until(done)
        await screen.settle()
        const list = await frames(screen, 600)
        assert.ok(list.length > 5, `1コマごとに集められない：${list.length}`)
        for (const [index, now] of list.entries()) {
          assert.ok(seen(now), `${what}：${index + 1}コマ目で、カーソルが画面の外にある ${JSON.stringify(now)}`)
          assert.equal(now.layout, list[0].layout, `${what}：${index + 1}コマ目で、送りが続いている`)
        }
        return screen
      }

      await check(`勢い：本文が動いている間に1字打つと、カーソルが見え続け、送りは止まり、そのあと払うと勢いが付く・${where}`, async ({ open: launch }) => {
        const screen = await typeWhileMoving(() => open(launch), '1字打つ', 0, (screen) => screen.commit('あ'), (now) => now.length > LONG.length)
        assert.equal(await screen.text(), `あ${LONG}`)
        await startFling(screen, env)
        await ordinary(screen, env)
      }, env.options)

      await check(`勢い：本文が動いている間に変換を始めると、カーソルが見え続け、送りは止まる・${where}`, async ({ open: launch }) => {
        const screen = await typeWhileMoving(() => open(launch), '変換を始める', 0, (screen) => screen.compose('へんかん'), (now) => now.marked === 1)
        await screen.commit('変換')
        await startFling(screen, env)
        await ordinary(screen, env)
      }, env.options)

      await check(`勢い：本文が動いている間に消すと、カーソルが見え続け、送りは止まる・${where}`, async ({ open: launch }) => {
        // 3字目の後ろにカーソルを置いて払う。消すのは、その直前の字
        const screen = await typeWhileMoving(() => open(launch), '消す', 3, (screen) => screen.press('Backspace'), (now) => now.length < LONG.length)
        assert.equal(await screen.text(), LONG.slice(0, 2) + LONG.slice(3))
        await startFling(screen, env)
        await ordinary(screen, env)
      }, env.options)

      await check(`勢い：本文が動いている間に「元に戻す」を押すと、カーソルが見え続け、送りは止まる・${where}`, async ({ open: launch }) => {
        const screen = await open(launch)
        // 本文の始めに1字足して、書き終えたことにする。「元に戻す」で、そこへカーソルが戻る
        await screen.press('Control+Home')
        await screen.commit('あ')
        await screen.press('Control+End')
        await screen.saved()
        await startFling(screen, env, 0)
        const { tap } = hand(screen, env)
        await tap(...env.undo)
        await screen.until((now) => now.length === LONG.length)
        await screen.settle()
        const list = await frames(screen, 600)
        for (const [index, now] of list.entries()) {
          assert.ok(seen(now), `元に戻す：${index + 1}コマ目で、カーソルが画面の外にある ${JSON.stringify(now)}`)
          assert.equal(now.layout, list[0].layout, `元に戻す：${index + 1}コマ目で、送りが続いている`)
        }
        await startFling(screen, env)
        await ordinary(screen, env, LONG)
      }, env.options)
    }
  }
}
