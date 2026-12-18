import { read } from './fonts.js'
import init, * as app from './web.js'

const find = (id) => document.getElementById(id)
find('reopen').onclick = () => location.reload()
// 最初の絵が出るまで、本文の入力欄の上に残る。ここを押したときに焦点が外れると、開き終えても打てない（#191）
find('loading').onmousedown = (event) => event.preventDefault()

let started = false
let stopped = false
// 描く部品（WebGL2）を失って、描けなくなったことを知らせている間（#357）。Rust は止まっていないので、`stopped` とは分ける
let graphicsLost = false

const query = new URLSearchParams(location.search)
// ?rescue のときは、本文を描く部品を動かさず、保存した文章を取り出す画面だけを出す（#79）
const rescuing = query.has('rescue')
// ?parts のときは、作品も保存も開かず、部品の見本だけを出す（#217）
const parts = query.has('parts') && !rescuing

// 同じ作品が続けて止まったかを見るための記録。使えないブラウザでは、いつも続けて止まったことにする（出しすぎても害が無い）
const STOPPED = 'fuminel-stopped'
const AGAIN = 10 * 60 * 1000
/**
 * 今のアドレスが指す作品の名前。決め方は Rust の側（`app::work_in`）と同じ：英小文字と数字だけの64字まで。
 * 無いか使えない名前なら `null`（本棚）。ページを読み直さずに行き来するので、起動時ではなく、止まった時点で読む
 */
const workName = () => {
  const asked = new URLSearchParams(location.search).get('work')
  return asked !== null && /^[a-z0-9]{1,64}$/.test(asked) ? asked : null
}
/** 今止まったことを記録し、同じ作品が10分以内にも止まっていたかを返す。作品の名前は、止まった時点のアドレスから取る。 */
const stoppedAgain = (work) => {
  try {
    const now = Date.now()
    let before = null
    try {
      before = JSON.parse(localStorage.getItem(STOPPED))
    } catch {
      // 壊れた記録は、無いものとして扱う
    }
    localStorage.setItem(STOPPED, JSON.stringify({ work, at: now }))
    return before?.work === work && Math.abs(now - before.at) <= AGAIN
  } catch {
    return true
  }
}

// Rust の側は、止まると何も描けなくなる。気づいて知らせるのは、こちらで行う。
const watch = (error) => {
  if (stopped || graphicsLost || !(error instanceof WebAssembly.RuntimeError || error instanceof RangeError)) return
  stopped = true
  find('loading')?.remove()
  // 取り出す画面が止まったときと、本棚で止まったときは、記録も、取り出しの案内も出さない。開き直すだけにする
  const work = workName()
  if (!rescuing && work !== null && stoppedAgain(work)) {
    find('stopped-title').textContent = '画面がまた止まりました'
    find('stopped-text').textContent =
      '開き直しても止まるときは、書いた文章を取り出せます。文章は、最後に保存した所まで、この端末に残っています。'
    const take = find('take-out')
    take.hidden = false
    take.onclick = () => {
      location.href = `${location.pathname}${location.search ? `${location.search}&rescue` : '?rescue'}${location.hash}`
    }
  }
  find('stopped').hidden = false
  // 入力欄から離れないと、打った文字が消え続ける
  document.activeElement?.blur()
  find('reopen').focus()
}
// 止まったあとに、描く側が残していた処理が入力欄へ焦点を移すことがある。窓の外へ移ったら戻す
addEventListener('focusin', (event) => {
  if ((stopped || graphicsLost) && !find('stopped').contains(event.target)) find('reopen').focus()
})
addEventListener('error', (event) => watch(event.error))
addEventListener('unhandledrejection', (event) => watch(event.reason))

