// アドレスに ?times を付けたときだけ、書けるようになったあとに、起動の時間の表を出す。iPhone で、開いてから書けるまでの内訳を見るためのもの。
// 時刻はすべて、ページを開き始めてからのミリ秒（performance.now()）。本文と題名は出さず、どこにも送らない。押すと消える。

const mark = (name) => performance.getEntriesByName(`fuminel:${name}`, 'mark').at(-1)?.startTime
const number = (value) => (Number.isFinite(value) ? Math.round(value) : null)

// 2つは並んで進むので、終わった順に並べ替えて、前の行との差が負にならないようにする
const rows = (core) => {
  const [page] = performance.getEntriesByType('navigation')
  const wasm = performance.getEntriesByType('resource').find((entry) => new URL(entry.name).pathname.endsWith('/web_bg.wasm'))
  const boot = performance.getEntriesByType('resource').find((entry) => new URL(entry.name).pathname === '/boot.js')
  return [
    ['ページの受け取りが始まった', page?.responseStart],
    ['ページの受け取りが終わった', page?.responseEnd],
    ['入口（boot.js）を受け取った', boot?.responseEnd],
    ['入口が動き始めた', mark('boot')],
    ['画面のプログラムが動き始めた', mark('main')],
    ['プログラムの受け取りが終わった', wasm?.responseEnd],
    ['プログラムの準備が終わった', mark('init')],
    ['フォントを控えに見つけた', mark('font-found')],
    ['フォントを読み終えた', mark('font')],
    ['画面を作り始めた', mark('start')],
    ['画面の準備が終わった', mark('screen')],
    ['作品を開けた', mark('opened')],
    ['書けるようになった', mark('ready')],
  ]
    .map(([label, time]) => ({ label, time: number(time) }))
    .sort((a, b) => (a.time ?? Infinity) - (b.time ?? Infinity))
}

// 端末の控えから来たものは、通信の量が 0 になる。フォントは Cache Storage から読むと、通信の記録そのものが無い
const source = (entry) => (!entry || entry.transferSize === 0 ? '端末の控え' : '通信')

const browser = () => {
  const agent = navigator.userAgent
  const found = [
    [/EdgA?\/([\d.]+)/, 'Edge'],
    [/CriOS\/([\d.]+)/, 'Chrome'],
    [/FxiOS\/([\d.]+)/, 'Firefox'],
    [/Firefox\/([\d.]+)/, 'Firefox'],
    [/Chrome\/([\d.]+)/, 'Chrome'],
    [/Version\/([\d.]+).*Safari/, 'Safari'],
  ].find(([pattern]) => pattern.test(agent))
  return found ? `${found[1]} ${agent.match(found[0])[1]}` : '不明'
}

export const show = ({ app, core }) => {
  const list = rows(core)
  const font = performance.getEntriesByType('resource').find((entry) => entry.name.endsWith(`/fonts/${core}`))
  const wasm = performance.getEntriesByType('resource').find((entry) => entry.name.endsWith('/web_bg.wasm'))
  let before = 0
  const body = list.map(({ label, time }) => {
    const gap = time === null ? '-' : `+${time - before}`
    if (time !== null) before = time
    return `<tr><td>${label}</td><td>${time ?? '-'}</td><td>${gap}</td></tr>`
  })
  const panel = document.createElement('div')
  panel.id = 'times'
  panel.setAttribute('role', 'status')
  panel.innerHTML = `
    <table>
      <thead><tr><th>できごと</th><th>時刻</th><th>差</th></tr></thead>
      <tbody>${body.join('')}</tbody>
    </table>
    <p>単位はミリ秒。「差」は前の行から。プログラムとフォントは並んで読むので、終わった順に並べている。</p>
    <p>${mark('read-only') === undefined ? '書く権利：取れた' : '書く権利：取れなかった（読むだけで開いた）'}</p>
    <p>ブラウザ：${browser()}<br>画面：${innerWidth}×${innerHeight}<br>プログラム：${source(wasm)}<br>フォント：${source(font)}<br>本文：${app.text_length()}字</p>
    <p>もう一度測るときは、ブラウザを終わらせてから開いてください。</p>
    <p>押すと消えます。</p>`
  const style = {
    position: 'fixed',
    inset: '8px',
    margin: 'auto',
    width: 'fit-content',
    height: 'fit-content',
    maxWidth: 'calc(100% - 16px)',
    maxHeight: 'calc(100% - 16px)',
    overflow: 'auto',
    boxSizing: 'border-box',
    padding: '8px 10px',
    zIndex: '3',
    font: '13px/1.45 ui-monospace, monospace',
    color: '#fff',
    background: 'rgb(0 0 0 / 88%)',
    borderRadius: '8px',
  }
  for (const [name, value] of Object.entries(style)) panel.style[name] = value
  for (const part of panel.querySelectorAll('p')) part.style.cssText = 'margin: 6px 0 0; font-size: 12px'
  for (const cell of panel.querySelectorAll('td, th')) cell.style.cssText = 'padding: 1px 6px 1px 0; text-align: left; font-weight: normal'
  panel.addEventListener('click', () => panel.remove())
  document.body.append(panel)
}
