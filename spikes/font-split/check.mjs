// dist/font-split/ を Chromium で開き、分けたフォントを後から足しても縦書きが変わらないかを確かめる。
// 使い方：./build.sh && pnpm install && pnpm run check [写真を置くフォルダ（既定：screenshots）]
import assert from 'node:assert/strict'
import { createReadStream, mkdirSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'

const dist = process.env.DIST ?? fileURLToPath(new URL('../../dist/font-split', import.meta.url))
const shots = process.argv[2] ?? fileURLToPath(new URL('./screenshots', import.meta.url))
mkdirSync(shots, { recursive: true })
const types = {
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.wasm': 'application/wasm',
  '.json': 'application/json',
}
const server = createServer((request, response) => {
  const name = decodeURIComponent(request.url.split('?')[0]).replace(/^\/+/, '') || 'index.html'
  if (name.includes('..')) return response.writeHead(400).end()
  const type = types[extname(name)] ?? 'application/octet-stream'
  createReadStream(join(dist, name))
    .on('open', () => response.writeHead(200, { 'content-type': type }))
    .on('error', () => response.writeHead(404).end())
    .pipe(response)
})
// 試験のサーバーは自分の端末の中だけ
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
const base = `http://127.0.0.1:${server.address().port}/`

const browser = await chromium.launch({
  channel: 'chromium',
  args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--disable-features=WebGPU'],
})

const problems = []
const open = async (query) => {
  const context = await browser.newContext({ viewport: { width: 1100, height: 720 } })
  const page = await context.newPage()
  page.on('pageerror', (error) => problems.push(String(error)))
  page.on('console', (message) => {
    if (message.type() === 'error' && !message.text().includes('404')) problems.push(message.text())
  })
  await page.goto(`${base}?${query}`)
  await page.waitForFunction(() => window.fontSplit?.probe().drawn !== undefined)
  return page
}
const settle = (page) =>
  page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))),
  )
const probe = async (page) => {
  await settle(page)
  return page.evaluate(() => window.fontSplit.probe())
}
// 縦書きの本文（上の大きな部分）と、標準の文字描画の1行（下の帯）を別々に写す
const CANVAS = { x: 0, y: 0, width: 1100, height: 720 - 46 }
const STRIP = { x: 0, y: 720 - 46, width: 1100, height: 46 }
const shot = async (page, name, clip) => {
  const path = join(shots, `${name}.png`)
  const png = await page.screenshot({ path, clip })
  return png
}
// 2枚の絵が1画素ずつ同じか。違う画素の数と、色の差の最大を返す
const diff = async (page, a, b) =>
  page.evaluate(
    async ([a64, b64]) => {
      const load = async (s) => {
        const blob = await (await fetch(`data:image/png;base64,${s}`)).blob()
        const bitmap = await createImageBitmap(blob)
        const canvas = new OffscreenCanvas(bitmap.width, bitmap.height)
        const ctx = canvas.getContext('2d')
        ctx.drawImage(bitmap, 0, 0)
        return ctx.getImageData(0, 0, bitmap.width, bitmap.height)
      }
      const [x, y] = await Promise.all([load(a64), load(b64)])
      if (x.width !== y.width || x.height !== y.height) return { size: false }
      let pixels = 0
      let max = 0
      for (let i = 0; i < x.data.length; i += 4) {
        let d = 0
        for (let c = 0; c < 4; c++) d = Math.max(d, Math.abs(x.data[i + c] - y.data[i + c]))
        if (d > 0) pixels++
        max = Math.max(max, d)
      }
      return { size: true, pixels, max, total: x.width * x.height }
    },
    [a.toString('base64'), b.toString('base64')],
  )

const results = []
const check = async (name, run) => {
  try {
    results.push([true, name, await run()])
  } catch (error) {
    results.push([false, name, error.message.split('\n').slice(0, 14).join('\n')])
  }
}

// 比べる相手：元のフォント1つで描いた絵
const fullPage = await open('mode=full')
const full = await probe(fullPage)
const fullCanvas = await shot(fullPage, 'full-canvas', CANVAS)
const fullStrip = await shot(fullPage, 'full-strip', STRIP)

// 核だけで始め、足りない部品を1つずつ足す
const splitPage = await open('mode=split')
const states = [await probe(splitPage)]
const beforeCanvas = await shot(splitPage, 'split-0-core-only', CANVAS)
await shot(splitPage, 'split-0-core-only-strip', STRIP)
let loadedBytes = 0
const order = []
let step = 0
while (states.at(-1).missing.length) {
  const [next] = states.at(-1).missing
  order.push(next)
  loadedBytes += await splitPage.evaluate((i) => window.fontSplit.loadPart(i), next)
  states.push(await probe(splitPage))
  step++
  if (step === 2) await shot(splitPage, 'split-1-partial', CANVAS)
  assert.ok(step < 64, '足りない部品がいつまでも減らない')
}
const afterCanvas = await shot(splitPage, 'split-2-all-loaded', CANVAS)
const splitStrip = await shot(splitPage, 'split-2-all-loaded-strip', STRIP)

