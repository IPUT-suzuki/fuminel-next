// 試作（#239）：Safari で Control+x の切り取りが効かなかった理由を調べる。結果を出すだけで、落とさない。
// 使い方：CHECK_ENV=safari node crates/web/check/env/diag-safari.mjs
import { borrow, Screen, serve } from '../browser.mjs'

const server = await serve()
const { context, close } = await borrow()
const screen = await Screen.open(context, server.url)
const show = async (step) => {
  const now = await screen.probe()
  const text = await screen.text()
  console.log(JSON.stringify({ step, text, head: now.head, start: now.start, end: now.end, toast: now.toast, errors: screen.errors }))
}
for (const keys of [['Control+x'], ['Meta+x'], ['Meta+c', 'End', 'Meta+v']]) {
  await screen.page.evaluate(() => {
    const data = new DataTransfer()
    data.setData('text/plain', 'あいうえお')
    document.querySelector('textarea').dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))
  })
  await screen.press('Control+Home', 'Shift+ArrowDown', 'Shift+ArrowDown')
  await show(`${keys.join(' ')} の前`)
  await screen.press(...keys)
  await new Promise((done) => setTimeout(done, 1500))
  await show(`${keys.join(' ')} の後`)
  await screen.press('Control+a', 'Backspace')
}
await close()
server.close()
process.exit(0)
