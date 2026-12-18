// 今ある機能を、連打・途中でやめる・押したまま外へずらす・重ねて開く、で確かめる（#164）。check.mjs から呼ぶ。
//
// 操作ごとに、パソコン・縦書き、パソコン・横書き、スマホ・縦書き、スマホ・横書きの4通りで動かす。
// スマホは、指（touch）と、キーボードからの文字（commit・compose）だけで動かす。press と mouse は準備にだけ使う。
// 1つ試すたびに、そのあとふつうに1行書けて、保存されることを見る。
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { slack } from '../../../scripts/browser/suite.mjs'
import { eventually, fakeKeyboard, faulty, keyboard, killable, tell } from './browser.mjs'
import { gap as gapOf } from './picture.mjs'

export const SAMPLE = `　吾輩は猫である。名前はまだ無い。
　どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。

「え、12月25日!?　それは本当ですか」
　彼は Rust と gpui で書かれたエディタを、ゆっくりと開いた。「速い……」——そう呟いた。`
const PHONE = { viewport: { width: 390, height: 720 }, hasTouch: true, isMobile: true }
const LINE = 'ふつうの1行。'
/** 本文の字の無い所（縦書きでも横書きでも）。 */
export const BLANK = [200, 600]

/** 端末ごとの条件と、画面の上の帯の押す所。スマホの画面は幅 390、パソコンは 900。 */
export const ENVS = [
  { name: 'パソコン・縦書き', phone: false, vertical: true },
  { name: 'パソコン・横書き', phone: false, vertical: false },
  { name: 'スマホ・縦書き', phone: true, vertical: true },
  { name: 'スマホ・横書き', phone: true, vertical: false },
].map((env) => ({
  ...env,
  options: env.phone ? PHONE : undefined,
  width: env.phone ? 390 : 900,
  // 帯の中の、押す所。幅の違いで文字を出さなくなるので、右端から数える
  undo: env.phone ? [256, 24] : [672, 24],
  redo: env.phone ? [292, 24] : [770, 24],
  view: env.phone ? [350, 24] : [852, 24],
  // 題名が1字だけのときは、ボタンが小さくなるので、左の端を押す。パソコンは左の帯（幅72）の右、スマホは「本棚へ」の右
  title: env.phone ? [70, 24] : [92, 24],
  // 題名が1字のときの、ボタン（幅44）の右の端。スマホは「本棚へ」（幅56）の、パソコンは左の帯（幅72）の右から数える
  titleEdge: env.phone ? [106, 24] : [122, 24],
  take: env.phone ? [321, 76] : [831, 72],
  // 新しい版の案内の「開き直す」
  renew: env.phone ? [341, 76] : [850, 72],
  // 窓のボタン（「画面が止まりました」の「開き直す」、「保存できなくなりました」の2つ、確かめる窓の2つ）
  reopen: env.phone ? [310, 416] : [586, 366],
  rescue: env.phone ? { copy: [209, 406], reopen: [310, 406] } : { copy: [486, 366], reopen: [586, 366] },
  confirm: env.phone ? { discard: [210, 406], back: [323, 406] } : { discard: [486, 355], back: [599, 355] },
}))

/**
 * 書き方で動きが変わらない操作（本棚、行き来、止まったとき、見た目の部品、記録）を動かす端末。
 * パソコン1通りと、スマホの指1通り。縦書きと横書きは分けない（tests.md の「端末と書き方を増やす基準」、#287）。
 */
export const ONCE = [ENVS[0], ENVS[2]]

/**
 * 「本棚へ」を押す。パソコンは左の帯。スマホは、上の帯の「目次」で全面の面を開き、面の上の「本棚へ」を押す。
 * 押せる所が描かれるまで待つ。
 */
export const tapShelf = async (screen, env) => {
  const { tap } = hand(screen, env)
  if (!env.phone) {
    const now = await screen.until((now) => now.place === 'work' && now.railX !== undefined)
    return tap(now.railX, now.railY)
  }
  const now = await screen.until((now) => now.place === 'work' && (now.side === 'toc' ? now.spots?.['side:shelf'] : now.spots?.['bar:toc']))
  if (now.side !== 'toc') await tap(now.spots['bar:toc'].x, now.spots['bar:toc'].y)
  const open = await screen.until((now) => now.side === 'toc' && now.spots?.['side:shelf'])
  await tap(open.spots['side:shelf'].x, open.spots['side:shelf'].y)
}

/** 道具のボタン1つの高さ。 */
const bar = (env) => (env.phone ? 40 : 34)
export const direction = (env) => `localStorage.setItem('fuminel-direction', '${env.vertical ? 'vertical' : 'horizontal'}')`
export const touching = (screen) => (type, ...points) => screen.touch(type, points)

/** パソコンはマウス、スマホは指で押す。待たずに続けて送れる。 */
export const hand = (screen, env) => {
  const touch = touching(screen)
  const { mouse } = screen.page
  return {
    /** 軽く押して、離す。返事は待たない。 */
    tap: (x, y) => (env.phone ? Promise.all([touch('touchStart', [x, y]), touch('touchEnd')]) : mouse.click(x, y)),
    /**
     * 人がいちばん速く連打するよりも速く（0.06秒おきに）`count` 回押す。
     * これより速く送ると、ブラウザが続けて来る押しの一部を取りこぼす（人の手では起きない）。
     * `gap` を広げて、「2回押して単語を選ぶ」のような、間が決まった押しにも使う。どれも、返事を待たずに送るので、
     * 混んだ機械で画面が止まっても、間は開かない（待つと、2回目が、続けて押した扱いの時間を過ぎて届く）。
     */
    mash: async ([x, y], count, gap = 60) => {
      // 返事を待たずに送る。混んだ機械で画面が止まっても、押しは順に溜まり、続けて届く（返事を待つと、止まった間に間が開き、連打でなくなる）
      const sent = []
      for (let i = 0; i < count; i++) {
        const one = env.phone ? Promise.all([touch('touchStart', [x, y]), touch('touchEnd')]) : mouse.click(x, y)
        one.catch(() => {})
        sent.push(one)
        await wait(gap) // 残す：連打の間隔。何ミリ秒おきに押すかが試験の入力
      }
      // 開き直しで画面が入れ替わる最中は、ブラウザが押しの返事を返さないことがある。押しは届いたものとして、次へ進む
      await Promise.race([Promise.allSettled(sent), wait(2000 * slack)]) // 待つ上限（返事が来ないときに先へ進む）
    },
    /** 押したまま `ms` ミリ秒待ち、離す。 */
    hold: async (x, y, ms = 700) => {
      if (env.phone) {
        await touch('touchStart', [x, y])
        await wait(ms) // 残す：押している長さそのものが試験の入力
        await touch('touchEnd')
      } else {
        await mouse.move(x, y)
        await mouse.down()
        await wait(ms) // 残す：押している長さそのものが試験の入力
        await mouse.up()
      }
    },
    /** 押して、`to` までずらして、そこで離す。 */
    slide: async ([x, y], [tx, ty]) => {
      if (env.phone) {
        await touch('touchStart', [x, y])
        for (let i = 1; i <= 4; i++) await touch('touchMove', [x + ((tx - x) * i) / 4, y + ((ty - y) * i) / 4])
        await touch('touchEnd')
      } else {
        await mouse.move(x, y)
        await mouse.down()
        await mouse.move(tx, ty, { steps: 4 })
        await mouse.up()
      }
    },
  }
}

/** 本文を入れる。カーソルは先頭。 */
export const prepare = async (screen, text = SAMPLE) => {
  await screen.paste(text)
  await screen.press('Control+Home')
}

/**
 * 1つ試したあと。ふつうに1行書け、増えも消えもせず、保存される。
 * 書く所は、いまの選択（なければカーソル）。`expect` は、書く前の本文。
 */
export const ordinary = async (screen, env, expect) => {
  const before = await screen.text()
  if (expect !== undefined) assert.equal(before, expect, '本文が変わった')
  const { start, end, marked } = await screen.probe()
  assert.equal(marked, 0, '変換の途中のまま')
  // 開き直した直後は、本文の入力欄にフォーカスが移るのを待つ
  await screen.page.waitForFunction(() => document.activeElement?.tagName === 'TEXTAREA', undefined, { timeout: 5000 })
  if (env.phone) await screen.commit(LINE)
  else await screen.page.keyboard.type(LINE)
  assert.equal(await screen.text(), before.slice(0, start) + LINE + before.slice(end), 'ふつうに1行書けない')
  await screen.until((now) => now.status === '保存済み')
  assert.deepEqual(screen.errors, [])
}

/** 「吾輩」を選ぶ。矢印で選んだあと、スマホは長押しで選び直す（`byKeys` なら矢印のまま。時間の節約）。選んだ帯の位置と道具の出る所を返す。 */
export const choose = async (screen, env, byKeys = false) => {
  const next = env.vertical ? 'ArrowDown' : 'ArrowRight'
  await screen.press('Control+Home', next, `Shift+${next}`, `Shift+${next}`)
  const chosen = await screen.until((now) => now.toolsX !== undefined)
  // 矢印とシフトで、書く向きに合わせて「吾輩」が選ばれる（縦書きは下、横書きは右が、次の字）
  assert.equal(SAMPLE.slice(chosen.start, chosen.end), '吾輩', '矢印で選べない')
  if (!env.phone || byKeys) return chosen
  await screen.press(next)
  const at = await screen.probe()
  const { bandX, bandY } = chosen
  await hand(screen, env).hold(bandX, bandY)
  const now = await screen.until((now) => now.toolsX !== undefined)
  assert.equal(SAMPLE.slice(now.start, now.end), '吾輩', `長押しで選べない ${JSON.stringify([at.head, bandX, bandY])}`)
  return now
}

