// 本棚と作品を、ページを読み直さずに行き来する（#218）。check.mjs から呼ぶ。
//
// 操作ごとに、パソコン・縦書き、パソコン・横書き、スマホ・縦書き、スマホ・横書きの4通りで動かす。
// スマホは、指（touch）と、キーボードからの文字（commit・compose）だけで動かす。press と mouse は準備にだけ使う。
// 押す所は、画面が `probe` で教える場所（`railX`・`shelfX`・`newX`・`rows`）から取る。
// 試験の名前は、どれも「行き来」を含む（`node check.mjs 行き来`）。
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { channel, fakeKeyboard, faulty, keyboard, Screen, tell } from './browser.mjs'
import { direction, ENVS, hand, ONCE } from './misuse.mjs'

const LINE = 'ふつうの1行。'

/** 保存を遅らせる、または失敗させる（`tell(screen, { time, fail })`）。作品も本棚も、同じ裏の処理を使う。 */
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

/** 本棚の裏の処理だけを、開けなくする。 */
const brokenShelf = `if (self.name.includes('shelf')) throw new Error('試験のために開けない')`

export const checkPlaces = async ({ check, server }) => {
  const url = () => server.url
  const checkAll = check
  // 本棚・行き来は書き方で変わらないので、パソコン・スマホの1通りずつだけ。書き方で結果が変わる試験だけ `checkAll` で4通りに回す（#319）
  for (const env of ENVS) {
    const check = (...args) => (ONCE.includes(env) ? checkAll(...args) : undefined)
    const init = (extra = '') =>
      `${extra === 'keyboard' ? `(${fakeKeyboard})();` : ''}${direction(env)}`
    const shelf = (context, extra) => Screen.openShelf(context, url(), init(extra))
    const direct = (context, name = 'work', extra) =>
      Screen.open(context, url(), init(extra), `&work=${name}`)
    const at = (screen) => hand(screen, env)
    // 保存・履歴・タブの扱いは、押す道具（指かマウスか）で変わらない。パソコンだけで見る（#287）。指の操作は、ほかの試験が見る
    const desktopOnly = (name, run, options) => (env.phone ? undefined : check(name, run, options))

    // --- 場所と操作 ---
    const inShelf = (screen) => screen.until((now) => now.place === 'shelf' && now.usable && !now.pending)
    const inWork = (screen) =>
      screen.until((now) => now.place === 'work' && now.mode === 'Writable' && now.status !== undefined)
    const shelfSpot = (now) => (env.phone ? [now.shelfX, now.shelfY] : [now.railX, now.railY])
    /** 「本棚へ」を押す。押せる所が描かれるまで待つ。 */
    const toShelf = async (screen) => {
      const now = await screen.until((now) => now.place === 'work' && shelfSpot(now)[0] !== undefined)
      await at(screen).tap(...shelfSpot(now))
    }
    const openRow = async (screen, index) => {
      const now = await screen.until((now) => now.place === 'shelf' && now.rows[index]?.x !== undefined)
      await at(screen).tap(now.rows[index].x, now.rows[index].y)
    }
    /** 一覧の、この名前の作品を押す。 */
    const openName = async (screen, name) => {
      const now = await screen.until((now) => now.place === 'shelf' && now.rows.some((row) => row.name === name && row.x !== undefined))
      const row = now.rows.find((row) => row.name === name)
      await at(screen).tap(row.x, row.y)
    }
    const newWork = async (screen) => {
      const now = await screen.until((now) => now.place === 'shelf' && now.newX !== undefined)
      await at(screen).tap(now.newX, now.newY)
    }
    const write = (screen, text) => (env.phone ? screen.commit(text) : screen.page.keyboard.type(text))
    /** 本棚から新しい作品を開いて書き、保存を待つ。作品の名前を返す。 */
    const fresh = async (screen, text) => {
      await newWork(screen)
      const now = await inWork(screen)
      await write(screen, text)
      await screen.saved()
      return now.name
    }
    const search = (screen) => screen.page.evaluate(() => location.search)
    const rowsOf = async (screen) => (await inShelf(screen)).rows
    /** 1行書けて、保存される。 */
    const ordinary = async (screen, expect) => {
      const now = await inWork(screen)
      assert.equal(now.marked, 0, '変換の途中のまま')
      await screen.page.waitForFunction(() => document.activeElement?.tagName === 'TEXTAREA', undefined, { timeout: 5000 })
      await screen.press('Control+End')
      await write(screen, LINE)
      assert.equal(await screen.text(), expect + LINE)
      await screen.saved()
    }
    /** 読み直していないことの印。ページが生きていれば残る。 */
    const mark = (screen) => screen.page.evaluate(() => (window.kept = 'まだ同じページ'))
    const same = async (screen) => assert.equal(await screen.page.evaluate(() => window.kept), 'まだ同じページ', 'ページを読み直した')

    await check(`行き来：${env.name}：本棚から作品を開いて書き、戻り、別の作品を書き、また開く`, async ({ context }) => {
      const screen = await shelf(context)
      assert.deepEqual((await inShelf(screen)).rows, [], '0冊のはずが並んでいる')
      assert.equal(await search(screen), '?check')
      await mark(screen)
      const a = await fresh(screen, '一つ目の作品の文')
      assert.equal(await search(screen), `?check&work=${a}`)
      await toShelf(screen)
      const first = await rowsOf(screen)
      assert.deepEqual(first.map((row) => row.name), [a])
      assert.equal(await search(screen), '?check')
      const b = await fresh(screen, '二つ目の作品の文')
      assert.notEqual(a, b)
      await toShelf(screen)
      assert.deepEqual((await rowsOf(screen)).map((row) => row.name), [b, a], `最近書いた順になっていない ${JSON.stringify(await screen.probe())}`)
      // 開くと、書いた文がそのまま出る。別の作品の文は混ざらない
      await openName(screen, a)
      await inWork(screen)
      assert.equal(await screen.text(), '一つ目の作品の文')
      assert.equal(await search(screen), `?check&work=${a}`)
      await ordinary(screen, '一つ目の作品の文')
      await toShelf(screen)
      await openName(screen, b)
      await inWork(screen)
      assert.equal(await screen.text(), '二つ目の作品の文')
      await same(screen)
      assert.deepEqual(screen.errors, [])
    }, env.options)

    await check(`行き来：${env.name}：書いてすぐ「本棚へ」を押しても、書いた文が消えない`, async ({ context }) => {
      const screen = await shelf(context, env.phone ? 'keyboard' : '')
      const a = await fresh(screen, '最初の文')
      if (env.phone) await keyboard(screen, 300)
      // 保存が済むのを待たずに、書いてすぐ押す
      await write(screen, 'すぐ戻る分。')
      await toShelf(screen)
      await inShelf(screen)
      if (env.phone) {
        // キーボードを閉じる。本棚に、打つ入力欄の焦点が残らない
        const asks = await screen.page.evaluate(() => document.activeElement?.tagName === 'TEXTAREA' && document.activeElement.inputMode === 'text')
        assert.equal(asks, false, 'キーボードが出たまま')
        // 画面が、キーボードに隠れた分のまま、下へずれていない
        assert.equal(await screen.page.evaluate(() => window.fuminel.room()), '')
        await keyboard(screen, 0)
        assert.equal((await screen.probe()).place, 'shelf')
      }
      await openRow(screen, 0)
      await inWork(screen)
      assert.equal(await screen.text(), '最初の文すぐ戻る分。')
      assert.equal((await screen.probe()).name, a)
      assert.deepEqual(screen.errors, [])
    }, env.options)

    await check(`行き来：${env.name}：変換の途中で「本棚へ」を押すと、その字も入って残る`, async ({ context }) => {
      const screen = await shelf(context)
      await fresh(screen, '前の文')
      await screen.compose('へんかん')
      await toShelf(screen)
      await inShelf(screen)
      await openRow(screen, 0)
      await inWork(screen)
      assert.equal(await screen.text(), '前の文へんかん')
      await ordinary(screen, '前の文へんかん')
      assert.deepEqual(screen.errors, [])
    }, env.options)

    if (env.vertical || env.phone) {
      // 題名の欄は書く向きに関わらないので、縦書きのほか、スマホで1つ（横書きは縦書きと同じ欄）
      await check(`行き来：${env.name}：題名を直している途中で「本棚へ」を押すと、題名が入って残る`, async ({ context }) => {
        const screen = await shelf(context)
        await fresh(screen, '本文')
        await at(screen).tap(...env.title)
        await screen.until((now) => now.titleField !== undefined)
        await screen.commit('灯台守の')
        await screen.compose('娘')
        await toShelf(screen)
        const shown = await screen.until((now) => now.place === 'shelf' && now.rows[0]?.title === '灯台守の娘')
        assert.equal(shown.rows.length, 1)
        await openRow(screen, 0)
        assert.equal((await inWork(screen)).title, '灯台守の娘')
        assert.equal(await screen.text(), '本文')
        assert.deepEqual(screen.errors, [])
      }, env.options)

      await desktopOnly(`行き来：${env.name}：ブラウザの「戻る」で本棚へ、「進む」で作品へ戻る`, async ({ context }) => {
        const screen = await shelf(context)
        await mark(screen)
        const a = await fresh(screen, '戻る前の文')
        await screen.page.goBack()
        await inShelf(screen)
        assert.equal(await search(screen), '?check')
        await screen.page.goForward()
        await inWork(screen)
        assert.equal(await screen.text(), '戻る前の文')
        assert.equal((await screen.probe()).name, a)
        // 戻る・進むを続けても、数が合う
        for (let i = 0; i < 5; i++) {
          await screen.page.goBack()
          await screen.page.goForward()
        }
        await inWork(screen)
        assert.equal(await screen.text(), '戻る前の文')
        await same(screen)
        // 「本棚へ」を押した履歴にも、戻れる
        await toShelf(screen)
        await inShelf(screen)
        await screen.page.goBack()
        await inWork(screen)
        assert.equal(await screen.text(), '戻る前の文')
        assert.deepEqual(screen.errors, [])
      }, env.options)
    }

    await check(`行き来：${env.name}：作品を10回続けて押しても、1度だけ開く`, async ({ context }) => {
      const screen = await shelf(context)
      const a = await fresh(screen, '連打の文')
      await toShelf(screen)
      const now = await screen.until((now) => now.place === 'shelf' && now.rows[0]?.x !== undefined)
      await hand(screen, env).mash([now.rows[0].x, now.rows[0].y], 10)
      await inWork(screen)
      try {
        assert.equal(await screen.text(), '連打の文')
      } catch (error) {
        // 落ちたとき、開いている作品・読み込み中か・開いた回数（履歴の数）を、失敗の文に載せる
        const { place, name, status, length } = await screen.probe()
        const page = await screen.page.evaluate(() => ({ loading: !!document.getElementById('loading'), history: history.length, search: location.search }))
        throw new Error(`${error.message} ${JSON.stringify({ opened: a, now: { place, name, status, length }, ...page })}`, { cause: error })
      }
      assert.equal((await screen.probe()).name, a)
      await ordinary(screen, '連打の文')
      await toShelf(screen)
      assert.equal((await rowsOf(screen)).length, 1)
      assert.deepEqual(screen.errors, [])
    }, env.options)

    await checkAll(`行き来：${env.name}：作品を10回続けて押して開いた直後に打つと、今ある文に足される`, async ({ context }) => {
      const screen = await shelf(context)
      await fresh(screen, '二つ目の文。')
      await toShelf(screen)
      const now = await screen.until((now) => now.place === 'shelf' && now.rows[0]?.x !== undefined)
      await hand(screen, env).mash([now.rows[0].x, now.rows[0].y], 10)
      await inWork(screen)
      // 開いた直後のカーソルは最後に書いた所（記録が無ければ場面の終わり。#323）なので、足した字は終わりに入る。カーソルの決まりを変えたら、ここの期待も変える。
      // 連打の続きが本文に届くと、単語や段落が選ばれ、打った字がそれを置き換える
      await screen.commit('あと')
      const { start, end } = await screen.probe()
      assert.equal(await screen.text(), '二つ目の文。あと', `選択 ${start}..${end}`)
      await screen.saved()
      assert.deepEqual(screen.errors, [])
    }, env.options)

    await check(`行き来：${env.name}：作品を10回続けて押して開いたあと、間を空けて2回押すと単語が選ばれる`, async ({ context }) => {
      const screen = await shelf(context)
      await fresh(screen, '二つ目の文。')
      await toShelf(screen)
      const now = await screen.until((now) => now.place === 'shelf' && now.rows[0]?.x !== undefined)
      await hand(screen, env).mash([now.rows[0].x, now.rows[0].y], 10)
      await inWork(screen)
      // 開いた直後の連打の続きは本文に届かない。数え直した押しは、ふつうに効く
      const opened = await screen.probe()
      assert.equal(opened.end, opened.start, '連打の続きが本文を選んだ')
      await wait(500) // 残す：前の押しと続けて数えられないようにする。押しの間が、2回押しと見なされる長さより空いていること自体が試験の前提
      const { caretX, caretY, length } = opened
      // カーソルは文の終わり。縦書きのカーソルは最後の字の下にあるので、字の側（上）を押す
      await hand(screen, env).mash([caretX, env.vertical ? caretY - 24 : caretY + 6], 2, 100)
      const picked = await screen.until((now) => now.end > now.start)
      assert.ok(picked.end > picked.start && picked.end - picked.start < length, `単語が選ばれていない ${picked.start}..${picked.end}`)
      await screen.commit('あ')
      assert.equal((await screen.text()).length, length - (picked.end - picked.start) + 1)
      assert.deepEqual(screen.errors, [])
    }, env.options)

    await check(`行き来：${env.name}：「新しい作品」を10回続けて押しても、作品は1つだけ増える`, async ({ context }) => {
      const screen = await shelf(context)
      const now = await screen.until((now) => now.place === 'shelf' && now.newX !== undefined)
      await hand(screen, env).mash([now.newX, now.newY], 10)
      const work = await inWork(screen)
      await write(screen, '1冊だけ')
      await screen.saved()
      await toShelf(screen)
      const rows = await rowsOf(screen)
      assert.deepEqual(rows.map((row) => row.name), [work.name])
      assert.deepEqual(screen.errors, [])
    }, env.options)

    await check(`行き来：${env.name}：開いて戻るを10回続けても、毎回「読むだけ」にならず、最後に1行書ける`, async ({ context }) => {
      const screen = await shelf(context)
      await fresh(screen, '甲の文。')
      await toShelf(screen)
      await fresh(screen, '乙の文。')
      await toShelf(screen)
      await inShelf(screen)
      // 「読むだけ」の表示が、一瞬でも出ていないか
      await screen.page.evaluate(() => {
        window.statuses = new Set()
        setInterval(() => {
          const now = JSON.parse(window.fuminel.probe())
          if (now.status) window.statuses.add(now.status)
          if (now.place === 'work' && now.status !== undefined && now.mode !== 'Writable') window.statuses.add(`mode:${now.mode}`)
        }, 4)
      })
      // 同じ作品を続けて10回、そのあとに別の作品と交互に10回
      const names = []
      for (let i = 0; i < 10; i++) {
        await openRow(screen, 0)
        names.push((await inWork(screen)).name)
        await toShelf(screen)
        await inShelf(screen)
      }
      assert.equal(new Set(names).size, 1)
      for (let i = 0; i < 10; i++) {
        await openRow(screen, i % 2)
        await inWork(screen)
        await toShelf(screen)
        await inShelf(screen)
      }
      const seen = await screen.page.evaluate(() => [...window.statuses])
      assert.ok(!seen.includes('読むだけ') && !seen.some((s) => s.startsWith('mode:ReadOnly')), `読むだけが出た ${seen}`)
      await openRow(screen, 0)
      await inWork(screen)
      const text = await screen.text()
      await ordinary(screen, text)
      assert.deepEqual(screen.errors, [])
    }, env.options)

    await desktopOnly(`行き来：${env.name}：保存が遅くても、済むまで待ってから本棚へ戻り、文が残る`, async ({ context }) => {
      await faulty(context, slow)
      const screen = await shelf(context)
      await fresh(screen, '遅い前の文')
      await tell(screen, { time: 700 })
      await write(screen, '遅い間に書いた分')
      await toShelf(screen)
      // 待つ間は、作品の画面のまま、字を受ける
      const waiting = await screen.until((now) => now.pending)
      assert.equal(waiting.place, 'work')
      // 押したあとも、本文に打てる
      await write(screen, 'さらに')
      await tell(screen, { time: 0 })
      await inShelf(screen)
      await openRow(screen, 0)
      await inWork(screen)
      assert.equal(await screen.text(), '遅い前の文遅い間に書いた分さらに')
      assert.deepEqual(screen.errors, [])
    }, env.options)

    await desktopOnly(`行き来：${env.name}：保存を待つ間に「戻る」を押してすぐ「進む」を押すと、作品に残る`, async ({ context }) => {
      await faulty(context, slow)
      const screen = await shelf(context)
      const a = await fresh(screen, '前の文')
      await tell(screen, { time: 1200 })
      await write(screen, '待つ間の文')
      await screen.page.goBack()
      // 閉じる途中は、離れる前の確認を出す
      const waiting = await screen.until((now) => now.pending)
      assert.equal(await screen.page.evaluate(() => window.fuminel.has_unsaved()), true, '閉じる途中で、確認が出ない')
      await screen.page.goForward()
      await tell(screen, { time: 0 })
      const now = await screen.until((now) => now.place === 'work' && !now.pending && now.saved)
      assert.equal(now.name, a)
      assert.equal(waiting.place, 'work')
      assert.equal(await search(screen), `?check&work=${a}`)
      assert.equal(await screen.text(), '前の文待つ間の文')
      await ordinary(screen, '前の文待つ間の文')
      assert.deepEqual(screen.errors, [])
    }, env.options)

    await desktopOnly(`行き来：${env.name}：保存できないときは、本棚へ戻らず作品に残って知らせ、直ったらまた押せる`, async ({ context }) => {
      await faulty(context, slow)
      const screen = await shelf(context)
      await fresh(screen, '前の文')
      await tell(screen, { time: 0, fail: true })
      await write(screen, '保存できない文')
      await toShelf(screen)
      const stayed = await screen.until((now) => now.notice && now.place === 'work' && !now.pending)
      assert.match(stayed.notice, /保存できていません/)
      assert.equal(await screen.text(), '前の文保存できない文')
      assert.equal(await search(screen), `?check&work=${stayed.name}`, 'アドレスが作品から離れた')
      await tell(screen, { time: 0, fail: false })
      await screen.until((now) => now.saved)
      await toShelf(screen)
      await inShelf(screen)
      await openRow(screen, 0)
      await inWork(screen)
      assert.equal(await screen.text(), '前の文保存できない文')
    }, env.options)

    await desktopOnly(`行き来：${env.name}：開き直すと同じ場所に出る`, async ({ context }) => {
      const screen = await shelf(context)
      const a = await fresh(screen, '開き直す前の文')
      await screen.page.reload()
      await screen.ready()
      await inWork(screen)
      assert.equal(await screen.text(), '開き直す前の文')
      assert.equal((await screen.probe()).name, a)
      await toShelf(screen)
      await inShelf(screen)
      await screen.page.reload()
      await screen.ready()
      assert.equal((await inShelf(screen)).rows.length, 1)
      assert.deepEqual(screen.errors, [])
    }, env.options)

    await desktopOnly(`行き来：${env.name}：タブ1が作品を開いたまま、タブ2が本棚から同じ作品を開く。タブ1が本棚へ戻ると、タブ2で書ける`, async ({ context }) => {
      const first = await shelf(context)
      const a = await fresh(first, '先の文')
      const second = await shelf(context)
      await openRow(second, 0)
      const read = await second.until((now) => now.place === 'work' && now.name === a && now.mode === 'ReadOnly' && now.notice)
      assert.match(read.notice, /別のタブで開いている/)
      // タブ1が戻ると、書く権利が空く。タブ2は「このタブで書く」を押さなくても、開き直せば書ける
      await toShelf(first)
      await inShelf(first)
      await toShelf(second)
      await inShelf(second)
      await openRow(second, 0)
      await inWork(second)
      await ordinary(second, '先の文')
      assert.deepEqual([...first.errors, ...second.errors], [])
    }, env.options)

    await desktopOnly(`行き来：${env.name}：本棚の記録を開けない端末でも、作品はアドレスから書け、本棚へは戻れる`, async ({ context }) => {
      await faulty(context, brokenShelf)
      const screen = await direct(context)
      await screen.commit('記録が無くても書く')
      await screen.saved()
      await toShelf(screen)
      const now = await screen.until((now) => now.place === 'shelf' && now.usable === false)
      // 記録は開けないが、フォルダ名の一覧は届くことがある。出るなら、開いた作品だけ
      assert.ok(now.rows.every((row) => row.name === 'work'), `知らない作品が並んだ：${JSON.stringify(now.rows)}`)
      // 本棚から出ずに、ページを読み直すと、同じ作品に戻れる
      const again = await direct(context)
      assert.equal(await again.text(), '記録が無くても書く')
      assert.deepEqual(screen.errors.filter((e) => !e.includes('試験のために')), [])
    }, env.options)

    await desktopOnly(`行き来：${env.name}：開けない作品は、窓から本棚へ戻れる。ほかの作品は開ける`, async ({ context }) => {
      const good = await direct(context, 'good')
      await good.commit('開ける作品')
      await good.saved()
      await good.page.close()
      const broken = await direct(context, 'bad')
      await broken.commit('壊れる作品')
      await broken.saved()
      await broken.page.close()
      // 'bad' の保存した文章だけ、読むときに壊れて見える
      await faulty(
        context,
        `const post = self.postMessage.bind(self)
        self.postMessage = (message, transfer) => {
          if (self.name.includes('bad') && message[0] === 'opened' && message[2]) message[2][0] ^= 0xff
          post(message, transfer)
        }`,
      )
      const screen = await shelf(context)
      await inShelf(screen)
      await openName(screen, 'bad')
      const stopped = await screen.until((now) => now.place === 'work' && now.dialog)
      assert.equal(stopped.dialog, '文章を読めませんでした')
      // 開けなかった作品は、閉じても失うものが無いので、窓の「本棚へ」で戻れる（窓の外の帯は、窓が隠す）
      const spots = (await screen.until((now) => now.dialogButtons.length === 2)).dialogButtons
      await at(screen).tap(...spots[1])
      await inShelf(screen)
      await openName(screen, 'good')
      await inWork(screen)
      assert.equal(await screen.text(), '開ける作品')
    }, env.options)

    await desktopOnly(`行き来：${env.name}：作品を直接開いて書いたあと、本棚に出て、開き直せる（前の版の work も出る）`, async ({ context }) => {
      const old = await direct(context, 'work')
      await old.commit('前の版で書いた文')
      await old.saved()
      await toShelf(old)
      const rows = await rowsOf(old)
      assert.deepEqual(rows.map((row) => row.name), ['work'])
      assert.equal(rows[0].count, 8)
      const fresh = await shelf(context)
      assert.deepEqual((await inShelf(fresh)).rows.map((row) => row.name), ['work'])
      await openRow(fresh, 0)
      await inWork(fresh)
      assert.equal(await fresh.text(), '前の版で書いた文')
      assert.deepEqual([...old.errors, ...fresh.errors], [])
    }, env.options)
  }

  // 止まったときの窓は HTML なので、書く向きにも端末にも関わらない
  await check('行き来：本棚で止まったら「開き直す」だけを出し、作品で続けて止まったら、その作品の取り出しを案内する。本棚では離れる前の確認を出さない', async ({ context }) => {
    const screen = await Screen.openShelf(context, url(), undefined)
    await screen.until((now) => now.place === 'shelf' && now.usable)
    assert.equal(await screen.page.evaluate(() => window.fuminel.has_unsaved()), false, '本棚で、離れる前の確認が出る')
    const crashNow = async () => {
      await screen.page.evaluate(() => setTimeout(() => window.fuminel.crash()))
      await screen.page.waitForSelector('#stopped:not([hidden])')
    }
    await crashNow()
    assert.equal(await screen.page.isVisible('#take-out'), false, '本棚で止まったのに、取り出しを案内した')
    await screen.press('Enter')
    await screen.page.waitForSelector('#loading')
    await screen.ready()
    // 作品を開いて書き、続けて2度止まる
    const hands = hand(screen, ENVS[0])
    const shelf = await screen.until((now) => now.place === 'shelf' && now.newX !== undefined)
    await hands.tap(shelf.newX, shelf.newY)
    const work = await screen.until((now) => now.place === 'work' && now.mode === 'Writable')
    await screen.page.keyboard.type('取り出す文')
    await screen.saved()
    await crashNow()
    assert.equal(await screen.page.isVisible('#take-out'), false, '1度目なのに案内した')
    await screen.press('Enter')
    await screen.page.waitForSelector('#loading')
    await screen.ready()
    assert.equal(await screen.text(), '取り出す文')
    await crashNow()
    assert.equal(await screen.page.isVisible('#take-out'), true, '続けて止まったのに案内しない')
    await screen.page.click('#take-out')
    await screen.page.waitForSelector('#rescue:not([hidden])')
    assert.equal(await screen.page.evaluate(() => location.search), `?check&work=${work.name}&rescue`)
    assert.match(await screen.page.textContent('#rescue-text'), /全5字/)
  })

  // 作品の開け閉めを繰り返しても、聞き手とメモリが増え続けない
  await check('行き来：作品を10回開け閉めしても、聞き手が増え続けない', async ({ context }) => {
    await context.addInitScript(() => {
      // 画面のプログラムが使う、メモリの大きさを見るため
      for (const name of ['instantiate', 'instantiateStreaming']) {
        const original = WebAssembly[name]
        WebAssembly[name] = async (...args) => {
          const result = await original.apply(WebAssembly, args)
          const memory = (result.instance ?? result).exports.memory
          if (memory) window.wasmMemory = memory
          return result
        }
      }
      window.listening = new Map()
      for (const target of [window, document]) {
        const { addEventListener, removeEventListener } = target
        const label = target === window ? 'window' : 'document'
        target.addEventListener = function (type, listener, ...rest) {
          window.listening.set(label, (window.listening.get(label) ?? 0) + 1)
          return addEventListener.call(this, type, listener, ...rest)
        }
        target.removeEventListener = function (type, listener, ...rest) {
          window.listening.set(label, (window.listening.get(label) ?? 0) - 1)
          return removeEventListener.call(this, type, listener, ...rest)
        }
      }
    })
    const screen = await Screen.openShelf(context, url(), direction(ENVS[1]))
    await screen.until((now) => now.place === 'shelf' && now.usable && now.newX !== undefined)
    const hands = hand(screen, ENVS[1])
    const cycle = async (open) => {
      const now = await screen.until(
        (now) => now.place === 'shelf' && now.usable && now.newX !== undefined && !now.pending && (!open || now.rows[0]?.x !== undefined),
      )
      if (open) await hands.tap(now.rows[0].x, now.rows[0].y)
      else await hands.tap(now.newX, now.newY)
      const work = await screen.until((now) => now.place === 'work' && now.mode === 'Writable' && now.railX !== undefined)
      if (!open) {
        await screen.page.keyboard.type('一')
        await screen.saved()
      }
      await hands.tap(work.railX, work.railY)
    }
    await cycle(false)
    const counts = []
    const sizes = []
    for (let i = 0; i < 10; i++) {
      await cycle(true)
      await screen.until((now) => now.place === 'shelf' && now.usable)
      counts.push(JSON.stringify([...(await screen.page.evaluate(() => [...window.listening]))]))
      sizes.push(await screen.page.evaluate(() => window.wasmMemory.buffer.byteLength))
    }
    // 3回目から10回目まで、聞き手の数が変わらず、メモリも増え続けない（1回ごとに増えるなら、7回で数MBになる）
    assert.deepEqual([...new Set(counts.slice(2))].length, 1, counts.join('\n'))
    assert.ok(sizes[9] - sizes[2] <= 2 * 65536, `メモリが増え続ける：${sizes.join(' ')}`)
    assert.deepEqual(screen.errors, [])
  })
}
