// 書いている字が、右の面の決まった所にあるか（#131）を、スマホの縦書きで写真に撮る。目で見て確かめるためのもの。
// 使い方：../build.sh && pnpm run photo-follow <写真を置くフォルダ> [名前の一部]
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { fakeKeyboard, keyboard, launch, Screen, serve } from './browser.mjs'

const [folder, only = ''] = process.argv.slice(2)
if (!folder) throw new Error('写真を置くフォルダを渡す')
await mkdir(folder, { recursive: true })

const story = Array(14)
  .fill(
    '　その手紙が届いたのは、十二月の、風のない朝だった。島へ渡る船は週に二度しか来ない。だから郵便が届く日には、灯台守の老人はいつも決まって桟橋まで下りてきて、船長が投げる麻袋を両手で受け止めた。袋は軽かった。',
  )
  .join('\n')
const typed =
  '　封筒の表には、見覚えのない字で宛名が書かれていた。裏を返しても差出人の名はない。ただ、消印の日付だけがおかしかった。二十八年前の、同じ日のものだったのだ。老人は石段に腰を下ろし、しばらく海を見た。'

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
  const screen = await Screen.open(context, server.url)
  const land = () => screen.until((now) => !now.gliding)
  const shot = async (scene) => {
    await land()
    await screen.settle()
    const name = `${theme}-${scene}`
    if (name.includes(only)) await screen.page.screenshot({ path: join(folder, `${name}.png`) })
  }
  await screen.paste(story)
  await screen.page.mouse.click(350, 24)
  await screen.settle()
  await screen.page.mouse.click(253, 189)
  await screen.page.mouse.click(350, 24)
  await screen.settle()
  await screen.until((now) => now.view === 2)
  await keyboard(screen, KEYBOARD)
  await screen.until((now) => now.split === 1)
  await screen.page.mouse.click(300, 200)
  await screen.press('Control+Home')
  await shot('0-work-start')
  await screen.press('Control+End', 'Enter')
  let count = 0
  const type = async (until) => {
    while (count < until) await screen.commit(typed[count++])
  }
  await type(2)
  await shot('1-line-start')
  await type(12)
  await shot('2-middle')
  await type(26)
  await shot('3-near-line-end')
  await type(34)
  await shot('4-next-line')
  await screen.press('ArrowLeft', 'ArrowLeft', 'ArrowLeft')
  await shot('5-arrow')
  await screen.press('Control+End')
  await shot('6-work-end')
  const now = await screen.probe()
  await screen.page.mouse.click(now.caretX + 36, now.caretY - 72)
  await shot('7-pressed-right')
  await type(44)
  await shot('8-typed-after-press')
  await screen.compose('へんかん')
  await shot('9-converting')
  await close()
}
server.close()
process.exit(0)
