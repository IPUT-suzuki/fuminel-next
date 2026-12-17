// 試作（#239）：Safari で Shift と矢印で選べなかった理由を調べる。ページが受けたキーの出来事と、選んだ範囲を出すだけで、落とさない。
// 使い方：CHECK_ENV=safari node crates/web/check/env/diag-safari.mjs
import { borrow, Screen, serve } from '../browser.mjs'

const server = await serve()
const { context, close } = await borrow()
const screen = await Screen.open(context, server.url)
const { session } = await import('./webdriver.mjs').then((m) => ({ session: m.current() }))
await screen.page.evaluate(() => {
  window.seen = []
  for (const type of ['keydown', 'keyup']) {
    document.addEventListener(type, (e) => window.seen.push(`${type}:${e.key}${e.shiftKey ? '+shift' : ''}${e.metaKey ? '+meta' : ''}${e.ctrlKey ? '+ctrl' : ''}`), true)
  }
  const data = new DataTransfer()
  data.setData('text/plain', 'あいうえお')
  document.querySelector('textarea').dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))
})
const show = async (step) => {
  const now = await screen.probe()
  const seen = await screen.page.evaluate(() => window.seen.splice(0))
  console.log(JSON.stringify({ step, head: now.head, start: now.start, end: now.end, seen }))
}
await screen.press('Control+Home')
await show('Control+Home')
await screen.press('Shift+ArrowDown')
await show('actions：Shift+ArrowDown')
await screen.press('Control+Home')
await screen.page.keyboard.down('Shift')
await screen.page.keyboard.press('ArrowDown')
await screen.page.keyboard.up('Shift')
await show('actions：Shift を押したまま、別の操作で ArrowDown')
await screen.press('Control+Home')
const field = await session.$('textarea')
await field.addValue('')
await show('sendKeys：Shift+ArrowDown')
await screen.press('Control+Home')
await screen.press('Shift+End')
await show('actions：Shift+End')
await close()
server.close()
process.exit(0)
