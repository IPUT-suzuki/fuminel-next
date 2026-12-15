// dist/font-split/ を Chromium で開き、分けたフォントを後から読む画面を確かめる。写真は screenshots/ に置く。
// 使い方：./build.sh && pnpm install && pnpm run check
import assert from 'node:assert/strict'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { AREAS, difference, launchOptions, open, probe, serve } from './browser.mjs'

const shots = fileURLToPath(new URL('./screenshots', import.meta.url))
const areas = Object.keys(AREAS)
// 端末に残すものを、試験ごとに空から始める。ブラウザを閉じても残るよう、ディスクに置く
const fresh = async (run) => {
  const path = await mkdtemp(join(tmpdir(), 'fuminel-fonts-'))
  const start = () => chromium.launchPersistentContext(path, launchOptions)
  try {
    return await run(start)
  } finally {
    await rm(path, { recursive: true, force: true, maxRetries: 10 })
  }
}
const shoot = async (page, name) => {
  if (name) await page.screenshot({ path: join(shots, `${name}.png`) })
  return Object.fromEntries(
    await Promise.all(areas.map(async (area) => [area, await page.screenshot({ clip: AREAS[area] })])),
  )
}
const gaps = async (page, a, b) =>
  Object.fromEntries(await Promise.all(areas.map(async (area) => [area, await difference(page, a[area], b[area])])))
// 回した字形（「…」など）の縁は、隣に置かれた字の順で数画素だけ変わる（#22）
const same = (gap) => Object.values(gap).every(({ pixels, most }) => pixels <= 30 && most <= 64)
const untilSame = async (page, wanted) => {
  let gap
  for (let i = 0; i < 100; i++) {
    gap = await gaps(page, await shoot(page), wanted)
    if (same(gap)) return gap
    await sleep(100)
  }
  assert.fail(`元のフォントの絵と同じにならない：${JSON.stringify(gap)}`)
}

const whole = await fresh(async (start) => {
  const server = await serve()
  const context = await start()
  const page = await open(context, `${server.url}?whole=1`)
  const result = { probe: await probe(page), shots: await shoot(page, 'whole') }
  await page.keyboard.type('abc')
  Object.assign(result, { typedProbe: await probe(page), typedShots: await shoot(page) })
  await context.close()
  server.close()
  return result
})

