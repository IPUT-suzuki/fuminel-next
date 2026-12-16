// ブラウザの試験を1件ずつ動かし、結果を集める。crates/web/check と crates/platform-web/check が使う。

/** CI の機械は遅く、ほかの仕事で待たされることもある。速さや待ち時間の上限に掛ける。 */
export const slack = process.env.CI ? 5 : 1

/** 速さの上限を超えた。parallel.mjs は、ほかの試験が終わってから、1件だけでもう一度測る。 */
class TooSlow extends Error {}

/** 速さが上限に収まっていることを確かめる。混んだ機械で待たされただけの失敗を、ほかの失敗と分ける。 */
export const fast = (ok, text) => {
  if (!ok) throw new TooSlow(text)
}

/** これより長くかかる試験は、終わらないものとして失敗にする。 */
const LIMIT = 180_000

/** 失敗した試験と理由を最後にまとめて出し、ログの終わりを見れば分かるようにする。 */
export const summarize = (results) => {
  const failed = results.filter(({ ok }) => !ok)
  for (const { file, name, note } of failed) console.log(`失敗　${name}${file ? `（${file}）` : ''}\n　　${note}\n`)
  console.log(`${results.length}件のうち、失敗 ${failed.length}件`)
}

const results = []

/** parallel.mjs から動いているとき、この試験を引き受けてよいか。 */
const claim = (name) => {
  if (!process.send) return true
  return new Promise((done) => {
    process.once('message', ({ yours }) => done(yours))
    process.send({ claim: name })
  })
}

const within = (running, time) => {
  let timer
  const late = new Promise((_, fail) => {
    timer = setTimeout(() => fail(new Error(`${time / 1000}秒たっても終わらない`)), time)
  })
  return Promise.race([running, late]).finally(() => clearTimeout(timer))
}

/** 試験を1件動かす。引数に渡した文字を名前に含まないものは飛ばす。`run` が返した文は、結果に添える。 */
export const check = async (name, run) => {
  if (process.argv[2] && !name.includes(process.argv[2])) return
  if (!(await claim(name))) return
  const began = Date.now()
  const result = { name, ok: true }
  try {
    result.note = await within(run(), LIMIT)
  } catch (error) {
    result.ok = false
    result.slow = error instanceof TooSlow
    result.note = (error.stack ?? String(error)).split('\n').slice(0, 14).join('\n')
  }
  const time = ((Date.now() - began) / 1000).toFixed(1)
  result.time = Number(time)
  results.push(result)
  console.log(`${result.ok ? '成功' : '失敗'}　${name}（${time}秒）${result.note ? `\n　　${result.note}` : ''}`)
  process.send?.({ result })
}

/** すべての試験のあとに呼ぶ。終わらない試験が残っていても、ここで終える。 */
export const finish = () => {
  const code = results.every(({ ok }) => ok) ? 0 : 1
  if (!process.send) {
    summarize(results)
    process.exit(code)
  }
  // 送った結果が届いてから終わる
  process.send({}, () => process.exit(code))
}
