// ブラウザの試験を、いくつかのプロセスで同時に進める。CI で使う。
// 使い方：node scripts/browser/parallel.mjs <同時に動かす数> <check.mjs> [<check.mjs> …]
//
// どのプロセスも試験を上から順に見ていき、まだ誰も始めていないものだけを引き受ける（suite.mjs）。
import { fork } from 'node:child_process'
import { summarize } from './suite.mjs'

const [count, ...files] = process.argv.slice(2)
const began = Date.now()
const taken = new Set()
const results = []

const run = (file) =>
  new Promise((done) => {
    let running
    const child = fork(file)
    child.on('message', ({ claim, result }) => {
      if (result) {
        results.push({ file, ...result })
        running = undefined
      }
      if (!claim) return
      const key = `${file}：${claim}`
      const yours = !taken.has(key)
      if (yours) {
        taken.add(key)
        running = claim
      }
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
for (const file of files) {
  if (!results.some((result) => result.file === file)) results.push({ file, ok: false, name: file, note: '試験が1件も動いていない' })
}
console.log(`\n${'='.repeat(40)}`)
summarize(results)
console.log(`${Math.round((Date.now() - began) / 1000)}秒`)
process.exit(results.every(({ ok }) => ok) ? 0 : 1)
