// 段落1つを組む時間を、Chromium の中で測る（#5）。
// 使い方：./build.sh && node bench.mjs [dist のフォルダ…]（複数渡すと並べて比べる）
import { createReadStream } from 'node:fs'
import { createServer } from 'node:http'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'

const dists = process.argv.slice(2)
if (!dists.length) dists.push(fileURLToPath(new URL('../../dist', import.meta.url)))
const types = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.wasm': 'application/wasm' }

const plain = 'どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所で泣いていた事だけは記憶している。'
const ruby = plain.replace('見当', '見当《けんとう》')
const rich = ruby.replace('薄暗', '薄暗《うすぐら》').replace('所', '所《ところ》').replace('記憶', '記憶《きおく》')
const cases = [
  ['飾りなし 470字', plain.repeat(10)],
  ['ルビ10個 470字', ruby.repeat(10)],
  ['ルビ40個 470字', rich.repeat(10)],
  ['ルビ10個・傍点10個・縦中横10個 490字', ruby.replace('泣いて', '《《泣いて》》').replace('何でも', '12何でも').repeat(10)],
  ['ルビ40個 1,880字', ruby.repeat(40)],
]

const browser = await chromium.launch({
  channel: 'chromium',
  args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--disable-features=WebGPU'],
})
for (const dist of dists) {
  const server = createServer((request, response) => {
    const name = request.url === '/' ? 'index.html' : request.url.slice(1)
    createReadStream(join(dist, name))
      .on('open', () => response.writeHead(200, { 'content-type': types[extname(name)] ?? 'application/octet-stream' }))
      .on('error', () => response.writeHead(404).end())
      .pipe(response)
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const page = await browser.newPage()
  await page.goto(`http://127.0.0.1:${server.address().port}/`)
  await page.waitForFunction(() => window.tategaki?.probe())
  console.log(dist)
  for (const vertical of [true, false]) {
    for (const [name, source] of cases) {
      const times = await page.evaluate(
        async ([source, vertical]) => {
          const font = new Uint8Array(await (await fetch('./NotoSerifJP-Regular.otf')).arrayBuffer())
          window.tategaki.layout_times(font, source, vertical, 20) // ブラウザの最適化が済むまで回す
          return [...window.tategaki.layout_times(font, source, vertical, 60)]
        },
        [source, vertical],
      )
      times.sort((a, b) => a - b)
      const at = (rate) => times[Math.min(times.length - 1, Math.floor(times.length * rate))].toFixed(1)
      console.log(`${vertical ? '縦' : '横'}　${name}　中央 ${at(0.5)} / 95% ${at(0.95)} / 最大 ${at(1)} ミリ秒`)
    }
  }
  await page.close()
  server.close()
}
await browser.close()
