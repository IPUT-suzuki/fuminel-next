// 1つの台本を、パソコンとスマホ、縦書きと横書きの4通りで動かし、写真を残す。
// 使い方：node .claude/skills/verify/drive.mjs <台本.mjs> <写真のフォルダ> [名前の一部]
//
// 台本は、次のものを受け取る関数を `export default` する。どれかの中で失敗しても、残りの組み合わせは続ける。
// `export const start = 'shelf'` も書くと、作品ではなく本棚から始める（作品を1つ作らない）。
//   screen           画面。`paste`・`commit`・`compose`・`press`・`probe`・`text`・`until`（crates/web/check/browser.mjs）
//   name, phone, vertical  今の組み合わせ
//   open()           同じ端末の、もう1つのタブを開く。開き直すには `screen.page.reload()` のあとに `screen.ready()`
//   tap(x, y)        軽く押す。パソコンではクリック
//   hold(x, y, ms)   長く押して離す。はじめは 700 ミリ秒
//   drag(from, to)   なぞり、止めてから離す（勢いは付かない）
//   keyboard(hidden) スマホのキーボードで、下 `hidden` px が隠れたまねをする。0 で閉じる
//   trace(action)    `action` の間、1コマごとの `probe` を集めて返す
//   shot(title)      写真を撮る
import { mkdir } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { borrow, fakeKeyboard, keyboard, Screen, serve } from '../../../crates/web/check/browser.mjs'

const [script, folder, only = ''] = process.argv.slice(2)
if (!folder) throw new Error('台本と、写真を置くフォルダを渡す')
await mkdir(folder, { recursive: true })
const { default: play, start } = await import(pathToFileURL(resolve(script)))

const server = await serve()
const setups = [
  ['パソコン', { viewport: { width: 1000, height: 640 } }],
  ['スマホ', { viewport: { width: 390, height: 720 }, hasTouch: true, isMobile: true }],
].flatMap(([device, options]) =>
  [true, false].map((vertical) => ({ name: `${device}-${vertical ? '縦書き' : '横書き'}`, phone: device === 'スマホ', vertical, options })),
)
const pause = (ms) => new Promise((done) => setTimeout(done, ms))

const run = async ({ name, phone, vertical, options }) => {
  const { context, close } = await borrow(options)
  // 台本の中で書き方を替えて開き直しても、替えたほうを残す
  const direction = `localStorage.getItem('fuminel-direction') ?? localStorage.setItem('fuminel-direction', '${vertical ? 'vertical' : 'horizontal'}')`
  const init = `${direction};${phone ? `(${fakeKeyboard})()` : ''}`
  const open = () => (start === 'shelf' ? Screen.openShelf(context, server.url, init) : Screen.open(context, server.url, init))
  const screen = await open()
  const { mouse } = screen.page
  const touch = (type, ...points) =>
    screen.cdp.send('Input.dispatchTouchEvent', { type, touchPoints: points.map(([x, y]) => ({ x, y })) })
  const down = (at) => (phone ? touch('touchStart', at) : mouse.move(...at).then(() => mouse.down()))
  const move = (at) => (phone ? touch('touchMove', at) : mouse.move(...at))
  const up = () => (phone ? touch('touchEnd') : mouse.up())
  const hold = async (x, y, ms = 700) => {
    await down([x, y])
    if (ms) await pause(ms)
    await up()
    await screen.settle()
  }
  let count = 0
  const shot = async (title) => {
    await screen.settle()
    count += 1
    await screen.page.screenshot({ path: join(folder, `${name}-${count}-${title}.png`) })
  }
  const tools = {
    screen, name, phone, vertical, open, hold, shot,
    tap: (x, y) => hold(x, y, 0),
    // 最初に半分まで動かす。少しずつだと、混んだ機械では動いたと見なされる前に長押しになる。
    // 止めてから離す。勢いが残ると、次に押したのが「勢いを止める」ことになる
    drag: async (from, to) => {
      await down(from)
      for (let i = 6; i <= 12; i++) {
        await move(from.map((start, axis) => start + ((to[axis] - start) * i) / 12))
        await pause(16)
      }
      await pause(200)
      await up()
      await screen.settle()
    },
    keyboard: (hidden) => keyboard(screen, hidden),
    trace: async (action) => {
      const seen = []
      let going = true
      const watching = (async () => {
        while (going) seen.push(await screen.probe())
      })()
      try {
        await action()
        await pause(200)
      } finally {
        going = false
        await watching
      }
      return seen
    },
  }
  try {
    await play(tools)
    if (screen.errors.length) throw new Error(`ページのエラー：${screen.errors.join('\n')}`)
    console.log(`成功　${name}`)
    return true
  } catch (error) {
    await shot('失敗').catch(() => {})
    console.log(`失敗　${name}\n${error.stack}`)
    return false
  } finally {
    await close()
  }
}

let passed = true
for (const setup of setups.filter(({ name }) => name.includes(only))) passed = (await run(setup)) && passed
process.exit(passed ? 0 : 1)
