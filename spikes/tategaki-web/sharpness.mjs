// 縦書きの中の回した英字が、ほかの文字と同じくっきりさかを、画面の写真と数で確かめる（#6）。
// 使い方：node sharpness.mjs <直す前の dist> <直した後の dist> <写真を置くフォルダ>
// 直す前の dist は、ひとつ前の版を build.sh で作って dist から移したもの
//
// 本文を空にして英字だけを打ち、字のある画素を囲んだ枠を写真にする。
// 数は「縁の中間の濃さの画素の割合」：字の濃さが0.2〜0.8の画素 ÷ 字のある画素（濃さ0.05以上）。
// ぼやけるほど割合が大きい。縦書きの回した英字は、同じ英字を横書きで打った（回さない）ものと比べる。
import { createReadStream, mkdirSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { extname, join } from 'node:path'
import { chromium } from 'playwright'

const [before, after, out] = process.argv.slice(2)
if (!before || !after || !out) throw new Error('使い方：node sharpness.mjs <前の dist> <後の dist> <写真のフォルダ>')
mkdirSync(out, { recursive: true })

const types = {
  '.html': 'text/html',
  '.css': 'text/css',
  '.js': 'text/javascript',
  '.wasm': 'application/wasm',
}
const serve = async (dist) => {
  const server = createServer((request, response) => {
    const name = request.url === '/' ? 'index.html' : request.url.slice(1)
    createReadStream(join(dist, name))
      .on('open', () => response.writeHead(200, { 'content-type': types[extname(name)] ?? 'application/octet-stream' }))
      .on('error', () => response.writeHead(404).end())
      .pipe(response)
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  return server
}

// WebGL2（ソフトウェアの実装）で描く。ヘッドレスの WebGPU は画面が写らないので、写真では確かめられない（#7）
const browser = await chromium.launch({
  channel: 'chromium',
  args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--disable-features=WebGPU'],
})
const word = 'RustGpui'

// dist を開き、本文を空にして word だけを打った画面の写真（PNG）を返す。字は word しか写らない
const capture = async (dist, scale, vertical) => {
  const server = await serve(dist)
  const context = await browser.newContext({ viewport: { width: 1100, height: 720 }, deviceScaleFactor: scale })
  const page = await context.newPage()
  await page.goto(`http://127.0.0.1:${server.address().port}/`)
  await page.waitForFunction(() => window.tategaki?.probe())
  const settle = () =>
    page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))))
  if (!vertical) {
    await page.mouse.click(60, 25) // 「横書きにする」
    await settle()
  }
  const state = JSON.parse(await page.evaluate(() => window.tategaki.probe()))
  if (state.vertical !== vertical) throw new Error(`縦横が違う：${state.vertical}`)
  await page.keyboard.press('Control+a')
  await page.keyboard.press('Backspace')
  const cdp = await context.newCDPSession(page)
  await cdp.send('Input.insertText', { text: word })
  await settle()
  const png = await page.screenshot()
  await context.close()
  server.close()
  return png
}

