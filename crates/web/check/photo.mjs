// 見本の場面を、幅・明暗・書く向きを変えて写真に撮る。目で見て確かめるためのもの。
// 使い方：../build.sh && pnpm run photo <写真を置くフォルダ> [名前の一部]
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { borrow, fakeKeyboard, faulty, keyboard, killable, launch, Screen, serve, steady, tell } from './browser.mjs'

const [folder, only = ''] = process.argv.slice(2)
if (!folder) throw new Error('写真を置くフォルダを渡す')
await mkdir(folder, { recursive: true })

export const story = `　その手紙が届いたのは、十二月の、風のない朝だった。
　島へ渡る船は週に二度しか来ない。だから郵便が届く日には、灯台守の老人はいつも決まって桟橋まで下りてきて、船長が投げる麻袋を両手で受け止めた。袋は軽かった。この冬になってから、ずっと軽い。
「今日は一通だけだよ」
　船長はそう言って、帽子のつばを押さえた。風もないのに、である。
　封筒の表には、見覚えのない字で宛名が書かれていた。裏を返しても差出人の名はない。ただ、消印の日付だけがおかしかった。28年前の、同じ日のものだったのだ。
　老人は石段に腰を下ろし、しばらく海を見た。それから、もう一度、消印を見た。
「――遅かったじゃないか」
　誰に言うともなく、老人はつぶやいた。霧の向こうで、誰も鳴らしていないはずの霧笛が、ひとつ鳴った。`