/** 選んだ文の道具の、index 番目（ルビ・傍点・コピー・切り取り）の真ん中。 */
const LABELS = ['ルビ', '傍点', 'コピー', '切り取り']
export const toolSpot = (now, env, index) => {
  const width = (label) => 13 * label.length + 20
  const height = bar(env)
  if (now.vertical) {
    return [now.toolsX + 4 + width('切り取り') / 2, now.toolsY + 4 + height * index + height / 2]
  }
  const left = LABELS.slice(0, index).reduce((sum, label) => sum + width(label), 0)
  return [now.toolsX + 4 + left + width(LABELS[index]) / 2, now.toolsY + 4 + height / 2]
}

/**
 * 「表示」のメニューの項目。メニューは、帯の右端から同じ距離に出る（幅 270px）。
 * 場所は、画面が `probe` の `viewSpots` で教えるものと同じ（`view:<direction|size|theme>:<値>`）。
 */
const item = (env, name) => {
  const right = env.width
  const [direction, size, theme] = env.phone ? [105, 182, 259] : [98, 167, 236]
  const spots = {
    縦書き: [right - 210, direction],
    横書き: [right - 84, direction],
    小: [right - 231, size],
    中: [right - 147, size],
    大: [right - 62, size],
    明るい: [right - 241, theme],
    暗い: [right - 176, theme],
  }
  return spots[name]
}

/** 2枚の絵の、色が違う画素の数。 */
const gap = async (screen, a, b) => gapOf(a, b)
/**
 * 「表示」のメニューが開いているか。メニューのある所の絵が、閉じているときと違うかで見る。
 * `menuOpen(screen, env, true)` で、閉じているときの絵を覚える（そのあいだ、本文の字は同じにしておく）。
 */
const closed = new WeakMap()
export const menuOpen = async (screen, env, remember = false) => {
  await screen.settle()
  const { width, height } = screen.page.viewportSize()
  const shot = await screen.page.screenshot({ clip: { x: width - 262, y: 60, width: 248, height: Math.min(240, height - 60) } })
  if (remember) closed.set(screen, shot)
  return (await gap(screen, shot, closed.get(screen))) > 1500
}

const count = (text, part) => text.split(part).length - 1
/** ページを離れずに、その場で待つ。 */
/** クリップボードへの書き込みは、押したあとで遅れて済む。済むまで待つ。 */
const copied = async (clipboard, expected, message) => {
  const end = Date.now() + 5000 * slack
  while ((await clipboard()) !== expected && Date.now() < end) await wait(50) // 状態を見直す間隔
  assert.equal(await clipboard(), expected, message)
}
/**
 * 画面の時計で `ms` ミリ秒待つ。画面が止まっていた間に溜まった押しも、先に処理される。
 * 試験側の時計で待つと、画面が止まった間に、前の押しと次の押しが続けて届き、連打に数えられる。
 */
export const quiet = async (screen, ms) => {
  await screen.page.evaluate((ms) => new Promise((done) => setTimeout(done, ms)), ms)
  await screen.settle()
}
/** 押したあとの画面が落ち着くまで待つ。描くのが150ミリ秒止まれば、落ち着いたと見なす。 */
export const calm = (screen) => screen.quiet(150)

/** 押したものを数えるため、裏の処理へ送った頼みを、置き場の名前（作品か、本棚か）と一緒に記録する。 */
const SENT = `(() => {
  window.sent = []
  const names = new WeakMap()
  const Original = Worker
  window.Worker = class extends Original {
    constructor(url, options) {
      super(url, options)
      names.set(this, options?.name ?? '')
    }
    postMessage(message, transfer) {
      window.sent.push([names.get(this), String(message?.[0])])
      return super.postMessage(message, transfer)
    }
  }
})()`
/** 作品の裏の処理への頼みの数。本棚も、用事ができると自分で書く権利を頼むので、数えない。 */
const sent = (screen, kind) =>
  screen.page.evaluate((kind) => window.sent.filter(([name, one]) => one === kind && !name.includes('shelf')).length, kind)

