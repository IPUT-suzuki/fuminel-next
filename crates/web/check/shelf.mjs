// 本棚の画面（#219、#411）。check.mjs から呼ぶ。
//
// 本棚は、はじめ（端末に形の選びが無いとき）表紙の格子で出る（#411）。背表紙の形も残っているので、その形だけにある動き
// （開いた本の文の続き、背の題名の収まり）は、`form: 'spine'` で開いて確かめる。
//
// 操作ごとに、パソコン・縦書き、パソコン・横書き、スマホ・縦書き、スマホ・横書きの4通りで動かす。
// スマホは、指（touch）と、キーボードからの文字（commit・compose）だけで動かす。press と mouse は準備にだけ使う。
// 押す所は、画面が `probe` で教える場所（`books`・`newX`・`searchX`・`sortX`…）から取る。
// 本の数は `seed_shelf` で入れる。試験の名前は、どれも「本棚」を含む（`node check.mjs 本棚`）。
//
// 動かす環境：ここの試験は Chromium で回す。本物の Safari、iPhone・iPad のシミュレーター、Android のエミュレーターは、
// #53・#151 で CI に入ったら、同じものを流す。
// 対象外：探す欄の「変換の途中」（`compose`）は、変換のまねが CDP にしか無い。ほかの環境では、
// オーナーの iPhone で、探す欄に変換しながら打つ確認を頼む。
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { fakeKeyboard, keyboard, Screen } from './browser.mjs'
import { direction, hand, ONCE, tapShelf, touching } from './misuse.mjs'
import { books, edges } from './shelf-books.mjs'

// 見た目の違いは寸法の計算（`ui` の単体試験が5つとも見る）。画面では、背の欄を最も削る機材と、削らない余白の両端だけを見る
const LOOKS = ['machine', 'margin']
/** 送らずに題名が見える本の数。パソコンは1000×640、スマホは390×720 で、40冊のとき。 */
const VISIBLE = {
  cover: { phone: 4, desktop: 10 },
  spine: { phone: 10, desktop: 16 },
}

const seed = (screen, rows) => screen.page.evaluate((rows) => window.fuminel.seed_shelf(rows), rows)

/** 題名の字の箱が、棚の見えている所に全部入っている。 */
const inView = (book, view) =>
  book.title !== undefined &&
  book.title.x >= view.left &&
  book.title.x + book.title.w <= view.right &&
  book.title.y >= view.top &&
  book.title.y + book.title.h <= view.bottom

/** 表紙の全体が、棚の見えている所に全部入っている。 */
const coverInView = (book, view) =>
  book.box !== undefined &&
  inView(book, view) &&
  book.box.x >= view.left &&
  book.box.x + book.box.w <= view.right &&
  book.box.y >= view.top &&
  book.box.y + book.box.h <= view.bottom

/** 2つの箱が重なる。 */
const overlap = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
const inside = (inner, outer) =>
  inner.x >= outer.x - 0.5 && inner.y >= outer.y - 0.5 && inner.x + inner.w <= outer.x + outer.w + 0.5 && inner.y + inner.h <= outer.y + outer.h + 0.5

