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

    if (env.phone) {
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
  }
}