// 写真の数と拡大写真を作る。ブラウザの画像の機能を借りる
const measurer = await (await browser.newContext()).newPage()
const analyze = (images) =>
  measurer.evaluate(async (images) => {
    const decode = async (base64) => {
      const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${base64}`)).blob())
      const canvas = new OffscreenCanvas(bitmap.width, bitmap.height)
      const context = canvas.getContext('2d')
      context.drawImage(bitmap, 0, 0)
      return { bitmap, data: context.getImageData(0, 0, bitmap.width, bitmap.height) }
    }
    const full = await Promise.all(images.map((image) => decode(image.base64)))
    // 字の枠：ツールバーより下で、カーソルの赤い線を除いた、字のある画素を囲む
    const crop = ({ bitmap, data }, scale) => {
      const { width, height } = data
      let [left, top, right, bottom] = [width, height, -1, -1]
      for (let y = Math.round(64 * scale); y < height; y++)
        for (let x = 0; x < width; x++) {
          const at = (y * width + x) * 4
          const [r, g, b] = [data.data[at], data.data[at + 1], data.data[at + 2]]
          if (r - g > 40 || 0.299 * r + 0.587 * g + 0.114 * b > 200) continue
          left = Math.min(left, x)
          right = Math.max(right, x)
          top = Math.min(top, y)
          bottom = Math.max(bottom, y)
        }
      const margin = 2
      const box = { x: left - margin, y: top - margin, width: right - left + 1 + margin * 2, height: bottom - top + 1 + margin * 2 }
      const canvas = new OffscreenCanvas(box.width, box.height)
      const context = canvas.getContext('2d')
      context.drawImage(bitmap, box.x, box.y, box.width, box.height, 0, 0, box.width, box.height)
      const cropped = context.getImageData(0, 0, box.width, box.height)
      return { bitmap: canvas.transferToImageBitmap(), data: cropped }
    }
    const decoded = full.map((image, index) => crop(image, images[index].scale))
    const rate = ({ data }) => {
      const pixels = data.data
      let darkest = 0
      const level = []
      for (let i = 0; i < pixels.length; i += 4) {
        // カーソルの赤い線は字ではないので、紙の色として数える
        const reddish = pixels[i] - pixels[i + 1] > 25
        level.push(reddish ? 255 : 0.299 * pixels[i] + 0.587 * pixels[i + 1] + 0.114 * pixels[i + 2])
      }
      const paper = Math.max(...level)
      darkest = paper - Math.min(...level)
      let ink = 0
      let middle = 0
      for (const value of level) {
        const density = (paper - value) / darkest
        if (density >= 0.05) ink++
        if (density >= 0.2 && density <= 0.8) middle++
      }
      return { ink, middle, rate: middle / ink }
    }
    // 拡大写真：整数倍、画素をぼかさずに並べる。縦に長い写真は横に並べる
    const zoom = images[0].zoom
    const gap = 12
    const label = 22
    const sheet = new OffscreenCanvas(
      decoded.reduce((sum, { bitmap }) => sum + bitmap.width * zoom + gap, gap),
      Math.max(...decoded.map(({ bitmap }) => bitmap.height * zoom)) + gap * 2 + label,
    )
    const context = sheet.getContext('2d')
    context.fillStyle = '#fff'
    context.fillRect(0, 0, sheet.width, sheet.height)
    context.imageSmoothingEnabled = false
    context.font = '14px sans-serif'
    let x = gap
    decoded.forEach(({ bitmap }, index) => {
      context.fillStyle = '#222'
      context.fillText(images[index].label, x, 16)
      context.drawImage(bitmap, x, gap + label, bitmap.width * zoom, bitmap.height * zoom)
      x += bitmap.width * zoom + gap
    })
    const blob = await sheet.convertToBlob({ type: 'image/png' })
    const bytes = new Uint8Array(await blob.arrayBuffer())
    let binary = ''
    for (const byte of bytes) binary += String.fromCharCode(byte)
    return { rates: decoded.map(rate), sheet: btoa(binary) }
  }, images)

const rows = []
for (const scale of [1, 1.5, 2]) {
  const shots = [
    ['直す前・縦書き（回した英字）', before, true],
    ['直した後・縦書き（回した英字）', after, true],
    ['横書き（回さない英字・基準）', after, false],
  ]
  const images = []
  for (const [label, dist, vertical] of shots) {
    const png = await capture(dist, scale, vertical)
    images.push({ label, scale, base64: png.toString('base64'), zoom: Math.round(8 / scale) })
  }
  const { rates, sheet } = await analyze(images)
  const name = `sharpness-${scale}x.png`
  writeFileSync(join(out, name), Buffer.from(sheet, 'base64'))
  const row = { 拡大率: scale, 写真: name }
  images.forEach((image, index) => {
    row[image.label] = { 字のある画素: rates[index].ink, 中間の濃さの画素: rates[index].middle, 割合: Number(rates[index].rate.toFixed(3)) }
  })
  rows.push(row)
  console.log(`拡大率 ${scale}倍`)
  for (const [index, image] of images.entries())
    console.log(`　${image.label}　${rates[index].middle} / ${rates[index].ink} = ${(rates[index].rate * 100).toFixed(1)}%`)
}
writeFileSync(join(out, 'sharpness.json'), `${JSON.stringify(rows, null, 2)}\n`)
await browser.close()
