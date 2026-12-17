// ブラウザの試験を、いくつかのプロセスで同時に進める。CI で使う。
// 使い方：node scripts/browser/parallel.mjs [--shard=<何台目>/<台数>] <同時に動かす数> <check.mjs> [<check.mjs> …]
//
// どのプロセスも試験を上から順に見ていき、まだ誰も始めていないものだけを引き受ける（suite.mjs）。
// 速さを測る試験（`alone`）は、ほかの試験に機械を取られると遅く出るので、ほかが終わってから1件ずつ動かす。
// --shard を渡すと、上から数えて自分の番の試験だけを動かす。全部の台を合わせると、どの試験もちょうど1度動く。
import { fork } from 'node:child_process'
import { availableParallelism } from 'node:os'
import { SINGLE, env } from './env/index.mjs'
import { report, summarize } from './suite.mjs'

const args = process.argv.slice(2)
const [, shard, shards] = (args[0]?.startsWith('--shard=') ? args.shift() : '--shard=1/1').match(/^--shard=(\d+)\/(\d+)$/).map(Number)
const [wanted, ...files] = args
// Safari とシミュレーターは、1台で同時に1つの session しか持てない
// 手元（CI が無い）では、VM を詰まらせないよう、コア数の半分までに抑える
const limit = process.env.CI ? Infinity : Math.max(1, Math.floor(availableParallelism() / 2))
const count = SINGLE.includes(env.name) ? 1 : Math.min(Number(wanted), limit)
const facts = {}
const began = Date.now()
/** 見た試験と、それが全体の何番目か。どのプロセスも上から順に見るので、番号はどの台でも同じになる。 */
const seen = new Map(files.map((file) => [file, new Set()]))
/** あとで1件ずつ動かす試験。 */
const waiting = new Map(files.map((file) => [file, new Set()]))
const results = []

/** `alone` なら、あとに回した試験だけを引き受ける。 */
const run = (file, alone = false) =>
  new Promise((done) => {
    let running
    const child = fork(file)
    child.on('message', ({ claim, alone: speed, result, facts: found }) => {
      if (found) Object.assign(facts, found)
      if (result) {
        results.push({ file, ...result })
        running = undefined
      }
      if (!claim) return
      const names = seen.get(file)
      const mine = !alone && !names.has(claim) && names.size % shards === shard - 1
      names.add(claim)
      if (mine && speed) waiting.get(file).add(claim)
      const yours = alone ? waiting.get(file).delete(claim) : mine && !speed
      if (yours) running = claim
      child.send({ yours })
    })
    child.on('close', (code, signal) => {
      // 1 は、失敗した試験があるという知らせ。それは結果として、もう受け取っている
      const told = code === 1 && results.some((result) => result.file === file && !result.ok)
      if (running || signal || (code && !told)) {
        results.push({ file, ok: false, name: running ?? '試験の外', note: `途中で止まった（${signal ?? code}）` })
      }
      done()
    })
  })

await Promise.all(
  Array.from({ length: count }, async () => {
    for (const file of files) await run(file)
  }),
)
for (const file of files) {
  const left = waiting.get(file)
  // 途中で止まったら、残りを新しいプロセスで続ける。1件も進まなければ、そこでやめる
  for (let before = Infinity; left.size && left.size < before; ) {
    before = left.size
    await run(file, true)
  }
  for (const name of left) results.push({ file, ok: false, name, note: '動かせなかった' })
}
for (const file of files) {
  if (!results.some((result) => result.file === file)) results.push({ file, ok: false, name: file, note: '試験が1件も動いていない' })
}
console.log(`\n${'='.repeat(40)}`)
summarize(results)
report(results, facts, `${shard}/${shards}`)
const took = Math.round((Date.now() - began) / 1000)
console.log(`${took}秒`)
const slowest = results.filter(({ time }) => time).sort((a, b) => b.time - a.time).slice(0, 5)
console.log(`時間のかかった試験\n${slowest.map(({ name, time }) => `　${time}秒　${name}`).join('\n')}`)
// GitHub では、PR の画面に注意として出る
if (process.env.CI && took > 300) console.log(`::warning::ブラウザの試験が${took}秒かかった。scripts/changed.mjs の PER_SHARD を減らすか、上の遅い試験を短くする`)
process.exit(results.every(({ ok }) => ok) ? 0 : 1)
