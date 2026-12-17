// アドレスに ?viewport を付けた画面（#130）を、キーボードが出ている状態で写真に撮る。目で見て確かめるためのもの。
// 使い方：../build.sh && pnpm run photo-viewport <写真を置くフォルダ>
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { eventually, fakeKeyboard, keyboard, launch, Screen, serve } from './browser.mjs'

const [folder] = process.argv.slice(2)
if (!folder) throw new Error('写真を置くフォルダを渡す')
await mkdir(folder, { recursive: true })

const story = `　その手紙が届いたのは、十二月の、風のない朝だった。
　島へ渡る船は週に二度しか来ない。だから郵便が届く日には、灯台守の老人はいつも決まって桟橋まで下りてきて、船長が投げる麻袋を両手で受け止めた。`

const server = await serve()
const PHONE = { viewport: { width: 390, height: 720 }, hasTouch: true, isMobile: true }
const { context, close } = await launch(PHONE)
await context.addInitScript(
  (keyboardInit) => {
    localStorage.setItem('fuminel-size', '18')
    eval(`(${keyboardInit})()`)
  },
  fakeKeyboard.toString(),
)
const screen = await Screen.open(context, server.url, undefined, '&viewport')
await screen.paste(story)
await screen.page.mouse.click(300, 200)
await keyboard(screen, 300)
// 値の表は 0.5 秒ごとに書き直す。キーボードの高さが写るのを待つ
await eventually(
  () => screen.page.evaluate(() => document.getElementById('viewport-debug')?.textContent ?? ''),
  (text) => text.includes('height 420'),
  '値の表にキーボードの高さが写らない',
)
await screen.settle()
await screen.page.screenshot({ path: join(folder, 'viewport.png') })
await close()
server.close()
process.exit(0)
