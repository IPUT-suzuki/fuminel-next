// スマホの縦書きで書く画面（#127）を、キーボードを出した状態で写真に撮る。目で見て確かめるためのもの。
// 使い方：../build.sh && pnpm run photo-split <写真を置くフォルダ> [名前の一部]
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { fakeKeyboard, keyboard, launch, Screen, serve } from './browser.mjs'

const [folder, only = ''] = process.argv.slice(2)
if (!folder) throw new Error('写真を置くフォルダを渡す')
await mkdir(folder, { recursive: true })

const story = `　その手紙が届いたのは、十二月の、風のない朝だった。
　島へ渡る船は週に二度しか来ない。だから郵便が届く日には、灯台守の老人はいつも決まって桟橋まで下りてきて、船長が投げる麻袋を両手で受け止めた。袋は軽かった。この冬になってから、ずっと軽い。
「今日は一通だけだよ」
　船長はそう言って、帽子のつばを押さえた。風もないのに、である。`
const typed = '　封筒の表には、見覚えのない字で宛名が書かれていた。裏を返しても差出人の名はない。ただ、消印の日付だけがおかしかった。二十八年前の、同じ日のものだったのだ。老人は石段に腰を下ろし、しばらく海を見た。'

const server = await serve()
const PHONE = { viewport: { width: 390, height: 720 }, hasTouch: true, isMobile: true }
const KEYBOARD = 300
for (const theme of ['light', 'dark']) {
  const { context, close } = await launch(PHONE)
  await context.addInitScript(
    ([theme, keyboardInit]) => {
      localStorage.setItem('fuminel-theme', theme)
      localStorage.setItem('fuminel-size', '18')
      eval(`(${keyboardInit})()`)
    },
    [theme, fakeKeyboard.toString()],
  )
  const shot = async (screen, scene) => {
    const name = `${theme}-${scene}`
    await screen.settle()
    await screen.settle()
    if (name.includes(only)) await screen.page.screenshot({ path: join(folder, `${name}.png`) })
  }
  const view = async (screen, index) => {
    await screen.page.mouse.click(350, 24)
    await screen.settle()
    await screen.page.mouse.click(253, [109, 149, 189][index])
    await screen.settle()
  }

  // 書き始め：何も書いていない作品に、キーボードを出して打つ
  const screen = await Screen.open(context, server.url)
  await view(screen, 2)
  await shot(screen, '8-view-menu')
  await screen.page.mouse.click(350, 24)
  await screen.settle()
  await keyboard(screen, KEYBOARD)
  await screen.page.mouse.click(300, 200)
  await shot(screen, '0-empty')
  const { head: _ } = await screen.probe()
  let count = 0
  const type = async (until) => {
    while (count < until) await screen.commit(typed[count++])
  }
  await type(12)
  await shot(screen, '1-middle-of-line')
  await type(34)
  await shot(screen, '2-near-line-end')
  await type(40)
  await shot(screen, '3-next-line')
  await screen.compose('へんかん')
  await shot(screen, '4-converting')
  await screen.commit('変換')
  for (let i = 0; i < 4; i++) await screen.press('Shift+ArrowUp')
  await shot(screen, '5-selecting')
  await screen.press('ArrowDown')
  await keyboard(screen, 0)
  await shot(screen, '7-closed')

  // 作品の始め
  await screen.page.mouse.click(350, 24)
  await screen.page.keyboard.press('Escape')
  await screen.paste(story)
  await screen.page.mouse.click(300, 400)
  await screen.press('Control+Home')
  await keyboard(screen, KEYBOARD)
  await screen.page.mouse.click(300, 200)
  await screen.press('Control+Home')
  await shot(screen, '6-start')
  await close()
}
server.close()
process.exit(0)