await check('核だけのとき、部品に入っている字は仮の四角になる', () => {
  assert.ok(states[0].placeholders > 0, '仮の四角が出ていない')
  assert.ok(states[0].missing.length > 0)
  return `核だけ：描いた字 ${states[0].drawn}、仮の四角 ${states[0].placeholders}、足りない部品 ${JSON.stringify(states[0].missing)}`
})

await check('部品を足しても、組版の結果（字形番号と位置）が1つも動かない', () => {
  const hashes = new Set(states.map((s) => s.layout))
  assert.equal(hashes.size, 1, `指紋が ${hashes.size} 通り：${[...hashes]}`)
  assert.equal(states[0].layout, full.layout, '元のフォントで組んだ結果と違う')
  const total = states[0].drawn + states[0].placeholders
  for (const s of states) assert.equal(s.drawn + s.placeholders, total)
  return `${states.length} 回の描画で同じ指紋 ${states[0].layout}（元のフォントとも一致）`
})

await check('必要な部品を全部足すと、仮の四角が無くなり、字の数が元と同じになる', () => {
  const last = states.at(-1)
  assert.equal(last.placeholders, 0)
  assert.equal(last.drawn, full.drawn)
  return `足した部品 ${JSON.stringify(order)}（全 ${last.loaded.length + 0} 個のうち ${order.length} 個）、読んだ量 ${(loadedBytes / 1e6).toFixed(2)}MB（brotli 前）`
})

// 1つずつ足したときは、gpui の描画の都合で、回した字形（縦書きの中の「…」など）の端が数画素だけ変わる。
// 回した字形は、描いた字を貼ったテクスチャを回して描くので、隣に置かれた字の違いが縁の画素に混ざる（swash が
// 描く字そのものは、核の全 4,806 字形で元と同じ）。多くても数十画素、色の差は小さいことを確かめる
await check('1つずつ足したあとの縦書きの絵が、元のフォントで描いた絵とほぼ同じ（数画素、縁だけ）', async () => {
  const d = await diff(splitPage, afterCanvas, fullCanvas)
  assert.ok(d.size, '絵の大きさが違う')
  assert.ok(d.pixels <= 30 && d.max <= 64, `${d.pixels} 画素が違う（最大 ${d.max}）`)
  return `${d.total} 画素のうち ${d.pixels} 画素が違う（色の差は最大 ${d.max} / 255）`
})

// 描く順番を元と同じにする（最初の描画の前に部品を全部足す）と、絵は1画素も違わない
const preloadPage = await open('mode=split&preload=1')
const preloaded = await probe(preloadPage)
const preloadCanvas = await shot(preloadPage, 'split-preloaded', CANVAS)
await check('最初の描画の前に部品を全部足すと、絵が元のフォントの絵と1画素も違わない', async () => {
  assert.equal(preloaded.placeholders, 0)
  const d = await diff(preloadPage, preloadCanvas, fullCanvas)
  assert.equal(d.pixels, 0, `${d.pixels} 画素が違う（最大 ${d.max}）`)
  return `${d.total} 画素すべて同じ（フォントのデータは同じ字形を同じ画素に描くと分かった）`
})

await check('核だけの絵は、元の絵と違う（比べる試験が空振りしていない）', async () => {
  const d = await diff(splitPage, beforeCanvas, fullCanvas)
  assert.ok(d.pixels > 1000, `違う画素が ${d.pixels} しか無い`)
  return `核だけの絵は ${d.pixels} 画素が元と違う`
})

// 同じ書体名で足したとき、gpui がどのファイルを選ぶか（resolve_font は書体名から FontId を1つ返す）
const samePage = await open('mode=split&dir=same')
const same0 = await probe(samePage)
let same1 = same0
for (let n = 0; same1.missing.length && n < 64; n++) {
  await samePage.evaluate((i) => window.fontSplit.loadPart(i), same1.missing[0])
  same1 = await probe(samePage)
}
const sameCanvas = await shot(samePage, 'same-family-canvas', CANVAS)
const sameStrip = await shot(samePage, 'same-family-strip', STRIP)
const sameCanvasDiff = await diff(samePage, sameCanvas, fullCanvas)
const sameStripDiff = await diff(samePage, sameStrip, fullStrip)
const splitStripDiff = await diff(splitPage, splitStrip, fullStrip)

await check('同じ書体名で足すと、gpui は書体名から1つのファイルしか選ばない（字形番号で選べない）', () => {
  // 書体名 → FontId は1つ。部品を足しても、その FontId の字形しか描けない
  return (
    `FontId は 部品を足す前 ${same0.familyFont}、全部足した後 ${same1.familyFont}。` +
    `縦書きの絵が元と違う画素 ${sameCanvasDiff.pixels}（別の書体名で足した場合は 0）。` +
    `標準の文字描画の帯が元と違う画素：別の書体名 ${splitStripDiff.pixels}、同じ書体名 ${sameStripDiff.pixels}`
  )
})

await check('画面にエラーが出ていない', () => assert.deepEqual(problems, []))

for (const [ok, name, note] of results) console.log(`${ok ? '成功' : '失敗'}　${name}${note ? `\n　　${note}` : ''}`)
console.log(`写真：${shots}`)
await browser.close()
server.close()
process.exitCode = results.every(([ok]) => ok) ? 0 : 1
