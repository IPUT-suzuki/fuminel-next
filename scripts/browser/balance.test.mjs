// 台への割り当て（balance.mjs）と、時間の表の作り直し（times.mjs）の確かめ。使い方：node --test scripts/browser/balance.test.mjs
import assert from 'node:assert/strict'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { assignAll, estimate, fallbackOwner, loads, loadTimes, meanTime, shardCount, wallTime } from './balance.mjs'
import { merge, parseLog } from './times.mjs'

const names = Array.from({ length: 50 }, (_, i) => `試験${i}`)
/** どの試験も、ちょうど1つの台が持つか。 */
const exactlyOnce = (list, shards, times) => {
  const owners = assignAll(list, shards, times)
  for (const owner of owners) assert.ok(owner >= 1 && owner <= shards)
  // どの台も同じ順で計算するので、もう1度計算しても同じ
  assert.deepEqual(assignAll(list, shards, times), owners)
  return owners
}

test('表が空でも、全部の試験がどれか1つの台に行き、台に散る', () => {
  const owners = exactlyOnce(names, 4, new Map())
  assert.equal(new Set(owners).size, 4)
})

test('表が古い（一部しか無い・消えた試験が残る）ときも、全部の試験が1度ずつ', () => {
  const old = new Map([['試験3', 80], ['もう無い試験', 500], ['試験10', 40]])
  const owners = exactlyOnce(names, 5, old)
  assert.equal(owners.length, names.length)
})

test('試験が増えても（表に無い試験は平均）、全部の台の持つ数の合計は変わらない', () => {
  const times = new Map(names.map((name) => [name, 2]))
  const more = [...names, ...Array.from({ length: 20 }, (_, i) => `新しい${i}`)]
  const owners = exactlyOnce(more, 3, times)
  const counts = [1, 2, 3].map((shard) => owners.filter((owner) => owner === shard).length)
  assert.equal(counts.reduce((a, b) => a + b), more.length)
})

test('1台だけなら、全部その台', () => {
  assert.deepEqual(new Set(exactlyOnce(names, 1, new Map())), new Set([1]))
})

test('1つずつ動かす環境では、時間の合計が、どの台もほぼ同じになる', () => {
  // 時間の長さがばらばらな試験を、でたらめな順で見る（決まった種）
  let seed = 7
  const rand = () => (seed = (seed * 48271) % 2147483647) / 2147483647
  const list = Array.from({ length: 120 }, (_, i) => `試験${i}`)
  const times = new Map(list.map((name) => [name, Math.round((rand() ** 3 * 60 + 1) * 10) / 10]))
  times.set('試験0', 87)
  const load = loads(list, 8, times, 1)
  assert.ok(Math.max(...load) - Math.min(...load) <= 3, `${load}`)
})

test('台の中で並べて動かすとき、終わりに長い試験があっても、いちばん遅い台は、長い試験1つぶん＋少し', () => {
  // 後ろに長い試験が4つ。前に短い試験がたくさん。台の中では5つずつ並べて動くので、長い試験は同じ台でも並んで動ける
  const list = [...Array.from({ length: 80 }, (_, i) => `短${i}`), '長1', '長2', '長3', '長4']
  const times = new Map(list.map((name) => [name, name.startsWith('長') ? 60 : 3]))
  const load = loads(list, 4, times)
  assert.ok(Math.max(...load) <= 75, `${load}`)
  exactlyOnce(list, 4, times)
})

test('台の中の終わる時間は、動かす順に、空いたプロセスから取った結果', () => {
  assert.equal(wallTime([10, 10, 10, 10], 2), 20)
  assert.equal(wallTime([1, 1, 1, 30], 3), 31)
  assert.equal(wallTime([], 5), 0)
})

test('一覧に無い試験の台は、名前だけで決まり、範囲の中', () => {
  for (const name of names) assert.ok(fallbackOwner(name, 6) >= 1 && fallbackOwner(name, 6) <= 6)
  assert.equal(fallbackOwner('a', 5), fallbackOwner('a', 5))
})

test('表に無い試験は、表の平均とみなす（0 秒の対象外は平均に入れない）', () => {
  assert.equal(meanTime(new Map([['a', 10], ['b', 20], ['c', 0]])), 15)
  assert.ok(meanTime(new Map()) > 0)
})

test('静的に拾った名前（〼）は、表の名前に当てはめて足す', () => {
  const times = new Map([['横書き：a', 3], ['縦書き：a', 4], ['別', 100]])
  assert.equal(estimate('〼書き：a', times), 7)
  assert.equal(estimate('別', times), 100)
  assert.equal(estimate('(.*)', times), meanTime(times))
  assert.equal(estimate('', times), meanTime(times))
})

test('台の数は、合計の時間から決まり、上限を超えない', () => {
  const times = new Map([['a', 100], ['b', 100], ['c', 100]])
  const tests = [{ name: 'a' }, { name: 'b' }, { name: 'c' }]
  assert.equal(shardCount(tests, times, 150, 10), 2)
  assert.equal(shardCount(tests, times, 10, 4), 4)
  assert.equal(shardCount([], times, 150, 10), 1)
})

test('表を読めなければ空、環境の表が無ければ chromium の表', () => {
  const dir = mkdtempSync(join(tmpdir(), 'times-'))
  assert.equal(loadTimes('chromium', join(dir, 'ない.json')).size, 0)
  const file = join(dir, 'times.json')
  writeFileSync(file, JSON.stringify({ chromium: { a: 1 }, safari: { b: 2 } }))
  assert.deepEqual([...loadTimes('safari', file)], [['b', 2]])
  assert.deepEqual([...loadTimes('android', file)], [['a', 1]])
  writeFileSync(file, 'こわれた')
  assert.equal(loadTimes('chromium', file).size, 0)
})

test('CI の記録から表を作る', () => {
  const log = [
    'browser (1)\tRun x\t2026-12-17T19:06:57.4328857Z 成功　横書き：a（8.8秒）',
    'browser (2)\tRun x\t2026-12-17T19:06:58.4328857Z 対象外　指の試験（0.0秒）\r',
    'safari (1)\tRun x\t2026-12-17T19:06:59.4328857Z 失敗　横書き：a（12.5秒）',
    'rust\tRun x\t2026-12-17T19:06:59.4328857Z 成功　これは入れない（1.0秒）',
    'browser (1)\tRun x\t2026-12-17T19:06:59.4328857Z 126秒',
  ].join('\n')
  const table = parseLog(log)
  assert.deepEqual(table, { chromium: { '横書き：a': 8.8, '指の試験': 0 }, safari: { '横書き：a': 12.5 } })
  assert.equal(merge([table, { chromium: { '横書き：a': 9.2, '指の試験': 0 } }]).chromium['横書き：a'], 9)
  assert.equal(merge([table]).chromium['指の試験'], 0)
})
