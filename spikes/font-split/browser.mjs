// 試験で使うサーバーと、絵の比べ方。
import { createReadStream } from 'node:fs'
import { createServer } from 'node:http'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const dist = fileURLToPath(new URL('../../dist/font-split', import.meta.url))
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm' }

/**
 * `asked` に、頼まれたファイルの名前が順に入る。
 * `answer(name)` が返すもので、応答を変える：'hold'（`held` に入れて待たせる。送るか切るかは試験が決める）、数（その状態で失敗）、文字列（別の中身）
 */
export const serve = async (headers = {}) => {
  const state = { asked: [], answer: () => undefined, held: [] }
  const server = createServer((request, response) => {
    const name = decodeURIComponent(request.url.split('?')[0]).slice(1) || 'index.html'
    state.asked.push(name)
    const type = { 'content-type': types[extname(name)] ?? 'application/octet-stream' }
    const send = () =>
      createReadStream(join(dist, name))
        .on('open', () => response.writeHead(200, { ...type, ...headers }))
        .on('error', () => response.writeHead(404).end())
        .pipe(response)
    const answer = state.answer(name)
    if (answer === 'hold') state.held.push({ send, cut: () => response.destroy() })
    else if (typeof answer === 'number') response.writeHead(answer).end()
    else if (typeof answer === 'string') response.writeHead(200, headers).end(answer)
    else send()
  })
  // 試験のサーバーは自分の端末の中だけ
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  return Object.assign(state, {
    url: `http://127.0.0.1:${server.address().port}/`,
    fonts: () => state.asked.filter((name) => name.startsWith('fonts/')),
    parts: () => state.asked.filter((name) => name.startsWith('fonts/part-')),
    close: () => server.close(),
  })
}

export const launchOptions = {
  channel: 'chromium',
  viewport: { width: 1100, height: 720 },
  args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--disable-features=WebGPU'],
}

export const probe = (page) =>
  page.evaluate(
    () =>
      new Promise((done) =>
        requestAnimationFrame(() => requestAnimationFrame(() => done(window.probe()))),
      ),
  )

export const open = async (context, url) => {
  const page = await context.newPage()
  await page.goto(url)
  await page.waitForFunction(() => window.probe?.())
  await probe(page)
  return page
}

/** 標準の文字描画の2行（題名と、ゴシック体の文言）と、縦書きの本文。 */
export const AREAS = {
  title: { x: 0, y: 0, width: 1100, height: 40 },
  label: { x: 0, y: 40, width: 1100, height: 40 },
  body: { x: 0, y: 80, width: 1100, height: 640 },
}

/** 2枚の絵の、違う画素の数と、色の差の最大。 */
export const difference = (page, a, b) =>
  page.evaluate(
    async (images) => {
      const [x, y] = await Promise.all(
        images.map(async (image) => {
          const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${image}`)).blob())
          const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d')
          context.drawImage(bitmap, 0, 0)
          return context.getImageData(0, 0, bitmap.width, bitmap.height).data
        }),
      )
      let pixels = 0
      let most = 0
      for (let i = 0; i < x.length; i += 4) {
        const gap = Math.max(...[0, 1, 2, 3].map((c) => Math.abs(x[i + c] - y[i + c])))
        if (gap) pixels++
        most = Math.max(most, gap)
      }
      return { pixels, most }
    },
    [a.toString('base64'), b.toString('base64')],
  )
