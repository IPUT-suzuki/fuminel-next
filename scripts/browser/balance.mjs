// 画面の試験を台に分けるときの時間の見積もり（#304）。
//
// `times.json` に、環境ごとの「試験の名前 → 秒」を置く。CI の結果から `times.mjs` で作り直す。
// 台への割り当て（parallel.mjs）と、台の数（changed.mjs）が、この表を使う。
// 表が古くても、空でも、全部の試験はちょうど1度どこかの台で動く（時間は割り当ての偏りに効くだけ）。
import { readFileSync } from 'node:fs'

/** 表に無い試験を見積もるときの、表が空のときの秒数。 */
const FALLBACK = 5

export const TIMES_FILE = new URL('./times.json', import.meta.url)

/** 環境の表を読む。環境の表が無ければ chromium の表を使う。読めなければ空。 */
export const loadTimes = (envName = 'chromium', file = TIMES_FILE) => {
  try {
    const all = JSON.parse(readFileSync(file, 'utf8'))
    return new Map(Object.entries(all[envName] ?? all.chromium ?? {}))
  } catch {
    return new Map()
  }
}

/** 表に無い試験を、表の平均（動いたもの）とみなす。 */
export const meanTime = (times) => {
  const found = [...times.values()].filter((time) => time > 0)
  return found.length ? found.reduce((sum, time) => sum + time, 0) / found.length : FALLBACK
}

/**
 * 名前の一覧（`names`）を、時間の長い順に、そこまでの合計がいちばん小さい台へ渡す。返す配列は、`names` と同じ並びで、
 * 台の番号（1 から）が入る。どの台も同じ一覧と同じ表から計算するので、同じ割り当てになり、どの試験もちょうど1つの台が持つ。
 * 同じ時間なら、一覧で先のものを先に、同じ合計なら、番号の小さい台に渡す。
 */
export const assignAll = (names, shards, times) => {
  const mean = meanTime(times)
  const cost = names.map((name) => times.get(name) ?? mean)
  const order = names.map((_, index) => index).sort((a, b) => cost[b] - cost[a] || a - b)
  const load = Array.from({ length: shards }, () => 0)
  const owners = []
  for (const index of order) {
    let best = 0
    for (let i = 1; i < shards; i++) if (load[i] < load[best]) best = i
    load[best] += cost[index]
    owners[index] = best + 1
  }
  return owners
}

/** 各台の見積もりの合計（秒）。 */
export const loads = (names, shards, times) => {
  const mean = meanTime(times)
  const out = Array.from({ length: shards }, () => 0)
  assignAll(names, shards, times).forEach((owner, index) => (out[owner - 1] += times.get(names[index]) ?? mean))
  return out
}

/** 一覧に無かった試験（一覧を作るときと動かすときで名前が違った）の台。名前だけで決まるので、どの台も同じ答えになる。 */
export const fallbackOwner = (name, shards) => {
  let hash = 0
  for (const char of name) hash = (hash * 31 + char.codePointAt(0)) >>> 0
  return (hash % shards) + 1
}

/** 静的に拾った名前（`${…}` は `〼`）の見積もり秒。表の名前に当てはまるものを足し、無ければ平均。 */
export const estimate = (name, times) => {
  const mean = meanTime(times)
  if (!name) return mean
  const pattern = new RegExp(`^${name.split('〼').map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('.*')}$`)
  let sum = 0
  let hit = false
  for (const [key, time] of times) {
    if (pattern.test(key)) {
      sum += time
      hit = true
    }
  }
  return hit ? sum : mean
}

/** 台の数：見積もりの合計を、1台の目安の秒で割る。1 以上、`most` 以下。 */
export const shardCount = (tests, times, target, most) => {
  const total = tests.reduce((sum, { name }) => sum + estimate(name, times), 0)
  return Math.min(most, Math.max(1, Math.ceil(total / target)))
}