const server = await serve()
const { url } = server
for (const width of [900, 390]) {
  for (const theme of ['light', 'dark']) {
    for (const direction of ['vertical', 'horizontal']) {
      // 見本ページと書く画面だけを撮るときは、この場面を飛ばす
      if (/^(parts|work)-/.test(only)) continue
      const { context, close } = await launch({ viewport: { width, height: width > 620 ? 640 : 720 } })
      await context.addInitScript(
        ([theme, direction]) => {
          localStorage.setItem('fuminel-theme', theme)
          localStorage.setItem('fuminel-direction', direction)
        },
        [theme, direction],
      )
      const shot = async (screen, scene) => {
        const name = `${width}-${theme}-${direction}-${scene}`
        await screen.settle()
        if (name.includes(only)) await screen.page.screenshot({ path: join(folder, `${name}.png`) })
      }
      await faulty(context, killable)
      const screen = await Screen.open(context, url)
      await shot(screen, '0-empty')
      await screen.paste(story)
      await screen.page.mouse.click(100, 24)
      await screen.page.keyboard.press('Control+a')
      await screen.commit('灯台守の手紙')
      await shot(screen, '1-title')
      await screen.press('Enter')
      await screen.saved()
      await screen.until((now) => now.status === '保存済み')
      await shot(screen, '1-write')

      const { caretX, caretY } = await screen.probe()
      const [back, forward] = direction === 'vertical' ? ['ArrowUp', 'ArrowDown'] : ['ArrowLeft', 'ArrowRight']
      for (let i = 0; i < 4; i++) await screen.press(back)
      for (let i = 0; i < 2; i++) await screen.press(`Shift+${back}`)
      await shot(screen, '2-select')
      const { toolsX, toolsY } = await screen.probe()
      await screen.page.mouse.click(toolsX + 30, toolsY + 20)
      await screen.settle()
      await screen.commit('よみ')
      await shot(screen, '2-reading')
      await screen.press('Escape')
      await screen.press('Escape', forward)

      await screen.page.mouse.click(direction === 'vertical' ? 300 : 120, 300, { button: 'right' })
      await screen.page.mouse.move(direction === 'vertical' ? 340 : 160, 354)
      await shot(screen, '3-menu')
      await screen.press('Escape')

      const { width: wide } = screen.page.viewportSize()
      await screen.page.mouse.click(wide - 40, 24)
      await shot(screen, '3-view')
      await screen.press('Escape')

      const other = await Screen.open(context, url)
      await shot(other, '4-other-tab')
      await other.page.close()

      await screen.page.evaluate(() => {
        Object.defineProperty(navigator, 'clipboard', {
          configurable: true,
          value: { writeText: () => Promise.reject(new DOMException('denied', 'NotAllowedError')) },
        })
      })
      await screen.page.mouse.click(caretX, caretY)
      await screen.press(`Shift+${back}`, `Shift+${back}`, 'Control+c')
      await screen.until((now) => now.toast)
      await shot(screen, '5-copy')

      await screen.commit('まだの文')
      await tell(screen, 'die')
      await screen.until((now) => now.dialog)
      await shot(screen, '7-rescue')
      await screen.press('Tab', 'Tab', 'Enter')
      await shot(screen, '7-confirm')
      await screen.page.close()

      const last = await Screen.open(context, url)
      await last.page.evaluate(() => setTimeout(() => window.fuminel.crash()))
      await last.page.waitForSelector('#stopped:not([hidden])')
      await last.page.screenshot({ path: join(folder, `${width}-${theme}-${direction}-6-stopped.png`) })
      await last.page.close()

      // 前の版を開いたままのとき。核に無い字は四角で出る
      server.answer = (name) => (name.startsWith('fonts/part-') ? 404 : undefined)
      const old = await Screen.open(context, url)
      await old.commit('鬱蒼たる竈の鱻、')
      await old.until((now) => now.notice)
      await old.until((now) => now.status === '保存済み')
      await shot(old, '9-new-version')
      await old.page.close()
      server.reset()

      // 最初の行にルビと傍点の両方を付ける。外側に出る傍点が、面の端で切れないことを見る
      await context.addInitScript(() => localStorage.setItem('fuminel-size', '21'))
      const marked = await Screen.open(context, url)
      const tool = async (along) => {
        const { toolsX, toolsY } = await marked.probe()
        const [x, y] = direction === 'vertical' ? [30, 20 + along * 34] : [30 + along * 45, 20]
        await marked.page.mouse.click(toolsX + x, toolsY + y)
        await marked.settle()
      }
      await marked.press('Control+a')
      await marked.paste('灯台守の手紙\n'.repeat(40))
      await marked.press('Control+Home', 'Shift+End')
      await tool(0)
      await marked.commit('とうだいもりのてがみ')
      await marked.press('Enter')
      await tool(1)
      await marked.press('Control+Home')
      await shot(marked, '8-marks')
      // 2つの段落にルビを付け、まとめて選ぶ
      await marked.press('ArrowDown', 'ArrowDown')
      const along = direction === 'vertical' ? 'ArrowLeft' : 'ArrowDown'
      await marked.press('Control+Home', along, 'Shift+End')
      await tool(0)
      await marked.commit('とうだいもりのてがみ')
      await marked.press('Enter', 'Control+Home', `Shift+${along}`, 'Shift+End')
      await shot(marked, '8-remove')
      // 開いたままだと、次の画面が読むだけになる
      await marked.saved()
      await marked.page.close()

      // スクロールバー：普段、送っている間、つかんでいる間
      await context.addInitScript(() => localStorage.setItem('fuminel-size', '18'))
      const long = await Screen.open(context, url)
      await long.press('Control+a')
      await long.paste(`${story}\n`.repeat(12))
      await long.press('Control+Home')
      await long.saved()
      await long.page.mouse.move(200, 300)
      await long.page.mouse.wheel(0, 2400)
      await shot(long, '9-bar-scrolling')
      await long.quiet(300) // バーが消えて、描くのが止まるまで
      await shot(long, '9-bar-quiet')
      const { barX, barY } = await long.probe()
      await long.page.mouse.move(barX, barY)
      await long.page.mouse.down()
      await long.page.mouse.move(barX - 80, barY + 80, { steps: 4 })
      await shot(long, '9-bar-held')
      await long.page.mouse.up()
      await close()
    }
  }
}

