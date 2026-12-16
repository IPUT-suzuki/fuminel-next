import { read } from './fonts.js'
import init, * as app from './web.js'

const find = (id) => document.getElementById(id)
const reload = () => location.reload()
find('retry').onclick = reload
find('reopen').onclick = reload
// 最初の絵が出るまで、本文の入力欄の上に残る。ここを押したときに焦点が外れると、開き終えても打てない（#191）
find('loading').onmousedown = (event) => event.preventDefault()

let started = false
let stopped = false

// Rust の側は、止まると何も描けなくなる。気づいて知らせるのは、こちらで行う。
const watch = (error) => {
  if (stopped || !(error instanceof WebAssembly.RuntimeError || error instanceof RangeError)) return
  stopped = true
  find('loading')?.remove()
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

try {
  // 組版と描画の両方で使うので、フォントの核を読み終わってから始める。名前は build.sh が書き込む
  // 起動の時間の印（?times で表にする）。数が決まっていて軽いので、いつも付ける
  const mark = (name) => performance.mark(`fuminel:${name}`)
  const core = 'CORE_FONT'
  const query = new URLSearchParams(location.search)
  // ?record のときだけ、画面を作る前から出来事を書き留める
  const record = query.has('record') ? (await import('./record.js')).start() : null
  const [font] = await Promise.all([read(core).then((bytes) => (mark('font'), bytes)), init().then(() => mark('init'))])
  started = true
  mark('start')
  app.start(font, () => {
    mark('ready')
    record?.ready(app)
    find('loading')?.remove()
    if (query.has('times')) import('./times.js').then((times) => times.show({ app, core }))
  })
  if (query.has('check')) window.fuminel = app
  if (query.has('viewport')) (await import('./viewport.js')).show(app)
} catch (error) {
  if (!stopped) {
    find('status').textContent = '読み込めませんでした。つながりを確かめて、開き直してください。'
    find('retry').hidden = false
  }
  throw error
}
