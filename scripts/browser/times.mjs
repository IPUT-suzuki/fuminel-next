// CI の記録から、試験ごとの時間の表（times.json）を作り直す（#304）。
// 使い方：gh run view <run の id> --log > run.log && node scripts/browser/times.mjs run.log [さらに記録…]
//   全部の試験が動いた回（定期の回、main への PR、領域が all の PR）を使う。結果は scripts/browser/times.json に上書きする。
//   記録を複数渡すと、試験ごとの時間は平均にする（1回の測りは、CI の機械の速さでぶれるため。2〜3回分を渡すとよい）。
// 記録の行：「<仕事の名前>\t…\t<時刻> 成功　<試験の名前>（<N>秒）」。仕事が `browser (…)` なら chromium、`safari (…)` なら safari。
//   対象外は 0 秒として残す（その環境では動かないので、平均にも数えない）。
import { readFileSync, writeFileSync } from 'node:fs'
import { TIMES_FILE } from './balance.mjs'

const JOBS = { browser: 'chromium', safari: 'safari', android: 'android', iphone: 'iphone', ipad: 'ipad' }
const LINE = /^([a-z]+) \([^)]*\)\t.*?\d{4}-\d\d-\d\dT[\d:.]+Z (成功|失敗|既知の失敗|対象外)　(.+?)（([\d.]+)秒）$/

/** 記録の本文から `{ 環境: { 試験の名前: 秒 } }`。 */
export const parseLog = (text) => {
  const out = {}
  for (const line of text.split('\n')) {
    const [, job, kind, name, seconds] = line.replace(/\r$/, '').match(LINE) ?? []
    const env = JOBS[job]
    if (!env) continue
    ;(out[env] ??= {})[name] = kind === '対象外' ? 0 : Number(seconds)
  }
  return out
}

/** 記録ごとの表を、試験ごとの平均にする。対象外（0 秒）は、動いた回があればその平均、無ければ 0。 */
export const merge = (tables) => {
  const sums = {}
  for (const table of tables) {
    for (const [env, names] of Object.entries(table)) {
      for (const [name, time] of Object.entries(names)) {
        const entry = ((sums[env] ??= {})[name] ??= { total: 0, count: 0 })
        if (time > 0) {
          entry.total += time
          entry.count++
        }
      }
    }
  }
  return Object.fromEntries(
    Object.entries(sums).map(([env, names]) => [
      env,
      Object.fromEntries(Object.entries(names).map(([name, { total, count }]) => [name, count ? Math.round((total / count) * 10) / 10 : 0])),
    ]),
  )
}

/** 名前の順に並べ、差分が読めるようにする。 */
export const format = (all) =>
  `${JSON.stringify(Object.fromEntries(Object.entries(all).sort().map(([env, names]) => [env, Object.fromEntries(Object.entries(names).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))])), null, 1)}\n`

if (process.argv[1] === new URL(import.meta.url).pathname) {
  const files = process.argv.slice(2)
  if (!files.length) {
    console.error('使い方：node scripts/browser/times.mjs <gh run view --log の記録> …')
    process.exit(2)
  }
  const found = merge(files.map((file) => parseLog(readFileSync(file, 'utf8'))))
  // 記録に無い環境は、今の表のまま残す
  let old = {}
  try {
    old = JSON.parse(readFileSync(TIMES_FILE, 'utf8'))
  } catch {}
  const all = { ...old, ...found }
  writeFileSync(TIMES_FILE, format(all))
  for (const [env, names] of Object.entries(all)) console.log(`${env}：${Object.keys(names).length}件、合計 ${Math.round(Object.values(names).reduce((a, b) => a + b, 0))}秒`)
}