export const checkShelf = async ({ check, server }) => {
  const url = () => server.url
  for (const env of ONCE) {
    // 本棚の画面の大きさは、パソコン 1000×640、スマホ 390×720
    const options = env.phone ? env.options : { viewport: { width: 1000, height: 640 } }
    const at = (screen) => hand(screen, env)
    const shelfOf = (context, { look = 'margin', keyboard: fake = false, form } = {}) =>
      Screen.openShelf(
        context,
        url(),
        `${fake ? `(${fakeKeyboard})();` : ''}${direction(env)};localStorage.setItem('fuminel-look', '${look}')${form ? `;localStorage.setItem('fuminel-shelf', '${form}')` : ''}`,
      )
    /** 本棚が出て、題名用の書体も届いた。 */
    const ready = (screen, count) =>
      screen.until((now) => now.place === 'shelf' && now.usable && now.titleFont && (count === undefined || now.books.length === count))
    /** 数の分だけ入れて、本が並ぶまで待つ。 */
    const fill = async (screen, rows, total = rows.length) => {
      await seed(screen, rows)
      return ready(screen, total)
    }
    // 背の幅と題名の収まりは寸法の計算（`ui` の単体試験が狭い幅も見る）。画面で見る端の題名と文の続きは、パソコンだけ（#287）
    const desktopOnly = (name, run, options) => (env.phone ? undefined : check(name, run, options))
    const drawn = (now) => now.books.filter((book) => book.box)
    const names = (now) => now.books.map((book) => book.name)

    /** 指でなぞって送る（スマホ）。勢いが付かないよう、止めてから離す。 */
    const touch = touching
    const scroll = async (screen, by) => {
      const now = await screen.probe()
      const { left, right, top, bottom } = now.shelfView
      const x = (left + right) / 2
      if (env.phone) {
        const send = touch(screen)
        const from = (top + bottom) / 2 + by / 2
        await send('touchStart', [x, from])
        for (let i = 1; i <= 6; i++) {
          await send('touchMove', [x, from - (by * i) / 6])
          await wait(16) // 残す：指の動きの間隔
        }
        await wait(200) // 残す：止めてから離す。勢いを付けずに離すこと自体が前提
        await send('touchEnd')
      } else {
        await screen.page.mouse.move(x, (top + bottom) / 2)
        await screen.page.mouse.wheel(0, by)
      }
      await screen.settle()
    }

    // --- 40冊を開く：送らずに見える数 ---
    for (const look of LOOKS) {
      await check(`本棚：${env.name}：40冊を開くと、送らずに題名が見える表紙が${env.phone ? VISIBLE.cover.phone : VISIBLE.cover.desktop}冊以上ある（${look}）`, async ({ context }) => {
        const screen = await shelfOf(context, { look })
        await fill(screen, books())
        // 書体が届いて組み直し終えるまで、描き直しが続く。落ち着いたところで数える
        const now = await screen.until((now) => now.titleFont && drawn(now).length > 0)
        await screen.settle()
        const settled = await screen.probe()
        assert.equal(settled.form, 'cover', 'はじめての端末なのに、表紙の格子で出ていない')
        const visible = settled.books.filter((book) => coverInView(book, settled.shelfView)).length
        const least = env.phone ? VISIBLE.cover.phone : VISIBLE.cover.desktop
        assert.ok(visible >= least, `${look}：送らずに見える表紙が ${visible} 冊（${least} 冊以上のはず）${JSON.stringify(now.shelfView)}`)
        // 横に並ぶ数は、棚の幅で決まる（パソコンは5列、スマホは2列）
        const firstRow = settled.books.filter((book) => book.box && Math.abs(book.box.y - settled.books[0].box.y) < 1).length
        assert.equal(firstRow, env.phone ? 2 : 5, `${look}：1段の表紙の数`)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    // 背表紙の形も残っている（形を選ぶ画面は #412）。端末が背表紙の形を選んでいれば、背表紙で出る
    await check(`本棚：${env.name}：背表紙の形を選んだ端末では、40冊を開くと、送らずに題名が見える背が${env.phone ? VISIBLE.spine.phone : VISIBLE.spine.desktop}冊以上ある（margin）`, async ({ context }) => {
      const screen = await shelfOf(context, { look: 'margin', form: 'spine' })
      await fill(screen, books())
      const now = await screen.until((now) => now.titleFont && drawn(now).length > 0)
      await screen.settle()
      const settled = await screen.probe()
      assert.equal(settled.form, 'spine')
      assert.equal(settled.lead, undefined, '背表紙の形に、横長の1枚が出ている')
      assert.deepEqual(settled.books.slice(0, 2).map((book) => book.kind), ['open', 'spine'])
      const visible = settled.books.filter((book) => inView(book, settled.shelfView)).length
      const least = env.phone ? VISIBLE.spine.phone : VISIBLE.spine.desktop
      assert.ok(visible >= least, `送らずに見える本が ${visible} 冊（${least} 冊以上のはず）${JSON.stringify(now.shelfView)}`)
      assert.deepEqual(screen.errors, [])
    }, options)

    // --- 0・1・4・12冊 ---
    await check(`本棚：${env.name}：0冊は「書き始める」だけ、1冊以上は最後に書いた本の1枚と表紙、4冊は探す欄なし、12冊は探す欄あり`, async ({ context }) => {
      const screen = await shelfOf(context)
      const empty = await ready(screen, 0)
      assert.equal(empty.books.length, 0)
      assert.equal(empty.lead, undefined, '0冊で、最後に書いた本の1枚が出ている')
      assert.ok(empty.newX !== undefined, '「書き始める」が無い')
      assert.equal(empty.searchX, undefined, '0冊で探す欄がある')
      await fill(screen, books().slice(0, 1))
      const one = await screen.until((now) => now.books[0]?.box && now.lead?.box)
      assert.equal(one.books.length, 1)
      assert.equal(one.books[0].kind, 'cover', '1冊は表紙のはず')
      // 最後に書いた本は、横長の1枚と、格子の1枚目の両方に出る
      assert.equal(one.lead.name, one.books[0].name)
      assert.equal(one.searchX, undefined)
      await fill(screen, books().slice(1, 4), 4)
      const four = await screen.until((now) => drawn(now).length === 4)
      assert.deepEqual(four.books.map((book) => book.kind), ['cover', 'cover', 'cover', 'cover'])
      assert.equal(four.lead.name, four.books[0].name, '横長の1枚は、最後に書いた本のはず')
      assert.equal(four.searchX, undefined, '4冊で探す欄がある')
      assert.equal(four.sortX, undefined)
      await fill(screen, books().slice(4, 12), 12)
      const twelve = await screen.until((now) => now.searchX !== undefined && now.sortX !== undefined)
      assert.equal(twelve.books.length, 12)
      // 8冊目までは、探す欄が出ない（7冊では出ない）
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`本棚：${env.name}：背表紙の形では、1冊は開いた本だけ、4冊は開いた本と背で、横長の1枚は出ない`, async ({ context }) => {
      const screen = await shelfOf(context, { form: 'spine' })
      await ready(screen, 0)
      await fill(screen, books().slice(0, 1))
      const one = await screen.until((now) => now.books[0]?.box)
      assert.equal(one.form, 'spine')
      assert.equal(one.books[0].kind, 'open', '1冊は開いた本のはず')
      await fill(screen, books().slice(1, 4), 4)
      const four = await screen.until((now) => drawn(now).length === 4)
      assert.deepEqual(four.books.map((book) => book.kind), ['open', 'spine', 'spine', 'spine'])
      assert.equal(four.lead, undefined)
      assert.deepEqual(screen.errors, [])
    }, options)

    // 7冊までは探す欄を出さず8冊から出す境は、`ui::MANY` の単体試験で見る（上の「4冊は探す欄なし、12冊は探す欄あり」が画面の結果）

    // --- 端の題名と字数 ---
    await desktopOnly(`本棚：${env.name}：背表紙の形で、50字の題名・空の題名・0字・100万字の背が、背の幅に収まり、隣と重ならない`, async ({ context }) => {
      for (const look of LOOKS) {
        const screen = await shelfOf(context, { look, form: 'spine' })
        // 同じ端末で、見た目を替えて開き直す。端の4冊は、はじめの見た目で1度だけ入れる
        if (look === LOOKS[0]) await fill(screen, [...books().slice(0, 8), ...edges()])
        const now = await ready(screen, 12)
        await screen.until((now) => drawn(now).length >= 6)
        const settled = await screen.probe()
        const spines = settled.books.filter((book) => book.kind === 'spine' && book.box && book.title)
        for (const book of spines) {
          assert.ok(inside(book.title, book.box), `${look}：${book.name} の題名が背からはみ出す ${JSON.stringify(book)}`)
        }
        for (const [index, a] of spines.entries()) {
          for (const b of spines.slice(index + 1)) {
            assert.ok(!overlap(a.box, b.box), `${look}：${a.name} と ${b.name} が重なる`)
          }
        }
        const ends = settled.books.filter((book) => ['seed8', 'seed9', 'seed10', 'seed11'].includes(book.name))
        assert.equal(ends.length, 4)
        // 50字の題名は3行に入り、「…」で終わる。空の題名は「無題の作品」
        const long = settled.books.find((book) => book.name === 'seed8')
        assert.ok(long.label.endsWith('…'), `50字の題名が「…」で終わらない：${long.label}`)
        assert.ok(long.lines <= 3, `50字の題名が ${long.lines} 行`)
        const blank = settled.books.find((book) => book.name === 'seed9')
        assert.equal(blank.label, '無題の作品')
        assert.equal(now.books.length, 12)
        await screen.page.close()
      }
    }, options)

    await desktopOnly(`本棚：${env.name}：50字の題名・空の題名・0字・100万字の表紙が、表紙に収まり、隣と重ならない`, async ({ context }) => {
      for (const look of LOOKS) {
        const screen = await shelfOf(context, { look })
        if (look === LOOKS[0]) await fill(screen, [...books().slice(0, 8), ...edges()])
        await ready(screen, 12)
        await screen.until((now) => drawn(now).length >= 10)
        await screen.settle()
        const settled = await screen.probe()
        const covers = settled.books.filter((book) => book.box && book.title)
        for (const book of covers) {
          assert.ok(inside(book.title, book.box), `${look}：${book.name} の題名が表紙からはみ出す ${JSON.stringify(book)}`)
        }
        for (const [index, a] of covers.entries()) {
          for (const b of covers.slice(index + 1)) {
            assert.ok(!overlap(a.box, b.box), `${look}：${a.name} と ${b.name} が重なる`)
          }
        }
        // 「…」が表紙の中にあり、題名と重ならない
        for (const book of covers) {
          const more = settled.spots[`more:${book.name}`]
          assert.ok(more, `${look}：${book.name} の「…」が出ていない`)
          assert.ok(more.x - more.w / 2 >= book.box.x - 0.5 && more.x + more.w / 2 <= book.box.x + book.box.w + 0.5, `${look}：${book.name} の「…」が表紙の外にある`)
        }
        await screen.page.close()
      }
    }, options)

    // --- 開いた本の文の続き（背表紙の形） ---
    await check(`本棚：${env.name}：背表紙の形で、書いて本棚に戻ると、開いた本に書いた所の終わりが出る`, async ({ context }) => {
      const screen = await shelfOf(context, { keyboard: env.phone, form: 'spine' })
      const empty = await ready(screen, 0)
      await at(screen).tap(empty.newX, empty.newY)
      await screen.until((now) => now.place === 'work' && now.mode === 'Writable' && now.status !== undefined)
      const text = '一行目です。二行目は、待合室の場面で書きました。'
      if (env.phone) await screen.commit(text)
      else await screen.page.keyboard.type(text)
      await screen.saved()
      if (env.phone) await keyboard(screen, 300)
      await tapShelf(screen, env)
      const now = await screen.until((now) => now.place === 'shelf' && now.books[0]?.box && now.books[0].excerpt !== undefined)
      assert.equal(now.books[0].kind, 'open')
      assert.equal(now.books[0].excerpt, text, `書いた所の終わりが出ていない ${JSON.stringify(now.books[0])}`)
      // 作品の書き方の設定は、まだ画面から変えられない（端末の書き方の設定とは別）。縦書きの作品として写る
      assert.equal(now.books[0].horizontal, false)
      assert.deepEqual(screen.errors, [])
    }, options)

    for (const first of [false, true]) {
      await desktopOnly(`本棚：${env.name}：背表紙の形で、${first ? '横書き' : '縦書き'}の作品の文の続きが、開いた本に収まる（ほかの作品は縦書きと横書きが混ざる）`, async ({ context }) => {
        const screen = await shelfOf(context, { form: 'spine' })
        await fill(screen, books({ first, mixed: true }).slice(0, 6))
        const now = await screen.until((now) => now.books[0]?.box && now.books[0].excerptBox)
        const open = now.books[0]
        assert.equal(open.horizontal, first)
        assert.ok(inside(open.excerptBox, open.box), `文の続きが本からはみ出す ${JSON.stringify(open)}`)
        assert.ok(inside(open.title, open.box), '題名が本からはみ出す')
        assert.ok(!overlap(open.title, open.excerptBox), '題名と文の続きが重なる')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    // --- 表紙・最後に書いた本の1枚を押して開く ---
    await check(`本棚：${env.name}：表紙を押すとその作品が開き、10回連打しても1回だけで、押したまま外へずらすと開かない`, async ({ context }) => {
      const screen = await shelfOf(context)
      const now = await fill(screen, books().slice(0, 12))
      await screen.until((now) => drawn(now).length >= 4)
      const target = (now) => now.books.filter((book) => book.kind === 'cover' && book.box)[1]
      // 押したまま、表紙と表紙の間（本のない所）へずらして離す
      const before = target(await screen.probe())
      const gap = [before.box.x + before.box.w + 6, before.y]
      await at(screen).slide([before.x, before.y], gap)
      await screen.quiet(300) // 何も起きないことを、描くのが止まったあとも見る
      const stayed = await screen.probe()
      assert.equal(stayed.place, 'shelf', '押したまま外へずらしても開いた')
      // 10回連打する。開くのは1回だけ
      await at(screen).mash([before.x, before.y], 10)
      const opened = await screen.until((now) => now.place === 'work' && now.mode === 'Writable')
      assert.equal(opened.name, before.name, '別の作品が開いた')
      await screen.quiet(300) // 何も起きないことを、描くのが止まったあとも見る
      assert.equal((await screen.probe()).name, before.name, '連打で別の作品が開いた')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`本棚：${env.name}：最後に書いた本の1枚は、題名の側を押しても「続きを書く」を押しても、その作品が開く`, async ({ context }) => {
      const screen = await shelfOf(context)
      await fill(screen, books().slice(0, 4))
      const now = await screen.until((now) => now.lead?.box && now.lead.resumeX !== undefined)
      assert.equal(now.lead.name, now.books[0].name)
      // 題名の字の上
      await at(screen).tap(now.lead.title.x + now.lead.title.w / 2, now.lead.title.y + now.lead.title.h / 2)
      const first = await screen.until((now) => now.place === 'work' && now.mode === 'Writable')
      assert.equal(first.name, now.lead.name)
      // 本棚に戻って、「続きを書く」
      await tapShelf(screen, env)
      const back = await screen.until((now) => now.place === 'shelf' && now.usable && now.lead?.resumeX !== undefined)
      await at(screen).tap(back.lead.resumeX, back.lead.resumeY)
      const second = await screen.until((now) => now.place === 'work' && now.mode === 'Writable')
      assert.equal(second.name, now.lead.name)
      assert.deepEqual(screen.errors, [])
    }, options)

    // --- 新しい作品・書き始める ---
    await check(`本棚：${env.name}：「書き始める」で書き、戻ると最後に書いた本の1枚になる。1冊以上では「新しい作品」から書く`, async ({ context }) => {
      const screen = await shelfOf(context)
      const empty = await ready(screen, 0)
      await at(screen).tap(empty.newX, empty.newY)
      const first = await screen.until((now) => now.place === 'work' && now.mode === 'Writable' && now.status !== undefined)
      if (env.phone) await screen.commit('一つ目')
      else await screen.page.keyboard.type('一つ目')
      await screen.saved()
      const toShelf = async () => {
        await tapShelf(screen, env)
        return screen.until((now) => now.place === 'shelf' && now.usable && now.books[0]?.box && now.lead?.box)
      }
      const one = await toShelf()
      assert.deepEqual(names(one), [first.name])
      assert.equal(one.books[0].kind, 'cover')
      assert.equal(one.lead?.name, first.name)
      await at(screen).tap(one.newX, one.newY)
      const second = await screen.until((now) => now.place === 'work' && now.mode === 'Writable' && now.status !== undefined && now.name !== first.name)
      if (env.phone) await screen.commit('二つ目')
      else await screen.page.keyboard.type('二つ目')
      await screen.saved()
      const two = await toShelf()
      assert.deepEqual(names(two), [second.name, first.name], '最近書いた順に並んでいない')
      assert.equal(two.lead?.name, second.name, '横長の1枚が、最後に書いた本になっていない')
      assert.deepEqual(screen.errors, [])
    }, options)

    // --- 探す（12冊） ---
    await check(`本棚：${env.name}：題名で探すと絞られ、最後に書いた本の1枚が消える。変換の途中は絞らず、確かめると絞る。当たりが無ければ「探す言葉を消す」`, async ({ context }) => {
      const screen = await shelfOf(context)
      await fill(screen, books().slice(0, 12))
      const full = await screen.until((now) => now.searchX !== undefined && now.books[0]?.box)
      assert.equal(full.lead?.name, full.books[0].name)
      const type = async (text) => {
        if (env.phone) await screen.commit(text)
        else await screen.page.keyboard.type(text)
      }
      await at(screen).tap(full.searchX, full.searchY)
      // 変換の途中は、絞らない（対象外：変換のまねが CDP にしか無い。上の注を見る）
      await screen.compose('星')
      await screen.quiet(200) // 何も起きないことを、描くのが止まったあとも見る
      const composing = await screen.probe()
      assert.equal(composing.books.length, 12, '変換の途中で絞った')
      assert.equal(composing.query, '')
      await screen.commit('星')
      const found = await screen.until((now) => now.query === '星')
      assert.deepEqual(found.books.map((book) => book.name), ['seed3'])
      assert.equal(found.books[0].kind, 'cover')
      assert.equal(found.lead, undefined, '探しているときは、最後に書いた本の1枚を出さない')
      // 当たりが無い
      await type('ぜったいにない')
      const none = await screen.until((now) => now.notFound && now.clearX !== undefined)
      assert.equal(none.books.length, 0)
      await at(screen).tap(none.clearX, none.clearY)
      const back = await screen.until((now) => now.query === '' && now.books.length === 12 && now.books[0]?.box)
      await screen.until((now) => now.lead?.box)
      assert.equal((await screen.probe()).lead.name, back.books[0].name, '探す言葉を消しても、最後に書いた本の1枚が戻らない')
      assert.deepEqual(screen.errors, [])
    }, options)

    // --- 並べ替え（12冊） ---
    await check(`本棚：${env.name}：並べ替えで題名の順に並び、最近書いた順に戻すと最後に書いた本の1枚が戻る`, async ({ context }) => {
      const screen = await shelfOf(context)
      const rows = books().slice(0, 12)
      await fill(screen, rows)
      const full = await screen.until((now) => now.sortX !== undefined && now.books[0]?.box)
      const recent = names(full)
      const choose = async (name) => {
        const now = await screen.probe()
        await at(screen).tap(now.sortX, now.sortY)
        const menu = await screen.until((now) => now.sortMenu.length === 3)
        const item = menu.sortMenu.find((item) => item.name === name)
        await at(screen).tap(item.x, item.y)
        return screen.until((now) => now.sort === name && now.sortMenu.length === 0 && now.books.every((book) => book.box || true))
      }
      // 字数の順・同じものの並びは `ui` の単体試験。画面は、押した結果が使われることを日本語の並び（Intl.Collator）で見る
      const byTitle = await choose('題名の順')
      const titles = byTitle.rows.map((row) => row.title)
      assert.deepEqual(titles, [...titles].sort((a, b) => a.localeCompare(b, 'ja')), '題名の順になっていない')
      assert.equal(byTitle.lead, undefined, '並べ替えているときは、最後に書いた本の1枚を出さない')
      const again = await choose('最近書いた順')
      assert.deepEqual(names(again), recent)
      await screen.until((now) => now.books[0]?.box && now.lead?.box)
      assert.equal((await screen.probe()).lead.name, again.books[0].name, '最近書いた順に戻しても、最後に書いた本の1枚が戻らない')
      assert.deepEqual(screen.errors, [])
    }, options)

    // --- 送る（300冊） ---
    await check(`本棚：${env.name}：300冊を下まで送っても、送っている間に題名を組み直さず、最後の本まで押せる`, async ({ context }) => {
      const screen = await shelfOf(context)
      const many = Array.from({ length: 300 }, (_, k) => ({ ...books()[k % 40], title: `${books()[k % 40].title}${k >= 40 ? k : ''}`, changed: Date.now() * 1000 - k * 60_000_000 }))
      await fill(screen, many)
      await screen.until((now) => drawn(now).length > 0)
      // 題名用の書体が届いたあとの組み直しを待つ
      await screen.until((now) => now.titleFont)
      await screen.settle()
      const first = await screen.probe()
      const laid = first.laid
      // 下まで送る。1回ずつ、組んだ回数が増えていないことを見る
      let last = first.scroll
      const trail = [last]
      for (let step = 0; step < 200; step++) {
        await scroll(screen, 600)
        const now = await screen.probe()
        trail.push(now.scroll)
        assert.equal(now.laid, laid, `送っている間に題名を組み直した（${step}回目）`)
        if (now.scroll === last && step > 2) break
        last = now.scroll
      }
      const end = await screen.probe()
      assert.ok(end.scroll > 1000, `ほとんど送れていない（${end.scroll}、送った経過 ${trail.slice(0, 8)}）`)
      const tail = end.books.filter((book) => book.box).at(-1)
      assert.equal(tail.name, end.books.at(-1).name, '最後の本まで届いていない')
      await at(screen).tap(tail.x, tail.y)
      const opened = await screen.until((now) => now.place === 'work' && now.mode === 'Writable')
      assert.equal(opened.name, tail.name)
      assert.deepEqual(screen.errors, [])
    }, options)
  }
}
