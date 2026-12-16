// Chromium（iPhone のふり）で、操作の記録を取り、records/ に置く（#162）。
// 使い方：../build.sh のあとに `node take.mjs`。作る記録は `record.mjs` の `play` の操作で、試験が流す。
// 本文は、入れた見本の文だけ。記録には、字数しか入らない。
import { mkdir, writeFile } from 'node:fs/promises'
import { borrow, serve } from './browser.mjs'
import { play, reopen } from './record.mjs'

const SAMPLE = `　吾輩は猫である。名前はまだ無い。
　どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。

「え、12月25日!?　それは本当ですか」
　彼は Rust と gpui で書かれたエディタを、ゆっくりと開いた。「速い……」——そう呟いた。`

const server = await serve()
const folder = new URL('./records/', import.meta.url)
await mkdir(folder, { recursive: true })
for (const [name, vertical] of [['vertical', true], ['horizontal', false]]) {
  const { context, close } = await borrow({ viewport: { width: 390, height: 720 }, hasTouch: true, isMobile: true })
  const screen = await reopen(context, server.url, vertical, SAMPLE)
  await play(screen, { vertical, pitch: await measure(screen, vertical) })
  const record = await screen.page.evaluate(() => window.fuminelRecord())
  await writeFile(new URL(`162-${name}.json`, folder), `${JSON.stringify(JSON.parse(record))}\n`)
  console.log(`${name}：${JSON.parse(record).events.length}件、${record.length}文字`)
  if (screen.errors.length) throw new Error(screen.errors.join('\n'))
  await close()
}
server.close()
process.exit(0)

/** 1字分の大きさ。カーソルを1字動かして測る。 */
async function measure(screen, vertical) {
  await screen.press('Control+Home')
  const from = await screen.probe()
  await screen.press(vertical ? 'ArrowDown' : 'ArrowRight')
  const to = await screen.probe()
  await screen.press('Control+Home')
  return vertical ? to.caretY - from.caretY : to.caretX - from.caretX
}