export const checkMisuse = async ({ check, server }) => {
  for (const env of ENVS) {
    // 書き方で変わらない操作（帯・読み込み中・描き直しの遅さ）は、ONCE の2通りだけ（#287）
    const once = (name, run, options) => (ONCE.includes(env) ? check(name, run, options) : undefined)
    const init = (extra = '') => `${env.phone && extra === 'keyboard' ? `(${fakeKeyboard})();` : ''}${direction(env)}`

    const undoRedo = async (screen) => {
      const { tap, mash, hold, slide } = hand(screen, env)
      // カーソルを動かすたびに、別の操作として数えられる（続けて打つと、まとめて1回で戻る）
      for (const step of ['一', '二', '三', '四']) {
        await screen.press('Control+End')
        await screen.commit(step)
        await screen.press('Control+Home')
      }
      await screen.saved()
      const full = await screen.text()
      assert.equal(full, '一二三四')
      // 戻すものが無いうちのやり直しは、何も起こさない
      await mash(env.redo, 3)
      await calm(screen)
      assert.equal(await screen.text(), full, '戻していないのに、やり直しで変わった')
      // 2回押すと、2回ぶん戻る。10回連打すると全部戻り、戻る先が無くなっても何も起きない
      await tap(...env.undo)
      await tap(...env.undo)
      await calm(screen)
      assert.equal(await screen.text(), '一二', '2回押して、2回ぶん戻らない')
      await mash(env.undo, 10)
      await calm(screen)
      assert.equal(await screen.text(), '', '連打で戻りきらない')
      await mash(env.undo, 3)
      await calm(screen)
      assert.equal(await screen.text(), '', '戻る先が無いのに、変わった')
      // 10回連打で、全部やり直される。やり直す先が無くなっても、何も起きない
      await mash(env.redo, 10)
      await calm(screen)
      assert.equal(await screen.text(), full, '連打のやり直しで元に戻らない')
      // 押したまま外へずらして離すと、効かない
      await slide(env.undo, BLANK)
      await calm(screen)
      assert.equal(await screen.text(), full, 'ずらして離したのに戻った')
      await slide(env.redo, BLANK)
      // 長押しは1回ぶん
      await hold(...env.undo)
      await calm(screen)
      const held = await screen.text()
      assert.equal(held, '一二三', `長押しで ${full} → ${held}`)
      await ordinary(screen, env)
    }

    // 指で0.7秒押して離すのも、1回押したのと同じ（#180）。ページを開いて最初の指の操作から見る。
    // パソコンは、マウスを乗せると説明が出る
    const longPress = async (screen) => {
      const { tap, hold } = hand(screen, env)
      await screen.commit('一二三')
      await screen.saved()
      await hold(...env.undo)
      await calm(screen)
      assert.equal(await screen.text(), '', '「元に戻す」を長押しして、効かない')
      await hold(...env.redo)
      await calm(screen)
      assert.equal(await screen.text(), '一二三', '「やり直す」を長押しして、効かない')
      await hold(...env.title)
      await calm(screen)
      assert.notEqual((await screen.probe()).titleField, undefined, '題名を長押しして、欄が開かない')
      await tap(...BLANK)
      await calm(screen)
      // 続けて押して、2回効かない
      await hold(...env.undo)
      await hold(...env.undo)
      await calm(screen)
      assert.equal(await screen.text(), '', '長押しを2回して、おかしい')
      if (!env.phone) {
        const { width } = screen.page.viewportSize()
        const under = (x) => ({ x: Math.max(0, Math.min(width - 240, x - 120)), y: 50, width: 240, height: 60 })
        for (const [name, [x, y]] of [['題名', env.title], ['元に戻す', env.undo], ['やり直す', env.redo]]) {
          await screen.page.mouse.move(...BLANK)
          // 前の説明が消えて、絵が変わらなくなるまで待つ
          const shot = () => screen.page.screenshot({ clip: under(x) })
          let away = await shot()
          let still = Date.now()
          await eventually(
            async () => {
              const now = await shot()
              if ((await gap(screen, away, now)) > 0) [away, still] = [now, Date.now()]
              return Date.now() - still
            },
            (span) => span >= 300,
            `${name}：マウスを外しても、前の説明が消えない。絵が変わらなくなるまでの時間`,
          )
          await screen.page.mouse.move(x, y)
          await eventually(
            async () => gap(screen, away, await shot()),
            (pixels) => pixels > 100,
            `${name}：マウスを乗せても説明が出ない。変わった画素の数`,
          )
        }
      }
      await ordinary(screen, env)
    }

    const viewMenu = async (screen) => {
      const { tap, mash, slide } = hand(screen, env)
      // スマホの空の作品では、本文を2回押すと「貼り付け」の帯が出る（#163）。メニューの絵と混ざらないよう、もう1回押して消す
      const dropBar = async () => {
        if (!(await screen.probe()).toolCount) return
        await quiet(screen, 600) // 残す：前の押しと続けて数えない。押しの間が、続けた押しと見なされる長さより空いていること自体が前提
        await tap(...BLANK)
        assert.equal((await screen.probe()).toolCount, 0, '帯が消えない')
      }
      await screen.saved()
      assert.equal(await menuOpen(screen, env, true), false, '押す前から開いている')
      // 1回押すと開き、もう1回で閉じる
      await tap(...env.view)
      assert.equal(await menuOpen(screen, env), true, '押しても開かない')
      await tap(...env.view)
      assert.equal(await menuOpen(screen, env), false, '2回目で閉じない')
      // 10回の連打のあと、開いているか閉じているかは問わない（描き直しより速い押しは、1回に数えられることがある）。次の1回で、必ず入れ替わる
      await mash(env.view, 10)
      const mashed = await menuOpen(screen, env)
      await tap(...env.view)
      assert.equal(await menuOpen(screen, env), !mashed, '連打のあと、押しても入れ替わらない')
      if (mashed) await tap(...env.view)
      assert.equal(await menuOpen(screen, env), true)
      // 外を押すと閉じる。Esc でも閉じる（パソコン）
      await tap(...BLANK)
      assert.equal(await menuOpen(screen, env), false, '外を押しても閉じない')
      if (!env.phone) {
        await tap(...env.view)
        await screen.press('Escape')
        assert.equal(await menuOpen(screen, env), false, 'Esc で閉じない')
      }
      // 閉じた直後に、項目のあった所を押しても、効かない（本文を押したことになる）
      await tap(...env.view)
      await calm(screen)
      assert.equal((await screen.probe()).size, 18)
      await tap(...env.view)
      await screen.settle()
      await tap(...item(env, '大'))
      await calm(screen)
      assert.equal((await screen.probe()).size, 18, '閉じたあとの項目が効いた')
      await dropBar()
      assert.equal(await menuOpen(screen, env), false)
      // 出た直後に項目を押す。効くか、本文を押したことになるかのどちらかで、どちらも壊れない
      await Promise.all([tap(...env.view), tap(...item(env, '大'))])
      await calm(screen)
      assert.ok([18, 21].includes((await screen.probe()).size))
      if (await menuOpen(screen, env)) await tap(...BLANK)
      // 押したまま外へずらして離すと、効かない
      await tap(...env.view)
      await calm(screen)
      const before = (await screen.probe()).size
      const other = before === 21 ? '小' : '大'
      await slide(item(env, other), BLANK)
      await calm(screen)
      assert.equal((await screen.probe()).size, before, 'ずらして離したのに選ばれた')
      // 項目の連打は、同じ値を選び直すだけ。書き方と明るさも、行ったり来たりしない
      if (!(await menuOpen(screen, env))) await tap(...env.view)
      const stored = (key) => screen.page.evaluate((key) => localStorage.getItem(key), key)
      await mash(item(env, '小'), 10)
      await calm(screen)
      assert.equal((await screen.probe()).size, 16)
      assert.equal(await stored('fuminel-size'), '16')
      const turn = env.vertical ? '横書き' : '縦書き'
      await mash(item(env, turn), 10)
      await mash(item(env, '暗い'), 10)
      await calm(screen)
      const now = await screen.probe()
      assert.deepEqual([now.vertical, now.dark], [!env.vertical, true])
      assert.equal(await stored('fuminel-direction'), env.vertical ? 'horizontal' : 'vertical')
      assert.equal(await menuOpen(screen, env), true, '項目を選ぶとメニューが閉じた')
      await tap(...item(env, '明るい'))
      // あとの確かめのために、書き方と大きさを元に戻す
      await tap(...item(env, env.vertical ? '縦書き' : '横書き'))
      await tap(...item(env, '中'))
      await calm(screen)
      assert.deepEqual([(await screen.probe()).vertical, (await screen.probe()).size], [env.vertical, 18])
      // どの閉じ方でも、閉じたらすぐ打った文字が本文に入る（#181）
      await tap(...BLANK)
      assert.equal(await menuOpen(screen, env, true), false)
      const typed = async (way) => {
        await screen.settle()
        assert.equal(await menuOpen(screen, env), false, `${way}：閉じない`)
        const before = await screen.text()
        const { start, end } = await screen.probe()
        if (env.phone) await screen.commit(LINE)
        else await screen.page.keyboard.type(LINE)
        assert.equal(await screen.text(), before.slice(0, start) + LINE + before.slice(end), `${way}：閉じてすぐ打った文字が入らない`)
        // 閉じているメニューの絵と見比べられるよう、本文を空に戻す
        await screen.press('Control+a', 'Backspace')
        await calm(screen)
      }
      const open = async () => {
        await tap(...env.view)
        await calm(screen)
        assert.equal(await menuOpen(screen, env), true, '開かない')
      }
      await open()
      await tap(...env.view)
      await typed('「表示」で閉じる')
      await open()
      await tap(...item(env, '中'))
      await calm(screen)
      assert.equal(await menuOpen(screen, env), true, '項目を選ぶと閉じた')
      await tap(...env.view)
      await typed('項目を選んでから「表示」で閉じる')
      if (!env.phone) {
        await open()
        await screen.press('Escape')
        await typed('Esc で閉じる')
      }
      await open()
      await tap(...BLANK)
      await typed('外を押して閉じる')
      await ordinary(screen, env)
    }

    const tools = async (screen) => {
      const { tap, mash, slide } = hand(screen, env)
      const sentinel = 'さいしょの中身'
      const clipboard = () => screen.page.evaluate(() => navigator.clipboard.readText())
      await screen.page.evaluate((text) => navigator.clipboard.writeText(text), sentinel)
      let now = await choose(screen, env)
      const chosen = [now.start, now.end]
      assert.equal(SAMPLE.slice(...chosen), '吾輩')
      // 押したまま外へずらして離すと、効かない（コピーされず、選んだ所も変わらない）
      await slide(toolSpot(now, env, 2), BLANK)
      await calm(screen)
      assert.equal(await clipboard(), sentinel, 'ずらして離したのにコピーされた')
      assert.equal(await screen.text(), SAMPLE)
      now = await screen.probe()
      if (now.toolsX === undefined) now = await choose(screen, env)
      // 「コピー」を10回押しても、本文も選んだ所も変わらず、中身は選んだ文
      await mash(toolSpot(now, env, 2), 10)
      await calm(screen)
      await copied(clipboard, '吾輩', 'コピーの中身')
      assert.equal(await screen.text(), SAMPLE, 'コピーで本文が変わった')
      now = await screen.probe()
      assert.deepEqual([now.start, now.end], chosen, 'コピーで選んだ所が変わった')
      // 「コピーしました」が消えると、道具も消える。選び直すと、また出る
      await screen.until((now) => now.copied === 0 && now.toolsX === undefined)
      now = await choose(screen, env)
      // 「傍点」を10回押すと、付けて外してを5回くり返して、外れている。3回なら付いている
      await mash(toolSpot(now, env, 1), 10)
      await calm(screen)
      assert.equal((await screen.probe()).marks, '', '傍点を10回押して、付いたまま')
      await mash(toolSpot(now, env, 1), 3)
      await calm(screen)
      assert.equal((await screen.probe()).marks, '《《吾輩》》')
      await tap(...toolSpot(now, env, 1))
      await calm(screen)
      assert.equal(await screen.text(), SAMPLE)
      // 選んだ所の外を押して道具を閉じる。そのすぐあとに、道具のあった所を押しても、何も切り取られない
      now = await screen.probe()
      await Promise.all([tap(...BLANK), tap(...toolSpot(now, env, 3))])
      await calm(screen)
      assert.equal(await screen.text(), SAMPLE, '閉じる途中の押しで、本文が切り取られた')
      // 「切り取り」を10回押しても、切り取るのは1回だけ
      now = await choose(screen, env)
      await mash(toolSpot(now, env, 3), 10)
      const cut = SAMPLE.replace('吾輩', '')
      await screen.until((now) => now.length === cut.length)
      await calm(screen)
      assert.equal(await screen.text(), cut, '切り取りが2回以上効いた、または効かない')
      await copied(clipboard, '吾輩', '切り取りの中身')
      // クリップボードに書けないときは、知らせて、本文を消さない
      await screen.page.evaluate(() =>
        Object.defineProperty(navigator, 'clipboard', {
          configurable: true,
          value: { writeText: () => Promise.reject(new DOMException('denied', 'NotAllowedError')) },
        }),
      )
      now = await choose(screen, env, true)
      await tap(...toolSpot(now, env, 2))
      await screen.until((now) => now.toast)
      assert.equal(await screen.text(), cut, 'コピーに失敗して、本文が変わった')
      await tap(...toolSpot(now, env, 3))
      await calm(screen)
      assert.equal(await screen.text(), cut, '切り取りに失敗して、本文が消えた')
      await ordinary(screen, env)
    }

    const ruby = async (screen) => {
      const { tap, mash } = hand(screen, env)
      const height = bar(env)
      const notes = []
      const cases = [
        ['空', ''],
        ['空白だけ', ' 　 '],
        ['とても長い文', 'あ'.repeat(2000)],
        ['絵文字', '👨‍👩‍👧‍👦😀'],
        ['結合文字', 'ゆ\u3099\u3099'],
        ['制御文字', '\u0007\u0000x\t'],
      ]
      for (const [name, reading] of cases) {
        let now = await choose(screen, env, notes.length > 0)
        await tap(...toolSpot(now, env, 0))
        await calm(screen)
        if (reading) await screen.commit(reading)
        now = await screen.probe()
        assert.ok(now.toolsX !== undefined, `${name}：欄が出ない`)
        // 欄の右の「付ける」
        await tap(now.toolsX + 4 + 150 + 29, now.toolsY + 4 + height / 2)
        await calm(screen)
        const after = await screen.probe()
        assert.equal(await screen.text(), SAMPLE, `${name}：本文が変わった`)
        assert.ok(after.marks === '' || after.marks.startsWith('吾輩《'), `${name}：${after.marks.slice(0, 30)}`)
        assert.deepEqual(screen.errors, [], name)
        notes.push(`${name}：${after.marks.length}字`)
        if (after.marks) {
          // 戻すと、付ける前に戻る
          await tap(...env.undo)
          await calm(screen)
          assert.equal((await screen.probe()).marks, '', `${name}：戻せない`)
        }
      }
      // 帯が入れ替わるボタン（#182）：押した所に、次の帯の別のボタンが重なっても、続けて押した2回目以降は効かない。
      // 読みを付けて、押し直した人が、本文を変えたり、別の道具を押したりしないこと。
      const clipboard = () => screen.page.evaluate(() => navigator.clipboard.readText())
      const sentinel = 'さいしょの中身'
      await screen.page.evaluate((text) => navigator.clipboard.writeText(text), sentinel)
      const open = async (byKeys) => {
        const now = await choose(screen, env, byKeys)
        await tap(...toolSpot(now, env, 0))
        await calm(screen)
        await screen.commit('わがはい')
        return screen.probe()
      }
      const applySpot = (now) => [now.toolsX + 4 + 150 + 29, now.toolsY + 4 + height / 2]
      // 「付ける」を、0.12秒おきに2回、0.06秒おきに10回押す
      for (const [name, press] of [
        ['2回', (spot) => mash(spot, 2, 120)],
        ['10回', (spot) => mash(spot, 10)],
      ]) {
        const opened = await open(true)
        await press(applySpot(opened))
        await calm(screen)
        // 落ちたとき、どのボタンが押されたかが分かるよう、帯・受けない間・クリップボードの状態を、失敗の文に載せる
        try {
          assert.equal(await screen.text(), SAMPLE, `「付ける」を${name}押して、本文が変わった`)
          assert.equal((await screen.probe()).marks, '吾輩《わがはい》', `「付ける」を${name}押して、ルビだけが付かない`)
          assert.equal(await clipboard(), sentinel, `「付ける」を${name}押して、コピーか切り取りが効いた`)
        } catch (error) {
          const { toolsX, toolCount, swapBusy, toast, copied: shown, start, end, length, marks } = await screen.probe()
          const state = { opened: [opened.toolsX, opened.toolsY], now: { toolsX, toolCount, swapBusy, toast, shown, start, end, length, marks }, text: (await screen.text()).slice(0, 12), clipboard: await clipboard() }
          throw new Error(`${error.message} ${JSON.stringify(state)}`, { cause: error })
        }
        assert.deepEqual(screen.errors, [], name)
        // 連打が止まって0.4秒たてば、道具は今までどおり1回で効く
        // 受けない間は、画面が教える（`swapBusy`）。決まった時間を待つと、遅い機械で、数え直した分だけ足りなくなる
        const settled = await screen.until((now) => now.tool2X !== undefined && !now.swapBusy)
        await tap(settled.tool2X, settled.tool2Y)
        await calm(screen)
        try {
          await copied(clipboard, '吾輩', `${name}のあと、「コピー」が効かない`)
        } catch (error) {
          const { toolsX, tool2X, tool2Y, swapBusy, toast, copied: shown, start, end, toolCount } = await screen.probe()
          // 落ちたときの状態は、メッセージを書き換えても表示に出ないので、新しい Error に載せて投げる。
          // 入力先が背面だと、ブラウザがクリップボードへの書き込みを断るので、前面かも出す
          const front = await screen.page.evaluate(() => document.hasFocus()).catch(() => '不明')
          const state = { settled: [settled.tool2X, settled.tool2Y], now: { toolsX, tool2X, tool2Y, toolCount, swapBusy, toast, shown, start, end }, front }
          throw new Error(`${error.message} ${JSON.stringify(state)}`, { cause: error })
        }
        await tap(...env.undo)
        await calm(screen)
        assert.equal((await screen.probe()).marks, '', `${name}：戻せない`)
        await screen.page.evaluate((text) => navigator.clipboard.writeText(text), sentinel)
      }
      // ルビがあるときの、読みの欄の「外す」を、続けて2回押す。外した所に、別のボタンが重なる
      {
        let now = await open(true)
        await tap(...applySpot(now))
        await calm(screen)
        await screen.until((now) => now.toolsX !== undefined)
        await quiet(screen, 500) // 残す：前の押しと続けて数えない。押しの間が、続けた押しと見なされる長さより空いていること自体が前提
        now = await screen.probe()
        await tap(now.tool0X, now.tool0Y)
        await calm(screen)
        now = await screen.probe()
        assert.equal(now.toolCount, 3, '読みの欄に「外す」が出ない')
        const remove = [now.tool2X, now.tool2Y]
        await mash(remove, 2, 120)
        await calm(screen)
        assert.equal(await screen.text(), SAMPLE, '「外す」を続けて押して、本文が変わった')
        assert.equal((await screen.probe()).marks, '', '「外す」を続けて押して、ルビが残った・傍点が付いた')
        assert.equal(await clipboard(), sentinel, '「外す」を続けて押して、コピーか切り取りが効いた')
      }
      // 「ルビ」を続けて2回押しても、読みの欄が開くだけ
      {
        const now = await choose(screen, env, true)
        const spot = toolSpot(now, env, 0)
        await mash(spot, 2, 120)
        await calm(screen)
        assert.equal(await screen.text(), SAMPLE, '「ルビ」を続けて押して、本文が変わった')
        assert.equal((await screen.probe()).marks, '', '「ルビ」を続けて押して、ルビか傍点が付いた')
        await tap(...BLANK)
        await calm(screen)
      }
      // 変換の途中で「付ける」を押す。変換の文字が重ならず、読みは1つだけ
      let now = await choose(screen, env, true)
      await tap(...toolSpot(now, env, 0))
      await calm(screen)
      await screen.compose('よみ')
      now = await screen.probe()
      await tap(now.toolsX + 4 + 150 + 29, now.toolsY + 4 + height / 2)
      await calm(screen)
      const marks = (await screen.probe()).marks
      assert.ok(['', '吾輩《よみ》'].includes(marks), `変換の途中で付けた：${marks}`)
      assert.equal(await screen.text(), SAMPLE)
      // 欄を開いたまま、外を押すと、欄が閉じて、読みは付かない
      now = await choose(screen, env, true)
      await tap(...toolSpot(now, env, 0))
      await calm(screen)
      await screen.commit('そと')
      await tap(...BLANK)
      await calm(screen)
      assert.equal((await screen.probe()).toolsX, undefined, '外を押しても、欄が残った')
      assert.equal(await screen.text(), SAMPLE)
      await ordinary(screen, env)
      return notes.join('、')
    }

    const title = async (screen) => {
      const { tap } = hand(screen, env)
      const body = await screen.text()
      // パソコンは Enter、スマホはキーボードに Enter が無いことがあるので、外を押して確かめる
      const confirmBar = async () => {
        if (env.phone) await tap(...BLANK)
        else await screen.press('Enter')
        await calm(screen)
      }
      // 帯の名前（今の場面の名前）を直す。目次が閉じている間は、帯の決まった所を押せる
      const editBar = async (text) => {
        await tap(...env.title)
        await calm(screen)
        await screen.press('Control+a', 'Backspace')
        if (text) await screen.commit(text)
      }
      // 名前が1字でも、ボタンは幅が44ピクセル以上ある（左の端から、44ピクセルの右の端を押す。#184）
      await editBar('一')
      await confirmBar()
      assert.equal((await screen.probe()).barName, '一')
      assert.equal((await screen.probe()).title, '', '帯の名前を直して、作品の題名が替わった')
      await tap(...env.titleEdge)
      await calm(screen)
      assert.equal((await screen.probe()).titleField, '一', '名前が1字のとき、ボタンの右の端が押せない')
      await confirmBar()
      // 長い名前でも、帯の「表示」が押せる
      for (const [name, text] of [['絵文字', '👨‍👩‍👧‍👦😀'], ['とても長い文', '長'.repeat(3000)]]) {
        await editBar(text)
        await confirmBar()
        const now = await screen.probe()
        assert.equal(now.titleField, undefined, `帯・${name}：欄が閉じない`)
        assert.equal(now.barName, text, `帯・${name}：名前が違う`)
        assert.equal(await screen.text(), body, `帯・${name}：本文が変わった`)
      }
      await screen.settle()
      await menuOpen(screen, env, true)
      await tap(...env.view)
      assert.equal(await menuOpen(screen, env), true, '長い名前で、「表示」が押せない')
      await tap(...BLANK)
      // 帯の名前の変換の途中に「元に戻す」を押す
      await editBar('')
      await screen.compose('かいだい')
      await tap(...env.undo)
      await calm(screen)
      // 「元に戻す」は本文の操作なので、押すと貼った本文が戻ることはあるが、名前の文字が本文に入ってはいけない
      const undone = await screen.text()
      assert.ok(undone === body || undone === '', `名前の変換の途中に「元に戻す」で、本文が変わった：${undone.slice(0, 30)}`)
      await screen.press('Escape')
      await screen.settle()
      await tap(...BLANK)
      await calm(screen)
      const text = await screen.text()

      // 作品の題名は、目次の「題名を変える」の窓で直す（#468）
      const edit = async (words) => {
        await screen.openWorkTitle(env.phone)
        await screen.press('Backspace')
        if (words) await screen.commit(words)
      }
      const confirm = async () => {
        if (env.phone) {
          const now = await screen.until((now) => now.spots?.['rename:ok'])
          await tap(now.spots['rename:ok'].x, now.spots['rename:ok'].y)
        } else await screen.press('Enter')
        await screen.until((now) => !now.workRename)
        await calm(screen)
      }
      const cases = [
        ['空', '', ''],
        ['空白だけ', ' 　 ', ''],
        ['絵文字', '👨‍👩‍👧‍👦😀', '👨‍👩‍👧‍👦😀'],
        ['結合文字', 'ゆ\u3099\u3099', 'ゆ\u3099\u3099'],
        ['とても長い文', '長'.repeat(3000), '長'.repeat(3000)],
      ]
      for (const [name, words, expected] of cases) {
        await edit(words)
        await confirm()
        const now = await screen.probe()
        assert.equal(now.workField, undefined, `${name}：窓が閉じない`)
        assert.equal(now.title, expected, `${name}：題名が違う`)
        assert.equal(await screen.text(), text, `${name}：本文が変わった`)
        assert.deepEqual(screen.errors, [], name)
      }
      // 制御文字は、欄に入っても、壊れない
      await edit('\u0007\u0000a\tb')
      await confirm()
      assert.equal(typeof (await screen.probe()).title, 'string')
      assert.deepEqual(screen.errors, [])
      // 変換の途中で、窓の外を押す：取りやめになり、題名も本文も壊れない
      const settled = (await screen.probe()).title
      await edit('')
      await screen.compose('とうだい')
      await tap(...BLANK)
      await screen.until((now) => !now.workRename)
      await calm(screen)
      assert.equal((await screen.probe()).title, settled, '変換の途中で外を押して、題名が変わった')
      assert.equal(await screen.text(), text)
      await screen.closeSide(env.phone)
      // スマホは、面を閉じても本文にフォーカスは戻らない。本文を押して、書ける状態にする
      if (env.phone) await tap(...BLANK)
      await ordinary(screen, env)
      // 開き直しても、最後に確かめた題名のまま
      const { title } = await screen.probe()
      await screen.saved()
      await screen.page.reload()
      await screen.ready()
      assert.equal((await screen.probe()).title, title)
    }

    const conversion = async (screen) => {
      const { tap } = hand(screen, env)
      const word = 'へんかん'
      // 本文や題名を押すと、ブラウザが変換を確定する（`commit`）。帯のボタンは、変換の途中のまま押される
      const operations = {
        元に戻す: async () => tap(...env.undo),
        表示を開いて閉じる: async () => {
          await tap(...env.view)
          await calm(screen)
          await tap(...BLANK)
        },
        ...(env.phone
          ? {}
          : {
              // パソコンの保存。変換の途中の文字も、続けて打てる
              '保存（Ctrl+S）を続けて押す': async () => screen.press('Control+s', 'Control+s', 'Control+s'),
            }),
        '表示を開いて、「表示」で閉じる': async () => {
          await tap(...env.view)
          await calm(screen)
          await tap(...env.view)
        },
        本文を押す: async () => {
          await screen.commit(word)
          await tap(...BLANK)
        },
        題名を押す: async () => {
          await screen.commit(word)
          await tap(...env.title)
          await calm(screen)
          await tap(...BLANK)
        },
      }
      for (const [name, operate] of Object.entries(operations)) {
        const before = await screen.text()
        await screen.compose(word)
        await calm(screen)
        await operate()
        await calm(screen)
        // 途中の文字は、本文に入っているか、消えているか。重ならない
        const middle = await screen.text()
        assert.ok(count(middle, word) - count(before, word) <= 1, `${name}：変換の文字が重なった：${middle}`)
        await screen.commit('確定')
        await calm(screen)
        const after = await screen.text()
        assert.equal(count(after, '確定') - count(before, '確定'), 1, `${name}：確定の文字が1つでない：${after}`)
        assert.equal((await screen.probe()).marked, 0, `${name}：変換の途中のまま`)
        assert.deepEqual(screen.errors, [], name)
      }
      // 開いたまま、戻らずに閉じる。見えていた途中の文字も残る（#204）
      for (const [name, at] of Object.entries({ 表示: env.view, 題名: env.title })) {
        await screen.compose(word)
        await calm(screen)
        await tap(...at)
        await calm(screen)
        const shown = await screen.text()
        await screen.saved()
        await screen.page.reload()
        await screen.ready()
        assert.equal(await screen.text(), shown, `「${name}」を開いたまま閉じると、変換の途中の文字が消えた`)
        await tap(...BLANK)
      }
      await ordinary(screen, env)
    }

    const overlap = async (screen) => {
      const { tap } = hand(screen, env)
      const width = env.width
      const clipboard = () => screen.page.evaluate(() => navigator.clipboard.readText())
      await screen.page.evaluate(() => navigator.clipboard.writeText('さいしょの中身'))
      // 1. 選んだ文の道具が出ているところへ、「表示」のメニューを重ねる
      let now = await choose(screen, env)
      await menuOpen(screen, env, true)
      await tap(...env.view)
      assert.equal(await menuOpen(screen, env), true, '道具が出ていると、「表示」が開かない')
      // メニューと道具が重なる所を押しても、メニューの側だけが受ける（道具は動かない）
      const stacked = now.vertical
      const label = Math.max(...LABELS.map((one) => 13 * one.length + 20))
      const box = {
        left: now.toolsX,
        top: now.toolsY,
        right: now.toolsX + (stacked ? label + 8 : LABELS.reduce((sum, one) => sum + 13 * one.length + 20, 8)),
        bottom: now.toolsY + (stacked ? bar(env) * 4 + 8 : bar(env) + 8),
      }
      const menu = { left: width - 261, top: 52, right: width - 13, bottom: env.phone ? 308 : 277 }
      const cross = [Math.max(box.left, menu.left), Math.max(box.top, menu.top), Math.min(box.right, menu.right), Math.min(box.bottom, menu.bottom)]
      const overlap = cross[0] < cross[2] && cross[1] < cross[3]
      if (overlap) {
        // 2つが重なる所を、真ん中から順に押す
        await tap((cross[0] + cross[2]) / 2, (cross[1] + cross[3]) / 2)
        await calm(screen)
        assert.equal(await screen.text(), SAMPLE, '重なる所を押して、本文が変わった')
        assert.equal(await clipboard(), 'さいしょの中身', '重なる所を押して、道具が動いた')
        assert.equal((await screen.probe()).marks, '', '重なる所を押して、道具が動いた')
      }
      assert.deepEqual(screen.errors, [])
      // 2. 「表示」を開いたまま、向きを変える（パソコンは窓の大きさを変える）。メニューは右上に付いて来る
      const { height } = screen.page.viewportSize()
      const turned = env.phone ? { width: height, height: width } : { width: 600, height: 420 }
      if (!(await menuOpen(screen, env))) await tap(...env.view)
      await screen.repainted(() => screen.page.setViewportSize(turned))
      // 横長（幅 600 以上）になると、スマホでもパソコンと同じ大きさの並びになる
      const now2 = { phone: false, width: turned.width }
      const size = (await screen.probe()).size
      await tap(...item(now2, size === 21 ? '中' : '大'))
      await calm(screen)
      assert.notEqual((await screen.probe()).size, size, '向きを変えたあと、メニューの項目が押せない')
      await tap(...item(now2, '中'))
      await screen.repainted(() => screen.page.setViewportSize({ width, height }))
      assert.equal((await screen.probe()).size, 18)
      assert.equal(await menuOpen(screen, env), true, '元の向きに戻したら、メニューが消えた')
      await tap(...BLANK)
      // 3. 道具を出したまま向きを変えても、道具は画面の中にある
      now = await choose(screen, env)
      await screen.repainted(() => screen.page.setViewportSize(turned))
      const turnedTools = await screen.probe()
      if (turnedTools.toolsX !== undefined) {
        assert.ok(turnedTools.toolsX >= 0 && turnedTools.toolsX < turned.width - 40, `道具が画面の外 ${turnedTools.toolsX}`)
        assert.ok(turnedTools.toolsY >= 0 && turnedTools.toolsY < turned.height - 20, `道具が画面の外 ${turnedTools.toolsY}`)
      }
      await screen.repainted(() => screen.page.setViewportSize({ width, height }))
      assert.equal(await screen.text(), SAMPLE)
      // 4. 「表示」を開いたまま、キーボードを出す。メニューは上に付いたまま、押せる（スマホ）
      if (env.phone) {
        await tap(...BLANK)
        await calm(screen)
        await tap(...env.view)
        await calm(screen)
        await keyboard(screen, 300)
        const before = (await screen.probe()).size
        await tap(...item(env, before === 21 ? '中' : '大'))
        await calm(screen)
        assert.notEqual((await screen.probe()).size, before, 'キーボードが出ているとき、メニューの項目が押せない')
        await tap(...item(env, '中'))
        await keyboard(screen, 0)
        await tap(...BLANK)
        await calm(screen)
      }
      await ordinary(screen, env)
    }

    const pressBody = async (screen) => {
      const { tap, mash, slide } = hand(screen, env)
      const next = env.vertical ? 'ArrowDown' : 'ArrowRight'
      await screen.press('Control+Home', next, `Shift+${next}`, `Shift+${next}`)
      const { bandX, bandY } = await screen.probe()
      await screen.press(next)
      const chosen = async () => {
        const { start, end } = await screen.probe()
        return SAMPLE.slice(start, end)
      }
      // 2回で単語、3回で段落。間は0.12秒
      await mash([bandX, bandY], 2, 120)
      await calm(screen)
      assert.equal(await chosen(), '吾輩', '2回押して、単語が選ばれない')
      await tap(...BLANK)
      await quiet(screen, 600)
      await mash([bandX, bandY], 3, 120)
      await calm(screen)
      assert.equal(await chosen(), SAMPLE.split('\n')[0], '3回押して、段落が選ばれない')
      // なぞって選ぶ（パソコンはドラッグ、スマホは長押ししてから、そのままなぞる）。本文は変わらない
      await tap(...BLANK)
      await quiet(screen, 600)
      const along = env.vertical ? [0, 1] : [1, 0]
      if (env.phone) {
        const touch = touching(screen)
        await touch('touchStart', [bandX, bandY])
        await wait(700) // 残す：長押しと見なされる長さ。置いたまま待ってからなぞること自体が試験の入力
        for (let i = 1; i <= 8; i++) await touch('touchMove', [bandX + along[0] * i * 12, bandY + along[1] * i * 12])
        await touch('touchEnd')
      } else {
        await slide([bandX, bandY], [bandX + along[0] * 90, bandY + along[1] * 90])
      }
      await calm(screen)
      const dragged = await screen.probe()
      assert.ok(dragged.end - dragged.start > 2, `なぞって選べない：${dragged.start}-${dragged.end}`)
      assert.equal(await screen.text(), SAMPLE)
      // 10回押しても、本文は変わらず、選んだ所は本文の中にある
      await tap(...BLANK)
      await quiet(screen, 600)
      await mash([bandX, bandY], 10)
      await calm(screen)
      const now = await screen.probe()
      assert.equal(await screen.text(), SAMPLE, '押しただけで本文が変わった')
      assert.ok(now.start <= now.end && now.end <= now.length, `選んだ所が本文の外：${now.start}-${now.end}`)
    }

    const keyboardStorm = async (screen) => {
      const { tap } = hand(screen, env)
      const set = (hidden) => screen.page.evaluate((hidden) => window.keyboard(hidden), hidden)
      // 出る・閉じるを30ミリ秒おきに8回。そのあいだに、本文と「元に戻す」を押す
      for (let i = 0; i < 8; i++) {
        await set(i % 2 === 0 ? 300 : 0)
        await wait(30) // 残す：出し入れの間隔。30ミリ秒おきに出し入れしながら押すこと自体が試験の入力
        await tap(...(i % 3 === 0 ? BLANK : env.undo))
        await wait(30) // 残す：出し入れの間隔
      }
      // 閉じたあとの組み直しを待つ
      await screen.repainted(() => set(0))
      let now = await screen.probe()
      assert.equal(now.roomHeight, undefined, '閉じたのに、狭いまま')
      assert.equal(now.split, 0, '閉じたのに、分かれたまま')
      assert.deepEqual(screen.errors, [])
      // 出したまま横長にして、戻す。書いている所が画面の中にある
      await keyboard(screen, 300)
      const { width, height } = screen.page.viewportSize()
      await screen.repainted(() => screen.page.setViewportSize({ width: height, height: width }))
      await screen.repainted(() => screen.page.setViewportSize({ width, height }))
      await keyboard(screen, 0)
      now = await screen.probe()
      assert.equal(now.roomHeight, undefined)
      assert.equal(now.split, 0)
      // 出して、閉じる途中に、「表示」を押す
      await keyboard(screen, 300)
      await set(0)
      await tap(...env.view)
      await calm(screen)
      await tap(...BLANK)
      await calm(screen)
      assert.equal((await screen.probe()).roomHeight, undefined)
      await ordinary(screen, env)
    }

    // 1つの画面で続けて試せるものは、1件にまとめる（画面を開く時間が、1件ごとにかかるため）
    // 帯のボタン・窓・「このタブで書く」は、書き方で動きが変わらないので、パソコンは横書き、スマホは縦書き（スマホの初めの書き方）だけで動かす
    if (env.vertical === env.phone) {
      await check(`変な操作：「元に戻す」「やり直す」の連打、途中で外へずらす、長押しは、押した数だけ効く・${env.name}`, async ({ open }) => {
        await undoRedo(await open(init()))
      }, env.options)
    }

    await once(`変な操作：「表示」のメニューの連打と、道具との重なり、向きの変更、キーボード・${env.name}`, async ({ open }) => {
      const screen = await open(init('keyboard'))
      await viewMenu(screen)
      await screen.press('Control+a')
      await prepare(screen)
      await overlap(screen)
      if (env.phone) await keyboardStorm(screen)
    }, env.options)

    await once(`変な操作：帯の「元に戻す」「やり直す」と題名を0.7秒押す。パソコンは説明が出る・${env.name}`, async ({ open }) => {
      await longPress(await open(init()))
    }, env.options)

    await check(`変な操作：本文を続けて押す、選んだ文の道具の連打、ずらして離す、閉じる途中に押す・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      await prepare(screen)
      await pressBody(screen)
      await tools(screen)
    }, env.options)

    await check(`変な操作：ルビの読みに、空・空白だけ・とても長い文・絵文字・制御文字を入れて付ける・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      await prepare(screen)
      return ruby(screen)
    }, env.options)

    await check(`変な操作：題名に空・長い文・絵文字・制御文字を入れる。変換の途中に、ほかを押す・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      await prepare(screen)
      await title(screen)
      await conversion(screen)
    }, env.options)

    // 消した直後に、消したものと同じ文を入れる（#203）。キーで消した直後は、隠した入力欄にまだ消す前の文と選択が残っていて、
    // 同じ文が入っても中身が変わらず、入った文として扱われなかった。描き直しを待たずに、消すのと入れるのを続けて送る
    await check(`変な操作：すべて選んで消した直後に、同じ文を100回入れても、毎回入る・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      const word = 'あいう'
      await screen.paste(word)
      await screen.saved()
      const missed = []
      for (let round = 1; round <= 100; round++) {
        await screen.settle()
        await screen.press('Control+a')
        await screen.settle()
        // 選ぶのは準備。消すキーと、キーボードからの文字を、返事を待たずに続けて送る
        const erased = screen.press('Delete')
        const typed = screen.commit(word)
        await Promise.all([erased, typed])
        await screen.settle()
        const text = await screen.text()
        if (text !== word) missed.push(`${round}回目：${JSON.stringify(text)}`)
      }
      assert.deepEqual(missed, [], '消した直後に入れた文が、本文に入らなかった')
      await ordinary(screen, env)
    }, env.options)

    // 開いた直後の入力欄の写し（#322）。ソフトキーボードは入力欄の中身を見て、消す・直すを決める。写しが空のままだと、
    // 開いた直後の消す操作が効かず、候補に前の文が出ない。写しは、押す・打つなどの出来事のあとに作り直されるので、
    // 開いただけでは作られていなかった。写しは、何も押さずに開いた直後を見る
    const BODY = '吾輩は猫である。名前はまだ無い。'
    const reopened = async (open) => {
      const screen = await open(init())
      await screen.paste(BODY)
      await screen.saved()
      await screen.page.reload()
      await screen.ready()
      const mirror = () => screen.page.evaluate(() => document.querySelector('textarea').value)
      // 開き直した直後は、カーソルが最後に書いた所（ここでは貼った文の終わり）にある。何も押さずに見る
      await eventually(mirror, (value) => value === BODY, '開いた直後の入力欄に、本文が写っていない', 3000)
      assert.equal(await screen.text(), BODY)
      return screen
    }

    await check(`変な操作：作品を開いた直後に、変換を受ける入力欄が本文を写し、変換が効く・${env.name}`, async ({ open }) => {
      const screen = await reopened(open)
      // 開いた直後に、変換の途中の文字を入れても、確定しても、本文のカーソルの所に入る
      await screen.compose('へんかん')
      await screen.commit('変換')
      assert.equal(await screen.text(), `${BODY}変換`, '開いた直後の変換が、本文に入らない')
      await ordinary(screen, env)
    }, env.options)

    // ソフトキーボードの消す操作は、ブラウザの変換の仕組み（CDP）でしか作れない。CDP の無い環境は、理由つきで対象外になる
    await check(`変な操作：作品を開いた直後に、ソフトキーボードの消す操作が効く・${env.name}`, async ({ open }) => {
      const screen = await reopened(open)
      await screen.commit('変換')
      await screen.imeBackspace()
      assert.equal(await screen.text(), `${BODY}変`, '開いた直後の消す操作が、本文に効かない')
      await ordinary(screen, env)
    }, { ...env.options, needs: ['cdp'] })

    // 開き直したときのカーソル（#323）。最後に書いた所に置き、そこを見せる。書き方と端末で、見える範囲が変わる
    const ROWS = Array.from({ length: 300 }, (_, i) => `${i + 1}行目。`).join('\n')
    await check(`開き直した直後は、カーソルが最後に書いた所（最初の画面に入らない奥）にあり、そこまで送られて見えている・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      await screen.paste(ROWS)
      // 場面の終わりでも先頭でもない、150段落目のはじめに最後に書く（1段落は1行なので、書く向きの「次の行」へ149回）
      await screen.press('Control+Home', ...Array(149).fill(env.vertical ? 'ArrowLeft' : 'ArrowDown'))
      await screen.commit('ここ')
      const written = await screen.probe()
      assert.ok(written.caretX !== undefined, '書いた所が見えていない（準備）')
      // 書いた所を作品に残す保存まで済むのを待つ
      await screen.saved()
      await screen.quiet(1500)
      await screen.saved()
      const text = await screen.text()
      assert.ok(text.includes('\nここ150行目。\n'), '150段落目に書けていない（準備）')
      await screen.page.reload()
      await screen.ready()
      const now = await screen.until((now) => now.head !== undefined && now.caretX !== undefined)
      assert.equal(await screen.text(), text)
      assert.equal(now.head, written.head, '開き直したら、カーソルが最後に書いた所に無い')
      assert.ok(now.position > 0, '最初の画面のまま（奥へ送られていない）')
      const { height } = screen.page.viewportSize()
      const inside = now.caretX > 0 && now.caretX < env.width && now.caretY > 0 && now.caretY < height
      assert.ok(inside, `最後に書いた所が見えていない：(${now.caretX}, ${now.caretY})`)
      await ordinary(screen, env)
    }, env.options)

    await check(`変な操作：選んで、同じ文を入れても、増えも消えもしない。「元に戻す」で、1つずつ戻る・${env.name}`, async ({ open }) => {
      const screen = await open(init())
      const { tap } = hand(screen, env)
      // 打つたびに別の操作になるよう、カーソルを動かす
      for (const step of ['前', 'あいう']) {
        await screen.press('Control+End')
        await screen.commit(step)
        await screen.press('Control+Home')
      }
      await screen.saved()
      assert.equal(await screen.text(), '前あいう')
      // 全部を選んで、同じ文を入れる
      await screen.press('Control+a')
      await screen.settle()
      await screen.commit('前あいう')
      await screen.settle()
      assert.equal(await screen.text(), '前あいう', '同じ文を入れたら、本文が変わった')
      // 同じ文を入れたのは、直前に打った文と同じ操作に数えられる。「元に戻す」1回で、「あいう」を打つ前へ戻り、2回で空になる
      await tap(...env.undo)
      await calm(screen)
      assert.equal(await screen.text(), '前', '同じ文を入れたあと、「元に戻す」1回で、入れる前へ戻らない')
      await tap(...env.undo)
      await calm(screen)
      assert.equal(await screen.text(), '', '「元に戻す」2回で、空にならない')
      await ordinary(screen, env, '')
    }, env.options)


    // --- 窓のボタン ---
    if (env.vertical === env.phone) {
      await check(`変な操作：窓のボタンの連打、ずらして離す、窓の後ろを押す、向きを変える、確かめる窓を続けて押す・${env.name}`, async ({ context, open }) => {
        await faulty(context, killable)
        const screen = await open(init())
        const { tap, mash, slide } = hand(screen, env)
        const navigations = []
        screen.page.on('framenavigated', (frame) => frame === screen.page.mainFrame() && navigations.push(frame.url()))
        const clipboard = () => screen.page.evaluate(() => navigator.clipboard.readText())
        const sentinel = 'さいしょの中身'
        await screen.page.evaluate((text) => navigator.clipboard.writeText(text), sentinel)
        await screen.commit('保存した文')
        await screen.saved()
        await screen.commit('まだの文')
        await tell(screen, 'die')
        assert.equal((await screen.until((now) => now.dialog)).dialog, '保存できなくなりました')
        // 押したまま外へずらして離すと、コピーされない
        await slide(env.rescue.copy, BLANK)
        await calm(screen)
        await wait(150) // 残す：何も起きないことを、時間をおいて見る間。クリップボードの書き込みが遅れて済んでも、書き換わらないこと
        assert.equal(await clipboard(), sentinel, 'ずらして離したのにコピーされた')
        // 窓の後ろの「表示」と本文は、押しても動かない
        await tap(...env.view)
        await tap(...item(env, '大'))
        await tap(...BLANK)
        await calm(screen)
        const behind = await screen.probe()
        assert.deepEqual([behind.size, behind.dialog, behind.start, behind.end], [18, '保存できなくなりました', 9, 9], '窓の後ろが動いた')
        // 窓を開いたまま向きを変える（パソコンは窓の大きさを変える）。窓は出たまま、元の大きさに戻すとボタンが同じ所に戻る
        const { width, height } = screen.page.viewportSize()
        await screen.repainted(() => screen.page.setViewportSize(env.phone ? { width: height, height: width } : { width: 600, height: 420 }))
        assert.equal((await screen.probe()).dialog, '保存できなくなりました', '向きを変えたら窓が消えた')
        await screen.repainted(() => screen.page.setViewportSize({ width, height }))
        // 「コピーせずに開き直す」の確かめる窓。続けて押しても、捨てない（「開き直す」の場所に、確かめる窓の「戻る」が来る）
        await mash(env.rescue.reopen, 10)
        await calm(screen)
        assert.equal(navigations.length, 0, '確かめる前に開き直した（捨てた）')
        assert.equal(await screen.text(), '保存した文まだの文')
        let now = await screen.probe()
        assert.ok(['コピーせずに開き直しますか', '保存できなくなりました'].includes(now.dialog), `窓が ${now.dialog}`)
        if (now.dialog === 'コピーせずに開き直しますか') {
          await slide(env.confirm.discard, BLANK)
          await calm(screen)
          assert.equal(navigations.length, 0, 'ずらして離したのに、捨てた')
          await tap(...env.confirm.back)
          await calm(screen)
        }
        assert.equal((await screen.probe()).dialog, '保存できなくなりました')
        // 「全文をコピー」を10回押しても、コピーするのは同じ全文
        await mash(env.rescue.copy, 10)
        await copied(clipboard, '保存した文まだの文', '全文コピーの中身')
        assert.equal(await screen.text(), '保存した文まだの文')
        // コピーしたあとの「開き直す」は10回押しても、開き直すのは1回で、保存した所から続く
        await screen.page.evaluate(() => (window.before = true))
        await mash(env.rescue.reopen, 10)
        await screen.page.waitForFunction(() => !window.before && window.fuminel, undefined, { timeout: 15000 })
        await screen.ready()
        await calm(screen) // 押しはすべて送り終えている。新しい画面が描き終わって落ち着いても、開き直しが増えないこと
        assert.equal(navigations.length, 1, `開き直しが ${navigations.length} 回`)
        assert.equal(await screen.text(), '保存した文')
        // 内部のエラーで止まった窓（捨てる文が無い）。「開き直す」を10回押しても、開き直すのは1回
        await screen.saved()
        await tell(screen, 'die')
        assert.equal((await screen.until((now) => now.dialog)).dialog, '画面が止まりました')
        await screen.page.evaluate(() => (window.before = true))
        await mash(env.reopen, 10)
        await screen.page.waitForFunction(() => !window.before && window.fuminel, undefined, { timeout: 15000 })
        await screen.ready()
        await calm(screen) // 押しはすべて送り終えている。新しい画面が描き終わって落ち着いても、開き直しが増えないこと
        assert.equal(navigations.length, 2, `開き直しが ${navigations.length - 1} 回`)
        assert.equal(await screen.text(), '保存した文')
        await ordinary(screen, env)
      }, env.options)
    }

    // --- 新しい版の案内の「開き直す」 ---
    if (env.vertical === env.phone) {
      await check(`変な操作：新しい版の「開き直す」の連打は、開き直すのが1度だけ・${env.name}`, async ({ open }) => {
        const screen = await open(init())
        const navigations = []
        screen.page.on('framenavigated', (frame) => frame === screen.page.mainFrame() && navigations.push(frame.url()))
        await screen.commit('前の文。')
        server.answer = (name) => (name.startsWith('fonts/part-') ? 404 : undefined)
        await screen.commit('鬱蒼たる竈')
        await screen.until((now) => now.notice)
        // 新しい版が配られたことにして、開き直したあとは案内が出ないようにする
        server.answer = () => undefined
        await screen.page.evaluate(() => (window.before = true))
        await hand(screen, env).mash(env.renew, 10)
        await screen.page.waitForFunction(() => !window.before && window.fuminel, undefined, { timeout: 15000 })
        await screen.ready()
        await calm(screen) // 押しはすべて送り終えている。新しい画面が描き終わって落ち着いても、開き直しが増えないこと
        assert.equal(navigations.length, 1, `開き直しが ${navigations.length} 回`)
        assert.equal(await screen.text(), '前の文。鬱蒼たる竈')
        // 部品が無いふりをして出た、読み込みの失敗の記録は、開き直す前の分
        screen.errors.length = 0
        await ordinary(screen, env)
      }, env.options)
    }

    // --- 「このタブで書く」 ---
    if (env.vertical === env.phone) {
      await check(`変な操作：「このタブで書く」の連打と、ずらして離すは、頼むのが1度だけ・${env.name}`, async ({ open }) => {
        const first = await open(`${SENT};${init()}`)
        await prepare(first)
        const second = await open(`${SENT};${init()}`)
        await second.until((now) => now.mode === 'ReadOnly')
        // 押したまま外へずらして離すと、頼まない
        await hand(second, env).slide(env.take, BLANK)
        await calm(second)
        assert.equal(await sent(second, 'take-over'), 0, 'ずらして離したのに頼んだ')
        assert.equal((await second.probe()).mode, 'ReadOnly')
        // 10回押しても、頼むのは1度
        await hand(second, env).mash(env.take, 10)
        await second.until((now) => now.mode === 'Writable')
        await first.until((now) => now.mode === 'ReadOnly')
        assert.equal(await sent(second, 'take-over'), 1, `「このタブで書く」を何度も頼んだ：${JSON.stringify(await second.page.evaluate(() => window.sent))}`)
        assert.equal(await second.text(), SAMPLE)
        await ordinary(second, env)
        assert.deepEqual([...first.errors, ...second.errors], [])
      }, env.options)
    }

    // --- 読み込み中 ---
    await once(`変な操作：読み込み中の画面を続けて押しても、開き終えたらすぐ打てる・${env.name}`, async ({ open }) => {
      // 読み込み中の画面が消えるまで、描き直しを0.6秒ずつ待たせる
      const slow = `(() => {
        const request = window.requestAnimationFrame.bind(window)
        window.requestAnimationFrame = (run) => (document.getElementById('loading') ? setTimeout(() => request(run), 600) : request(run))
      })()`
      const screen = await open(`${slow};${init()}`)
      await screen.page.reload({ waitUntil: 'commit' })
      const covered = () => document.getElementById('loading') && document.activeElement?.tagName === 'TEXTAREA'
      await screen.page.waitForFunction(covered, undefined, { timeout: 15000 })
      // 最初の絵が出るときに焦点を取り直すので、消えるまで押し続ける
      let presses = 0
      for (; await screen.page.evaluate(() => Boolean(document.getElementById('loading'))); presses++) await hand(screen, env).mash(BLANK, 1)
      assert.ok(presses > 3, `読み込み中の画面を ${presses} 回しか押せなかった`)
      await screen.ready()
      await ordinary(screen, env, '')
    }, env.options)

    // --- 描き直しの遅い端末 ---
    await once(`変な操作：描き直しが遅い端末で、消えたはずのメニューや帯を続けて押しても、効くのは1回だけ・${env.name}`, async ({ open }) => {
      // 次の描き直しまで、`window.slow` ミリ秒待たせる
      const slow = `(() => {
        window.slow = 0
        const request = window.requestAnimationFrame.bind(window)
        window.requestAnimationFrame = (run) => (window.slow ? setTimeout(() => request(run), window.slow) : request(run))
      })()`
      const screen = await open(`${slow};${init()}`)
      await prepare(screen)
      const { tap } = hand(screen, env)
      const lag = (ms) => screen.page.evaluate((ms) => (window.slow = ms), ms)
      /** 描き直しを遅らせて、0.1秒おきに `times` 回押す。 */
      const press = async (spot, times) => {
        await lag(700)
        for (let i = 0; i < times; i++) {
          await tap(...spot)
          await wait(100) // 残す：押す間隔。描き直しが遅れている間に、0.1秒おきに押すこと自体が試験の入力
        }
        await lag(0)
        // 遅らせていた描き直しが出尽くすまで、遅れの長さ（700ms）より長く、描かれないのを待つ
        await screen.quiet(800)
      }
      await screen.page.evaluate(() => navigator.clipboard.writeText('貼る字'))
      const pasted = SAMPLE.replace('吾輩', '貼る字')
      let now = await choose(screen, env)
      if (env.phone) {
        await press([now.tool4X, now.tool4Y], 3)
      } else {
        await screen.page.mouse.click(now.bandX, now.bandY, { button: 'right' })
        await calm(screen)
        now = await screen.probe()
        // 右端では、メニューが画面に収まる所へずれる
        const left = Math.min(now.menuX, screen.page.viewportSize().width - 8 - 176)
        await press([left + 60, now.menuY + 22 + 2 * 32], 3)
      }
      assert.equal(await screen.text(), pasted, '貼り付けが1回でない')
      // 受けなかった押しのあとも、本文を押し直さずに、キーボードが効く
      if (env.phone) await tap(...env.undo)
      else await screen.press('Control+z')
      await calm(screen)
      assert.equal(await screen.text(), SAMPLE, '1回で戻らない')
      // 傍点は、2回で付いて外れ、3回で付く
      now = await choose(screen, env)
      await press(toolSpot(now, env, 1), 2)
      assert.equal((await screen.probe()).marks, '', '傍点を2回押して、外れていない')
      await press(toolSpot(now, env, 1), 3)
      assert.equal((await screen.probe()).marks, '《《吾輩》》', '傍点を3回押して、付いていない')
      await tap(...env.undo)
      await ordinary(screen, env)
    }, env.options)

    // --- 右クリックのメニュー（パソコンだけ。スマホには右クリックが無い） ---
    if (!env.phone) {
      await check(`変な操作：右クリックのメニューの連打、外の右クリックで開き直す、ずらして離す、「表示」と同時に開く、窓の大きさを変える・${env.name}`, async ({ open }) => {
        const screen = await open(init())
        await prepare(screen)
        const { tap, mash, slide } = hand(screen, env)
        // 縦書きでも横書きでも、字の無い所。メニューが下に収まる高さ
        const MIDDLE = [300, 400]
        const clipboard = () => screen.page.evaluate(() => navigator.clipboard.readText())
        const right = (x, y) => screen.page.mouse.click(x, y, { button: 'right' })
        const spot = async (index) => {
          const { menuX, menuY } = await screen.probe()
          const left = Math.min(menuX, screen.page.viewportSize().width - 8 - 176)
          return [left + 60, menuY + 22 + index * 32]
        }
        // メニューの上を10回続けて右クリックしても、メニューは動かず、1つのまま
        // （描かれる前に次を押すと、あとに押した所に開く。1つだけ開くことは変わらない）
        await right(300, 400)
        await calm(screen)
        for (let i = 1; i < 10; i++) {
          await right(300 + i * 10, 400)
          await wait(60) // 残す：連打の間隔
        }
        await screen.settle()
        let now = await screen.probe()
        assert.deepEqual([now.menuX, now.menuY], [300, 400], '開いているメニューが動いた')
        // メニューの外を右クリックすると、今のメニューを閉じて、押した所に開き直す（#183）
        await right(620, 250)
        await calm(screen)
        now = await screen.probe()
        assert.deepEqual([now.menuX, now.menuY], [620, 250], '外を右クリックしても、押した所に開き直さない')
        // 離れた2か所を交互に、0.06秒おきに10回右クリックしても、最後に押した所に1つだけ開く
        const places = [[150, 200], [620, 450]]
        for (let i = 0; i < 10; i++) {
          // 最後だけ、前のメニューが描かれてから押す。描き直す前は、もう無いメニューの上を押したことになる
          if (i === 9) await calm(screen)
          await right(...places[i % 2])
          await wait(i % 3 === 0 ? 0 : 60) // 残す：連打の間隔
        }
        await calm(screen)
        now = await screen.probe()
        assert.deepEqual([now.menuX, now.menuY], places[1], '右クリックの連打のあと、最後に押した所に開いていない')
        assert.equal(now.start, now.end, '右クリックで選ばれた')
        await screen.press('Escape')
        await calm(screen)
        assert.equal((await screen.probe()).menuX, undefined, '1度閉じても、メニューが残った')
        await right(300, 400)
        await calm(screen)
        // 押したまま外へずらして離すと、「すべて選択」は選ばれない
        await slide(await spot(3), BLANK)
        await calm(screen)
        now = await screen.probe()
        assert.equal(now.start, now.end, 'ずらして離したのに、全部選ばれた')
        if (now.menuX !== undefined) await screen.press('Escape')
        // 選んだ文の上で開いたメニューも、外の右クリックで開き直す
        now = await choose(screen, env)
        await right(now.bandX, now.bandY)
        await calm(screen)
        now = await screen.probe()
        const first = [now.menuX, now.menuY]
        for (const at of [[620, 250], [200, 150], [700, 500]]) {
          await right(...at)
          await calm(screen)
          now = await screen.probe()
          assert.deepEqual([now.menuX, now.menuY], at, `選んだ文のメニューのあと、${at}を右クリック ${first}`)
        }
        await screen.press('Escape')
        await calm(screen)
        assert.equal((await screen.probe()).menuX, undefined, '閉じたはずのメニューが残った')
        // 「貼り付け」を10回押しても、貼るのは1回
        await screen.page.evaluate(() => navigator.clipboard.writeText('貼る字'))
        await right(...MIDDLE)
        await calm(screen)
        assert.equal((await screen.probe()).start, (await screen.probe()).end, '字の無い所の右クリックで、選びが残った')
        await mash(await spot(2), 10)
        await screen.until((now) => now.length > SAMPLE.length)
        await calm(screen)
        const pasted = await screen.text()
        assert.equal(count(pasted, '貼る字'), 1, `貼り付けが ${count(pasted, '貼る字')} 回`)
        assert.equal(pasted.length, SAMPLE.length + 3)
        // 「切り取り」を10回押しても、切り取るのは1回
        now = await choose(screen, env)
        await right(now.bandX, now.bandY)
        await calm(screen)
        await mash(await spot(0), 10)
        await screen.until((now) => now.length < pasted.length)
        await calm(screen)
        assert.equal(await screen.text(), pasted.replace('吾輩', ''), '切り取りが2回以上効いた、または効かない')
        await copied(clipboard, '吾輩', '切り取りの中身')
        // 「表示」のメニューと右クリックのメニューは、同時には開かない
        await menuOpen(screen, env, true)
        await tap(...env.view)
        assert.equal(await menuOpen(screen, env), true)
        await right(...MIDDLE)
        await calm(screen)
        assert.equal((await screen.probe()).menuX, MIDDLE[0], '「表示」を開いたままで、右クリックのメニューが出ない')
        assert.equal(await menuOpen(screen, env), false, '2つのメニューが同時に開いた')
        await tap(...env.view)
        await calm(screen)
        assert.equal((await screen.probe()).menuX, undefined, '「表示」を押しても、右クリックのメニューが残った')
        assert.equal(await menuOpen(screen, env), true)
        await tap(...BLANK)
        // 右クリックのメニューを開いたまま窓の大きさを変えても、押せて、閉じられる
        await right(...MIDDLE)
        await screen.repainted(() => screen.page.setViewportSize({ width: 500, height: 420 }))
        assert.notEqual((await screen.probe()).menuX, undefined)
        await screen.press('Escape')
        await screen.repainted(() => screen.page.setViewportSize({ width: 900, height: 640 }))
        assert.equal((await screen.probe()).menuX, undefined)
        await ordinary(screen, env)
      }, env.options)
    }
  }
}
