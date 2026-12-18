// 本棚の「表示」の窓（#412）。check.mjs から呼ぶ。
//
// 本棚の操作なので、書き方では変わらない（`.claude/rules/tests.md`）。パソコン（縦書き）1通りと、スマホ（指だけ）1通り。
// 押す所は、画面が `probe` の `spots`（`display-open`・`display-size`・`display-info:<名前>`…）で教える。
// 列の数や出す情報の計算そのものは `ui` の単体試験。ここでは、押すとその計算が使われて、後ろの本棚に出ることを見る。
// 試験の名前は、どれも「本棚」を含む（`node check.mjs 本棚`）。
import assert from 'node:assert/strict'
import { Screen } from './browser.mjs'
import { direction, hand, ONCE } from './misuse.mjs'
import { books, EXCERPT } from './shelf-books.mjs'

const seed = (screen, rows) => screen.page.evaluate((rows) => window.fuminel.seed_shelf(rows), rows)

/** 点が箱の中にある。 */
const inside = ([x, y], box) => x >= box.x - box.w / 2 && x <= box.x + box.w / 2 && y >= box.y - box.h / 2 && y <= box.y + box.h / 2

export const checkShelfDisplay = async ({ check, server }) => {
  for (const env of ONCE) {
    const options = env.phone ? env.options : { viewport: { width: 1000, height: 640 } }
    const at = (screen) => hand(screen, env)
    const shelfOf = (context, init = '') =>
      Screen.openShelf(context, server.url, `${direction(env)};localStorage.setItem('fuminel-look', 'margin');${init}`)
    /** 8冊。2冊目に文の続きを持たせる（1冊目は横長の1枚になり、表紙の欄を持たない）。 */
    const fill = async (screen) => {
      const rows = books().slice(0, 8)
      rows[1].excerpt = EXCERPT
      await seed(screen, rows)
      return screen.until((now) => now.place === 'shelf' && now.usable && now.titleFont && now.books.length === 8 && now.display?.cols)
    }
    const press = async (screen, key) => {
      const now = await screen.until((now) => now.spots?.[key])
      await at(screen).tap(now.spots[key].x, now.spots[key].y)
    }
    /** 大きさの3つの区切り（詰める・ふつう・ゆったり）のうち、`index` 番目を押す。 */
    const size = async (screen, index) => {
      const now = await screen.until((now) => now.spots?.['display-size'])
      const bar = now.spots['display-size']
      await at(screen).tap(bar.x - bar.w / 2 + (bar.w * (index + 0.5)) / 3, bar.y)
    }
    const open = async (screen) => {
      await press(screen, 'display-open')
      return screen.until((now) => now.display.open && now.spots['display-card'])
    }
    const close = async (screen) => {
      await press(screen, 'display-close')
      return screen.until((now) => !now.display.open)
    }

    await check(`本棚：${env.name}：「表示」の窓を開いたまま大きさを変えると、閉じずに後ろの表紙の列と間が変わる`, async ({ context }) => {
      const screen = await shelfOf(context)
      await fill(screen)
      const normal = await open(screen)
      assert.equal(normal.display.size, 'normal')
      await size(screen, 0)
      const tight = await screen.until((now) => now.display.size === 'tight' && now.display.cols !== normal.display.cols)
      assert.ok(tight.display.open, '大きさを選んだら窓が閉じた')
      assert.ok(tight.display.cols > normal.display.cols && tight.display.gap < normal.display.gap, JSON.stringify(tight.display))
      await size(screen, 2)
      const roomy = await screen.until((now) => now.display.size === 'roomy' && now.display.cols !== tight.display.cols)
      assert.ok(roomy.display.open, '大きさを選んだら窓が閉じた')
      assert.ok(roomy.display.cols < normal.display.cols && roomy.display.gap > normal.display.gap, JSON.stringify(roomy.display))
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`本棚：${env.name}：「表示」の窓で「文の続き」を切り入りすると、窓を開いたまま後ろの表紙に出入りする`, async ({ context }) => {
      const screen = await shelfOf(context)
      await fill(screen)
      const hasExcerpt = (now) => now.books.some((book) => book.kind === 'cover' && book.excerptBox)
      await screen.until(hasExcerpt)
      await open(screen)
      await press(screen, 'display-info:excerpt')
      const off = await screen.until((now) => now.display.excerpt === false && !hasExcerpt(now))
      assert.ok(off.display.open, '切ったら窓が閉じた')
      await press(screen, 'display-info:excerpt')
      const on = await screen.until((now) => now.display.excerpt === true && hasExcerpt(now))
      assert.ok(on.display.open, '入れたら窓が閉じた')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`本棚：${env.name}：「表示」の窓で選んだ大きさと出す情報は、開き直しても残る`, async ({ context }) => {
      const screen = await shelfOf(context)
      await fill(screen)
      await open(screen)
      await size(screen, 0)
      await screen.until((now) => now.display.size === 'tight')
      await press(screen, 'display-info:date')
      await screen.until((now) => now.display.date === false)
      await press(screen, 'display-info:count')
      await screen.until((now) => now.display.count === false)
      await screen.page.reload()
      await screen.ready()
      const now = await screen.until((now) => now.place === 'shelf' && now.display?.size)
      assert.deepEqual(
        [now.display.size, now.display.count, now.display.date, now.display.excerpt],
        ['tight', false, false, true],
        '開き直したら、選んだ大きさ・出す情報が戻った',
      )
    }, options)

    await check(`本棚：${env.name}：「表示」の窓で選んだ表示の形は、開き直しても残る`, async ({ context }) => {
      const screen = await shelfOf(context)
      await fill(screen)
      await open(screen)
      await press(screen, 'display-form:spine')
      const spine = await screen.until((now) => now.form === 'spine')
      assert.equal(spine.spots['display-size'], undefined, '背表紙の形に、効かない「大きさ」が出ている')
      await screen.page.reload()
      await screen.ready()
      await screen.until((now) => now.place === 'shelf' && now.form === 'spine')
    }, options)

    // 窓の上と外を押しても、後ろの本は開かない。押し方ごとに1試験
    const presses = {
      軽く: (screen, from) => at(screen).tap(...from),
      '0.7秒': (screen, from) => at(screen).hold(...from, 700),
      なぞって: (screen, from, to) => at(screen).slide(from, to),
    }
    for (const [how, press1] of Object.entries(presses)) {
      await check(`本棚：${env.name}：「表示」の窓の上と外を${how}押しても、後ろの本が開かない`, async ({ context }) => {
        const screen = await shelfOf(context)
        await fill(screen)
        const opened = await open(screen)
        const card = opened.spots['display-card']
        // 窓の上：見出しの下の、押す部品が無い所
        const near = opened.spots['display-close']
        const top = [near.x - 100, near.y + 30]
        await press1(screen, top, [top[0] + 10, top[1] + 10])
        // 窓の上の押しが済んだあとに、Esc で閉じる（準備）。窓が残っていれば閉じられる。
        // 指でなぞった直後の1回目の押しは、ブラウザが取りこぼすことがあるので、閉じるのに押しは使わない
        await screen.page.keyboard.press('Escape')
        await screen.until((now) => !now.display.open)
        const after = await screen.probe()
        assert.equal(after.place, 'shelf', '窓の上を押したら、後ろの本が開いた')
        // 外：窓の外に見えている本（表紙か、最後に書いた本の横長の1枚）の上のほう
        await open(screen)
        const now = await screen.probe()
        const view = now.shelfView
        const points = [now.lead?.box, ...now.books.map((book) => book.box)]
          .filter(Boolean)
          .map((box) => ({ x: box.x + box.w / 2, y: Math.max(box.y, view.top) + 10 }))
          .filter((point) => point.y < view.bottom && !inside([point.x, point.y], now.spots['display-card']))
        const book = points[0]
        assert.ok(book, `窓の外に見える本が無い：${JSON.stringify(now.spots['display-card'])} ${JSON.stringify(view)}`)
        await press1(screen, [book.x, book.y], [book.x + 12, book.y + 12])
        // 外を押すと窓は閉じる。指でなぞったときは、棚を送る動きになり、閉じないことがある。どちらでも、本は開かない
        if ((await screen.probe()).display.open) {
          await screen.page.keyboard.press('Escape')
          await screen.until((now) => !now.display.open)
        }
        const end = await screen.probe()
        assert.equal(end.place, 'shelf', '窓の外を押したら、後ろの本が開いた')
        assert.deepEqual(screen.errors, [])
      }, options)
    }
  }
}
