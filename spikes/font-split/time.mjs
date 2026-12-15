// 部品が届いたときに、画面の処理（メインスレッド）が続けて塞がる時間を測る。
// 使い方：./build.sh && pnpm run time
// 「処理」は CPU を使った時間、「実時間」は始めから終わりまで。機械が混んでいると、実時間だけが延びる。
import { setTimeout as sleep } from 'node:timers/promises'
import { chromium } from 'playwright'
import { launchOptions, open, probe, serve } from './browser.mjs'

const tasks = async (page, run) => {
  const client = await page.context().newCDPSession(page)
  const events = []
  client.on('Tracing.dataCollected', ({ value }) => events.push(...value))
  await client.send('Tracing.start', { categories: 'disabled-by-default-devtools.timeline,devtools.timeline,toplevel,__metadata' })
  await run()
  const ended = new Promise((resolve) => client.once('Tracing.tracingComplete', resolve))
  await client.send('Tracing.end')
  await ended
  const mains = new Set(
    events.filter((e) => e.name === 'thread_name' && e.args.name === 'CrRendererMain').map((e) => `${e.pid}/${e.tid}`),
  )
  return events
    .filter((e) => e.name === 'RunTask' && mains.has(`${e.pid}/${e.tid}`))
    .map((e) => ({ cpu: (e.tdur ?? 0) / 1000, wall: e.dur / 1000 }))
}
const longest = (all) =>
  ['cpu', 'wall']
    .map((kind) => all.map((task) => task[kind]).sort((a, b) => b - a).slice(0, 4))
    .map((times, i) => `${['処理', '実時間'][i]} ${times.map((ms) => ms.toFixed(1)).join('・')}ms`)
    .join('、')

const server = await serve()
const runs = { together: [], apart: [], typing: [] }
for (let i = 0; i < 10; i++) {
  const browser = await chromium.launch(launchOptions)
  for (const gap of [0, 200]) {
    server.answer = (name) => (name.startsWith('fonts/part-') ? 'hold' : undefined)
    const context = await browser.newContext({ viewport: launchOptions.viewport })
    const page = await open(context, server.url)
    const type = async () => {
      for (const key of 'abcdefghij') {
        await page.keyboard.type(key)
        await sleep(50)
      }
    }
    if (gap) runs.typing.push(...(await tasks(page, type)))
    const arrive = async () => {
      server.answer = () => undefined
      for (const { send } of server.held.splice(0)) {
        send()
        if (gap) await sleep(gap)
      }
      await sleep(800)
      await probe(page)
    }
    runs[gap ? 'apart' : 'together'].push(...(await tasks(page, arrive)))
    await context.close()
  }
  await browser.close()
}
console.log('10回ずつ測った中で、長いものから4つ')
console.log(`7個がまとめて届く：${longest(runs.together)}`)
console.log(`1個ずつ届く：${longest(runs.apart)}`)
console.log(`待っている間に打つ：${longest(runs.typing)}`)
server.close()
process.exit()
