// 20万字の作品で、保存と開く時間を測る。使い方：./build.sh && pnpm install && pnpm run time
// PROFILE_DIR を渡すと、測る場所（ディスク）を変えられる
import { launch, open, profile, ready, saved, serve, state } from './browser.mjs'

const server = await serve()
const url = `http://127.0.0.1:${server.address().port}`
const place = await profile()
const context = await launch(place.path)
const line = (name, times) => {
  const sorted = times.toSorted((a, b) => a - b)
  const at = (rate) => sorted[Math.floor((sorted.length - 1) * rate)].toFixed(1)
  console.log(`| ${name} | ${at(0.5)} | ${at(0.95)} | ${at(1)} |`)
}
console.log('| | 中央 (ms) | 95% | 最大 |\n|---|---:|---:|---:|')
const sizes = []

for (const step of [50, 3]) {
  const work = `step${step}`
  const note = `20万字、${step}字ずつ`
  let page = await open(context, url, { work })
  await saved(page)
  const first = await page.evaluate(async (step) => {
    const start = performance.now()
    window.app.fill(200_000, step)
    const made = performance.now()
    const done = new Promise((done) => (window.changed = done))
    window.app.save_now()
    const asked = performance.now()
    await done
    return [made - start, asked - made, performance.now() - made]
  }, step)
  line(`${note}：全部を初めて保存（画面を止める分）`, [first[1]])
  line(`${note}：全部を初めて保存（終わるまで）`, [first[2]])

  const saves = await page.evaluate(async () => {
    const held = []
    const whole = []
    for (let count = 0; count < 200; count++) {
      window.app.type_text('吾輩は猫である名前はまだ無い')
      const start = performance.now()
      const done = new Promise((done) => (window.changed = done))
      window.app.save_now()
      held.push(performance.now() - start)
      await done
      whole.push(performance.now() - start)
      await new Promise((done) => setTimeout(done, 20))
    }
    return [held, whole]
  })
  line(`${note}：14字を足して保存（画面を止める分）`, saves[0])
  line(`${note}：14字を足して保存（終わるまで）`, saves[1])
  sizes.push([
    note,
    await page.evaluate(async (work) => {
      const root = await navigator.storage.getDirectory()
      const directory = await (await root.getDirectoryHandle('works')).getDirectoryHandle(work)
      let size = 0
      for (const name of ['a', 'b']) size += (await (await directory.getFileHandle(name)).getFile()).size
      return size
    }, work),
  ])

  const times = []
  for (let count = 0; count < 20; count++) {
    await page.reload()
    await ready(page)
    times.push(await page.evaluate(() => window.took))
    if ((await state(page)).access !== 'writing') throw new Error('書けない')
  }
  line(`${note}：開く（裏の処理の読み込みから画面の状態ができるまで）`, times)

  times.length = 0
  for (let count = 0; count < 5; count++) {
    const reader = await open(context, url, { work })
    times.push(await reader.evaluate(() => window.took))
    await reader.close()
  }
  line(`${note}：2つめのタブで読むだけで開く`, times)

  // 書けなかったあとの、全部の作り直し
  await page.goto(`${url}/?${new URLSearchParams({ work, worker: './faulty-worker.js' })}`)
  await ready(page)
  const rewrites = await page.evaluate(async () => {
    const faults = new BroadcastChannel('faults')
    const times = []
    for (let count = 0; count < 10; count++) {
      for (const rate of [1, 0]) {
        faults.postMessage(rate)
        await new Promise((done) => setTimeout(done, 20))
        if (rate) window.app.type_text('字')
        const done = new Promise((done) => (window.changed = done))
        const start = performance.now()
        window.app.save_now()
        await done
        if (!rate) times.push(performance.now() - start)
      }
    }
    return times
  })
  line(`${note}：書けなかったあとに全部を作り直す`, rewrites)
  await page.close()
}
for (const [note, size] of sizes) console.log(`\n${note}のファイル：${(size / 1024).toFixed(0)}KB`)
console.log(`\n${context.browser()?.version() ?? ''}`)
await context.close()
await place.remove()
server.close()
