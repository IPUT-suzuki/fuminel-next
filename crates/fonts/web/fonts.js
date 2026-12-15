// 分けたフォントを読む。一度読んだものは端末に残し、次からは通信しない。
// 画面の入口（核）と fonts の crate（部品）の両方から使う。このファイルの隣の fonts/ に、フォントを置く。
const place = (name) => new URL(`fonts/${name}`, import.meta.url).href
// ブラウザの普通のキャッシュは、ほかのサイトの分と一緒に、いつ消えるか分からない。原稿と同じ所に残る
// Cache Storage に置く。https でないページなど `caches` の無い所では失敗する
const open = async () => caches.open('fuminel-fonts')

// ファイルの名前に入っている SHA-256。通信の途中で別のものに替わったら、受け取らずに失敗にする
const integrity = (name) => {
  const hash = name.match(/[0-9a-f]{64}/)[0]
  const bytes = hash.match(/../g).map((byte) => parseInt(byte, 16))
  return `sha256-${btoa(String.fromCharCode(...bytes))}`
}

export const read = async (name) => {
  // 端末に残せないときは、毎回読む
  const kept = await open().catch(() => null)
  const found = await kept?.match(place(name)).catch(() => null)
  if (found) return new Uint8Array(await found.arrayBuffer())
  const response = await fetch(place(name), {
    integrity: integrity(name),
    // 途中で止まった通信を、いつまでも待たない
    signal: AbortSignal.timeout(30_000),
  })
  if (!response.ok) throw new Error(`${name} を読めません（${response.status}）`)
  const bytes = await response.arrayBuffer()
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
