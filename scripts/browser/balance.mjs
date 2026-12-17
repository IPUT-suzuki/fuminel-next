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

/** 計画のとき、1台の中で同時に動くものの数（CI の Linux。試験を動かす数 nproc+1 に近い固定の値）。台によらず同じにする。 */
export const WORKERS = 5

/**
 * 1台の中で、試験を一覧の順に、空いたプロセスから取っていくと、全部が終わるまで何秒かかるか。
 * 長い試験が最後に回ると、そのぶん、ほかのプロセスが遊ぶ。その遊びも数える。
 */
export const wallTime = (costs, workers = WORKERS) => {
  const free = Array.from({ length: Math.min(workers, Math.max(1, costs.length)) }, () => 0)
  for (const cost of costs) {
    let at = 0
    for (let i = 1; i < free.length; i++) if (free[i] < free[at]) at = i
    free[at] += cost
  }
  return Math.max(...free)
}

/**
 * 名前の一覧（`names`。試験を動かす順）を、台に分ける。返す配列は、`names` と同じ並びで、台の番号（1 から）が入る。
 * まず、時間の長い順に、いちばん空いている台へ渡し（合計をそろえる）、そのあと、いちばん遅い台の試験を動かしたり
 * ほかの台の試験と入れ替えたりして、`wallTime`（動かす順に進めたときの終わる時間）の差を縮める。
 * どの台も同じ一覧・同じ表・同じ手順で計算するので、同じ割り当てになり、どの試験もちょうど1つの台が持つ。
 * 同じ時間なら一覧で先のものを先に、同じ値なら番号の小さい台を選ぶ。
 */
export const assignAll = (names, shards, times, workers = WORKERS) => {
  const mean = meanTime(times)
  const cost = names.map((name) => times.get(name) ?? mean)
  const order = names.map((_, index) => index).sort((a, b) => cost[b] - cost[a] || a - b)
  const load = Array.from({ length: shards }, () => 0)
  const owner = []
  for (const index of order) {
    let best = 0
    for (let i = 1; i < shards; i++) if (load[i] < load[best]) best = i
    load[best] += cost[index]
    owner[index] = best
  }
  if (shards > 1) improve(owner, cost, shards, workers)
  return owner.map((shard) => shard + 1)
}

/**
 * `owner` を、台ごとの終わる時間の2乗の合計が小さくなる向きに、少しずつ直す。遅い台から順に、その台の試験を
 * ほかの台へ動かす・ほかの台の試験と入れ替える手のうち、いちばん減る1手を選ぶ。2台ぶんだけ計算し直す。回数に上限がある。
 */
const improve = (owner, cost, shards, workers) => {
  /** 台ごとの試験（動かす順の番号）。 */
  const members = Array.from({ length: shards }, () => [])
  owner.forEach((shard, index) => members[shard].push(index))
  const wall = members.map((list) => wallTime(list.map((index) => cost[index]), workers))
  const wallOf = (list) => wallTime(list.map((index) => cost[index]), workers)
  for (let round = 0; round < 400; round++) {
    let found
    for (const from of wall.map((_, shard) => shard).sort((a, b) => wall[b] - wall[a] || a - b)) {
      let best = 1e-9
      for (const index of members[from]) {
        const rest = members[from].filter((other) => other !== index)
        for (let to = 0; to < shards; to++) {
          if (to === from) continue
          // 動かす
          const moved = [...members[to], index].sort((a, b) => a - b)
          let gain = wall[from] ** 2 + wall[to] ** 2 - wallOf(rest) ** 2 - wallOf(moved) ** 2
          if (gain > best) (best = gain), (found = { from, to, index, swap: -1 })
          // to の台の試験 swap と入れ替える
          for (const swap of members[to]) {
            const left = [...rest, swap].sort((a, b) => a - b)
            const right = [...members[to].filter((other) => other !== swap), index].sort((a, b) => a - b)
            gain = wall[from] ** 2 + wall[to] ** 2 - wallOf(left) ** 2 - wallOf(right) ** 2
            if (gain > best) (best = gain), (found = { from, to, index, swap })
          }
        }
      }
      if (found) break
    }
    if (!found) break
    const { from, to, index, swap } = found
    members[from] = members[from].filter((other) => other !== index)
    members[to] = members[to].filter((other) => other !== swap)
    members[from].push(...(swap >= 0 ? [swap] : []))
    members[to].push(index)
    members[from].sort((a, b) => a - b)
    members[to].sort((a, b) => a - b)
    wall[from] = wallOf(members[from])
    wall[to] = wallOf(members[to])
    owner[index] = to
    if (swap >= 0) owner[swap] = from
  }
}

/** 各台の見積もり（秒。`wallTime`）。 */
export const loads = (names, shards, times, workers = WORKERS) => {
  const mean = meanTime(times)
  const owners = assignAll(names, shards, times, workers)
  return Array.from({ length: shards }, (_, shard) =>
    wallTime(names.flatMap((name, index) => (owners[index] === shard + 1 ? [times.get(name) ?? mean] : [])), workers),
  )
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
