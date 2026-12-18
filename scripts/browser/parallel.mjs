// ブラウザの試験を、いくつかのプロセスで同時に進める。CI で使う。
// 使い方：node scripts/browser/parallel.mjs [--shard=<何台目>/<台数>] <同時に動かす数> <check.mjs> [<check.mjs> …]
//
// どのプロセスも試験を上から順に見ていき、まだ誰も始めていないものだけを引き受ける（suite.mjs）。
// 速さを測る試験（`alone`）は、ほかの試験に機械を取られると遅く出るので、ほかが終わってから1件ずつ動かす。
// --shard を渡すと、自分の台に割り当てた試験だけを動かす。割り当ては、試験を上から見た順に、表（times.json）の時間の
// 合計がいちばん小さい台へ渡し、台の中で動かす順に進めたときの終わる時間がそろうよう、入れ替える（balance.mjs、#304）。全部の台を合わせると、どの試験もちょうど1度動く。表が古くても同じ。
import { fork } from 'node:child_process'
import { availableParallelism } from 'node:os'
import { SINGLE, env } from './env/index.mjs'
import { assignAll, fallbackOwner, loadTimes, WORKERS } from './balance.mjs'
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
/** 見た試験。 */
const seen = new Map(files.map((file) => [file, new Set()]))
/** あとで1件ずつ動かす試験。 */
const waiting = new Map(files.map((file) => [file, new Set()]))
const results = []

/**
 * 先に、全部の試験の名前を、試験のファイルから集める（`CHECK_LIST`。試験は動かさない）。それを、台の終わる時間がそろうように台へ
 * 分ける（balance.mjs）。集められなかったら、名前から決めた台に渡す。どちらでも、どの試験もちょうど1つの台が持つ。
 */
const listed = new Map(files.map((file) => [file, []]))
/** 名前を集める途中で落ちたファイル。 */
const listFailed = []
await Promise.all(
  files.map(
    (file) =>
      shards === 1 ? undefined : new Promise((done) => {
        const child = fork(file, { env: { ...process.env, CHECK_LIST: '1' }, stdio: ['ignore', 'ignore', 'inherit', 'ipc'] })
        child.on('message', ({ listed: name }) => name && listed.get(file).push(name))
        // 一覧が欠けると、台ごとに割り当てが食い違い、動かない試験と2度動く試験ができる。黙って進めず、落とす
        child.on('close', (code, signal) => {
          if (code || signal) listFailed.push(`${file}（${signal ?? code}）`)
          done()
        })
      }),
  ),
)
if (listFailed.length) throw new Error(`試験の名前を集められなかった：${listFailed.join('、')}`)
const keys = files.flatMap((file) => listed.get(file).map((name) => `${file}\0${name}`))
const planned = new Map()
const times = loadTimes(env.name)
const timesByKey = new Map(keys.map((key) => [key, times.get(key.split('\0')[1])]).filter(([, time]) => time !== undefined))
assignAll(keys, shards, timesByKey, SINGLE.includes(env.name) ? 1 : WORKERS).forEach((owner, index) => planned.set(keys[index], owner))
const owner = (file, name) => planned.get(`${file}\0${name}`) ?? fallbackOwner(name, shards)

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
      const mine = !alone && !names.has(claim) && owner(file, claim) === shard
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
  // 台に分けたとき、その台に1件も渡らないファイルがあってよい。名前の一覧が空だったか、台に分けていないときだけ、動いていないと見る
  const expected = shards === 1 || !listed.get(file).length || listed.get(file).some((name) => owner(file, name) === shard)
  if (expected && !results.some((result) => result.file === file)) results.push({ file, ok: false, name: file, note: '試験が1件も動いていない' })
}
console.log(`\n${'='.repeat(40)}`)
summarize(results)
report(results, facts, `${shard}/${shards}`)
const took = Math.round((Date.now() - began) / 1000)
console.log(`${took}秒`)
const slowest = results.filter(({ time }) => time).sort((a, b) => b.time - a.time).slice(0, 5)
console.log(`時間のかかった試験\n${slowest.map(({ name, time }) => `　${time}秒　${name}`).join('\n')}`)
// GitHub では、PR の画面に注意として出る
if (process.env.CI && took > 300) console.log(`::warning::ブラウザの試験が${took}秒かかった。scripts/changed.mjs の TARGET_SECONDS を減らすか、上の遅い試験を短くする。表が古ければ scripts/browser/times.mjs で作り直す`)
process.exit(results.every(({ ok }) => ok) ? 0 : 1)
