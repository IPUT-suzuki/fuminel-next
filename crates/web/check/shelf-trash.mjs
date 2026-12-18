// 本棚の、作品の操作と作品のゴミ箱（#342）。check.mjs から呼ぶ。
//
// 本棚の操作なので、書き方では変わらない（`.claude/rules/tests.md`）。パソコン（縦書き）1通りと、スマホ（指だけ）1通り。
// 押す所は、画面が `probe` の `spots`（`more:<名前>`・`ops:rename`…）と `railTrashX` で教える。
// 試験の名前は、どれも「本棚」を含む（`node check.mjs 本棚`）。
import assert from 'node:assert/strict'
import { Screen } from './browser.mjs'
import { direction, hand, ONCE } from './misuse.mjs'
import { books } from './shelf-books.mjs'

const seed = (screen, rows) => screen.page.evaluate((rows) => window.fuminel.seed_shelf(rows), rows)

export const checkShelfTrash = async ({ check, server }) => {
  const url = () => server.url
  for (const env of ONCE) {
    const options = env.phone ? env.options : { viewport: { width: 1000, height: 640 } }
    const at = (screen) => hand(screen, env)
    const desktopOnly = (name, run, options) => (env.phone ? undefined : check(name, run, options))
    const shelfOf = (context, look = 'margin') =>
      Screen.openShelf(context, url(), `${direction(env)};localStorage.setItem('fuminel-look', '${look}')`)
    const ready = (screen, count) =>
      screen.until((now) => now.place === 'shelf' && now.usable && now.titleFont && now.books.length === count)
    const fill = async (screen, count) => {
      await seed(screen, books().slice(0, count))
      return ready(screen, count)
    }
    /** 画面が教えた場所を押す。 */
    const press = async (screen, key) => {
      const now = await screen.until((now) => now.spots?.[key])
      await at(screen).tap(now.spots[key].x, now.spots[key].y)
    }
    const title = (now, name) => now.rows.find((row) => row.name === name)?.title
    /** 本の下の「作品の操作」から、操作の一覧を開く。 */
    const openMenu = async (screen, name) => {
      await press(screen, `more:${name}`)
      return screen.until((now) => now.menu === name && now.spots['ops:rename'])
    }
    const openTrash = async (screen) => {
      const now = await screen.probe()
      if (env.phone) await press(screen, 'trash-open')
      else await at(screen).tap(now.railTrashX, now.railTrashY)
      return screen.until((now) => now.trashOpen)
    }
    const type = async (screen, text) => {
      await screen.page.keyboard.press('Control+A') // 準備：前の題名を選ぶ
      if (env.phone) await screen.commit(text)
      else await screen.page.keyboard.type(text)
    }

    await check(`本棚：${env.name}：ドットの見た目でも、「…」が本の中にあり、次の段に隠れず押せる（#351）`, async ({ context }) => {
      const screen = await shelfOf(context, 'dot')
      // 表紙の格子は縦に長いので、スマホは、2段（4冊）が送らずに見える数にする
      const now = await fill(screen, env.phone ? 4 : 6)
      for (const book of now.books) {
        const spot = now.spots[`more:${book.name}`]
        assert.ok(spot, `「${book.name}」の「…」が出ていない`)
        const { x, y, w, h } = book.box
        assert.ok(spot.x >= x && spot.x <= x + w && spot.y >= y && spot.y <= y + h, `「${book.name}」の「…」が本の外にある`)
        assert.ok(spot.h >= (env.phone ? 28 : 30) - 0.5, `「…」の押せる高さが足りない：${spot.h}`)
      }
      // 次の段の背に隠れていない：押すと、押した本の操作が開く
      const last = now.books.at(-1).name
      await openMenu(screen, last)
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`本棚：${env.name}：作品の操作を開いて題名を変えると、背と開いた本の題名が替わり、知らせが出る`, async ({ context }) => {
      const screen = await shelfOf(context)
      const before = await fill(screen, 4)
      const target = before.books[1].name
      await openMenu(screen, target)
      await press(screen, 'ops:rename')
      await screen.until((now) => now.renameOpen && now.spots['rename:ok'])
      await type(screen, '改めた題名')
      await press(screen, 'rename:ok')
      const after = await screen.until((now) => title(now, target) === '改めた題名')
      assert.match(after.toast ?? (await screen.until((now) => now.toast)).toast, /題名を「改めた題名」に変えました/)
      assert.equal(after.rows.length, 4, '題名を変えて、作品の数が変わった')
      assert.ok(!after.menu, '題名を変えたあとも、作品の操作が出たまま')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`本棚：${env.name}：ゴミ箱に入れると本棚から消えて知らせが出て、作品のゴミ箱から戻すと本棚に戻る`, async ({ context }) => {
      const screen = await shelfOf(context)
      const before = await fill(screen, 4)
      const target = before.books[2].name
      const titleOf = title(before, target)
      await openMenu(screen, target)
      await press(screen, 'ops:trash')
      const trashed = await screen.until((now) => now.books.length === 3 && now.toast)
      assert.match(trashed.toast, /をゴミ箱に入れました/)
      assert.ok(!trashed.books.some((book) => book.name === target), 'ゴミ箱に入れた作品が本棚に残っている')
      assert.ok(!trashed.menu)
      await openTrash(screen)
      const listed = await screen.until((now) => now.trashRows.length === 1 && now.spots[`restore:${target}`])
      assert.equal(listed.trashRows[0].title, titleOf)
      await press(screen, `restore:${target}`)
      const back = await screen.until((now) => now.books.length === 4 && now.trashRows.length === 0)
      assert.ok(back.books.some((book) => book.name === target), '戻した作品が本棚に無い')
      assert.match((await screen.until((now) => now.toast)).toast, /を本棚に戻しました/)
      assert.deepEqual(screen.errors, [])
    }, options)

    await desktopOnly(`本棚：${env.name}：完全に消すは、確かめる窓で「やめる」なら何も消えず、「完全に消す」なら作品が無くなる`, async ({ context }) => {
      const screen = await shelfOf(context)
      const before = await fill(screen, 4)
      const target = before.books[3].name
      await openMenu(screen, target)
      await press(screen, 'ops:trash')
      await screen.until((now) => now.books.length === 3)
      await openTrash(screen)
      await press(screen, `erase:${target}`)
      await screen.until((now) => now.confirm === target && now.spots['confirm:cancel'])
      await press(screen, 'confirm:cancel')
      const kept = await screen.until((now) => !now.confirm)
      assert.equal(kept.trashRows.length, 1, '「やめる」を押したのに消えた')
      await press(screen, `erase:${target}`)
      await screen.until((now) => now.confirm === target && now.spots['confirm:erase'])
      await press(screen, 'confirm:erase')
      const gone = await screen.until((now) => now.trashRows.length === 0 && now.toast)
      assert.match(gone.toast, /を完全に消しました/)
      assert.equal(gone.books.length, 3)
      assert.deepEqual(screen.errors, [])
    }, options)

    await desktopOnly(`本棚：${env.name}：別のタブで開いている作品は、完全に消そうとしても消えず、断る文が出る`, async ({ context }) => {
      // タブ1：新しい作品を書き、開いたままにする
      const first = await shelfOf(context)
      const empty = await ready(first, 0)
      await at(first).tap(empty.newX, empty.newY)
      const work = await first.until((now) => now.place === 'work' && now.mode === 'Writable' && now.status !== undefined)
      await first.page.keyboard.type('開いたままの作品')
      await first.saved()
      // タブ2：その作品をゴミ箱に入れて、完全に消そうとする
      const second = await shelfOf(context)
      const listed = await second.until((now) => now.place === 'shelf' && now.usable && now.books.some((book) => book.name === work.name))
      await openMenu(second, listed.books[0].name)
      await press(second, 'ops:trash')
      await second.until((now) => now.books.length === 0 && now.toast)
      await openTrash(second)
      await press(second, `erase:${work.name}`)
      await press(second, 'confirm:erase')
      const refused = await second.until((now) => now.toast?.includes('別のタブで開いている'))
      assert.match(refused.toast, /消していません/)
      assert.equal(refused.trashRows.length, 1, '別のタブで開いている作品が、ゴミ箱から消えた')
      // タブ1の作品は、そのまま書ける
      assert.equal((await first.probe()).mode, 'Writable')
      assert.deepEqual([...first.errors, ...second.errors], [])
    }, options)

    await desktopOnly(`本棚：${env.name}：Esc で、いちばん上の窓だけが閉じ、古い知らせは窓と並ばない（確かめる窓の下のゴミ箱の窓は隠れる）`, async ({ context }) => {
      const screen = await shelfOf(context)
      const before = await fill(screen, 4)
      const target = before.books[1].name
      const esc = () => screen.page.keyboard.press('Escape')
      // 作品の操作
      await openMenu(screen, target)
      await esc()
      await screen.until((now) => !now.menu)
      // ゴミ箱に入れた知らせは、ゴミ箱を開くと消える
      await openMenu(screen, target)
      await press(screen, 'ops:trash')
      await screen.until((now) => now.toast)
      await openTrash(screen)
      assert.ok(!(await screen.until((now) => now.trashOpen && !now.toast)).toast, '古い知らせが窓と並んでいる')
      // 確かめる窓：下のゴミ箱の窓は隠れ、Esc で確かめる窓だけが閉じる
      await press(screen, `erase:${target}`)
      const confirming = await screen.until((now) => now.confirm && !now.spots[`erase:${target}`])
      assert.ok(confirming.trashOpen)
      await esc()
      const back = await screen.until((now) => !now.confirm && now.spots[`erase:${target}`])
      assert.ok(back.trashOpen, 'Esc で下のゴミ箱の窓まで閉じた')
      assert.equal(back.trashRows.length, 1, 'Esc で作品が消えた')
      await esc()
      await screen.until((now) => !now.trashOpen)
      // 題名を変える窓
      await openMenu(screen, before.books[0].name)
      await press(screen, 'ops:rename')
      await screen.until((now) => now.renameOpen)
      await esc()
      await screen.until((now) => !now.renameOpen)
      assert.deepEqual(screen.errors, [])
    }, options)
  }
}
