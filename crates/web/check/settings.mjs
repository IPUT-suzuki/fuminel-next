// 設定の窓（#380）。check.mjs から呼ぶ。
//
// 設定は書き方で変わらないので、パソコン（縦書き）1通りと、スマホの指1通り（`.claude/rules/tests.md`）。
// 押す所は、画面が `probe` の `settingsSpots`（`settings:close`・`settings:cat:<分類>`・`settings:<id>:<値>`…）と、
// `railSettingsX/Y`（帯の「設定」）・`viewMoreX/Y`（「表示」の「ほかの設定」）で教える。
// 試験の名前は、どれも「設定：」で始める（`node check.mjs 設定：`）。
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { Screen } from './browser.mjs'
import { direction, hand, ONCE, quiet } from './misuse.mjs'
import { books } from './shelf-books.mjs'

const WRITING = '書く画面'

export const checkSettings = async ({ check, server }) => {
  const url = () => server.url
  for (const env of ONCE) {
    const options = env.phone ? env.options : { viewport: { width: 1000, height: 640 } }
    const kind = env.phone ? 'スマホ' : 'パソコン'
    const at = (screen) => hand(screen, env)
    const shelfOf = (context, look = 'margin') =>
      Screen.openShelf(context, url(), `${direction(env)};localStorage.setItem('fuminel-look', '${look}')`)
    const workOf = (context, look = 'margin') =>
      Screen.open(context, url(), `${direction(env)};localStorage.setItem('fuminel-look', '${look}')`)
    const type = async (screen, text) => {
      if (env.phone) await screen.commit(text)
      else await screen.page.keyboard.type(text)
    }
    const spot = (now, key) => {
      const found = now.settingsSpots?.[key]
      assert.ok(found, `${key} の場所が無い：${Object.keys(now.settingsSpots ?? {})}`)
      return found
    }
    const press = async (screen, key) => {
      const now = await screen.until((now) => now.settingsSpots?.[key])
      await at(screen).tap(now.settingsSpots[key].x, now.settingsSpots[key].y)
    }
    /** 指で上へ送る（勢いを付けずに離す）。送り終わるまで待つ。 */
    const drag = async (screen, x, from, to) => {
      const touch = (type, ...points) => screen.touch(type, points)
      await touch('touchStart', [x, from])
      for (let i = 1; i <= 6; i++) {
        await touch('touchMove', [x, from + ((to - from) * i) / 6])
        await wait(16) // 残す：指の動きの間隔
      }
      await wait(200) // 残す：止めてから離す。勢いを付けずに離すこと自体が前提
      await touch('touchEnd')
      await screen.settle()
    }
    /** 窓を開く：パソコンは帯の「設定」、スマホは本棚の上の帯の「設定」か、作品の「表示」の「ほかの設定」。 */
    const openWindow = async (screen) => {
      const now = await screen.until((now) => now.railSettingsX || now.spots?.['settings-open'] || now.place === 'work')
      if (!env.phone) await at(screen).tap(now.railSettingsX, now.railSettingsY)
      else if (now.place === 'shelf') await at(screen).tap(now.spots['settings-open'].x, now.spots['settings-open'].y)
      else {
        await at(screen).tap(...env.view)
        const menu = await screen.until((now) => now.viewMoreX)
        await at(screen).tap(menu.viewMoreX, menu.viewMoreY)
      }
      return screen.until((now) => now.settingsOpen)
    }
    const shelfReady = (screen) => screen.until((now) => now.place === 'shelf' && now.usable)
    const closeWindow = async (screen) => {
      await press(screen, 'settings:close')
      return screen.until((now) => !now.settingsOpen)
    }

    await check(`設定：${kind}：${'本棚で窓を開いて閉じる' + (env.phone ? '：分類→項目→「戻る」→「閉じる」とたどれる' : '')}`, async ({ context }) => {
      const screen = await shelfOf(context)
      await shelfReady(screen)
      const opened = await openWindow(screen)
      assert.equal(opened.settingsCategory, WRITING)
      if (env.phone) {
        assert.equal(opened.settingsLevel, 'categories')
        await press(screen, `settings:cat:${WRITING}`)
        await screen.until((now) => now.settingsLevel === 'items' && now.settingsSpots['settings:item:direction'])
        await press(screen, 'settings:back')
        await screen.until((now) => now.settingsLevel === 'categories')
      }
      await closeWindow(screen)
      assert.deepEqual(screen.errors, [])
    }, options)

    if (!env.phone) {
      await check(`設定：${kind}：Esc と、窓の外を押すことでも閉じる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await openWindow(screen)
        await screen.press('Escape')
        await screen.until((now) => !now.settingsOpen)
        await openWindow(screen)
        await quiet(screen, 500) // 残す：開いた直後の押しは、外を押したことにしない（0.4秒）
        await screen.page.mouse.click(520, 10) // 幕（カードの外）
        await screen.until((now) => !now.settingsOpen)
        await openWindow(screen)
        const card = await screen.probe()
        await at(screen).tap(card.settingsSpots['settings:close'].x - 400, card.settingsSpots['settings:close'].y + 60) // カードの中は閉じない
        assert.equal((await screen.probe()).settingsOpen, true, 'カードの中を押して閉じた')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    await check(`設定：${kind}：${env.phone ? '「表示」の「ほかの設定」で窓が開く' : '作品の中で帯の「設定」を押すと、本棚と同じ窓が同じ分類で開く'}`, async ({ context }) => {
      const screen = await workOf(context)
      await screen.until((now) => now.place === 'work')
      const opened = await openWindow(screen)
      assert.equal(opened.settingsCategory, WRITING)
      assert.equal(opened.settingsLevel, 'categories')
      assert.deepEqual(screen.errors, [])
    }, options)

    if (!env.phone) {
      await check(`設定：${kind}：分類を押すと、右の項目と見出しが替わる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await screen.page.evaluate(() => window.fuminel.seed_settings(6, 3))
        await openWindow(screen)
        await press(screen, 'settings:cat:仮の分類 1')
        const now = await screen.until((now) => now.settingsCategory === '仮の分類 1')
        assert.ok(now.settingsSpots['settings:item:fake1'], '選んだ分類の項目が出ない')
        assert.ok(!now.settingsSpots['settings:item:fake0'], '別の分類の項目が出たまま')
      }, options)
    }

    if (!env.phone) {
      await check(`設定：${kind}：検索欄に打つと分類をまたいで項目が出て、消すと元の分類に戻る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await screen.page.evaluate(() => window.fuminel.seed_settings(6, 3))
        await openWindow(screen)
        await type(screen, '仮の項目')
        const found = await screen.until((now) => now.settingsHits === 6)
        assert.ok(found.settingsSpots['settings:item:fake0'] && found.settingsSpots['settings:item:fake5'])
        await screen.press('Control+A')
        await screen.press('Backspace')
        const back = await screen.until((now) => now.settingsHits === null)
        assert.equal(back.settingsCategory, WRITING)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    if (!env.phone) {
      await check(`設定：${kind}：「キーの一覧」に「元に戻す」と「Ctrl+Z」が出て、分類を押したあとの検索欄に「コピー」と打つと見つかる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await openWindow(screen)
        await press(screen, 'settings:cat:キーの一覧')
        const listed = await screen.until((now) => now.settingsCategory === 'キーの一覧' && now.settingsSpots?.['settings:item:key:0'])
        assert.ok(listed.settingsSpots['settings:item:key-note'], '「Mac では…」の行が出ない')
        // 12行。行の名前と字は Rust の試験が `SHOWN` と照らす。ここは、押す所が全部出ていること
        for (let n = 0; n < 12; n++) assert.ok(listed.settingsSpots[`settings:item:key:${n}`], `key:${n} の行が出ない`)
        // 分類を押したあとでも、探す欄を押せば日本語が入る（#449）
        await press(screen, 'settings:search')
        await screen.until((now) => now.settingsSearchFocused)
        await type(screen, 'コピー')
        const found = await screen.until((now) => now.settingsHits === 1)
        assert.ok(found.settingsSpots['settings:item:key:4'], '「コピー」の行が見つからない')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：「使っている書体」を押すと書体の一覧が開き、「戻る」で「このアプリ」に、Esc で窓が閉じる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await openWindow(screen)
        await press(screen, 'settings:cat:このアプリ')
        await screen.until((now) => now.settingsCategory === 'このアプリ')
        await press(screen, 'settings:item:fonts')
        const deep = await screen.until((now) => now.settingsDepth === '使っている書体')
        assert.ok(deep.settingsSpots['settings:back'] && deep.settingsSpots['settings:license'])
        await press(screen, 'settings:back')
        const back = await screen.until((now) => now.settingsDepth === null)
        assert.equal(back.settingsCategory, 'このアプリ')
        await press(screen, 'settings:item:fonts')
        await screen.until((now) => now.settingsDepth === '使っている書体')
        await screen.press('Escape')
        await screen.until((now) => !now.settingsOpen && now.settingsDepth === null)
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：検索で「ライセンス」と打って「使っている書体」を押すと一段深い面が開き、「戻る」で検索の結果に戻る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await openWindow(screen)
        await press(screen, 'settings:search')
        await type(screen, 'ライセンス')
        await screen.until((now) => now.settingsHits === 1)
        await press(screen, 'settings:item:fonts')
        await screen.until((now) => now.settingsDepth === '使っている書体')
        await press(screen, 'settings:back')
        const back = await screen.until((now) => now.settingsDepth === null)
        assert.equal(back.settingsQuery, 'ライセンス')
        assert.equal(back.settingsHits, 1)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    if (env.phone) {
      await check(`設定：${kind}：「このアプリ」→「使っている書体」→「ライセンスの全文」と開き、指で最後まで送れる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await openWindow(screen)
        await press(screen, 'settings:cat:このアプリ')
        await screen.until((now) => now.settingsLevel === 'items')
        await press(screen, 'settings:item:fonts')
        await screen.until((now) => now.settingsDepth === '使っている書体')
        // 「ライセンスの全文」は下にあるので、指で送って出す
        for (let turn = 0; turn < 10; turn++) {
          const now = await screen.probe()
          if (now.settingsSpots['settings:license']?.y < 600) break
          await drag(screen, 200, 640, 300)
        }
        await press(screen, 'settings:license')
        const opened = await screen.until((now) => now.settingsLicense && now.settingsDeepScroll.max > 200)
        // 指で上へ送る。最後まで着くまで（上限つき）
        let now = opened
        for (let turn = 0; turn < 40 && now.settingsDeepScroll.top < now.settingsDeepScroll.max - 1; turn++) {
          await drag(screen, 200, 640, 300)
          now = await screen.probe()
        }
        assert.ok(now.settingsDeepScroll.top >= now.settingsDeepScroll.max - 1, `最後まで送れない：${JSON.stringify(now.settingsDeepScroll)}`)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    if (env.phone) {
      await check(`設定：${kind}：分類を押したあとの検索欄に、キーボードから「コピー」と変換して打つと見つかる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await openWindow(screen)
        await press(screen, 'settings:cat:キーの一覧')
        await screen.until((now) => now.settingsLevel === 'items')
        await press(screen, 'settings:back')
        await screen.until((now) => now.settingsLevel === 'categories')
        await press(screen, 'settings:search')
        await screen.until((now) => now.settingsSearchFocused)
        await screen.compose('こぴー')
        await screen.commit('コピー')
        const found = await screen.until((now) => now.settingsQuery === 'コピー' && now.settingsHits === 1)
        assert.ok(found.settingsSpots['settings:item:key:4'], '「コピー」の行が見つからない')
        assert.deepEqual(screen.errors, [])
      }, options)


      await check(`設定：${kind}：検索欄に変換して打つと項目が出て、当たらないと「見つかりませんでした。」が出る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await openWindow(screen)
        await press(screen, 'settings:search')
        await screen.compose('もじ')
        await screen.commit('文字')
        const found = await screen.until((now) => now.settingsQuery === '文字' && now.settingsHits === 1)
        assert.ok(found.settingsSpots['settings:item:size'])
        await screen.press('Control+A')
        await screen.commit('ありえない言葉')
        const none = await screen.until((now) => now.settingsHits === 0)
        assert.equal(none.settingsSpots['settings:item:size'], undefined)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    if (!env.phone) {
      await check(`設定：${kind}：窓で文字の大きさを替えると、本文の見本と本文がその場で替わる`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await openWindow(screen)
        await press(screen, 'settings:size:21')
        const now = await screen.until((now) => now.settingsPreview?.size === 21 && now.size === 21)
        assert.ok(now.settingsPreview.lines > 0, '見本が組まれていない')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    if (env.phone) {
      await check(`設定：${kind}：窓で書き方を横書きにすると見本が横書きになり、閉じると本文も横書きになっている`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await openWindow(screen)
        await press(screen, `settings:cat:${WRITING}`)
        await press(screen, 'settings:direction:0')
        await screen.until((now) => now.settingsPreview?.vertical === false)
        await closeWindow(screen)
        assert.equal((await screen.probe()).vertical, false)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    const LOOKS = ['machine', 'morph', 'cursor', 'margin', 'dot']
    const toLooks = async (screen) => {
      await openWindow(screen)
      await press(screen, 'settings:cat:見た目')
      await screen.until((now) => now.settingsSpots['settings:look:machine'])
    }

    /** 窓の中で下にある項目を、窓の中の見える所まで送る（窓の外を押すと閉じてしまう）。 */
    const reach = async (screen, key) => {
      for (let step = 0; step < 12; step++) {
        const now = await screen.until((now) => now.settingsSpots?.[key])
        if (now.settingsSpots[key].y < 540) return
        await screen.page.mouse.move(600, 380)
        await screen.page.mouse.wheel(0, 120)
        await screen.settle()
      }
      assert.fail(`${key} が窓の中に出ない`)
    }
    const tuningOf = (now) => Object.fromEntries((now.tuning ? now.tuning.split(',') : []).map((item) => item.split('=')))
    const toColors = async (screen) => {
      await toLooks(screen)
      await screen.until((now) => now.settingsSpots['settings:accent:none'])
    }

    if (!env.phone) {
      await check(`設定：${kind}：色を選ぶと窓と画面の色がその場で替わり、「もとの色」で戻る`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await toColors(screen)
        await press(screen, 'settings:accent:青')
        await screen.until((now) => tuningOf(now).accent === '2438ff')
        await closeWindow(screen)
        await openWindow(screen)
        assert.equal(tuningOf(await screen.probe()).accent, '2438ff', '開き直したら色が戻った')
        await press(screen, 'settings:accent:none')
        await screen.until((now) => tuningOf(now).accent === undefined)
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：角・動き・部品の大きさを替えると調整の値が替わり、開き直しても残る`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await toColors(screen)
        await reach(screen, 'settings:corner:丸い')
        await press(screen, 'settings:corner:丸い')
        await screen.until((now) => tuningOf(now).corner === 'round')
        await reach(screen, 'settings:motion:ゆっくり')
        await press(screen, 'settings:motion:ゆっくり')
        await screen.until((now) => tuningOf(now).motion === 'slow')
        await reach(screen, 'settings:zoom:大きい')
        await press(screen, 'settings:zoom:大きい')
        await screen.until((now) => tuningOf(now).size === 'large')
        await screen.page.reload()
        await screen.ready()
        assert.equal((await screen.probe()).tuning, 'corner=round,motion=slow,size=large')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：ドットでは、角の項目が説明の文になり、押す所が無い`, async ({ context }) => {
        const screen = await workOf(context, 'dot')
        await screen.until((now) => now.place === 'work')
        await toColors(screen)
        await screen.until((now) => now.settingsSpots['settings:motion:ふつう'])
        const now = await screen.probe()
        assert.ok(!now.settingsSpots['settings:corner:丸い'], 'ドットなのに角の切り替えが出ている')
        assert.ok(now.settingsSpots['settings:item:corner'], '角の項目が無い')
        assert.deepEqual(screen.errors, [])
      }, options)
    } else {
      await check(`設定：${kind}：色の丸を押すとその色になり、開き直しても残る`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await toColors(screen)
        await press(screen, 'settings:accent:緑')
        await screen.until((now) => tuningOf(now).accent === '00d296')
        await screen.page.reload()
        await screen.ready()
        assert.equal(tuningOf(await screen.probe()).accent, '00d296')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：幅320pxで部品の大きさを「大きい」にしても、窓の押す所が画面の中に収まる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toColors(screen)
        await press(screen, 'settings:zoom:大きい')
        await screen.until((now) => tuningOf(now).size === 'large')
        const wide = Object.entries((await screen.probe()).settingsSpots).filter(
          ([, at]) => at.x + at.w / 2 > 320.5 || at.x - at.w / 2 < -0.5,
        )
        assert.deepEqual(wide.map(([key]) => key), [], '画面の幅 320 からはみ出す所がある')
        assert.deepEqual(screen.errors, [])
      }, { ...options, viewport: { width: 320, height: 1400 } })
    }

    if (!env.phone) {
      await check(`設定：${kind}：見た目の札を押すと、窓と後ろの画面がその見た目になり、開き直しても残る`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await toLooks(screen)
        await press(screen, 'settings:look:machine')
        await screen.until((now) => now.look === 'machine')
        assert.equal(await screen.page.evaluate(() => document.documentElement.dataset.look), 'machine')
        await closeWindow(screen)
        assert.equal((await screen.probe()).look, 'machine', '閉じても、後ろの画面はその見た目のまま')
        assert.equal(await screen.page.evaluate(() => localStorage.getItem('fuminel-look')), 'machine', '端末に残っていない')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：見た目の札を続けて10回押すと、最後に押したものになり、止まったあとは替わらない`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await toLooks(screen)
        const order = [0, 1, 2, 3, 4, 3, 1, 0, 4, 1]
        const now = await screen.probe()
        const taps = order.map((index) => spot(now, `settings:look:${LOOKS[index]}`))
        for (const tap of taps) {
          await at(screen).tap(tap.x, tap.y)
          await wait(60) // 残す：連打の間隔が、この試験の入力
        }
        const last = LOOKS[order.at(-1)]
        await screen.until((now) => now.look === last)
        await screen.settle()
        // 止まったあとに、遅れて別の見た目へ替わらないこと
        assert.equal((await screen.probe()).look, last)
        assert.deepEqual(screen.errors, [])
      }, options)
    } else {
      await check(`設定：${kind}：見た目の札を押すと窓がその見た目になり、閉じると本棚もその見た目になっている`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toLooks(screen)
        await press(screen, 'settings:look:dot')
        await screen.until((now) => now.look === 'dot')
        await closeWindow(screen)
        const now = await screen.probe()
        assert.equal(now.look, 'dot')
        assert.equal(await screen.page.evaluate(() => document.documentElement.dataset.look), 'dot')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    if (!env.phone) {
      const dark = { ...options, colorScheme: 'dark' }
      await check(`設定：${kind}：明るさを「端末に合わせる」にすると、OS の明暗を替えたときにその場で替わる`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await toLooks(screen)
        await press(screen, 'settings:theme:1')
        await screen.until((now) => now.theme === 'dark' && now.dark === true)
        await screen.page.emulateMedia({ colorScheme: 'light' })
        await screen.settle()
        assert.equal((await screen.probe()).dark, true, '「暗い」を選んだのに、OS に付いていった')
        await press(screen, 'settings:theme:2')
        await screen.until((now) => now.theme === 'system' && now.dark === false)
        await screen.page.emulateMedia({ colorScheme: 'dark' })
        await screen.until((now) => now.dark === true)
        assert.equal(await screen.page.evaluate(() => document.documentElement.dataset.theme), 'dark')
        await screen.page.emulateMedia({ colorScheme: 'light' })
        await screen.until((now) => now.dark === false)
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：「端末に合わせる」で開き直すと、読み込み中の画面も OS の色になり、「暗い」なら OS が明るくても暗い`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        const reloaded = async (theme) => {
          await screen.page.evaluate((theme) => localStorage.setItem('fuminel-theme', theme), theme)
          await screen.page.reload()
          return screen.page.evaluate(() => document.documentElement.dataset.theme)
        }
        assert.equal(await reloaded('system'), 'dark')
        assert.equal(await reloaded('light'), 'light')
        assert.equal(await reloaded('dark'), 'dark')
        await screen.page.emulateMedia({ colorScheme: 'light' })
        assert.equal(await reloaded('system'), 'light')
        await screen.ready()
        assert.equal((await screen.probe()).theme, 'system')
      }, dark)

      await check(`設定：${kind}：明るさを選ばずに文字の大きさを替えても、OS の明暗を替えると付いていく`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await openWindow(screen)
        await press(screen, 'settings:size:21')
        await screen.until((now) => now.size === 21)
        assert.equal((await screen.probe()).theme, 'system')
        await screen.page.emulateMedia({ colorScheme: 'dark' })
        await screen.until((now) => now.dark === true)
        assert.equal(await screen.page.evaluate(() => localStorage.getItem('fuminel-theme')), 'system')
        assert.deepEqual(screen.errors, [])
      }, options)
    } else {
      await check(`設定：${kind}：「表示」のメニューの明るさの3つが押せて、窓の明るさも同じになる`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await at(screen).tap(...env.view)
        await screen.settle()
        for (const [value, theme] of [[1, 'dark'], [2, 'system'], [0, 'light']]) {
          const now = await screen.until((now) => now.viewSpots?.[`view:theme:${value}`])
          const choice = now.viewSpots[`view:theme:${value}`]
          await at(screen).tap(choice.x, choice.y)
          await screen.until((now) => now.theme === theme)
        }
        const menu = await screen.until((now) => now.viewMoreX)
        await at(screen).tap(menu.viewMoreX, menu.viewMoreY)
        await screen.until((now) => now.settingsOpen)
        await press(screen, 'settings:cat:見た目')
        await screen.until((now) => now.settingsSpots['settings:theme:0'])
        await press(screen, 'settings:theme:1')
        await screen.until((now) => now.theme === 'dark' && now.dark === true)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    await check(`設定：${kind}：${env.phone ? '窓を閉じたあとに打つと、前のカーソルの所に入る' : '字を選んだまま窓を開け閉めすると選んだ所が残り、打つと置き換わる'}`, async ({ context }) => {
      const screen = await workOf(context)
      await screen.until((now) => now.place === 'work')
      await type(screen, 'あいう')
      if (!env.phone) await screen.press('Control+A')
      await openWindow(screen)
      await closeWindow(screen)
      await type(screen, 'え')
      assert.equal(await screen.text(), env.phone ? 'あいうえ' : 'え')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`設定：${kind}：変換の途中で窓を開いても、変換中の字が消えず、二重にならない`, async ({ context }) => {
      const screen = await workOf(context)
      await screen.until((now) => now.place === 'work')
      await screen.compose('かんじ')
      await openWindow(screen)
      await closeWindow(screen)
      // 焦点が外れると、変換は今の字で終わる。消えず、二重にもならない
      assert.equal(await screen.text(), 'かんじ')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`設定：${kind}：${env.phone ? '分類を続けて押しても項目の段は1つで、「戻る」1回で分類に戻る' : '帯の「設定」を続けて5回押しても窓は1つで、閉じるとすぐ打てる'}`, async ({ context }) => {
      const screen = await workOf(context)
      await screen.until((now) => now.place === 'work')
      if (env.phone) {
        await openWindow(screen)
        const now = await screen.probe()
        const cat = spot(now, `settings:cat:${WRITING}`)
        await at(screen).mash([cat.x, cat.y], 5)
        await screen.until((now) => now.settingsLevel === 'items')
        await press(screen, 'settings:back')
        await screen.until((now) => now.settingsLevel === 'categories')
      } else {
        const now = await screen.until((now) => now.railSettingsX)
        await at(screen).mash([now.railSettingsX, now.railSettingsY], 5)
        await screen.until((now) => now.settingsOpen)
        await closeWindow(screen)
        await type(screen, 'あ')
        assert.equal(await screen.text(), 'あ')
      }
      assert.deepEqual(screen.errors, [])
    }, options)

    if (env.phone) {
      await check(`設定：${kind}：窓の上で長押ししても、下の本文が選ばれない`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await type(screen, 'あいうえお')
        await openWindow(screen)
        await at(screen).hold(200, 300)
        await closeWindow(screen)
        await type(screen, 'z')
        assert.equal(await screen.text(), 'あいうえおz')
      }, options)
    }


    // --- 「画面で見る」（#387） ---
    /** 「画面で見る」を押して、帯にたたむ。 */
    const fold = async (screen) => {
      await press(screen, 'settings:peek')
      await screen.until((now) => now.settingsPeek && now.settingsSpots['settings:unpeek'])
      // 帯が下から上がり終わるまで待つ（動いている間の場所は押せない）
      let last = null
      return screen.until((now) => {
        const y = now.settingsSpots['settings:unpeek']?.y
        const still = y !== undefined && y === last
        last = y
        return still && now
      })
    }
    const unfold = async (screen) => {
      await press(screen, 'settings:unpeek')
      return screen.until((now) => now.settingsOpen && !now.settingsPeek)
    }
    const toCategory = async (screen, name) => {
      await openWindow(screen)
      await press(screen, `settings:cat:${name}`)
      await screen.until((now) => now.settingsCategory === name && now.settingsSpots['settings:peek'])
    }
    const BOOKS = () => books().slice(0, 12)

    if (!env.phone) {
      await check(`設定：${kind}：「画面で見る」で窓が下の帯になり、「設定に戻る」で同じ分類の窓に戻る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toCategory(screen, '見た目')
        const folded = await fold(screen)
        assert.equal(folded.settingsSpots['settings:close'], undefined, '帯に「閉じる」が出ている')
        assert.ok(folded.settingsSpots['settings:unpeek'].y > 320, '帯が下に無い')
        assert.ok(folded.settingsSpots['settings:look:machine'], '帯に見た目の札が無い')
        assert.ok(folded.settingsSpots['settings:theme:1'], '帯に明るさが無い')
        await press(screen, 'settings:look:machine')
        await screen.until((now) => now.look === 'machine')
        const back = await unfold(screen)
        assert.equal(back.settingsCategory, '見た目')
        assert.equal(back.look, 'machine')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：本棚で開いた「書く画面」と、探している間は「画面で見る」が出ない`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        const opened = await openWindow(screen)
        assert.equal(opened.settingsCategory, WRITING)
        assert.equal(opened.settingsSpots['settings:peek'], undefined, '本棚の後ろには本文が無いのに出ている')
        await press(screen, 'settings:cat:見た目')
        await screen.until((now) => now.settingsSpots['settings:peek'])
        await closeWindow(screen)
        const again = await openWindow(screen) // 選んだ分類は覚えている
        assert.equal(again.settingsCategory, '見た目')
        await screen.until((now) => now.settingsSpots['settings:peek'])
        await type(screen, '明るさ')
        const found = await screen.until((now) => now.settingsHits >= 1)
        assert.equal(found.settingsSpots['settings:peek'], undefined, '探している間に出ている')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：作品の中で「書く画面」をたたみ、帯で文字の大きさを替えると本文がその場で替わる`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await openWindow(screen)
        await screen.until((now) => now.settingsSpots['settings:peek'])
        await fold(screen)
        await press(screen, 'settings:size:21')
        await screen.until((now) => now.size === 21)
        const now = await screen.probe()
        assert.equal(now.settingsPeek, true, '替えたら帯が閉じた')
        await unfold(screen)
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：たたんでいる間に後ろの本文を押しても字もカーソルも変わらず、窓に戻る。Esc でも窓に戻り、閉じない`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await type(screen, 'あいうえお')
        await openWindow(screen)
        await screen.until((now) => now.settingsSpots['settings:peek'])
        await fold(screen)
        await at(screen).tap(500, 200)
        await screen.until((now) => now.settingsOpen && !now.settingsPeek)
        await fold(screen)
        await screen.press('Escape')
        const back = await screen.until((now) => now.settingsOpen && !now.settingsPeek)
        assert.equal(back.settingsOpen, true, 'Esc で閉じた')
        await closeWindow(screen)
        await type(screen, 'z')
        assert.equal(await screen.text(), 'あいうえおz', '後ろの本文が押しで動いた')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    if (env.phone) {
      await check(`設定：${kind}：本棚で「画面で見る」を押すと本棚が見え、帯の見た目の札を替えると本棚がその見た目になる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await screen.page.evaluate((rows) => window.fuminel.seed_shelf(rows), BOOKS())
        await screen.until((now) => now.books.length === 12 && now.books[0]?.box)
        await toLooks(screen)
        await fold(screen)
        // 札は1列に並べて横に送る。画面に見えている1つ目を押す
        await press(screen, 'settings:look:machine')
        await screen.until((now) => now.look === 'machine')
        assert.equal(await screen.page.evaluate(() => document.documentElement.dataset.look), 'machine')
        await unfold(screen)
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：たたんでいる間に後ろの本棚の本を押しても作品は開かず、窓に戻る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await screen.page.evaluate((rows) => window.fuminel.seed_shelf(rows), BOOKS())
        const now = await screen.until((now) => now.books.length === 12 && now.books[0]?.box)
        await toLooks(screen)
        await fold(screen)
        await at(screen).tap(now.books[0].x, now.books[0].y)
        await screen.until((now) => now.settingsOpen && !now.settingsPeek)
        assert.equal((await screen.probe()).place, 'shelf', '作品が開いた')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：作品の中で「書く画面」をたたみ、帯で横書きにすると本文が横書きになり、帯は出たまま`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await toCategory(screen, WRITING)
        await fold(screen)
        await press(screen, 'settings:direction:0')
        const now = await screen.until((now) => now.vertical === false)
        assert.equal(now.settingsPeek, true, '替えたら帯が閉じた')
        await unfold(screen)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    // 後ろの画面は、軽く押しても、0.7秒押しても、なぞっても動かない（帯の外を押すと窓に戻る）
    await check(`設定：${kind}：たたんでいる間、後ろの画面を軽く押す・0.7秒押す・なぞるのどれも後ろに届かない`, async ({ context }) => {
      const screen = await workOf(context)
      await screen.until((now) => now.place === 'work')
      await type(screen, 'あいうえお')
      await toCategory(screen, WRITING)
      const hand_ = at(screen)
      const [x, y] = env.phone ? [200, 250] : [500, 200]
      const acts = [
        () => hand_.tap(x, y),
        () => hand_.hold(x, y, 700),
        () => hand_.slide([x, y], [x + 120, y + 60]),
      ]
      for (const act of acts) {
        await fold(screen)
        await act()
        await screen.settle()
        // 指のなぞり・長押しは「押した」出来事にならないので、帯が残ってよい。後ろに届かないことは、最後に本文で見る。
        // 残っていたら、帯の外を軽く押して窓に戻る
        if ((await screen.probe()).settingsPeek) await hand_.tap(x, y)
        await screen.until((now) => now.settingsOpen && !now.settingsPeek)
      }
      await closeWindow(screen)
      await type(screen, 'z')
      assert.equal(await screen.text(), 'あいうえおz', '後ろの本文が押しで動いた')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`設定：${kind}：仮の項目60・分類12で、分類を開けて、検索で最後の項目が見つかる`, async ({ context }) => {
      const screen = await shelfOf(context)
      await shelfReady(screen)
      await screen.page.evaluate(() => window.fuminel.seed_settings(60, 12))
      await openWindow(screen)
      if (!env.phone) {
        // 分類の列は、送らないと最後まで見えない
        const now = await screen.probe()
        const first = spot(now, `settings:cat:${WRITING}`)
        await screen.page.mouse.move(first.x, first.y)
        await screen.page.mouse.wheel(0, 2000)
      } else {
        // 分類が増えたので、指で上へ送って最後まで見せる
        const now = await screen.probe()
        const first = spot(now, `settings:cat:${WRITING}`)
        await drag(screen, first.x, 640, 200)
      }
      await screen.until((now) => now.settingsSpots['settings:cat:仮の分類 11']?.y < 700)
      await press(screen, 'settings:cat:仮の分類 11')
      await screen.until((now) => now.settingsCategory === '仮の分類 11' && now.settingsSpots['settings:item:fake59'])
      assert.deepEqual(screen.errors, [])
    }, options)

    if (env.phone) {
      await check(`設定：${kind}：仮の項目60の一覧を指で送って、最後の項目まで見える`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await screen.page.evaluate(() => window.fuminel.seed_settings(60, 1))
        await openWindow(screen)
        await press(screen, 'settings:cat:仮の分類 0')
        const first = await screen.until((now) => now.settingsSpots['settings:item:fake0'])
        const touch = (type, ...points) => screen.touch(type, points)
        for (let round = 0; round < 8; round++) {
          const now = await screen.probe()
          if (now.settingsSpots['settings:item:fake59']?.y < 700) break
          const from = 640
          await touch('touchStart', [first.settingsSpots['settings:item:fake0'].x, from])
          for (let i = 1; i <= 6; i++) {
            await touch('touchMove', [first.settingsSpots['settings:item:fake0'].x, from - (500 * i) / 6])
            await wait(16) // 残す：指の動きの間隔
          }
          await wait(200) // 残す：止めてから離す。勢いを付けずに離すこと自体が前提
          await touch('touchEnd')
          await screen.settle()
        }
        const last = await screen.until((now) => now.settingsSpots['settings:item:fake59']?.y < 700)
        assert.ok(last.settingsSpots['settings:item:fake59'].y > 0, '最後の項目が画面の上へ出てしまった')
        assert.deepEqual(screen.errors, [])
      }, options)
    }
    // --- 設定の窓を仕上げる（#470） ---
    const shelfWith = (context, extra, look = 'margin') =>
      Screen.openShelf(context, url(), `${direction(env)};localStorage.setItem('fuminel-look', '${look}');${extra}`)
    /** 窓の中の項目を、見える所（窓の外へ出ない所）まで送る。パソコンはホイール、スマホは指。 */
    const bring = async (screen, key) => {
      let seen
      for (let step = 0; step < 16; step++) {
        const found = (await screen.probe()).settingsSpots?.[key]
        seen = found
        if (found && found.y > 140 && found.y < (env.phone ? 760 : 560)) return found
        // 見える所より上にあれば戻し、下にあれば送る（見つからないときは下へ送る）
        const up = found && found.y <= 140
        if (env.phone) await drag(screen, 200, up ? 300 : 560, up ? 560 : 300)
        else {
          await screen.page.mouse.move(600, 380)
          await screen.page.mouse.wheel(0, up ? -160 : 160)
          await screen.settle()
        }
      }
      throw new Error(`${key} まで送れない：${JSON.stringify(seen)}`)
    }
    const pressAt = async (screen, key) => {
      await bring(screen, key)
      await press(screen, key)
    }
    const toCategoryOf = async (screen, name) => {
      await openWindow(screen)
      await press(screen, `settings:cat:${name}`)
      await screen.until((now) => now.settingsCategory === name)
    }
    const PARTS = '部品ごとの見た目'
    const BOOK = 12
    const toParts = async (screen) => {
      await toCategoryOf(screen, '見た目')
      await pressAt(screen, 'settings:item:parts')
      return screen.until((now) => now.settingsDepth === PARTS && now.settingsSpots[`settings:part:${BOOK}`])
    }
    const KINDS = ['machine', 'morph', 'cursor', 'margin', 'dot']

    if (!env.phone) {
      await check(`設定：${kind}：部品ごとの見た目で「本」を「ドット」にすると、本棚の背だけがドットになり、窓の見本も替わり、「全部を全体と同じに戻す」で戻る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toParts(screen)
        const before = await screen.probe()
        assert.equal(before.settingsSpots['settings:parts-reset'], undefined, '差し替えが無いのに「全部を全体と同じに戻す」が出ている')
        assert.deepEqual(before.partKinds, Array(13).fill('margin'))
        await pressAt(screen, `settings:part:${BOOK}`)
        await screen.until((now) => now.settingsSpots[`settings:part:${BOOK}:same`] && now.settingsSpots[`settings:part:${BOOK}:dot`])
        await pressAt(screen, `settings:part:${BOOK}:dot`)
        const now = await screen.until((now) => now.tuning === 'book=dot')
        assert.equal(now.look, 'margin', '全体の見た目が替わった')
        assert.deepEqual(now.partKinds, [...Array(12).fill('margin'), 'dot'], '本の背だけが替わる')
        assert.equal(now.settingsParts[BOOK].own, 'dot')
        assert.equal(now.settingsParts[BOOK].sample, 'dot', '窓の見本が替わっていない')
        assert.deepEqual(now.settingsParts.slice(0, 12).map((part) => part.sample), Array(12).fill('margin'), '別の部品の見本が替わった')
        // 閉じても、本棚の背はドットのまま
        await closeWindow(screen)
        assert.equal((await screen.probe()).partKinds[BOOK], 'dot')
        // 戻す
        await toParts(screen)
        await pressAt(screen, 'settings:parts-reset')
        const reset = await screen.until((now) => now.tuning === '' && !now.settingsSpots['settings:parts-reset'])
        assert.deepEqual(reset.partKinds, Array(13).fill('margin'))
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：部品の差し替えは、開き直しても残る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toParts(screen)
        await pressAt(screen, `settings:part:${BOOK}`)
        await screen.until((now) => now.settingsSpots[`settings:part:${BOOK}:dot`])
        await pressAt(screen, `settings:part:${BOOK}:dot`)
        await screen.until((now) => now.tuning === 'book=dot')
        await screen.page.reload()
        await screen.ready()
        const now = await screen.probe()
        assert.equal(now.tuning, 'book=dot')
        assert.equal(now.partKinds[BOOK], 'dot')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：検索で「ボタン」と打つと「部品ごとの見た目」が出る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await openWindow(screen)
        await type(screen, 'ボタン')
        const now = await screen.until((now) => now.settingsSpots['settings:item:parts'])
        assert.ok(now.settingsHits >= 1)
        assert.deepEqual(screen.errors, [])
      }, options)
    } else {
      await check(`設定：${kind}：見た目→部品ごとの見た目→部品→札と3段たどれて、「戻る」で1段ずつ戻る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toParts(screen)
        await press(screen, 'settings:part:0')
        await screen.until((now) => now.settingsSpots['settings:part:0:same'] && now.settingsSpots['settings:part:0:dot'])
        await press(screen, 'settings:part:0:dot')
        const picked = await screen.until((now) => now.tuning === 'button=dot')
        assert.equal(picked.partKinds[0], 'dot')
        await press(screen, 'settings:back')
        const items = await screen.until((now) => now.settingsDepth === null)
        assert.equal(items.settingsLevel, 'items', '「戻る」1回で分類の一覧まで戻った')
        assert.equal(items.settingsCategory, '見た目')
        await press(screen, 'settings:back')
        await screen.until((now) => now.settingsLevel === 'categories')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    if (!env.phone) {
      await check(`設定：${kind}：部品ごとの見た目で「一覧の行」を替えると、見本の色が行の見た目になり、窓の色は替わらない`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toParts(screen)
        const ROW = 3
        const before = await screen.probe()
        await pressAt(screen, `settings:part:${ROW}`)
        await screen.until((now) => now.settingsSpots[`settings:part:${ROW}:machine`])
        await pressAt(screen, `settings:part:${ROW}:machine`)
        const now = await screen.until((now) => now.settingsParts[ROW].own === 'machine' && now)
        const [was, is] = [before.settingsParts[ROW], now.settingsParts[ROW]]
        assert.equal(is.sample, 'machine')
        for (const key of ['ground', 'ink', 'line']) assert.notEqual(is[key], was[key], `行の見本の${key}が替わっていない（${is[key]}）`)
        // 窓の見本（ほかの部品）は、行を替えても替わらない
        assert.deepEqual(now.settingsParts[11], before.settingsParts[11], '窓の見本が替わった')
        assert.deepEqual(now.settingsParts[0], before.settingsParts[0], 'ボタンの見本が替わった')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    // 組み合わせ
    const toSaved = async (screen) => {
      await toCategoryOf(screen, '見た目')
      await bring(screen, 'settings:save')
    }
    /** 「名前を付けて残す」を押し、名前を打って決める。 */
    const saveAs = async (screen, name) => {
      await pressAt(screen, 'settings:save')
      await screen.until((now) => now.settingsNaming && now.settingsSpots['rename:field'])
      if (env.phone) {
        await screen.commit(name)
      } else {
        await screen.press('Control+A')
        await type(screen, name)
      }
      await screen.until((now) => now.settingsNaming?.value === name)
      await press(screen, 'rename:ok')
      return screen.until((now) => !now.settingsNaming && now.settingsSaved.includes(name))
    }
    const stored = (screen) => screen.page.evaluate(() => localStorage.getItem('fuminel-looks-saved'))

    if (!env.phone) {
      await check(`設定：${kind}：今の見た目に名前を付けて残し、ほかの見た目にしてから呼び出すと元に戻り、明るさは替わらず、開き直しても残る`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work')
        await toLooks(screen)
        await press(screen, 'settings:look:machine')
        await screen.until((now) => now.look === 'machine')
        await pressAt(screen, 'settings:zoom:大きい')
        await screen.until((now) => now.tuning === 'size=large')
        await pressAt(screen, 'settings:save')
        const naming = await screen.until((now) => now.settingsNaming)
        assert.equal(naming.settingsNaming.value, '機材の組み合わせ', '名前の初めの字は「<見た目の名前>の組み合わせ」')
        await screen.press('Escape') // 窓は閉じず、名前の窓だけを閉じる
        await screen.until((now) => !now.settingsNaming && now.settingsOpen)
        await saveAs(screen, '夜の机')
        assert.match(await stored(screen), /夜の机/)
        // ほかの見た目と明るさにする
        await pressAt(screen, 'settings:look:margin')
        await screen.until((now) => now.look === 'margin')
        await pressAt(screen, 'settings:zoom:ふつう')
        await pressAt(screen, 'settings:theme:1')
        await screen.until((now) => now.theme === 'dark' && now.tuning === '')
        const other = await screen.probe()
        assert.equal(other.settingsSavedMark, null, '今と同じ組み合わせが無いのに印が付いている')
        await pressAt(screen, 'settings:saved:0')
        const back = await screen.until((now) => now.look === 'machine' && now.tuning === 'size=large')
        assert.equal(back.theme, 'dark', '明るさが替わった')
        assert.equal(back.settingsSavedMark, 0, '今と同じ組み合わせに印が付いていない')
        // 開き直しても残る
        await screen.page.reload()
        await screen.ready()
        await toSaved(screen)
        assert.deepEqual((await screen.probe()).settingsSaved, ['夜の机'])
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：残した組み合わせの行に Tab で着き、Enter で呼べ、押しても焦点は窓に残る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toCategoryOf(screen, '見た目')
        await pressAt(screen, 'settings:look:dot')
        await screen.until((now) => now.look === 'dot')
        await saveAs(screen, '甲')
        await pressAt(screen, 'settings:look:machine')
        await screen.until((now) => now.look === 'machine')
        // 探す欄から Tab で進み、残した行に着くまで（行の手前に、ほかの部品が30ほどある）
        const reach = async () => {
          for (let step = 0; step < 80; step++) {
            await screen.press('Tab')
            const now = await screen.probe()
            if (now.settingsSavedFocus === 0) return now
          }
          throw new Error('Tab で残した行に着けない')
        }
        await screen.press('Shift+Tab', 'Tab') // 窓の先頭へ
        await reach()
        await screen.press('Enter')
        const now = await screen.until((now) => now.look === 'dot' && now)
        assert.equal(now.focus, 'settings', `Enter で呼んだあと、焦点が窓から別の所へ移った（${now.focus}）`)
        assert.equal(now.settingsSavedFocus, 0, 'Enter で呼んだあと、焦点が行から離れた')
        await pressAt(screen, 'settings:look:machine')
        await screen.until((now) => now.look === 'machine')
        await screen.press('Space')
        await screen.until((now) => now.look === 'dot')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：組み合わせの名前を変えられ、「…」から出る窓で新しい名前になる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toCategoryOf(screen, '見た目')
        await saveAs(screen, '甲')
        await pressAt(screen, 'settings:saved-more:0')
        await press(screen, 'settings:saved-rename')
        const open = await screen.until((now) => now.settingsNaming)
        assert.equal(open.settingsNaming.value, '甲', '名前を変える窓の初めの字は今の名前')
        await screen.press('Control+A')
        await type(screen, '乙')
        await screen.until((now) => now.settingsNaming?.value === '乙')
        await press(screen, 'rename:ok')
        await screen.until((now) => !now.settingsNaming && now.settingsSaved[0] === '乙')
        assert.deepEqual((await screen.probe()).settingsSaved, ['乙'])
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：組み合わせを消すと一覧から無くなり、今の見た目は変わらない`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toCategoryOf(screen, '見た目')
        await saveAs(screen, '甲')
        const before = await screen.probe()
        await pressAt(screen, 'settings:saved-more:0')
        await press(screen, 'settings:saved-delete')
        const ask = await screen.until((now) => now.settingsConfirm)
        assert.equal(ask.settingsConfirm, '「甲」を消しますか。今の見た目は変わりません。')
        await press(screen, 'settings:saved-delete-cancel')
        await screen.until((now) => !now.settingsConfirm)
        assert.deepEqual((await screen.probe()).settingsSaved, ['甲'], 'やめたのに消えた')
        await pressAt(screen, 'settings:saved-more:0')
        await press(screen, 'settings:saved-delete')
        await screen.until((now) => now.settingsConfirm)
        await press(screen, 'settings:saved-delete-ok')
        const after = await screen.until((now) => !now.settingsConfirm && now.settingsSaved.length === 0)
        assert.equal(after.look, before.look)
        assert.equal(after.tuning, before.tuning)
        assert.equal(await stored(screen), '', '端末に残ったまま')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：同じ名前と空の名前では残せない`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toCategoryOf(screen, '見た目')
        await saveAs(screen, '甲')
        await pressAt(screen, 'settings:save')
        await screen.until((now) => now.settingsNaming)
        await screen.press('Control+A')
        await type(screen, '甲')
        const same = await screen.until((now) => now.settingsNaming?.value === '甲')
        assert.equal(same.settingsNaming.ok, false, '同じ名前で決められる')
        assert.equal(same.settingsNaming.note, '同じ名前があります')
        await screen.press('Control+A')
        await screen.press('Backspace')
        const empty = await screen.until((now) => now.settingsNaming?.value === '')
        assert.equal(empty.settingsNaming.ok, false, '空の名前で決められる')
        await press(screen, 'rename:ok')
        assert.deepEqual((await screen.probe()).settingsSaved, ['甲'], '決められないのに増えた')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：20個あると「名前を付けて残す」が押せず、21個目は残せないと分かる`, async ({ context }) => {
        const lines = Array.from({ length: 20 }, (_, n) => `machine\t\t名前${n}`).join('\\n')
        const screen = await shelfWith(context, `localStorage.setItem('fuminel-looks-saved', '${lines}')`)
        await shelfReady(screen)
        await toCategoryOf(screen, '見た目')
        await bring(screen, 'settings:save')
        const full = await screen.probe()
        assert.equal(full.settingsSaved.length, 20)
        assert.equal(full.settingsSaveFull, true)
        assert.equal(full.settingsSaveNote, '20個まで残せます。使わないものを消してください。')
        await press(screen, 'settings:save')
        await screen.settle()
        assert.equal((await screen.probe()).settingsNaming, null, '20個あるのに名前の窓が開いた')
        // 1つ消すと、また残せる
        await pressAt(screen, 'settings:saved-more:0')
        await press(screen, 'settings:saved-delete')
        await screen.until((now) => now.settingsConfirm)
        await press(screen, 'settings:saved-delete-ok')
        const room = await screen.until((now) => now.settingsSaved.length === 19)
        assert.equal(room.settingsSaveFull, false)
        assert.deepEqual(screen.errors, [])
      }, options)
    } else {
      await check(`設定：${kind}：名前を付ける窓で、変換して名前を打って残せる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toCategoryOf(screen, '見た目')
        await pressAt(screen, 'settings:save')
        await screen.until((now) => now.settingsNaming && now.settingsSpots['rename:field'])
        await screen.compose('よる')
        await screen.commit('夜')
        await screen.until((now) => now.settingsNaming?.value === '夜')
        await press(screen, 'rename:ok')
        const now = await screen.until((now) => !now.settingsNaming && now.settingsSaved.length === 1)
        assert.deepEqual(now.settingsSaved, ['夜'])
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    // この端末の保存
    const STORAGE = 'この端末の保存'
    const stub = (usage, kept, answer) =>
      `(() => { let kept = ${kept}; Object.defineProperty(navigator, 'storage', { configurable: true, value: { estimate: async () => ({ usage: ${usage} }), persisted: async () => kept, persist: async () => { kept = ${answer}; return ${answer} } } }) })()`
    const toStorage = async (screen) => {
      await screen.page.evaluate((rows) => window.fuminel.seed_shelf(rows), books().slice(0, 4))
      await screen.until((now) => now.books.length === 4)
      await toCategoryOf(screen, STORAGE)
      return screen.until((now) => now.settingsStorage && now.settingsStorage.usage !== '調べています')
    }
    if (!env.phone) {
      await check(`設定：${kind}：「この端末の保存」に使っている量と作品の数が出る`, async ({ context }) => {
        const screen = await shelfWith(context, stub(12_345_678, false, true))
        await shelfReady(screen)
        const now = await toStorage(screen)
        assert.equal(now.settingsStorage.usage, '12.3MB')
        assert.equal(now.settingsStorage.works, '4作品')
        assert.equal(now.settingsStorage.kept, '頼んでいません')
        assert.ok(now.settingsSpots['settings:keep'], '頼んでいないのに「頼む」が無い')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：保存の量を読めないブラウザでは「分かりません」と出て、窓は止まらない`, async ({ context }) => {
        const screen = await shelfWith(context, `Object.defineProperty(navigator, 'storage', { configurable: true, value: undefined })`)
        await shelfReady(screen)
        const now = await toStorage(screen)
        assert.equal(now.settingsStorage.usage, '分かりません')
        assert.equal(now.settingsStorage.kept, '分かりません')
        assert.equal(now.settingsSpots['settings:keep'], undefined)
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：頼んでいないときに「頼む」を押すと「頼んであります」になる`, async ({ context }) => {
        const screen = await shelfWith(context, stub(1000, false, true))
        await shelfReady(screen)
        await toStorage(screen)
        await press(screen, 'settings:keep')
        const now = await screen.until((now) => now.settingsStorage?.kept === '頼んであります')
        assert.equal(now.settingsSpots['settings:keep'], undefined, '頼んだあとも「頼む」が残っている')
        assert.equal(now.settingsStorage.usage, '1MB未満')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`設定：${kind}：「頼む」をブラウザが断ると「ブラウザが断りました」と出る`, async ({ context }) => {
        const screen = await shelfWith(context, stub(1000, false, false))
        await shelfReady(screen)
        await toStorage(screen)
        await press(screen, 'settings:keep')
        const now = await screen.until((now) => now.settingsStorage?.kept === 'ブラウザが断りました')
        assert.equal(now.settingsStorage.note, '空きが足りないとき、ブラウザが消すことがあります。')
        assert.deepEqual(screen.errors, [])
      }, options)
    } else {
      await check(`設定：${kind}：「頼む」を指で押すと状態が替わる`, async ({ context }) => {
        const screen = await shelfWith(context, stub(1000, false, true))
        await shelfReady(screen)
        await toStorage(screen)
        await pressAt(screen, 'settings:keep')
        await screen.until((now) => now.settingsStorage?.kept === '頼んであります')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    // スマホの目次の面の「設定」
    if (env.phone) {
      await check(`設定：${kind}：目次の面の「設定」で窓が開き、閉じると目次の面に戻る`, async ({ context }) => {
        const screen = await workOf(context)
        await screen.until((now) => now.place === 'work' && now.spots?.['bar:toc'])
        const bar = (await screen.probe()).spots['bar:toc']
        await at(screen).tap(bar.x, bar.y)
        const toc = await screen.until((now) => now.side === 'toc' && now.spots?.['side:settings'])
        await at(screen).tap(toc.spots['side:settings'].x, toc.spots['side:settings'].y)
        await screen.until((now) => now.settingsOpen)
        await closeWindow(screen)
        const back = await screen.until((now) => now.side === 'toc')
        assert.equal(back.settingsOpen, false)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    // 見た目を切り替えても、焦点が外れない（#346）
    await check(`設定：${kind}：「画面で見る」の帯で見た目の札を押しても、焦点は窓に残り、外れた絵を描かない`, async ({ context }) => {
      const screen = await shelfOf(context)
      await shelfReady(screen)
      await toLooks(screen)
      await fold(screen)
      const before = await screen.probe()
      assert.equal(before.focus, 'settings', '帯にたたんだ直後の焦点は窓にある')
      // スマホの帯は札を1列に並べて横に送るので、見えている2つを押す
      for (const look of env.phone ? ['machine', 'morph'] : ['machine', 'morph', 'dot']) {
        await press(screen, `settings:look:${look}`)
        await screen.until((now) => now.look === look)
        await screen.settle()
        const now = await screen.probe()
        assert.equal(now.focus, 'settings', `「${look}」に替えたあと、焦点が窓から別の所へ移った（${now.focus}）`)
        assert.equal(now.focusLost, before.focusLost, `「${look}」に替えたとき、焦点が外れた絵を描いた`)
      }
      assert.deepEqual(screen.errors, [])
    }, options)

    if (!env.phone) {
      await check(`設定：${kind}：見た目を切り替えたあとも、続けて Esc で帯から窓に戻れる`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toLooks(screen)
        await fold(screen)
        await press(screen, 'settings:look:dot')
        await screen.until((now) => now.look === 'dot')
        await screen.press('Escape')
        await screen.until((now) => now.settingsOpen && !now.settingsPeek)
        assert.deepEqual(screen.errors, [])
      }, options)

      // 札は焦点を受ける部品のままで、キーボードでも選べる。マウスで押したときだけ焦点を移さない（#346）
      await check(`設定：${kind}：「画面で見る」の帯で、Tab で見た目の札に着き、Enter と Space で選べ、焦点は窓に残る`, async ({ context }) => {
        const screen = await shelfOf(context)
        await shelfReady(screen)
        await toLooks(screen)
        await fold(screen)
        const before = await screen.probe()
        assert.equal(before.focus, 'settings')
        // 最初の Tab は「設定に戻る」、次から札が見た目の並びの順に着く
        await screen.press('Tab', 'Tab', 'Enter')
        const first = await screen.until((now) => now.look === 'machine' && now)
        assert.equal(first.settingsPeek, true, '札を選ぶと帯が閉じた')
        assert.equal(first.focus, 'settings', `Enter で選んだあと、焦点が窓から別の所へ移った（${first.focus}）`)
        await screen.press('Tab', 'Space')
        const second = await screen.until((now) => now.look === 'morph' && now)
        assert.equal(second.focus, 'settings', `Space で選んだあと、焦点が窓から別の所へ移った（${second.focus}）`)
        assert.equal(second.focusLost, before.focusLost, 'キーで選んだとき、焦点が外れた絵を描いた')
        assert.deepEqual(screen.errors, [])
      }, options)
    }
  }
}