const tests = {
  '後から届いても行と字の位置が動かず、題名・文言・本文が、元のフォントと同じ絵になる': () =>
    fresh(async (start) => {
      const server = await serve()
      server.answer = (name) => (name.startsWith('fonts/part-') ? 'hold' : undefined)
      const context = await start()
      const page = await open(context, server.url)
      const waiting = await shoot(page, 'waiting')
      const before = await gaps(page, waiting, whole.shots)
      for (const area of areas) assert.ok(before[area].pixels > 1000, `${area} が初めから元と同じ`)
      const layouts = new Set([(await probe(page)).layout])
      assert.ok(server.held.length > 1)
      while (server.held.length) {
        server.held.shift().send()
        await sleep(100)
        layouts.add((await probe(page)).layout)
      }
      const gap = await untilSame(page, whole.shots)
      await shoot(page, 'arrived')
      assert.deepEqual([...layouts], [whole.probe.layout])
      const parts = server.parts()
      assert.equal(new Set(parts).size, parts.length, '同じ部品を2度頼んだ')
      assert.equal(server.asked.filter((name) => name.startsWith('fonts/core-')).length, 1)
      const { paints } = await probe(page)
      await sleep(500)
      assert.equal((await probe(page)).paints, paints, '届いたあとも描き続けている')
      await context.close()
      server.close()
      return `部品 ${parts.length}個。元の絵と違う画素：${areas.map((a) => `${a} ${gap[a].pixels}`).join('、')}`
    }),

  '描く前に部品を頼んでも、2度は頼まない': () =>
    fresh(async (start) => {
      const server = await serve()
      const context = await start()
      await untilSame(await open(context, `${server.url}?prepare=1`), whole.shots)
      assert.equal(server.parts().length, 7)
      assert.equal(new Set(server.parts()).size, 7)
      await context.close()
      server.close()
    }),

  '2度目に開くとき、フォントを通信で読まない': () =>
    fresh(async (start) => {
      // ブラウザのキャッシュが効かない配り方でも、読まない
      const server = await serve({ 'cache-control': 'no-store' })
      let context = await start()
      await untilSame(await open(context, server.url), whole.shots)
      const first = server.fonts().length
      await context.close()
      server.asked.length = 0
      context = await start()
      await untilSame(await open(context, server.url), whole.shots)
      assert.deepEqual(server.fonts(), [])
      const page = await context.newPage()
      await (await context.newCDPSession(page)).send('Network.clearBrowserCache')
      await untilSame(await open(context, server.url), whole.shots)
      assert.deepEqual(server.fonts(), [])
      await context.close()
      server.close()
      return `1度目 ${first}個、ブラウザを閉じて開き直した2度目 0個、ブラウザのキャッシュを消したあと 0個`
    }),

  '端末に残せないブラウザでも読める': () =>
    fresh(async (start) => {
      const visit = async (headers) => {
        const server = await serve(headers)
        const context = await start()
        await context.addInitScript(() => delete window.caches)
        const page = await open(context, server.url)
        assert.equal(await page.evaluate(() => 'caches' in window), false)
        await untilSame(page, whole.shots)
        server.asked.length = 0
        await untilSame(await open(context, server.url), whole.shots)
        const again = server.fonts().length
        await (await context.newCDPSession(page)).send('Network.clearBrowserCache')
        server.asked.length = 0
        await untilSame(await open(context, server.url), whole.shots)
        const cleared = server.fonts().length
        await context.close()
        server.close()
        return `2度目 ${again}個、ブラウザのキャッシュを消したあと ${cleared}個`
      }
      const kept = await visit({ 'cache-control': 'public, max-age=31536000, immutable' })
      return `immutable で配ったとき：${kept}`
    }),

  '前の版のフォントを端末から消す': () =>
    fresh(async (start) => {
      const server = await serve()
      const context = await start()
      const page = await open(context, server.url)
      await untilSame(page, whole.shots)
      const names = () =>
        page.evaluate(async () => (await (await caches.open('fuminel-fonts')).keys()).map(({ url }) => url))
      await page.evaluate(async () => {
        await (await caches.open('fuminel-fonts')).put('/fonts/core-old.otf', new Response('old'))
      })
      const before = await names()
      await page.reload()
      await page.waitForFunction(() => window.probe?.())
      await sleep(300)
      const after = await names()
      assert.deepEqual(after, before.filter((name) => !name.endsWith('core-old.otf')))
      await context.close()
      server.close()
    }),

  '通信が切れていても打てて、戻ったらすぐ直る': () =>
    fresh(async (start) => {
      const server = await serve()
      server.answer = (name) => (name.startsWith('fonts/part-') ? 'hold' : undefined)
      const context = await start()
      const page = await open(context, server.url)
      await context.setOffline(true)
      // 待っていた分も、途中で切れる
      server.answer = (name) => (name.startsWith('fonts/part-') ? 503 : undefined)
      for (const { cut } of server.held) cut()
      await page.keyboard.type('abc')
      const typed = await probe(page)
      assert.equal(typed.typed, 3)
      assert.equal(typed.layout, whole.typedProbe.layout)
      await shoot(page, 'offline')
      server.answer = () => undefined
      await context.setOffline(false)
      await untilSame(page, whole.typedShots)
      await context.close()
      server.close()
    }),

  'サーバーが失敗を返すか、別のものを返しても、残さずにやり直す': () =>
    fresh(async (start) => {
      const server = await serve()
      let tries = 0
      server.answer = (name) => {
        if (!name.startsWith('fonts/part-')) return undefined
        tries++
        return tries % 2 ? 503 : '<p>ログインしてください</p>'
      }
      const context = await start()
      const page = await open(context, server.url)
      const broken = () => [...new Set(server.parts())].filter((name) => server.parts().filter((n) => n === name).length > 2)
      while (broken().length < 7) await sleep(50)
      await page.keyboard.type('abc')
      assert.equal((await probe(page)).typed, 3)
      server.answer = () => undefined
      await untilSame(page, whole.typedShots)
      await context.close()
      server.close()
      return `7個の部品で、合わせて${tries}回の失敗のあと`
    }),
}

let failed = 0
for (const [name, run] of Object.entries(tests)) {
  try {
    const note = await run()
    console.log(`成功　${name}${note ? `\n　　${note}` : ''}`)
  } catch (error) {
    failed++
    console.log(`失敗　${name}\n${error.stack}`)
  }
}
process.exit(failed ? 1 : 0)
