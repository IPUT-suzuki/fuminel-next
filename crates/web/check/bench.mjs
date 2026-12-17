// 段落1つを組む時間を、Chromium の中で測る（#5）。
// 後ろに、20万字の試験の速さの上限（打鍵・スクロール・キーボードの出し入れ）も、手元で判定する（#288）。
// 使い方：PROFILE=release ../build.sh && pnpm run bench（CHECK_DIST を変えて回すと、前の版と比べられる）
import { launch, Screen, serve } from './browser.mjs'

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

const server = await serve()
const { context, close } = await launch()
const { page } = await Screen.open(context, server.url)
for (const vertical of [true, false]) {
  for (const [name, source] of cases) {
    const times = await page.evaluate(
      ([source, vertical]) => {
        window.fuminel.layout_times(source, vertical, 20) // ブラウザの最適化が済むまで回す
        return [...window.fuminel.layout_times(source, vertical, 60)]
      },
      [source, vertical],
    )
    times.sort((a, b) => a - b)
    const at = (rate) => times[Math.min(times.length - 1, Math.floor(times.length * rate))].toFixed(1)
    console.log(`${vertical ? '縦' : '横'}　${name}　中央 ${at(0.5)} / 95% ${at(0.95)} / 最大 ${at(1)} ミリ秒`)
  }
}
await close()

// 本棚（#219）：300冊を初めて出すまでの時間と、送る1コマの時間。CI では測らない。手元で、ほかの仕事が動いていないときに測る
{
  const { context, close } = await launch({ viewport: { width: 1000, height: 640 } })
  const shelf = await Screen.openShelf(context, server.url)
  const books = Array.from({ length: 300 }, (_, k) => ({
    title: `本棚の試験の題名${k}　${'あいうえお'.repeat(k % 4)}`,
    count: 1000 + k * 137,
    changed: Date.now() * 1000 - k * 3_600_000_000,
    excerpt: k === 0 ? 'どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所で泣いていた事だけは記憶している。' : '',
    place: k === 0 ? '第一章' : '',
    horizontal: false,
  }))
  const first = await shelf.page.evaluate(async (books) => {
    const start = performance.now()
    window.fuminel.seed_shelf(books)
    for (;;) {
      await new Promise((done) => requestAnimationFrame(done))
      const now = JSON.parse(window.fuminel.probe())
      if (now.books?.length === books.length && now.books[0]?.box) return performance.now() - start
    }
  }, books)
  console.log(`本棚　300冊を初めて出すまで　${first.toFixed(0)} ミリ秒（入れてから、先頭の本を描くまで）`)
  await shelf.until((now) => now.titleFont)
  const { left, right, top, bottom } = await shelf.probe().then((now) => now.shelfView)
  await shelf.page.mouse.move((left + right) / 2, (top + bottom) / 2)
  // コマの始まりから、この描画の処理（組み立てと描く指示）が終わるまで。ブラウザの合成と、画面への描き込みは含まない。
  // gpui の処理のあとに自分の処理が呼ばれるので、そこまでの時間を測る。コマの間隔は、別に出す
  const frames = shelf.page.evaluate(
    () =>
      new Promise((done) => {
        const works = []
        const gaps = []
        let before
        const tick = (now) => {
          works.push(performance.now() - now)
          if (before !== undefined) gaps.push(now - before)
          before = now
          if (works.length < 100) requestAnimationFrame(tick)
          else done({ works, gaps })
        }
        requestAnimationFrame(tick)
      }),
  )
  // 待たずに続けて送り、どのコマでも送っている状態にする
  await Promise.all(Array.from({ length: 400 }, () => shelf.page.mouse.wheel(0, 30)))
  const { works, gaps } = await frames
  const report = (name, list) => {
    list.sort((a, b) => a - b)
    const at = (rate) => list[Math.min(list.length - 1, Math.floor(list.length * rate))].toFixed(1)
    console.log(`本棚　送る1コマ　${name}　中央 ${at(0.5)} / 95% ${at(0.95)} / 最大 ${at(1)} ミリ秒`)
  }
  report('処理の時間', works)
  report('コマの間隔（60コマなら16.7）', gaps)
  await close()
}

// 比べるため、長い本文を同じやり方で送ったときの処理の時間。本棚の送りが、本文の送りより重くないことを見る
{
  const { context, close } = await launch({ viewport: { width: 1000, height: 640 } })
  const screen = await Screen.open(context, server.url, `localStorage.setItem('fuminel-direction', 'horizontal')`)
  await screen.paste(`${plain}\n`.repeat(400))
  await screen.press('Control+Home')
  await screen.settle()
  await screen.page.mouse.move(500, 300)
  const frames = screen.page.evaluate(
    () =>
      new Promise((done) => {
        const works = []
        const tick = (now) => {
          works.push(performance.now() - now)
          if (works.length < 100) requestAnimationFrame(tick)
          else done(works)
        }
        requestAnimationFrame(tick)
      }),
  )
  await Promise.all(Array.from({ length: 400 }, () => screen.page.mouse.wheel(0, 30)))
  const works = (await frames).sort((a, b) => a - b)
  const at = (rate) => works[Math.min(works.length - 1, Math.floor(works.length * rate))].toFixed(1)
  console.log(`本文　送る1コマ（比べるため）処理の時間　中央 ${at(0.5)} / 95% ${at(0.95)} / 最大 ${at(1)} ミリ秒`)
  await close()
}
server.close()
