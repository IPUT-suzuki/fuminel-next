import init, * as app from './web.js'

const find = (id) => document.getElementById(id)
const reload = () => location.reload()
find('retry').onclick = reload
find('reopen').onclick = reload

let started = false
let stopped = false

// Rust の側は、止まると何も描けなくなる。気づいて知らせるのは、こちらで行う。
const watch = (error) => {
  if (stopped || !(error instanceof WebAssembly.RuntimeError || error instanceof RangeError)) return
  stopped = true
  find('loading').hidden = true
  find('stopped').hidden = false
  // 入力欄から離れないと、打った文字が消え続ける
  document.activeElement?.blur()
  find('reopen').focus()
}
addEventListener('error', (event) => watch(event.error))
addEventListener('unhandledrejection', (event) => watch(event.reason))

addEventListener('beforeunload', (event) => {
  if (started && !stopped && app.has_unsaved()) event.preventDefault()
})

/** 本文のフォント。組版と描画の両方で使うので、読み終わってから始める。 */
const loadFont = async () => {
  const response = await fetch('./NotoSerifJP-Regular.otf')
  if (!response.ok) throw new Error(`フォントを読めない（${response.status}）`)
  return new Uint8Array(await response.arrayBuffer())
}

try {
  const [font] = await Promise.all([loadFont(), init()])
  started = true
  app.start(font, () => find('loading').remove())
  if (new URLSearchParams(location.search).has('check')) window.fuminel = app
} catch (error) {
  if (!stopped) {
    find('status').textContent = '読み込めませんでした。つながりを確かめて、開き直してください。'
    find('retry').hidden = false
  }
  throw error
}
