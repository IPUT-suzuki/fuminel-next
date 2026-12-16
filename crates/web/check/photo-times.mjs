// アドレスに ?times を付けた画面（#128）を、幅390px で写真に撮り、表の中身を出す。目で見て確かめるためのもの。
// 使い方：../build.sh && pnpm run photo-times <写真を置くフォルダ>
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { launch, Screen, serve } from './browser.mjs'

const [folder] = process.argv.slice(2)
if (!folder) throw new Error('写真を置くフォルダを渡す')
await mkdir(folder, { recursive: true })

const server = await serve()
const PHONE = { viewport: { width: 390, height: 720 }, hasTouch: true, isMobile: true }
const { context, close } = await launch(PHONE)
const screen = await Screen.open(context, server.url, undefined, '&times')
await screen.page.waitForSelector('#times')
await screen.page.screenshot({ path: join(folder, 'times.png') })
console.log(await screen.page.evaluate(() => document.getElementById('times').innerText))
await close()
server.close()
process.exit(0)
