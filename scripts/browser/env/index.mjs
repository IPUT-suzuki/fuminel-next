// 試験の動かし方を、環境ごとに替える層。`CHECK_ENV` で選ぶ（#239、#246）。
//
// 試験の本文は `Screen` と少しの `page` の機能だけを使い、その下の動かし方（変換のまね、指、ブラウザの起動）を
// 環境ごとの実装に任せる。環境が持たない機能を使う試験は、`needs` に書く。持たなければ、黙って飛ばさず
// `対象外：<理由>` の結果にする（suite.mjs）。理由の文は、下の `OUT` に1か所だけ書く。

/** 環境の名前。`chromium` は、パソコンとスマホのまねをする Playwright の Chromium。 */
export const NAMES = ['chromium', 'android', 'safari', 'iphone', 'ipad']

const named = process.env.CHECK_ENV || 'chromium'
if (!NAMES.includes(named)) {
  console.error(`知らない環境：CHECK_ENV=${named}（${NAMES.join('・')} のどれか）`)
  process.exit(2)
}

/** 動かしている環境の名前。 */
export const env = { name: named }

/** 同時に1つの session しか持てない環境。同時に動かす数を1にする（parallel.mjs）。 */
export const SINGLE = ['safari', 'iphone', 'ipad']

const desktopOnly = '対象外：パソコンのブラウザ。スマホは iPhone のシミュレーターで見る'
const noTouch = '対象外：macOS の Safari に指は無い。指の試験は iPhone・iPad のシミュレーターで見る'
const noCdp = '対象外：CDP が使えない環境'
const noCache = '対象外：途中でキャッシュを消す手段が無い。始めて開く場合は、session を作り直して見る'
const noQuota = '対象外：容量の上限を決める手段が無い。容量不足は Chromium で見る（ディスク満杯は #53）'
const noScale = '対象外：拡大率を変える手段が無い'
const noOutside = '対象外：WebDriver は、マウスを窓の外へ動かせない（範囲の外の座標はエラーになる）'
const macCtrlClick = '対象外：Mac では、OS が Ctrl を押しながらのクリックを右クリックにする。Windows のふるまいは Chromium で見る'
const synthetic = '対象外：合成の変換は、ブラウザの変換の仕組みを通らず、編集を渡している途中で変換の途中の字を確定する出来事の並びを、本物と同じにできない（Safari で確定が効かず、変換の途中の字が残る）。Chromium の CDP で見る'
const slowClose = '対象外：WebDriver の窓を閉じる命令は、ページが無くなるまで1秒ほどかかり（診断の記録：渡す処理が先に済む）、「すぐ閉じる」を作れない。渡す途中で相手が閉じる確かめは、書き込みを遅らせた「相手がすぐ閉じる」の試験で見る'
const sharedProcess = '対象外：Safari は、同じ session の窓を同じ処理で動かし、1つの窓の画面の処理を止めると、ほかの窓の命令も止まる（診断の記録：止める処理は動いたが、読む側の命令が止まっている間は返らず、終わってから前のタブが答えた）。「前のタブだけが答えない」を作れない'
const noSpeed = '対象外：CI の機械は一定でない。速さは手元で測る（決まりのとおり）'

/**
 * 環境が持たない機能と、その理由。ここに無い組は、その環境で使える。
 * 試験の `needs` には、左の名前を書く。
 *
 * - `cdp`：Chrome DevTools Protocol を直接使う
 * - `touch`：指の出来事を送る
 * - `phone`：スマホの画面（`viewport`・`hasTouch`・`isMobile`）をまねる。`fakeKeyboard` を使う試験もこれ
 * - `throttle`：端末を遅くする（`SLOW=`）。手元で使う道具
 * - `trace`：処理の時間を測る（CDP の Tracing）
 * - `clearCache`：途中でブラウザのキャッシュを消す
 * - `crash`：タブを落とす
 * - `quota`：容量の上限を決める
 * - `scale`：拡大率を途中で変える
 * - `shiftKeys`：Shift を押しながら特別なキーを送る
 * - `speed`：速さの数字（`fitMs`・`paintMs` など）を取る20万字の試験（`checkSpeed`）。CI では上限で判定せず、`pnpm run bench` が判定する（#288）
 * - `outside`：マウスを窓の外へ動かす
 * - `plainCtrlClick`：Ctrl を押しながらのクリックが、OS の右クリックにならない（Windows・Linux のまね）
 * - `realIme`：ブラウザの変換の仕組みそのもの（合成の出来事では並びを同じにできない確定）
 * - `fastClose`：窓を閉じる命令が、ページを（ほぼ）すぐに無くす
 * - `isolatedTab`：1つのタブの画面の処理を止めても、ほかのタブが動く
 */
