// 分けたフォントを読む。一度読んだものは端末に残し、次からは通信しない。
// 画面の入口（核）と fonts の crate（部品）の両方から使う。フォントは、プログラムの版に関わらず、ページの `/fonts/` に置く。
// 端末に残したフォントは、このアドレスで探すので、変えると全員が読み直す。
const place = (name) => new URL(`/fonts/${name}`, import.meta.url).href
// ブラウザの普通のキャッシュは、ほかのサイトの分と一緒に、いつ消えるか分からない。原稿と同じ所に残る
// Cache Storage に置く。https でないページなど `caches` の無い所では失敗する
const open = async () => caches.open('fuminel-fonts')

// 中身が、ファイルの名前に入っている SHA-256 と合うか。`fetch` の integrity に任せると、サーバーに無いという
// 答え（404）まで照合で落ち、ほかの失敗と見分けられない。https でないページでは計算できないので、確かめない
const isIntact = async (name, bytes) => {
  if (!globalThis.crypto?.subtle) return true
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))
  return name.includes(Array.from(hash, (byte) => byte.toString(16).padStart(2, '0')).join(''))
}

/** `found` は、端末の控えに見つけたとき（ArrayBuffer にする前）に呼ぶ。通信で読んだときは呼ばない。 */
export const read = async (name, { found: onFound } = {}) => {
  // 端末に残せないときは、毎回読む
  const kept = await open().catch(() => null)
  const found = await kept?.match(place(name)).catch(() => null)
  if (found) onFound?.()
  if (found) return new Uint8Array(await found.arrayBuffer())
  // 途中で止まった通信を、いつまでも待たない
  const response = await fetch(place(name), { signal: AbortSignal.timeout(30_000) })
  // サーバーに無いのは、フォントを作り直した新しい版に入れ替わったとき。やり直しても届かないので、見分けられるようにする
  if (response.status === 404) throw new DOMException(`${name} がありません`, 'NotFoundError')
  if (!response.ok) throw new Error(`${name} を読めません（${response.status}）`)
  const bytes = await response.arrayBuffer()
  // 通信の途中で別のものに替わったら、受け取らずに失敗にする
  if (!(await isIntact(name, bytes))) throw new Error(`${name} の中身が違います`)
  kept?.put(place(name), new Response(bytes)).catch(() => {})
  return new Uint8Array(bytes)
}

/** 時間が過ぎるか、通信が戻るまで待つ。 */
export const rest = (ms) =>
  new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer)
      removeEventListener('online', done)
      resolve()
    }
    const timer = setTimeout(done, ms)
    addEventListener('online', done)
  })

/** `names` に無い、前の版のフォントを端末から消す。 */
export const forgetOthers = async (names) => {
  const current = new Set(names.map(place))
  const kept = await open()
  for (const { url } of await kept.keys()) if (!current.has(url)) await kept.delete(url)
}
