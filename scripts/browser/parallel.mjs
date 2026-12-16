// ブラウザの試験を、いくつかのプロセスで同時に進める。CI で使う。
// 使い方：node scripts/browser/parallel.mjs [--shard=<何台目>/<台数>] <同時に動かす数> <check.mjs> [<check.mjs> …]
//
// どのプロセスも試験を上から順に見ていき、まだ誰も始めていないものだけを引き受ける（suite.mjs）。
// 速さの上限だけで落ちた試験は、終わりに1件ずつ、もう一度測る。それでも超えたら失敗にする。
// --shard を渡すと、上から数えて自分の番の試験だけを動かす。全部の台を合わせると、どの試験もちょうど1度動く。
import { fork } from 'node:child_process'
import { summarize } from './suite.mjs'

const args = process.argv.slice(2)
const [, shard, shards] = (args[0]?.startsWith('--shard=') ? args.shift() : '--shard=1/1').match(/^--shard=(\d+)\/(\d+)$/).map(Number)
const [count, ...files] = args
const began = Date.now()
/** 見た試験と、それが全体の何番目か。どのプロセスも上から順に見るので、番号はどの台でも同じになる。 */
const seen = new Map(files.map((file) => [file, new Set()]))
const results = []

/** `only` を渡すと、その名前の試験だけを動かす。 */
const run = (file, only) =>
  new Promise((done) => {
    let running
    const child = fork(file)
    child.on('message', ({ claim, result }) => {
      if (result) {
        results.push({ file, ...result })
        running = undefined
      }
      if (!claim) return
      if (only) {
        if (claim === only) running = claim
        child.send({ yours: claim === only })
        return
      }
      const names = seen.get(file)
      const mine = names.size % shards === shard - 1
      const yours = !names.has(claim) && mine
      names.add(claim)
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
  Array.from({ length: Number(count) }, async () => {
    for (const file of files) await run(file)
  }),
)
for (const first of results.filter(({ slow }) => slow)) {
  console.log(`\n速さの上限を超えたので、1件だけでもう一度測る　${first.name}`)
  const before = results.length
  await run(first.file, first.name)
  // 測り直した結果があるときだけ、はじめの失敗と入れ替える
  if (results.length > before) results.splice(results.indexOf(first), 1)
}
for (const file of files) {
  if (!results.some((result) => result.file === file)) results.push({ file, ok: false, name: file, note: '試験が1件も動いていない' })
}
console.log(`\n${'='.repeat(40)}`)
summarize(results)
const took = Math.round((Date.now() - began) / 1000)
console.log(`${took}秒`)
const slowest = results.filter(({ time }) => time).sort((a, b) => b.time - a.time).slice(0, 5)
console.log(`時間のかかった試験\n${slowest.map(({ name, time }) => `　${time}秒　${name}`).join('\n')}`)
// GitHub では、PR の画面に注意として出る
if (process.env.CI && took > 300) console.log(`::warning::ブラウザの試験が${took}秒かかった。scripts/changed.mjs の PER_SHARD を減らすか、上の遅い試験を短くする`)
process.exit(results.every(({ ok }) => ok) ? 0 : 1)
