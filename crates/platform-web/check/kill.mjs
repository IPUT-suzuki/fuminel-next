// でたらめな時点で Chromium を強制終了し、開き直せること、保存済みと知らせた文が残っていることを確かめる。
// 使い方：./build.sh && pnpm install && pnpm run kill [回数]
//
// 書き込みもわざと失敗させ、ファイルの作り直しを混ぜる。落とした相手を待ち続けることがあるので、
// Playwright はブラウザの場所を知るためだけに使う。打つのはページ（www/kill.html）が自分で行う。
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { chromium } from 'playwright'
import { profile, serve } from './browser.mjs'

const times = Number(process.argv[2] ?? 120)
const place = await profile()
const sleep = (ms) => new Promise((done) => setTimeout(done, ms))

let round = 0
/** 保存済みと知らされた、最後の数。 */
let least = 0
let tell = () => {}
const server = await serve((query) => {
  if (Number(query.get('round')) !== round) return
  const [kind, value] = [query.get('kind'), query.get('value')]
  if (kind === 'saved') least = Math.max(least, Number(value))
  else tell(kind, value)
})

let child
const start = () => {
  round++
  const args = [
    '--headless=new',
    '--no-sandbox', // Playwright の既定と同じ。開くのは手元のページだけ
    '--no-first-run',
    `--user-data-dir=${place.path}`,
    `http://127.0.0.1:${server.address().port}/kill.html?round=${round}`,
  ]
  // まとめて落とせるよう、別のプロセスの組にする
  child = spawn(chromium.executablePath(), args, { detached: true, stdio: 'ignore' })
}

/** 開けたら残っていた数を返す。`null` は、待っている間に開き終わらなかったこと。 */
const opened = (wait) => {
  const known = least
  const told = new Promise((done, fail) => {
    tell = (kind, value) => {
      if (kind === 'error') return fail(new Error(value))
      const message = `${known} まで保存済みと知らせたのに、${value} しか残っていない`
      if (Number(value) < known) return fail(new assert.AssertionError({ message }))
      done(Number(value))
    }
  })
  return Promise.race([told, sleep(wait).then(() => null)])
}

const kill = async () => {
  if (!child) return
  const exit = once(child, 'exit')
  process.kill(-child.pid, 'SIGKILL')
  await exit
  child = undefined
}

const began = performance.now()
let count = 0
let early = 0
try {
  for (; count < times; count++) {
    start()
    // 4回に1回は、開いている途中で落とす
    if (count % 4 === 3) {
      if ((await opened(100 + Math.random() * 500)) === null) early++
    } else {
      assert.notEqual(await opened(30_000), null, '30秒待っても開かない')
      await sleep(Math.random() * 1000)
    }
    await kill()
  }
  start()
  const found = await opened(30_000)
  assert.notEqual(found, null, '30秒待っても開かない')
  await kill()
  const seconds = Math.round((performance.now() - began) / 1000)
  console.log(
    `OK  強制終了 ${count}回（うち開き終わる前 ${early}回）。毎回開けて、保存済みと知らせた文が残っていた。` +
      `最後に残っていたのは ${found}語（${seconds}秒）`,
  )
  await place.remove()
  process.exit(0)
} catch (error) {
  await kill()
  console.log(`NG  ${count}回目の強制終了のあと\n${error.stack}\n中身は ${place.path} に残した`)
  process.exit(1)
}
