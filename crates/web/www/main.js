import { read } from './fonts.js'
import init, * as app from './web.js'

const find = (id) => document.getElementById(id)
find('reopen').onclick = () => location.reload()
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

// 読み込めなかったときの案内と、版が入れ替わったときの開き直しは、ここで投げた失敗を受けた boot.js が行う
// 組版と描画の両方で使うので、フォントの核を読み終わってから始める。名前は build.sh が書き込む
// 起動の時間の印（?times で表にする）。数が決まっていて軽いので、いつも付ける
const mark = (name) => performance.mark(`fuminel:${name}`)
const core = 'CORE_FONT'
const query = new URLSearchParams(location.search)
// ?record のときだけ、画面を作る前から出来事を書き留める
const record = query.has('record') ? (await import('./record.js')).start() : null
// 裏の処理は、同じ版のものを使う。画面を作る前に読めることを確かめておき、版が入れ替わっていたら、
// 読み込みの失敗として boot.js に開き直させる（#84）。読んだものは、あとの Worker が通信せずに使う
const worker = new URL('./worker.js', import.meta.url).href
const [font] = await Promise.all([
  read(core).then((bytes) => (mark('font'), bytes)),
  init().then(() => mark('init')),
  ...['./worker.js', './storage-worker.js', './storage-worker_bg.wasm'].map(async (name) => {
    const response = await fetch(new URL(name, import.meta.url))
    if (!response.ok) throw new Error(`${name} を読めません（${response.status}）`)
    await response.arrayBuffer()
  }),
])
started = true
mark('start')
app.start(font, worker, () => {
  mark('ready')
  record?.ready(app)
  find('loading')?.remove()
  if (query.has('times')) import('./times.js').then((times) => times.show({ app, core }))
})
if (query.has('check')) window.fuminel = app
if (query.has('viewport')) (await import('./viewport.js')).show(app)