// 描く部品を作れない・失ったときは、gpui が window に `gpuigraphicslost` を出す（detail の phase は
// `init`：作れなかった、`open`：窓は開いたが1度も描いていない、`draw`：描いたあとに失った）。
// 入力と保存は動き続けるので、保存してから開き直す・文章を取り出す、を出す
const GRAPHICS_CANNOT = [
  '画面を描けません',
  'このブラウザでは、いま画面を描けません。ほかのタブやアプリを閉じてから開き直すと、描けることがあります。書いた文章は、この端末に残っています。',
]
const GRAPHICS_LOST = ['画面を描けなくなりました', '開き直すと、最後に保存した所から続けられます。書いた文章は、この端末に残っています。']
/** 保存の確認を待つ間隔と、待つ上限。上限を過ぎたら、そのまま移る（離れる前の確認が出る） */
const SAVE_EVERY = 50
const SAVE_UNTIL = 3000
addEventListener('gpuigraphicslost', (event) => {
  event.preventDefault()
  if (stopped || graphicsLost) return
  graphicsLost = true
  const phase = event.detail?.phase
  console.error(`画面を描けません（${phase}）：${event.detail?.message ?? ''}`)
  find('loading')?.remove()
  const [title, text] = phase === 'draw' ? GRAPHICS_LOST : GRAPHICS_CANNOT
  find('stopped-title').textContent = title
  find('stopped-text').textContent = text
  // 保存してから移る。描く部品が動いていない `init` は、保存する物が無いので、すぐ移る
  let leaving = false
  const leave = (go) => async () => {
    if (leaving) return
    leaving = true
    if (phase !== 'init') {
      try {
        app.save_now()
        for (const end = Date.now() + SAVE_UNTIL; app.has_unsaved() && Date.now() < end; ) {
          await new Promise((done) => setTimeout(done, SAVE_EVERY))
        }
      } catch (error) {
        console.error(error)
      }
    }
    go()
  }
  find('reopen').onclick = leave(() => location.reload())
  // 取り出す画面は描く部品を使わないので、描けなくても動く
  const take = find('take-out')
  take.hidden = workName() === null || rescuing
  take.onclick = leave(() => {
    location.href = `${location.pathname}${location.search ? `${location.search}&rescue` : '?rescue'}${location.hash}`
  })
  find('stopped').hidden = false
  document.activeElement?.blur()
  find('reopen').focus()
})

addEventListener('beforeunload', (event) => {
  if (started && !stopped && app.has_unsaved()) event.preventDefault()
})

// 読み込めなかったときの案内と、版が入れ替わったときの開き直しは、ここで投げた失敗を受けた boot.js が行う
// 組版と描画の両方で使うので、フォントの核を読み終わってから始める。名前は build.sh が書き込む
// 起動の時間の印（?times で表にする）。数が決まっていて軽いので、いつも付ける
const mark = (name) => performance.mark(`fuminel:${name}`)
mark('main')
const core = 'CORE_FONT'
// 見た目ごとの文言用の書体。build.sh が「見た目の名前: ファイル名」の表を書き込む
const lookFonts = JSON.parse('LOOK_FONTS')
/** 端末に残した見た目。無い、または壊れていれば、はじめの見た目（Rust の側の `Kind::DEFAULT`）と同じ */
const chosenLook = () => {
  try {
    const stored = localStorage.getItem('fuminel-look')
    return stored in lookFonts ? stored : 'margin'
  } catch {
    return 'margin'
  }
}
// ?record のときだけ、画面を作る前から出来事を書き留める。取り出す画面では書き留めない
const record = query.has('record') && !rescuing ? (await import('./record.js')).start() : null
// 裏の処理は、同じ版のものを使う。画面を作る前に読めることを確かめておき、版が入れ替わっていたら、
// 読み込みの失敗として boot.js に開き直させる（#84）。読んだものは、あとの Worker が通信せずに使う
const worker = new URL('./worker.js', import.meta.url).href
// 取り出す画面は、本文を描かないので、本文のフォントを読まない
const lookFont = lookFonts[chosenLook()]
const [font, uiFont] = await Promise.all([
  rescuing ? null : read(core, { found: () => mark('font-found') }).then((bytes) => (mark('font'), bytes)),
  // 選んだ見た目の文言用の書体は、核と並べて読む。読めなくても始める（同梱の書体で出て、届いたら替わる）
  rescuing || !lookFont ? null : read(lookFont).catch(() => null),
  init().then(() => mark('init')),
  ...(parts ? [] : ['./worker.js', './storage-worker.js', './storage-worker_bg.wasm']).map(async (name) => {
    const response = await fetch(new URL(name, import.meta.url))
    if (!response.ok) throw new Error(`${name} を読めません（${response.status}）`)
    await response.arrayBuffer()
  }),
])
if (rescuing) {
  // 画面を作る部品（app.start）は呼ばない。止まった画面が、ここでも止まるのを避けるため
  ;(await import('./rescue.js')).show(app, worker)
} else if (parts) {
  started = true
  app.start_parts(font, uiFont ?? new Uint8Array(), () => find('loading')?.remove())
  window.fuminel = app
} else {
  started = true
  mark('start')
  app.start(font, uiFont ?? new Uint8Array(), worker, () => {
    mark('ready')
    record?.ready(app)
    find('loading')?.remove()
    if (query.has('times')) import('./times.js').then((times) => times.show({ app, core }))
  })
  if (query.has('check')) window.fuminel = app
  if (query.has('viewport')) (await import('./viewport.js')).show(app)
}