export const OUT = {
  cdp: { safari: noCdp, iphone: noCdp, ipad: noCdp },
  touch: { safari: noTouch },
  phone: { safari: desktopOnly },
  throttle: {
    android: '対象外：手元で使う道具。エミュレーターはそれ自体が遅い',
    safari: '対象外：手で遅くする手段が無い',
    iphone: '対象外：手で遅くする手段が無い',
    ipad: '対象外：手で遅くする手段が無い',
  },
  trace: {
    safari: '対象外：CDP の Tracing が要る',
    iphone: '対象外：CDP の Tracing が要る',
    ipad: '対象外：CDP の Tracing が要る',
  },
  clearCache: { safari: noCache, iphone: noCache, ipad: noCache },
  crash: {
    safari: '対象外：WebContent を止めて落とす手段は、まだ試験の道具に無い',
    iphone: '対象外：シミュレーターの中のプロセスを狙って止める手段を試していない',
    ipad: '対象外：シミュレーターの中のプロセスを狙って止める手段を試していない',
  },
  quota: { safari: noQuota, iphone: noQuota, ipad: noQuota },
  scale: {
    android: '対象外：起動の引数を渡せない',
    safari: noScale,
    iphone: '対象外：高い拡大率の描画は、拡大率3で動く iPhone で見る',
    ipad: '対象外：高い拡大率の描画は、拡大率3で動く iPhone で見る',
  },
  shiftKeys: { safari: '対象外：safaridriver が Shift と矢印を正しい key で送らない（key が \\^_ になる）' },
  speed: { android: noSpeed, safari: noSpeed, iphone: noSpeed, ipad: noSpeed },
  outside: { safari: noOutside, iphone: noOutside, ipad: noOutside },
  plainCtrlClick: { safari: macCtrlClick, iphone: macCtrlClick, ipad: macCtrlClick },
  realIme: { safari: synthetic, iphone: synthetic, ipad: synthetic },
  fastClose: { safari: slowClose, iphone: slowClose, ipad: slowClose },
  isolatedTab: { safari: sharedProcess },
}

/** 環境 `name` が、機能 `need` を持つか。 */
export const can = (need, name = env.name) => {
  if (!(need in OUT)) throw new Error(`知らない機能：${need}（${Object.keys(OUT).join('・')} のどれか）`)
  return !OUT[need][name]
}

/** 環境 `name` が持たない機能のうち、`needs` にあるものの理由。すべて持っていれば空。 */
export const missing = (needs = [], name = env.name) => [...new Set(needs.filter((need) => !can(need, name)).map((need) => OUT[need][name]))]

/**
 * 環境ごとの実装を取る。Playwright は試験の側の node_modules にあるので、`playwright` を渡してもらう。
 * `scripts` は、開く前の台本の置き場（`register(本文)` が番号を返し、`get(番号)` が本文を返す）。WebDriver の環境が使う。
 */
export const backend = async (playwright, name = env.name, scripts = { register: () => { throw new Error('台本を差し込めない') }, get: () => undefined }) => {
  if (name === 'chromium') return (await import('./chromium.mjs')).chromium(playwright)
  if (name === 'safari') return (await import('./safari.mjs')).safari({ scripts })
  throw new Error(`環境 ${name} の実装はまだ無い（android は #247、iphone・ipad は #249）`)
}