// スマホでキーボードが出ている間。キーボードの代わりに、灰色の板を置く
const phones = [
  { name: '390', width: 390, height: 720, hidden: 330 },
  { name: 'wide', width: 780, height: 360, hidden: 190 },
]
for (const { name, hidden, ...viewport } of phones) {
  for (const direction of ['vertical', 'horizontal']) {
    if (/^(parts|work)-/.test(only)) continue
    const { context, close } = await launch({ viewport, hasTouch: true, isMobile: true })
    await context.addInitScript(fakeKeyboard)
    await context.addInitScript((direction) => localStorage.setItem('fuminel-direction', direction), direction)
    const screen = await Screen.open(context, url)
    const shot = async (scene) => {
      const file = `${name}-keyboard-${direction}-${scene}`
      await screen.settle()
      if (file.includes(only)) await screen.page.screenshot({ path: join(folder, `${file}.png`) })
    }
    await screen.paste(story)
    await shot('0-closed')
    await screen.page.evaluate((hidden) => {
      const board = document.createElement('div')
      board.style.cssText = `position: fixed; inset: auto 0 0; height: ${hidden}px; background: #9aa0a8`
      document.body.append(board)
    }, hidden)
    await keyboard(screen, hidden)
    await shot('1-open')
    const back = direction === 'vertical' ? 'ArrowUp' : 'ArrowLeft'
    await screen.press(back, back, `Shift+${back}`, `Shift+${back}`)
    await shot('2-select')
    const { toolsX, toolsY } = await screen.probe()
    await screen.page.touchscreen.tap(toolsX + 24, toolsY + 22)
    await screen.settle()
    await screen.commit('よみ')
    await shot('3-reading')
    await close()
  }
}
// 部品の見本ページ（?parts）。5つの見た目を、明暗・パソコン・スマホで撮る（#217）
for (const width of [900, 390]) {
  for (const look of ['machine', 'morph', 'cursor', 'margin', 'dot']) {
    for (const theme of ['light', 'dark']) {
      const name = `parts-${width}-${look}-${theme}`
      if (!name.includes(only)) continue
      const { context, close } = await borrow({ viewport: { width, height: width > 620 ? 1900 : 3000 }, hasTouch: width < 620 })
      await context.addInitScript(
        ([look, theme]) => {
          localStorage.setItem('fuminel-look', look)
          localStorage.setItem('fuminel-theme', theme)
        },
        [look, theme],
      )
      const page = await context.newPage()
      await page.goto(`${url}/?parts&check`)
      await page.waitForSelector('#loading', { state: 'detached' })
      // 題名用と数字用の書体が届いて、描き終わるまで（描いた回数が止まるまで）
      await steady(() => page.evaluate(() => window.fuminel.parts_paints()), 800, '見本ページの描くのが止まらない')
      await page.screenshot({ path: join(folder, `${name}.png`) })
      await close()
    }
  }
}
// 書く画面（?work=work）。5つの見た目を、パソコン・スマホ（明るい）で撮る。帯・題名・保存の札・「表示」のメニューを見る（#217）
for (const [width, height, touch] of [[900, 640, false], [390, 720, true]]) {
  for (const look of ['machine', 'morph', 'cursor', 'margin', 'dot']) {
    const name = `work-${width}-${look}`
    if (!name.includes(only)) continue
    const { context, close } = await borrow({ viewport: { width, height }, hasTouch: touch })
    const init = `localStorage.setItem('fuminel-look', '${look}'); localStorage.setItem('fuminel-theme', 'light'); localStorage.setItem('fuminel-direction', 'horizontal')`
    const screen = await Screen.open(context, url, init, '&work=work')
    await screen.paste(story)
    await screen.page.mouse.click(touch ? 60 : 90, 24)
    await screen.page.keyboard.press('Control+a')
    await screen.commit('灯台守の手紙の続き')
    await screen.press('Enter')
    await screen.until((now) => now.status === '保存済み')
    await screen.settle()
    await screen.page.screenshot({ path: join(folder, `${name}-1-write.png`) })
    await screen.page.mouse.click(width - 50, 24)
    await screen.quiet(300) // メニューが開いて、描くのが止まるまで
    await screen.page.screenshot({ path: join(folder, `${name}-2-menu.png`) })
    await close()
  }
}
server.close()
